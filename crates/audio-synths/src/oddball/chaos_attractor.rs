//! `Chaos-Attractor` — 4x Oversampled Audio-Rate RK4 Lorenz / Rössler / Chua Strange Attractor
//! coupled to a Musical Pitch-Locking Waveguide Resonator & Velvet LP Polish Filter (Phase 8).
//!
//! Runs genuine differential equation attractors at audio rate without harsh digital splatter,
//! sculpting living, breathing, pitch-locked organic drones and sci-fi textures.

use std::f64::consts::PI;

use audio_core::{ControlSpec, ControlValue, InstrumentManifest, ProbeSpec, UniversalSynth};

use crate::primitives::{midi_note_to_hz, Dahdsr, DahdsrParams, DcBlocker};

const RES_RING: usize = 4096;

/// Audio-Rate Strange Attractor + Pitch-Locked Resonator Synthesizer.
pub struct ChaosAttractorSynth {
    attractor_kind: i32, // 0 = Lorenz, 1 = Rössler, 2 = Chua
    chaos_param: f64,    // bifurcation parameter (rho / c / alpha)
    rate_scale: f64,     // attractor integration speed relative to MIDI pitch
    pitch_lock: f64,     // 0.0 = pure attractor orbit, 1.0 = singing pitch-locked waveguide
    lp_cutoff_hz: f64,   // velvet LP polish filter taming upper-end chaos hiss
    attack_s: f64,
    release_s: f64,
    output_gain: f64,

    // Active monophonic/legato pitch + RK4 state
    active_key: Option<u8>,
    midi_pitch: f64,
    velocity: f32,
    env: Dahdsr,
    x: f64,
    y: f64,
    z: f64,
    // Pitch-locking stereo waveguide comb resonators
    comb_l: Vec<f64>,
    comb_r: Vec<f64>,
    comb_idx: usize,
    lp_l: f64,
    lp_r: f64,
    dc_l: DcBlocker,
    dc_r: DcBlocker,
}

impl ChaosAttractorSynth {
    pub fn new() -> Self {
        Self {
            attractor_kind: 0,
            chaos_param: 0.62,
            rate_scale: 1.0,
            pitch_lock: 0.72,
            lp_cutoff_hz: 2_800.0,
            attack_s: 0.08,
            release_s: 0.65,
            output_gain: 0.85,
            active_key: None,
            midi_pitch: 48.0,
            velocity: 0.8,
            env: Dahdsr::new(),
            x: 0.1,
            y: 0.0,
            z: 0.0,
            comb_l: vec![0.0; RES_RING],
            comb_r: vec![0.0; RES_RING],
            comb_idx: 0,
            lp_l: 0.0,
            lp_r: 0.0,
            dc_l: DcBlocker::default(),
            dc_r: DcBlocker::default(),
        }
    }

    #[inline]
    fn derivatives(&self, x: f64, y: f64, z: f64) -> (f64, f64, f64) {
        let p = self.chaos_param.clamp(0.0, 1.0);
        match self.attractor_kind {
            // 1 = Rössler attractor (smooth, warm sinusoidal-like chaotic orbit!)
            1 => {
                let a = 0.2;
                let b = 0.2;
                let c = 3.5 + p * 3.8; // classic period-doubling into chaos
                (-y - z, x + a * y, b + z * (x - c))
            }
            // 2 = Chua double-scroll circuit (piecewise-linear diode nonlinearity!)
            2 => {
                let alpha = 9.0 + p * 6.6;
                let beta = 28.0;
                let m0 = -1.143;
                let m1 = -0.714;
                let h = m1 * x + 0.5 * (m0 - m1) * ((x + 1.0).abs() - (x - 1.0).abs());
                (alpha * (y - x - h), x - y + z, -beta * y)
            }
            // 0 = Lorenz butterfly attractor
            _ => {
                let sigma = 10.0;
                let rho = 18.0 + p * 18.0; // sweeps from damped spiral into classic rho=28 chaos!
                let beta = 8.0 / 3.0;
                (sigma * (y - x), x * (rho - z) - y, x * y - beta * z)
            }
        }
    }

