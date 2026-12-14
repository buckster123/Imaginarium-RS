//! `Partial-Flock` — 256-Partial Autonomous Harmonic Ecology (Phase 9).
//!
//! Each of 256 sinusoidal partials is an autonomous Boid navigating continuous
//! `(log2_freq, vel_log2, amp, stereo_pan, phase)` space under:
//! - Boids flocking rules (`cohesion`, `separation`, `alignment`)
//! - Polyphonic Attractor Lattices (`harmonic_organ`, `prime_cathedral`, `vowel_formant`, `metallic_rain`, `just_chord`)
//! - **Zero-EQ Spectral Anti-Collision Repulsor Field**: live sliding 512-pt `realfft`
//!   analysis of a competing track fed via `feed_sidechain_block` (`preset: "repulsor:<track_id>"`)
//!   physically pushes colliding partials aside in log-frequency space without EQ cuts!
//! - Interactive 2D Gravity Well (`well_x`, `well_y`, `well_strength`) & manual Repulsor Wall
//!   (`repulsor_hz`, `repulsor_strength`) for tactile Vue Starfield painting.

use std::f32::consts::{PI, TAU};
use std::sync::Arc;

use audio_core::{
    ControlSpec, ControlValue, InstrumentManifest, MacroSpec, ProbeSpec, SeededRng, UniversalSynth,
};
use realfft::num_complex::Complex;
use realfft::{RealFftPlanner, RealToComplex};

use crate::primitives::{midi_note_to_hz, Dahdsr, DahdsrParams, DcBlocker};

pub const NUM_PARTIALS: usize = 256;
const MAX_ACTIVE_NOTES: usize = 6;
const FFT_SIZE: usize = 512;
const MAX_REPULSOR_PEAKS: usize = 8;
const BOID_CTRL_STRIDE: usize = 64; // 750 Hz @ 48 kHz — silky smooth, blazing fast

#[derive(Debug, Clone)]
struct ActiveNote {
    key_id: u8,
    midi_pitch: f64,
    velocity: f32,
    env: Dahdsr,
    active_key: Option<u8>,
    age: u64,
}

impl ActiveNote {
    fn new() -> Self {
        Self {
            key_id: 60,
            midi_pitch: 60.0,
            velocity: 0.0,
            env: Dahdsr::new(),
            active_key: None,
            age: 0,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct PartialBoid {
    log2_hz: f32,
    vel_log2: f32,
    amp: f32,
    target_amp: f32,
    pan: f32,
    pan_vel: f32,
    phase: f32,
    harmonic_rank: u16,
    note_slot: usize,
}

pub struct PartialFlockSynth {
    boids: [PartialBoid; NUM_PARTIALS],
    notes: [ActiveNote; MAX_ACTIVE_NOTES],
    age_counter: u64,
    rng: SeededRng,

    // Parameters
    lattice: u8, // 0=harmonic_organ, 1=prime_cathedral, 2=vowel_formant, 3=metallic_rain, 4=just_chord
    cohesion: f32,
    separation: f32,
    alignment: f32,
    lattice_pull: f32,
    turbulence: f32,
    stereo_orbit: f32,
    brightness: f32,
    tone_lp_hz: f32,
    repulsor_strength: f32,
    repulsor_hz: f32,
    repulsor_width_oct: f32,
    well_x: f32, // 0..1 -> log2 freq (80..8000 Hz)
    well_y: f32, // 0..1 -> stereo pan (-1..1)
    well_strength: f32,
    attack_s: f64,
    decay_s: f64,
    sustain: f64,
    release_s: f64,
    output_gain: f32,

    // Sliding 512-pt realfft sidechain analyzer (zero-alloc in process_block / feed_sidechain_block)
    fft: Arc<dyn RealToComplex<f32>>,
    fft_ring: [f32; FFT_SIZE],
    fft_ring_pos: usize,
    fft_samples_since_hop: usize,
    fft_window: [f32; FFT_SIZE],
    fft_in: Vec<f32>,
    fft_out: Vec<Complex<f32>>,
    fft_scratch: Vec<Complex<f32>>,
    repulsor_peaks_log2: [f32; MAX_REPULSOR_PEAKS],
    repulsor_peaks_weight: [f32; MAX_REPULSOR_PEAKS],
    repulsor_peak_count: usize,

    // Control-rate tick counter & smoothing
    ctrl_countdown: usize,
    lp_l1: f32,
    lp_l2: f32,
    lp_r1: f32,
    lp_r2: f32,
    dc_l: DcBlocker,
    dc_r: DcBlocker,

    // Live probes
    last_deflection_cents: f32,
    last_coherence: f32,
    last_repulsor_hz: [f32; 4],
}

impl PartialFlockSynth {
    pub fn new(seed: u64) -> Self {
        let mut planner = RealFftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(FFT_SIZE);
        let fft_in = fft.make_input_vec();
        let fft_out = fft.make_output_vec();
        let fft_scratch = fft.make_scratch_vec();

        let mut fft_window = [0.0f32; FFT_SIZE];
        for (i, w) in fft_window.iter_mut().enumerate() {
            *w = 0.5 - 0.5 * (TAU * i as f32 / FFT_SIZE as f32).cos();
        }

        let mut rng = SeededRng::new(seed ^ 0x5041_5254_464C_4F43);
        let mut boids = [PartialBoid {
            log2_hz: 261.63f32.log2(),
            vel_log2: 0.0,
            amp: 0.0,
            target_amp: 0.0,
            pan: 0.0,
            pan_vel: 0.0,
            phase: 0.0,
            harmonic_rank: 1,
            note_slot: 0,
        }; NUM_PARTIALS];

        for (i, b) in boids.iter_mut().enumerate() {
            let slot = i % MAX_ACTIVE_NOTES;
            let rank = (i / MAX_ACTIVE_NOTES) as u16 + 1;
            let init_hz = (110.0 * (rank as f32)).clamp(55.0, 9000.0);
            b.log2_hz = init_hz.log2() + (rng.next_f32() - 0.5) * 0.25;
            b.vel_log2 = (rng.next_f32() - 0.5) * 0.12;
            b.pan = (rng.next_f32() * 2.0 - 1.0) * 0.65;
            b.pan_vel = (rng.next_f32() - 0.5) * 0.15;
            b.phase = rng.next_f32();
            b.harmonic_rank = rank;
            b.note_slot = slot;
        }

        Self {
            boids,
            notes: std::array::from_fn(|_| ActiveNote::new()),
            age_counter: 0,
            rng,
            lattice: 0,
            cohesion: 0.42,
            separation: 0.28,
            alignment: 0.35,
            lattice_pull: 0.72,
            turbulence: 0.16,
            stereo_orbit: 0.48,
            brightness: 0.58,
            tone_lp_hz: 7200.0,
            repulsor_strength: 0.85,
            repulsor_hz: 0.0,
            repulsor_width_oct: 0.28,
            well_x: 0.5,
            well_y: 0.5,
            well_strength: 0.0,
            attack_s: 0.12,
            decay_s: 0.45,
            sustain: 0.78,
            release_s: 0.65,
            output_gain: 0.85,
            fft,
            fft_ring: [0.0; FFT_SIZE],
            fft_ring_pos: 0,
            fft_samples_since_hop: 0,
            fft_window,
            fft_in,
            fft_out,
            fft_scratch,
            repulsor_peaks_log2: [0.0; MAX_REPULSOR_PEAKS],
            repulsor_peaks_weight: [0.0; MAX_REPULSOR_PEAKS],
            repulsor_peak_count: 0,
            ctrl_countdown: 0,
            lp_l1: 0.0,
            lp_l2: 0.0,
            lp_r1: 0.0,
            lp_r2: 0.0,
            dc_l: DcBlocker::default(),
            dc_r: DcBlocker::default(),
            last_deflection_cents: 0.0,
            last_coherence: 0.0,
            last_repulsor_hz: [0.0; 4],
        }
    }

    fn lattice_ratio(lattice: u8, brightness: f32, rank: u16) -> (f32, f32) {
        let r = rank.max(1) as usize;
        match lattice {
            // 0: Harmonic cathedral organ
            0 => {
                let ratio = r as f32;
                let weight = 1.0 / (r as f32).powf(1.32 - brightness * 0.48);
                (ratio, weight)
            }
            // 1: Prime-limit luminous cathedral
            1 => {
                const PRIMES: [f32; 16] = [
                    1.0, 1.5, 2.0, 2.5, 3.0, 3.5, 4.0, 5.0, 5.5, 6.0, 7.0, 8.0, 9.0, 11.0, 13.0,
                    15.0,
                ];
                let idx = (r - 1) % PRIMES.len();
                let oct = ((r - 1) / PRIMES.len()) as f32;
                let ratio = PRIMES[idx] * 2.0f32.powf(oct * 0.5);
                let weight = 1.0 / (1.0 + ratio * (0.45 - brightness * 0.25));
                (ratio, weight)
            }
            // 2: Vowel formant swarm (choir-like formant peaks around 3x, 6x, 10x)
            2 => {
                let ratio = r as f32;
                let f1 = (-((ratio - 2.0) / 1.4).powi(2)).exp();
                let f2 = 0.75 * (-((ratio - 5.5) / 2.2).powi(2)).exp();
                let f3 = 0.45 * (-((ratio - 10.5) / 3.0).powi(2)).exp();
                let weight = (0.35 / ratio + f1 + f2 + f3) / (1.0 + 0.08 * ratio);
                (ratio, weight)
            }
            // 3: Shimmering metallic rain (stretched Bessel-like ratios)
            3 => {
                let ratio = (r as f32).powf(1.16) * (1.0 + 0.03 * ((r as f32) * 1.7).sin());
                let weight = 1.0 / (r as f32).powf(1.15 - brightness * 0.35);
                (ratio, weight)
            }
            // 4: Pure 5/7-limit Just Intonation chord cloud
            _ => {
                const JUST: [f32; 12] = [
                    1.0, 1.25, 1.5, 1.75, 2.0, 2.25, 2.5, 3.0, 3.5, 4.0, 5.0, 6.0,
                ];
                let idx = (r - 1) % JUST.len();
                let oct = ((r - 1) / JUST.len()) as f32;
                let ratio = JUST[idx] * 2.0f32.powf(oct);
                let weight = 1.0 / (ratio).powf(1.18 - brightness * 0.42);
                (ratio, weight)
            }
        }
    }

    fn trigger_note(&mut self, key_id: u8, midi_pitch: f64, velocity: f32, seed: u64) {
        self.age_counter += 1;
        let slot = self
            .notes
            .iter()
            .position(|n| !n.env.is_active())
            .or_else(|| {
                self.notes
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, n)| n.age)
                    .map(|(idx, _)| idx)
            })
            .unwrap_or(0);

        let ep = DahdsrParams {
            attack_s: self.attack_s,
            decay_s: self.decay_s,
            sustain: self.sustain,
            release_s: self.release_s,
            ..Default::default()
        };
        let n = &mut self.notes[slot];
        n.key_id = key_id;
        n.midi_pitch = midi_pitch;
        n.velocity = velocity.clamp(0.05, 1.0);
        n.active_key = Some(key_id);
        n.age = self.age_counter;
        n.env.trigger(n.velocity, 0.75, &ep);

        // Nudge this slot's partials gently toward the new pitch with organic scatter
        let mut r = SeededRng::new(seed ^ (slot as u64).wrapping_mul(0x9E37_79B9));
        let base_hz = midi_note_to_hz(midi_pitch) as f32;
        let lat = self.lattice;
        let br = self.brightness;
        for b in &mut self.boids {
            if b.note_slot == slot {
                let (ratio, _) = Self::lattice_ratio(lat, br, b.harmonic_rank);
                let target_hz = (base_hz * ratio).clamp(36.0, 15_000.0);
                let scatter = (r.next_f32() - 0.5) * (0.04 + self.turbulence * 0.35);
                b.log2_hz = target_hz.log2() + scatter;
                b.vel_log2 *= 0.35;
            }
        }
    }

    fn update_repulsor_fft(&mut self, sample_rate: u32) {
        for i in 0..FFT_SIZE {
            let idx = (self.fft_ring_pos + i) % FFT_SIZE;
            self.fft_in[i] = self.fft_ring[idx] * self.fft_window[i];
        }
        if self
            .fft
            .process_with_scratch(&mut self.fft_in, &mut self.fft_out, &mut self.fft_scratch)
            .is_err()
        {
            return;
        }

        let bin_hz = sample_rate as f32 / FFT_SIZE as f32;
        // Find top MAX_REPULSOR_PEAKS local spectral maxima above noise floor
        let mut top: [(f32, f32); MAX_REPULSOR_PEAKS] = [(0.0, 0.0); MAX_REPULSOR_PEAKS];
        let mut count = 0usize;
        let max_bin = (self.fft_out.len() - 2).min((12_000.0 / bin_hz) as usize);

        for k in 2..max_bin {
            let mag = self.fft_out[k].norm() / (FFT_SIZE as f32 * 0.5);
            if mag < 0.012 {
                continue;
            }
            let prev = self.fft_out[k - 1].norm() / (FFT_SIZE as f32 * 0.5);
            let next = self.fft_out[k + 1].norm() / (FFT_SIZE as f32 * 0.5);
            if mag >= prev && mag >= next {
                let hz = k as f32 * bin_hz;
                if hz < 55.0 {
                    continue;
                }
                let log2_hz = hz.log2();
                if count < MAX_REPULSOR_PEAKS {
                    top[count] = (log2_hz, mag.min(1.5));
                    count += 1;
                } else if let Some((min_i, _)) = top
                    .iter()
                    .enumerate()
                    .min_by(|a, b| a.1 .1.total_cmp(&b.1 .1))
                {
                    if mag > top[min_i].1 {
                        top[min_i] = (log2_hz, mag.min(1.5));
                    }
                }
            }
        }

        // Sort strongest first for probe readout
        top[..count].sort_by(|a, b| b.1.total_cmp(&a.1));
        self.repulsor_peak_count = count;
        self.last_repulsor_hz = [0.0; 4];
        for (i, &(log2_hz, weight)) in top.iter().enumerate().take(count) {
            self.repulsor_peaks_log2[i] = log2_hz;
            self.repulsor_peaks_weight[i] = weight;
            if i < 4 {
                self.last_repulsor_hz[i] = 2.0f32.powf(log2_hz);
            }
        }
    }

    fn step_boids(&mut self, dt_ctrl: f32) {
        // Compute per-slot flock centroid & mean velocity for O(N) Boids cohesion/alignment
        let mut slot_log2_sum = [0.0f32; MAX_ACTIVE_NOTES];
        let mut slot_vel_sum = [0.0f32; MAX_ACTIVE_NOTES];
        let mut slot_count = [0.0f32; MAX_ACTIVE_NOTES];
        let mut slot_base_hz = [261.63f32; MAX_ACTIVE_NOTES];
        let mut slot_env = [0.0f32; MAX_ACTIVE_NOTES];
        let mut any_active = false;

        for s in 0..MAX_ACTIVE_NOTES {
            let env = self.notes[s].env.level() as f32 * self.notes[s].velocity;
            slot_env[s] = env;
            slot_base_hz[s] = midi_note_to_hz(self.notes[s].midi_pitch) as f32;
            if env > 1e-4 {
                any_active = true;
            }
        }

        for b in &self.boids {
            let s = b.note_slot;
            slot_log2_sum[s] += b.log2_hz;
            slot_vel_sum[s] += b.vel_log2;
            slot_count[s] += 1.0;
        }
        let mut slot_mean_log2 = [8.0f32; MAX_ACTIVE_NOTES];
        let mut slot_mean_vel = [0.0f32; MAX_ACTIVE_NOTES];
        for s in 0..MAX_ACTIVE_NOTES {
            if slot_count[s] > 0.0 {
                slot_mean_log2[s] = slot_log2_sum[s] / slot_count[s];
                slot_mean_vel[s] = slot_vel_sum[s] / slot_count[s];
            }
        }

        let manual_repulsor_log2 = if self.repulsor_hz > 30.0 {
            Some(self.repulsor_hz.log2())
        } else {
            None
        };
        let well_log2 = (80.0f32 * 100.0f32.powf(self.well_x.clamp(0.0, 1.0))).log2();
        let well_pan = self.well_y.clamp(0.0, 1.0) * 2.0 - 1.0;
        let rep_w = self.repulsor_width_oct.max(0.05);
        let rep_w2 = rep_w * rep_w;

        let mut total_deflection_oct = 0.0f32;
        let mut total_coherence_err = 0.0f32;
        let mut active_boid_count = 0.0f32;

        // Snapshot neighbor log2 frequencies for lightweight O(N) ring separation
        let mut prev_log2 = [0.0f32; NUM_PARTIALS];
        for (i, b) in self.boids.iter().enumerate() {
            prev_log2[i] = b.log2_hz;
        }

        let lat = self.lattice;
        let br = self.brightness;
        for i in 0..NUM_PARTIALS {
            let b = &mut self.boids[i];
            let s = b.note_slot;
            let env = slot_env[s];
            let base_hz = slot_base_hz[s];
            let (ratio, weight) = Self::lattice_ratio(lat, br, b.harmonic_rank);
            let target_hz = (base_hz * ratio).clamp(36.0, 14_500.0);
            let target_log2 = target_hz.log2();

            // 1. Attractor Lattice spring pull
            let mut acc = (target_log2 - b.log2_hz) * (3.0 + self.lattice_pull * 24.0);

            // 2. Boids Cohesion + Alignment toward slot flock
            acc += (slot_mean_log2[s] - b.log2_hz) * self.cohesion * 1.4;
            acc += (slot_mean_vel[s] - b.vel_log2) * self.alignment * 3.5;

            // 3. Boids Separation against neighboring partials in log-freq space
            let n1 = prev_log2[(i + NUM_PARTIALS - 1) % NUM_PARTIALS];
            let n2 = prev_log2[(i + 1) % NUM_PARTIALS];
            for nb in [n1, n2] {
                let d = b.log2_hz - nb;
                if d.abs() < 0.06 {
                    let sign = if d >= 0.0 { 1.0 } else { -1.0 };
                    acc += sign * self.separation * 0.45 / (d.abs() + 0.012);
                }
            }

            // 4. Interactive Gravity Well (from Vue Starfield mouse painting)
            if self.well_strength > 0.01 {
                let dw = well_log2 - b.log2_hz;
                acc += dw * self.well_strength * 5.0 * (-dw * dw * 0.6).exp();
                b.pan_vel += (well_pan - b.pan) * self.well_strength * 2.4 * dt_ctrl;
            }

            // 5. Zero-EQ Spectral Anti-Collision Repulsor Field (Mk1.1 Intonation-Safe Carving):
            //    Strongly ducks colliding partials in amplitude (up to -14 dB clean pocket!) while
            //    keeping fundamental/low-rank partials locked in tune so sustained chords stay lush & musical!
            let mut rep_atten = 1.0f32;
            let mut rep_force = 0.0f32;
            let pitch_nudge_scale = if b.harmonic_rank <= 2 {
                0.08
            } else if b.harmonic_rank <= 4 {
                0.28
            } else {
                0.65
            };
            if self.repulsor_strength > 0.01 {
                for p in 0..self.repulsor_peak_count {
                    let pk_log2 = self.repulsor_peaks_log2[p];
                    let pk_w = self.repulsor_peaks_weight[p];
                    let d = b.log2_hz - pk_log2;
                    let d2 = d * d;
                    if d2 < rep_w2 * 9.0 {
                        let sign = if d >= 0.0 { 1.0 } else { -1.0 };
                        let falloff = (-d2 / (2.0 * rep_w2)).exp();
                        rep_force += sign
                            * pitch_nudge_scale
                            * self.repulsor_strength
                            * pk_w
                            * 18.0
                            * falloff
                            / (d.abs() + 0.06);
                        rep_atten *= 1.0
                            - (0.78 * self.repulsor_strength * pk_w.min(1.0) * falloff)
                                .clamp(0.0, 0.84);
                    }
                }
                if let Some(m_log2) = manual_repulsor_log2 {
                    let d = b.log2_hz - m_log2;
                    let d2 = d * d;
                    if d2 < rep_w2 * 9.0 {
                        let sign = if d >= 0.0 { 1.0 } else { -1.0 };
                        let falloff = (-d2 / (2.0 * rep_w2)).exp();
                        rep_force +=
                            sign * pitch_nudge_scale * self.repulsor_strength * 16.0 * falloff
                                / (d.abs() + 0.06);
                        rep_atten *=
                            1.0 - (0.75 * self.repulsor_strength * falloff).clamp(0.0, 0.82);
                    }
                }
            }
            acc += rep_force;

            // 6. Organic turbulence (wind -> cathedral flock)
            if self.turbulence > 0.001 {
                acc += (self.rng.next_f32() - 0.5) * self.turbulence * 4.5;
            }

            // Integrate damped velocity & position
            let damping = (-dt_ctrl * (5.5 + self.lattice_pull * 4.0)).exp();
            b.vel_log2 = (b.vel_log2 + acc * dt_ctrl) * damping;
            b.vel_log2 = b.vel_log2.clamp(-6.0, 6.0);
            b.log2_hz = (b.log2_hz + b.vel_log2 * dt_ctrl).clamp(5.2, 13.85); // ~36 Hz .. ~14.7 kHz

            // Stereo murmuration orbit
            let target_pan = (((b.harmonic_rank as f32) * 1.618_034 + s as f32 * 0.9) * TAU).sin()
                * self.stereo_orbit;
            b.pan_vel = (b.pan_vel + (target_pan - b.pan) * 2.2 * dt_ctrl) * 0.94;
            b.pan = (b.pan + b.pan_vel * dt_ctrl).clamp(-0.98, 0.98);

            // Soft rolloff near Nyquist so flock never aliases
            let nyq_fade = ((13.85 - b.log2_hz) / 1.2).clamp(0.0, 1.0);
            let active_target = if any_active {
                env * weight * rep_atten * nyq_fade * 0.14
            } else {
                0.0
            };
            b.target_amp = active_target;

            if env > 1e-3 {
                let err = (b.log2_hz - target_log2).abs();
                total_coherence_err += err;
                if rep_force.abs() > 0.05 {
                    total_deflection_oct += err;
                }
                active_boid_count += 1.0;
            }
        }

        if active_boid_count > 0.0 {
            let mean_err = total_coherence_err / active_boid_count;
            self.last_coherence = (1.0 / (1.0 + mean_err * 6.0)).clamp(0.0, 1.0);
            self.last_deflection_cents = (total_deflection_oct / active_boid_count) * 1200.0;
        } else {
            self.last_coherence = 0.0;
            self.last_deflection_cents = 0.0;
        }
    }
}

impl UniversalSynth for PartialFlockSynth {
    fn manifest(&self) -> InstrumentManifest {
        InstrumentManifest {
            id: "partial_flock".into(),
            display_name: "Partial-Flock 256-Partial Harmonic Ecology".into(),
            category: "post_human".into(),
            max_polyphony: MAX_ACTIVE_NOTES as u8,
            controls: vec![
                ControlSpec {
                    id: "lattice".into(),
                    label: "Attractor Lattice".into(),
                    group: "Ecology".into(),
                    default: ControlValue::Float { value: 0.0 },
                    min: Some(0.0),
                    max: Some(4.0),
                    unit: None,
                    variants: vec![
                        "harmonic_organ".into(),
                        "prime_cathedral".into(),
                        "vowel_formant".into(),
                        "metallic_rain".into(),
                        "just_chord".into(),
                    ],
                },
                c("lattice_pull", "Lattice Pull", "Ecology", 0.72, 0.0, 1.0, ""),
                c("cohesion", "Boids Cohesion", "Ecology", 0.42, 0.0, 1.0, ""),
                c("separation", "Boids Separation", "Ecology", 0.28, 0.0, 1.0, ""),
                c("alignment", "Boids Alignment", "Ecology", 0.35, 0.0, 1.0, ""),
                c("turbulence", "Wind Turbulence", "Ecology", 0.16, 0.0, 1.0, ""),
                c("stereo_orbit", "Stereo Orbit", "Ecology", 0.48, 0.0, 1.0, ""),
                c(
                    "repulsor_strength",
                    "Anti-Collision Repulsor",
                    "Repulsor Field",
                    0.85,
                    0.0,
                    2.0,
                    "",
                ),
                c(
                    "repulsor_hz",
                    "Manual Repulsor Wall",
                    "Repulsor Field",
                    0.0,
                    0.0,
                    8000.0,
                    "Hz",
                ),
                c(
                    "repulsor_width_oct",
                    "Repulsor Bandwidth",
                    "Repulsor Field",
                    0.28,
                    0.05,
                    1.0,
                    "oct",
                ),
                c("well_x", "Gravity Well X (Freq)", "Starfield", 0.5, 0.0, 1.0, ""),
                c("well_y", "Gravity Well Y (Pan)", "Starfield", 0.5, 0.0, 1.0, ""),
                c("well_strength", "Gravity Well Pull", "Starfield", 0.0, 0.0, 1.5, ""),
                c("brightness", "Harmonic Brightness", "Tone", 0.58, 0.0, 1.0, ""),
                c("tone_lp_hz", "Velvet LP Polish", "Tone", 7200.0, 400.0, 18000.0, "Hz"),
                c("attack_s", "Attack", "Envelope", 0.12, 0.004, 2.5, "s"),
                c("decay_s", "Decay", "Envelope", 0.45, 0.02, 3.0, "s"),
                c("sustain", "Sustain", "Envelope", 0.78, 0.0, 1.0, ""),
                c("release_s", "Release", "Envelope", 0.65, 0.02, 4.0, "s"),
                c("output_gain", "Output Gain", "Output", 0.85, 0.0, 2.0, ""),
            ],
            macros: vec![
                MacroSpec {
                    id: "flock_clarity".into(),
                    label: "Flock Clarity".into(),
                    description: "Tightens Attractor Lattice pull while lowering wind turbulence.".into(),
                    targets: vec!["lattice_pull".into(), "turbulence".into()],
                },
                MacroSpec {
                    id: "mix_carve".into(),
                    label: "Zero-EQ Mix Carve".into(),
                    description: "Controls Spectral Anti-Collision Repulsor deflection around competing tracks.".into(),
                    targets: vec!["repulsor_strength".into(), "repulsor_width_oct".into()],
                },
            ],
            probes: vec![
                ProbeSpec {
                    id: "mean_deflection_cents".into(),
                    label: "Mean Repulsor Deflection".into(),
                    unit: "cents".into(),
                    channels: 1,
                },
                ProbeSpec {
                    id: "flock_coherence".into(),
                    label: "Harmonic Lattice Coherence".into(),
                    unit: "ratio".into(),
                    channels: 1,
                },
                ProbeSpec {
                    id: "repulsor_peaks_hz".into(),
                    label: "Detected Sidechain Repulsor Peaks".into(),
                    unit: "Hz".into(),
                    channels: 4,
                },
                ProbeSpec {
                    id: "voice_env".into(),
                    label: "Peak Voice Envelope".into(),
                    unit: "norm".into(),
                    channels: 1,
                },
            ],
        }
    }