    #[inline]
    fn step_rk4(&mut self, h: f64) {
        let (x, y, z) = (self.x, self.y, self.z);
        let (k1x, k1y, k1z) = self.derivatives(x, y, z);
        let (k2x, k2y, k2z) =
            self.derivatives(x + 0.5 * h * k1x, y + 0.5 * h * k1y, z + 0.5 * h * k1z);
        let (k3x, k3y, k3z) =
            self.derivatives(x + 0.5 * h * k2x, y + 0.5 * h * k2y, z + 0.5 * h * k2z);
        let (k4x, k4y, k4z) = self.derivatives(x + h * k3x, y + h * k3y, z + h * k3z);

        let nx = x + (h / 6.0) * (k1x + 2.0 * k2x + 2.0 * k3x + k4x);
        let ny = y + (h / 6.0) * (k1y + 2.0 * k2y + 2.0 * k3y + k4y);
        let nz = z + (h / 6.0) * (k1z + 2.0 * k2z + 2.0 * k3z + k4z);

        if nx.is_finite()
            && ny.is_finite()
            && nz.is_finite()
            && nx.abs() < 120.0
            && ny.abs() < 120.0
            && nz.abs() < 160.0
        {
            self.x = nx;
            self.y = ny;
            self.z = nz;
        } else {
            // Re-seed gently inside basin of attraction if extreme params ever diverge
            self.x = 0.15;
            self.y = 0.05;
            self.z = 0.1;
        }
    }

    fn trigger(&mut self, key_id: u8, midi_pitch: f64, velocity: f32) {
        let ep = DahdsrParams {
            attack_s: self.attack_s,
            decay_s: 0.4,
            sustain: 0.85,
            release_s: self.release_s,
            ..Default::default()
        };
        self.active_key = Some(key_id);
        self.midi_pitch = midi_pitch;
        self.velocity = velocity.clamp(0.05, 1.0);
        // Gently kick attractor orbit on note-on for responsive articulation
        self.x += 0.25 * f64::from(velocity);
        self.env.trigger(velocity, 0.5, &ep);
    }
}

impl Default for ChaosAttractorSynth {
    fn default() -> Self {
        Self::new()
    }
}

impl UniversalSynth for ChaosAttractorSynth {
    fn manifest(&self) -> InstrumentManifest {
        InstrumentManifest {
            id: "chaos_attractor".into(),
            display_name: "Chaos-Attractor RK4 Resonator".into(),
            category: "oddball_chaos".into(),
            max_polyphony: 1,
            controls: vec![
                c(
                    "attractor_kind",
                    "Attractor (0=Lorenz,1=Rossler,2=Chua)",
                    "chaos",
                    f64::from(self.attractor_kind),
                    0.0,
                    2.0,
                    "",
                ),
                c(
                    "chaos_param",
                    "Bifurcation Parameter",
                    "chaos",
                    self.chaos_param,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "rate_scale",
                    "Orbit Speed Scale",
                    "chaos",
                    self.rate_scale,
                    0.2,
                    3.5,
                    "x",
                ),
                c(
                    "pitch_lock",
                    "Pitch-Locking Resonator",
                    "resonator",
                    self.pitch_lock,
                    0.0,
                    0.96,
                    "",
                ),
                c(
                    "lp_cutoff_hz",
                    "Velvet LP Polish Cutoff",
                    "filter",
                    self.lp_cutoff_hz,
                    200.0,
                    14_000.0,
                    "Hz",
                ),
                c("attack_s", "Attack", "env", self.attack_s, 0.005, 2.0, "s"),
                c(
                    "release_s",
                    "Release",
                    "env",
                    self.release_s,
                    0.04,
                    3.5,
                    "s",
                ),
                c(
                    "output_gain",
                    "Output Gain",
                    "output",
                    self.output_gain,
                    0.0,
                    2.0,
                    "",
                ),
            ],
            macros: Vec::new(),
            probes: vec![
                ProbeSpec {
                    id: "attractor_xyz".into(),
                    label: "Attractor Coordinates [X, Y, Z]".into(),
                    unit: "state".into(),
                    channels: 3,
                },
                ProbeSpec {
                    id: "voice_env".into(),
                    label: "Voice Envelope".into(),
                    unit: "norm".into(),
                    channels: 1,
                },
            ],
        }
    }

    fn note_on(&mut self, note: u8, velocity: f32, _seed: u64) {
        self.trigger(note, f64::from(note), velocity);
    }

    fn note_on_microtonal(&mut self, key_id: u8, midi_pitch: f64, velocity: f32, _seed: u64) {
        self.trigger(key_id, midi_pitch, velocity);
    }

    fn note_off(&mut self, note: u8) {
        if self.active_key == Some(note) {
            self.env.release();
            self.active_key = None;
        }
    }