    fn note_on(&mut self, note: u8, velocity: f32, seed: u64) {
        self.trigger_note(note, f64::from(note), velocity, seed);
    }

    fn note_on_microtonal(&mut self, key_id: u8, midi_pitch: f64, velocity: f32, seed: u64) {
        self.trigger_note(key_id, midi_pitch, velocity, seed);
    }

    fn note_off(&mut self, note: u8) {
        for n in &mut self.notes {
            if n.active_key == Some(note) {
                n.env.release();
                n.active_key = None;
            }
        }
    }

    fn set_param(&mut self, param_id: &str, value: &ControlValue) -> bool {
        if let ControlValue::Point2D { x, y } = value {
            if param_id == "well_xy" {
                self.well_x = (*x as f32).clamp(0.0, 1.0);
                self.well_y = (*y as f32).clamp(0.0, 1.0);
                if self.well_strength < 0.1 {
                    self.well_strength = 0.75;
                }
                return true;
            }
        }
        let Some(v) = value.as_f64() else {
            return false;
        };
        match param_id {
            "lattice" => self.lattice = (v.round() as i32).clamp(0, 4) as u8,
            "lattice_pull" => self.lattice_pull = (v as f32).clamp(0.0, 1.0),
            "cohesion" => self.cohesion = (v as f32).clamp(0.0, 1.0),
            "separation" => self.separation = (v as f32).clamp(0.0, 1.0),
            "alignment" => self.alignment = (v as f32).clamp(0.0, 1.0),
            "turbulence" => self.turbulence = (v as f32).clamp(0.0, 1.0),
            "stereo_orbit" => self.stereo_orbit = (v as f32).clamp(0.0, 1.0),
            "repulsor_strength" => self.repulsor_strength = (v as f32).clamp(0.0, 2.0),
            "repulsor_hz" => self.repulsor_hz = (v as f32).clamp(0.0, 12_000.0),
            "repulsor_width_oct" => self.repulsor_width_oct = (v as f32).clamp(0.05, 1.0),
            "well_x" => self.well_x = (v as f32).clamp(0.0, 1.0),
            "well_y" => self.well_y = (v as f32).clamp(0.0, 1.0),
            "well_strength" => self.well_strength = (v as f32).clamp(0.0, 1.5),
            "brightness" => self.brightness = (v as f32).clamp(0.0, 1.0),
            "tone_lp_hz" => self.tone_lp_hz = (v as f32).clamp(400.0, 18_000.0),
            "attack_s" => self.attack_s = v.clamp(0.004, 2.5),
            "decay_s" => self.decay_s = v.clamp(0.02, 3.0),
            "sustain" => self.sustain = v.clamp(0.0, 1.0),
            "release_s" => self.release_s = v.clamp(0.02, 4.0),
            "output_gain" => self.output_gain = (v as f32).clamp(0.0, 2.0),
            _ => return false,
        }
        true
    }

    fn feed_sidechain_block(&mut self, sample_rate: u32, sc_l: &[f32], sc_r: &[f32]) {
        let n = sc_l.len().min(sc_r.len());
        for i in 0..n {
            let mono = 0.5 * (sc_l[i] + sc_r[i]);
            self.fft_ring[self.fft_ring_pos] = if mono.is_finite() { mono } else { 0.0 };
            self.fft_ring_pos = (self.fft_ring_pos + 1) % FFT_SIZE;
            self.fft_samples_since_hop += 1;
            if self.fft_samples_since_hop >= 256 {
                self.fft_samples_since_hop = 0;
                self.update_repulsor_fft(sample_rate.max(8_000));
            }
        }
    }

    fn process_block(&mut self, sample_rate: u32, out_l: &mut [f32], out_r: &mut [f32]) {
        let sr = f64::from(sample_rate.max(8_000));
        let inv_sr = 1.0 / (sr as f32);
        let dt_ctrl = BOID_CTRL_STRIDE as f32 * inv_sr;
        let ep = DahdsrParams {
            attack_s: self.attack_s,
            decay_s: self.decay_s,
            sustain: self.sustain,
            release_s: self.release_s,
            ..Default::default()
        };

        // 2-pole cascade velvet LP coefficient
        let lp_a = (1.0 - (-TAU * self.tone_lp_hz.clamp(400.0, (sr as f32) * 0.44) * inv_sr).exp())
            .clamp(0.005, 0.99);

        let frames = out_l.len().min(out_r.len());
        let mut idx = 0usize;

        while idx < frames {
            if self.ctrl_countdown == 0 {
                // Advance note envelopes by BOID_CTRL_STRIDE equivalent? Better: tick envelopes per-sample below,
                // and step Boids physics at 750 Hz control rate!
                self.step_boids(dt_ctrl);
                self.ctrl_countdown = BOID_CTRL_STRIDE;
            }
            let chunk = self.ctrl_countdown.min(frames - idx);

            // Tick note envelopes cleanly across the chunk
            for _ in 0..chunk {
                for n in &mut self.notes {
                    if n.env.is_active() {
                        let _ = n.env.tick(&ep, sr);
                    }
                }
            }

            // Synthesize active partials into chunk (only partials with audible amp!)
            let mut sum_l = [0.0f32; BOID_CTRL_STRIDE];
            let mut sum_r = [0.0f32; BOID_CTRL_STRIDE];

            let amp_smooth = 1.0 - (-1.0 / (0.008 * sr as f32)).exp();
            for b in &mut self.boids {
                if b.amp < 1e-5 && b.target_amp < 1e-5 {
                    b.amp = 0.0;
                    continue;
                }
                let hz = 2.0f32.powf(b.log2_hz);
                let dphi = hz * inv_sr;
                let angle = (b.pan * 0.5 + 0.5) * (PI * 0.5);
                let gl = angle.cos();
                let gr = angle.sin();
                let mut ph = b.phase;
                let mut amp = b.amp;
                let tgt = b.target_amp;
                for k in 0..chunk {
                    amp += (tgt - amp) * amp_smooth;
                    let s = (ph * TAU).sin() * amp;
                    sum_l[k] += s * gl;
                    sum_r[k] += s * gr;
                    ph += dphi;
                    if ph >= 1.0 {
                        ph -= 1.0;
                    }
                }
                b.phase = ph;
                b.amp = amp;
            }

            // Velvet 2-pole LP + soft saturation + DC blocker
            for k in 0..chunk {
                let x_l = (sum_l[k] * self.output_gain).tanh();
                let x_r = (sum_r[k] * self.output_gain).tanh();
                self.lp_l1 += lp_a * (x_l - self.lp_l1);
                self.lp_l2 += lp_a * (self.lp_l1 - self.lp_l2);
                self.lp_r1 += lp_a * (x_r - self.lp_r1);
                self.lp_r2 += lp_a * (self.lp_r1 - self.lp_r2);
                out_l[idx + k] += self.dc_l.process(f64::from(self.lp_l2), sr) as f32;
                out_r[idx + k] += self.dc_r.process(f64::from(self.lp_r2), sr) as f32;
            }

            self.ctrl_countdown -= chunk;
            idx += chunk;
        }
    }