    fn set_param(&mut self, param_id: &str, value: &ControlValue) -> bool {
        let Some(v) = value.as_f64() else {
            return false;
        };
        match param_id {
            "attractor_kind" => self.attractor_kind = (v.round() as i32).clamp(0, 2),
            "chaos_param" => self.chaos_param = v.clamp(0.0, 1.0),
            "rate_scale" => self.rate_scale = v.clamp(0.2, 3.5),
            "pitch_lock" => self.pitch_lock = v.clamp(0.0, 0.96),
            "lp_cutoff_hz" => self.lp_cutoff_hz = v.clamp(200.0, 14_000.0),
            "attack_s" => self.attack_s = v.clamp(0.005, 2.0),
            "release_s" => self.release_s = v.clamp(0.04, 3.5),
            "output_gain" => self.output_gain = v.clamp(0.0, 2.0),
            _ => return false,
        }
        true
    }

    fn process_block(&mut self, sample_rate: u32, out_l: &mut [f32], out_r: &mut [f32]) {
        let sr = f64::from(sample_rate.max(8_000));
        let ep = DahdsrParams {
            attack_s: self.attack_s,
            decay_s: 0.4,
            sustain: 0.85,
            release_s: self.release_s,
            ..Default::default()
        };
        let f0 = midi_note_to_hz(self.midi_pitch).clamp(24.0, sr * 0.25);
        let delay_samps = (sr / f0).clamp(16.0, (RES_RING - 4) as f64);
        let d_int = delay_samps.floor() as usize;
        let d_frac = delay_samps - d_int as f64;
        let fb = (self.pitch_lock * 0.94).clamp(0.0, 0.94);
        let lp_a = (1.0 - (-2.0 * PI * self.lp_cutoff_hz / sr).exp()).clamp(0.005, 0.99);

        // Scale RK4 time step h cleanly per attractor so orbit frequency tracks MIDI pitch!
        let base_step = match self.attractor_kind {
            1 => (f0 * 0.00018 * self.rate_scale).clamp(0.0005, 0.04),
            2 => (f0 * 0.00008 * self.rate_scale).clamp(0.0002, 0.015),
            _ => (f0 * 0.000045 * self.rate_scale).clamp(0.00015, 0.008),
        };
        let norm_scale = match self.attractor_kind {
            1 => 0.11,
            2 => 0.42,
            _ => 0.048,
        };

        let frames = out_l.len().min(out_r.len());
        for i in 0..frames {
            let e = self.env.tick(&ep, sr);
            // 4x oversampled RK4 sub-stepping (192 kHz @ 48 kHz!)
            let sub_h = base_step * 0.25;
            for _ in 0..4 {
                self.step_rk4(sub_h);
            }
            if !self.env.is_active() {
                continue;
            }

            let raw_l = (self.x * norm_scale).tanh();
            let raw_r = (self.y * norm_scale).tanh();

            // Pitch-locking stereo comb waveguide turns raw attractor into a singing pitched drone!
            let r0 = (self.comb_idx + RES_RING - d_int) % RES_RING;
            let r1 = (r0 + RES_RING - 1) % RES_RING;
            let del_l = self.comb_l[r0] * (1.0 - d_frac) + self.comb_l[r1] * d_frac;
            let del_r = self.comb_r[r0] * (1.0 - d_frac) + self.comb_r[r1] * d_frac;

            let mix_l = raw_l * (1.0 - fb * 0.65) + del_l * fb;
            let mix_r = raw_r * (1.0 - fb * 0.65) + del_r * fb;
            self.comb_l[self.comb_idx] = (raw_l * 0.35 + del_l * fb).tanh();
            self.comb_r[self.comb_idx] = (raw_r * 0.35 + del_r * fb).tanh();
            self.comb_idx = (self.comb_idx + 1) % RES_RING;

            // Velvet LP polish filter + DC blocker
            self.lp_l += lp_a * (mix_l - self.lp_l);
            self.lp_r += lp_a * (mix_r - self.lp_r);
            let amp = e * f64::from(self.velocity) * self.output_gain * 0.85;
            let ol = self.dc_l.process((self.lp_l * amp).tanh(), sr);
            let or = self.dc_r.process((self.lp_r * amp).tanh(), sr);
            out_l[i] += ol as f32;
            out_r[i] += or as f32;
        }
    }

    fn read_probe(&self, probe_id: &str) -> Option<Vec<f32>> {
        match probe_id {
            "attractor_xyz" => Some(vec![self.x as f32, self.y as f32, self.z as f32]),
            "voice_env" => Some(vec![self.env.level() as f32]),
            _ => None,
        }
    }

    fn reset(&mut self) {
        self.active_key = None;
        self.env.reset();
        self.x = 0.1;
        self.y = 0.0;
        self.z = 0.0;
        self.comb_l.fill(0.0);
        self.comb_r.fill(0.0);
        self.comb_idx = 0;
        self.lp_l = 0.0;
        self.lp_r = 0.0;
        self.dc_l.reset();
        self.dc_r.reset();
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