    fn read_probe(&self, probe_id: &str) -> Option<Vec<f32>> {
        match probe_id {
            "mean_deflection_cents" => Some(vec![self.last_deflection_cents]),
            "flock_coherence" => Some(vec![self.last_coherence]),
            "repulsor_peaks_hz" => Some(self.last_repulsor_hz.to_vec()),
            "voice_env" => {
                let pk = self
                    .notes
                    .iter()
                    .map(|n| n.env.level() as f32)
                    .fold(0.0f32, f32::max);
                Some(vec![pk])
            }
            _ => None,
        }
    }

    fn reset(&mut self) {
        self.age_counter = 0;
        self.fft_ring.fill(0.0);
        self.fft_ring_pos = 0;
        self.fft_samples_since_hop = 0;
        self.repulsor_peak_count = 0;
        self.ctrl_countdown = 0;
        self.lp_l1 = 0.0;
        self.lp_l2 = 0.0;
        self.lp_r1 = 0.0;
        self.lp_r2 = 0.0;
        self.dc_l = DcBlocker::default();
        self.dc_r = DcBlocker::default();
        self.last_deflection_cents = 0.0;
        self.last_coherence = 0.0;
        self.last_repulsor_hz = [0.0; 4];
        for n in &mut self.notes {
            *n = ActiveNote::new();
        }
        for b in &mut self.boids {
            b.amp = 0.0;
            b.target_amp = 0.0;
            b.vel_log2 = 0.0;
        }
    }
}

fn c(
    id: &str,
    label: &str,
    group: &str,
    default: f64,
    min: f64,
    max: f64,
    unit: &str,
) -> ControlSpec {
    ControlSpec {
        id: id.into(),
        label: label.into(),
        group: group.into(),
        default: ControlValue::Float { value: default },
        min: Some(min),
        max: Some(max),
        unit: if unit.is_empty() {
            None
        } else {
            Some(unit.into())
        },
        variants: Vec::new(),
    }
}
