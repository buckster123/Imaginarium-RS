//! `Hyper-Matrix` — 16-Node Continuous-Topology Self-Rewiring Synthesizer (Phase 7).
//!
//! 16 primitive DSP neurons (4 PhaseOsc, 4 DelayTap, 3 Wavefolder, 3 OnePoleLp,
//! 1 SampleHold, 1 NoiseImpulse) wired through a continuous 16×16 audio-rate
//! weight matrix (256 patch cables) + 16×16 fractional micro-delay matrix (0.02..50 ms)
//! stabilized by an automatic Lyapunov RMS energy governor + stereo 15 Hz DC blocker.

use std::f32::consts::{FRAC_PI_2, TAU};

use audio_core::{
    ControlSpec, ControlValue, InstrumentManifest, ProbeSpec, SeededRng, UniversalSynth,
};
use base64::Engine as _;
use serde::{Deserialize, Serialize};

use crate::primitives::{midi_note_to_hz, Dahdsr, DahdsrParams};

pub const NODES: usize = 16;
const MAX_DELAY_SAMPLES: usize = 2400; // 50 ms @ 48 kHz
const MAX_VOICES: usize = 4;

pub const HYPER_MATRIX_PRESETS: &[&str] = &[
    "fm_marimba",
    "bowed_cello_comb",
    "alien_insect_hive",
    "sub_jet_reactor",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    PhaseOsc,
    DelayTap,
    Wavefolder,
    OnePoleLp,
    SampleHold,
    NoiseImpulse,
}

const NODE_LAYOUT: [NodeKind; NODES] = [
    NodeKind::NoiseImpulse, // 0: exciter injector
    NodeKind::PhaseOsc,     // 1: fundamental phase oscillator
    NodeKind::PhaseOsc,     // 2: harmonic modulator/carrier (2x)
    NodeKind::PhaseOsc,     // 3: sub/fifth phase oscillator (1.5x)
    NodeKind::PhaseOsc,     // 4: high metallic oscillator (3.17x)
    NodeKind::DelayTap,     // 5: waveguide/comb tap A
    NodeKind::DelayTap,     // 6: waveguide/comb tap B
    NodeKind::DelayTap,     // 7: cross-delay tap C
    NodeKind::DelayTap,     // 8: stereo diffuser tap D
    NodeKind::Wavefolder,   // 9: nonlinear wavefolder A
    NodeKind::Wavefolder,   // 10: nonlinear wavefolder B
    NodeKind::Wavefolder,   // 11: edge-of-chaos folder C
    NodeKind::OnePoleLp,    // 12: resonant body damping LP A
    NodeKind::OnePoleLp,    // 13: warm smoothing LP B
    NodeKind::OnePoleLp,    // 14: sub-bass integrator LP C
    NodeKind::SampleHold,   // 15: zero-crossing S&H chaos clock
];

const OSC_RATIOS: [f32; NODES] = [
    1.0, 1.0, 2.0, 1.498, 3.17, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0,
];

/// Serializable flat DNA genome for a `Hyper-Matrix` circuit (256 weights + 256 delays).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HyperMatrixGenome {
    pub name: String,
    /// Flattened 16×16 row-major weight matrix (`dst * 16 + src`, values typically `-1.6..=1.6`).
    pub weights: Vec<f32>,
    /// Flattened 16×16 row-major delay matrix in milliseconds (`0.02..=48.0 ms`).
    pub delays_ms: Vec<f32>,
    /// Per-node stereo readout taps.
    pub out_l: [f32; NODES],
    pub out_r: [f32; NODES],
    pub attack_s: f64,
    pub decay_s: f64,
    pub sustain: f64,
    pub release_s: f64,
    pub fm_depth: f32,
    pub brightness: f32,
}

impl Default for HyperMatrixGenome {
    fn default() -> Self {
        get_hyper_matrix_preset("fm_marimba").unwrap()
    }
}

impl HyperMatrixGenome {
    pub fn empty(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            weights: vec![0.0; NODES * NODES],
            delays_ms: vec![0.05; NODES * NODES],
            out_l: [0.0; NODES],
            out_r: [0.0; NODES],
            attack_s: 0.004,
            decay_s: 0.32,
            sustain: 0.45,
            release_s: 0.28,
            fm_depth: 1.6,
            brightness: 0.65,
        }
    }

    #[inline]
    pub fn set_edge(&mut self, dst: usize, src: usize, weight: f32, delay_ms: f32) {
        if dst < NODES && src < NODES {
            let idx = dst * NODES + src;
            self.weights[idx] = weight.clamp(-2.0, 2.0);
            self.delays_ms[idx] = delay_ms.clamp(0.02, 48.0);
        }
    }

    /// Encode this genome compactly as a URL-safe base64 JSON string (mounts via `preset: "genome:<b64>"`).
    pub fn to_base64(&self) -> anyhow::Result<String> {
        let json = serde_json::to_vec(self)?;
        Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(json))
    }

    /// Decode a base64-encoded genome string.
    pub fn from_base64(b64: &str) -> anyhow::Result<Self> {
        let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(b64.trim())
            .or_else(|_| base64::engine::general_purpose::STANDARD.decode(b64.trim()))
            .map_err(|e| anyhow::anyhow!("invalid Hyper-Matrix genome base64: {e}"))?;
        let mut g: Self = serde_json::from_slice(&raw)?;
        g.normalize_lengths();
        Ok(g)
    }

    pub fn normalize_lengths(&mut self) {
        self.weights.resize(NODES * NODES, 0.0);
        self.delays_ms.resize(NODES * NODES, 0.05);
        for w in &mut self.weights {
            if !w.is_finite() {
                *w = 0.0;
            }
            *w = w.clamp(-2.0, 2.0);
        }
        for d in &mut self.delays_ms {
            if !d.is_finite() {
                *d = 0.05;
            }
            *d = d.clamp(0.02, 48.0);
        }
        for t in &mut self.out_l {
            *t = if t.is_finite() {
                t.clamp(-4.0, 4.0)
            } else {
                0.0
            };
        }
        for t in &mut self.out_r {
            *t = if t.is_finite() {
                t.clamp(-4.0, 4.0)
            } else {
                0.0
            };
        }
        self.attack_s = if self.attack_s.is_finite() {
            self.attack_s.clamp(0.0005, 8.0)
        } else {
            0.004
        };
        self.decay_s = if self.decay_s.is_finite() {
            self.decay_s.clamp(0.002, 12.0)
        } else {
            0.32
        };
        self.sustain = if self.sustain.is_finite() {
            self.sustain.clamp(0.0, 1.0)
        } else {
            0.45
        };
        self.release_s = if self.release_s.is_finite() {
            self.release_s.clamp(0.002, 12.0)
        } else {
            0.28
        };
        self.fm_depth = if self.fm_depth.is_finite() {
            self.fm_depth.clamp(0.0, 12.0)
        } else {
            1.6
        };
        self.brightness = if self.brightness.is_finite() {
            self.brightness.clamp(0.0, 1.0)
        } else {
            0.65
        };
    }

    /// Smoothly interpolate all 256 weights, 256 delays, stereo taps, and envelopes between two genomes.
    pub fn lerp(&self, other: &Self, t: f32) -> Self {
        let a = t.clamp(0.0, 1.0);
        let b = 1.0 - a;
        let mut out = Self::empty(format!("{}_{}", self.name, other.name));
        for i in 0..(NODES * NODES) {
            out.weights[i] = self.weights[i] * b + other.weights[i] * a;
            out.delays_ms[i] = self.delays_ms[i] * b + other.delays_ms[i] * a;
        }
        for i in 0..NODES {
            out.out_l[i] = self.out_l[i] * b + other.out_l[i] * a;
            out.out_r[i] = self.out_r[i] * b + other.out_r[i] * a;
        }
        let af = f64::from(a);
        let bf = f64::from(b);
        out.attack_s = self.attack_s * bf + other.attack_s * af;
        out.decay_s = self.decay_s * bf + other.decay_s * af;
        out.sustain = self.sustain * bf + other.sustain * af;
        out.release_s = self.release_s * bf + other.release_s * af;
        out.fm_depth = self.fm_depth * b + other.fm_depth * a;
        out.brightness = self.brightness * b + other.brightness * a;
        out
    }

    /// Bilinearly morph across 4 corner genomes in 2D Topology DNA space `(x, y) in [0, 1]^2`.
    pub fn bilinear(c00: &Self, c10: &Self, c01: &Self, c11: &Self, x: f32, y: f32) -> Self {
        let top = c00.lerp(c10, x);
        let bot = c01.lerp(c11, x);
        top.lerp(&bot, y)
    }

    /// Spawn a sparse random circuit seeded deterministically for evolutionary search.
    pub fn random_sparse(seed: u64, name: impl Into<String>) -> Self {
        let mut rng = SeededRng::new(seed);
        let mut g = Self::empty(name);
        // Always ensure some musical excitation -> oscillator -> filter/folder path exists
        g.set_edge(1, 0, 0.35 + rng.next_f32() * 0.5, 0.05);
        g.set_edge(
            12,
            1,
            0.55 + rng.next_f32() * 0.45,
            0.1 + rng.next_f32() * 3.0,
        );
        // Add 14..28 random patch cables across the 16x16 matrix
        let edge_count = 14 + (rng.next_u64() as usize % 15);
        for _ in 0..edge_count {
            let dst = 1 + (rng.next_u64() as usize % (NODES - 1));
            let src = rng.next_u64() as usize % NODES;
            let w = (rng.next_f32() * 2.0 - 1.0) * 1.15;
            let d = if (5..=8).contains(&dst) {
                1.5 + rng.next_f32() * 26.0
            } else {
                0.03 + rng.next_f32() * 6.0
            };
            g.set_edge(dst, src, w, d);
        }
        // Stereo readout taps from oscillators, delays, wavefolders, and filters
        for i in [1, 2, 3, 5, 6, 9, 10, 12, 13, 14] {
            if rng.next_f32() < 0.45 {
                let amp = 0.25 + rng.next_f32() * 0.6;
                let pan = rng.next_f32();
                g.out_l[i] = amp * (1.0 - pan * 0.6);
                g.out_r[i] = amp * (0.4 + pan * 0.6);
            }
        }
        if g.out_l.iter().all(|&v| v.abs() < 0.05) {
            g.out_l[12] = 0.7;
            g.out_r[13] = 0.7;
        }
        g.attack_s = 0.002 + f64::from(rng.next_f32()).powi(2) * 0.18;
        g.decay_s = 0.08 + f64::from(rng.next_f32()) * 0.75;
        g.sustain = f64::from(rng.next_f32()) * 0.85;
        g.release_s = 0.08 + f64::from(rng.next_f32()) * 0.55;
        g.fm_depth = 0.4 + rng.next_f32() * 3.0;
        g.brightness = 0.2 + rng.next_f32() * 0.8;
        g
    }

    /// Genetic crossover + mutation for evolutionary sound discovery.
    pub fn breed(&self, other: &Self, seed: u64, mut_rate: f32, mut_strength: f32) -> Self {
        let mut rng = SeededRng::new(seed);
        let mut child = self.clone();
        for i in 0..(NODES * NODES) {
            if rng.next_f32() < 0.5 {
                child.weights[i] = other.weights[i];
                child.delays_ms[i] = other.delays_ms[i];
            }
            if rng.next_f32() < mut_rate {
                if child.weights[i].abs() < 1e-4 && rng.next_f32() < 0.7 {
                    // Keep matrix cleanly sparse most of the time
                } else {
                    let delta = (rng.next_f32() * 2.0 - 1.0) * mut_strength;
                    child.weights[i] = (child.weights[i] + delta).clamp(-1.8, 1.8);
                }
            } else if rng.next_f32() < mut_rate * 0.15 {
                // Occasionally sprout a brand-new patch cable!
                child.weights[i] = (rng.next_f32() * 2.0 - 1.0) * 0.85;
                child.delays_ms[i] = 0.04 + rng.next_f32() * 22.0;
            }
            if rng.next_f32() < mut_rate * 0.5 {
                let mult = 1.0 + (rng.next_f32() * 2.0 - 1.0) * 0.35;
                child.delays_ms[i] = (child.delays_ms[i] * mult).clamp(0.02, 48.0);
            }
        }
        for i in 0..NODES {
            if rng.next_f32() < 0.5 {
                child.out_l[i] = other.out_l[i];
                child.out_r[i] = other.out_r[i];
            }
            if rng.next_f32() < mut_rate {
                child.out_l[i] =
                    (child.out_l[i] + (rng.next_f32() * 2.0 - 1.0) * 0.25).clamp(-1.0, 1.0);
                child.out_r[i] =
                    (child.out_r[i] + (rng.next_f32() * 2.0 - 1.0) * 0.25).clamp(-1.0, 1.0);
            }
        }
        if rng.next_f32() < 0.5 {
            child.attack_s = other.attack_s;
        }
        if rng.next_f32() < 0.5 {
            child.decay_s = other.decay_s;
        }
        if rng.next_f32() < 0.5 {
            child.sustain = other.sustain;
        }
        if rng.next_f32() < mut_rate {
            child.attack_s = (child.attack_s * (1.0 + f64::from(rng.next_f32() * 2.0 - 1.0) * 0.4))
                .clamp(0.001, 0.6);
            child.decay_s = (child.decay_s * (1.0 + f64::from(rng.next_f32() * 2.0 - 1.0) * 0.35))
                .clamp(0.03, 1.8);
            child.sustain =
                (child.sustain + f64::from(rng.next_f32() * 2.0 - 1.0) * 0.2).clamp(0.0, 0.95);
            child.fm_depth = (child.fm_depth + (rng.next_f32() * 2.0 - 1.0) * 0.5).clamp(0.1, 4.5);
            child.brightness =
                (child.brightness + (rng.next_f32() * 2.0 - 1.0) * 0.2).clamp(0.05, 1.0);
        }
        child
    }

    pub fn density(&self) -> f32 {
        let active = self.weights.iter().filter(|&&w| w.abs() > 0.02).count();
        active as f32 / (NODES * NODES) as f32
    }
}

/// 4 Curated Topology DNA Presets spanning clean FM, physical comb waveguide,
/// chattering chaotic hive, and sub-bass jet reactor.
pub fn get_hyper_matrix_preset(name: &str) -> Option<HyperMatrixGenome> {
    match name.trim().to_ascii_lowercase().as_str() {
        "fm_marimba" => {
            let mut g = HyperMatrixGenome::empty("fm_marimba");
            // Clean 3-op FM wood-bell into resonant warm LP + subtle stereo delay
            g.set_edge(2, 0, 0.25, 0.03);
            g.set_edge(4, 0, 0.20, 0.03);
            g.set_edge(1, 2, 0.58, 0.04); // OP2 -> OP1 woody FM
            g.set_edge(1, 4, 0.22, 0.04); // OP4 -> OP1 glassy knock
            g.set_edge(12, 1, 0.92, 0.05);
            g.set_edge(5, 12, 0.45, 7.5);
            g.set_edge(6, 12, 0.42, 11.2);
            g.out_l[12] = 0.72;
            g.out_r[12] = 0.70;
            g.out_l[5] = 0.38;
            g.out_r[6] = 0.40;
            g.attack_s = 0.0015;
            g.decay_s = 0.26;
            g.sustain = 0.08;
            g.release_s = 0.22;
            g.fm_depth = 1.45;
            g.brightness = 0.72;
            Some(g)
        }
        "bowed_cello_comb" => {
            let mut g = HyperMatrixGenome::empty("bowed_cello_comb");
            // Continuous rosin bow -> wavefolder -> coupled pitch-comb delay waveguide
            g.set_edge(1, 0, 0.30, 0.05);
            g.set_edge(9, 1, 0.85, 0.04);
            g.set_edge(9, 3, 0.40, 0.08);
            g.set_edge(5, 9, 0.78, 4.5);
            g.set_edge(12, 5, 0.88, 0.05);
            g.set_edge(5, 12, 0.62, 6.8); // feedback waveguide loop!
            g.set_edge(6, 12, 0.52, 9.4);
            g.set_edge(13, 6, 0.80, 0.05);
            g.out_l[12] = 0.68;
            g.out_r[12] = 0.42;
            g.out_l[13] = 0.35;
            g.out_r[13] = 0.72;
            g.attack_s = 0.14;
            g.decay_s = 0.45;
            g.sustain = 0.78;
            g.release_s = 0.42;
            g.fm_depth = 0.95;
            g.brightness = 0.52;
            Some(g)
        }
        "alien_insect_hive" => {
            let mut g = HyperMatrixGenome::empty("alien_insect_hive");
            // Cross-coupled FM + Sample&Hold + Wavefolder + asymmetric micro-delay chaos!
            g.set_edge(15, 4, 0.95, 0.2); // S&H clocked by high inharmonic osc
            g.set_edge(2, 15, 0.82, 1.4);
            g.set_edge(4, 2, 0.90, 0.3);
            g.set_edge(1, 4, 0.75, 0.6);
            g.set_edge(10, 1, 1.15, 0.05);
            g.set_edge(11, 2, 1.05, 0.08);
            g.set_edge(7, 10, 0.72, 13.7);
            g.set_edge(8, 11, 0.74, 19.3);
            g.set_edge(15, 7, 0.48, 5.2); // feedback into S&H -> rhythmic chatter
            g.out_l[10] = 0.52;
            g.out_r[11] = 0.52;
            g.out_l[7] = 0.48;
            g.out_r[8] = 0.50;
            g.attack_s = 0.008;
            g.decay_s = 0.55;
            g.sustain = 0.65;
            g.release_s = 0.32;
            g.fm_depth = 3.2;
            g.brightness = 0.90;
            Some(g)
        }
        "sub_jet_reactor" => {
            let mut g = HyperMatrixGenome::empty("sub_jet_reactor");
            // Deep sub oscillator + wavefolded roaring comb turbine through heavy LP integrator
            g.set_edge(1, 3, 0.45, 0.12);
            g.set_edge(9, 1, 1.25, 0.04);
            g.set_edge(14, 9, 0.95, 0.05);
            g.set_edge(5, 14, 0.68, 18.5);
            g.set_edge(6, 14, 0.65, 24.2);
            g.set_edge(9, 5, 0.55, 8.0);
            g.set_edge(12, 6, 0.82, 0.06);
            g.out_l[14] = 0.85;
            g.out_r[14] = 0.85;
            g.out_l[12] = 0.45;
            g.out_r[5] = 0.45;
            g.attack_s = 0.06;
            g.decay_s = 0.65;
            g.sustain = 0.85;
            g.release_s = 0.55;
            g.fm_depth = 1.85;
            g.brightness = 0.34;
            Some(g)
        }
        _ => None,
    }
}

struct HyperVoice {
    active_key: Option<u8>,
    midi_pitch: f64,
    velocity: f32,
    age: u64,
    env: Dahdsr,
    state: [f32; NODES],
    aux: [f32; NODES],
    ring: Vec<[f32; MAX_DELAY_SAMPLES]>,
    write_idx: usize,
    energy_env: f32,
    rng: SeededRng,
    exciter_env: f32,
}

impl HyperVoice {
    fn new(seed: u64) -> Self {
        Self {
            active_key: None,
            midi_pitch: 60.0,
            velocity: 0.0,
            age: 0,
            env: Dahdsr::new(),
            state: [0.0; NODES],
            aux: [0.0; NODES],
            ring: vec![[0.0; MAX_DELAY_SAMPLES]; NODES],
            write_idx: 0,
            energy_env: 0.0,
            rng: SeededRng::new(seed),
            exciter_env: 0.0,
        }
    }

    fn reset(&mut self) {
        self.active_key = None;
        self.age = 0;
        self.env.reset();
        self.state = [0.0; NODES];
        self.aux = [0.0; NODES];
        for r in &mut self.ring {
            r.fill(0.0);
        }
        self.write_idx = 0;
        self.energy_env = 0.0;
        self.exciter_env = 0.0;
    }

    #[inline(always)]
    fn read_delay_linear(&self, node: usize, delay_samples: f32) -> f32 {
        let d = delay_samples.clamp(0.0, (MAX_DELAY_SAMPLES - 2) as f32);
        let d_int = d as usize;
        let frac = d - d_int as f32;
        let i0 = (self.write_idx + MAX_DELAY_SAMPLES - 1 - d_int) % MAX_DELAY_SAMPLES;
        let i1 = (i0 + MAX_DELAY_SAMPLES - 1) % MAX_DELAY_SAMPLES;
        let buf = &self.ring[node];
        buf[i0] * (1.0 - frac) + buf[i1] * frac
    }
}

/// 4-Voice Polyphonic `Hyper-Matrix` Synthesizer implementing `UniversalSynth`.
pub struct HyperMatrixSynth {
    base_genome: HyperMatrixGenome,
    active_genome: HyperMatrixGenome,
    corners: [HyperMatrixGenome; 4],
    use_morph_pad: bool,
    morph_x: f32,
    morph_y: f32,
    chaos_drive: f32,
    delay_scale: f32,
    polish_lp_hz: f32,
    polish_warmth: f32,
    output_gain: f32,
    voices: Vec<HyperVoice>,
    age_counter: u64,
    lp_l1: f64,
    lp_l2: f64,
    lp_r1: f64,
    lp_r2: f64,
    dc_x_l: f64,
    dc_y_l: f64,
    dc_x_r: f64,
    dc_y_r: f64,
    last_lyapunov: f32,
}

impl HyperMatrixSynth {
    pub fn new(genome: HyperMatrixGenome, seed: u64) -> Self {
        let mut g = genome;
        g.normalize_lengths();
        let corners = [
            get_hyper_matrix_preset("fm_marimba").unwrap(),
            get_hyper_matrix_preset("bowed_cello_comb").unwrap(),
            get_hyper_matrix_preset("alien_insect_hive").unwrap(),
            get_hyper_matrix_preset("sub_jet_reactor").unwrap(),
        ];
        Self {
            active_genome: g.clone(),
            base_genome: g,
            corners,
            use_morph_pad: false,
            morph_x: 0.0,
            morph_y: 0.0,
            chaos_drive: 1.0,
            delay_scale: 1.0,
            polish_lp_hz: 6800.0,
            polish_warmth: 0.35,
            output_gain: 0.82,
            voices: (0..MAX_VOICES)
                .map(|i| HyperVoice::new(seed.wrapping_add(i as u64 * 997 + 17)))
                .collect(),
            age_counter: 0,
            lp_l1: 0.0,
            lp_l2: 0.0,
            lp_r1: 0.0,
            lp_r2: 0.0,
            dc_x_l: 0.0,
            dc_y_l: 0.0,
            dc_x_r: 0.0,
            dc_y_r: 0.0,
            last_lyapunov: 0.0,
        }
    }

    pub fn from_preset_spec(spec: Option<&str>, seed: u64) -> anyhow::Result<Self> {
        let Some(s) = spec.map(str::trim).filter(|s| !s.is_empty()) else {
            return Ok(Self::new(HyperMatrixGenome::default(), seed));
        };
        if let Some(b64) = s.strip_prefix("genome:") {
            let g = HyperMatrixGenome::from_base64(b64)?;
            return Ok(Self::new(g, seed));
        }
        if let Some(p) = get_hyper_matrix_preset(s) {
            return Ok(Self::new(p, seed));
        }
        Ok(Self::new(HyperMatrixGenome::default(), seed))
    }

    pub fn genome(&self) -> &HyperMatrixGenome {
        &self.active_genome
    }

    fn refresh_active_genome(&mut self) {
        if self.use_morph_pad {
            self.active_genome = HyperMatrixGenome::bilinear(
                &self.corners[0],
                &self.corners[1],
                &self.corners[2],
                &self.corners[3],
                self.morph_x,
                self.morph_y,
            );
        } else {
            self.active_genome = self.base_genome.clone();
        }
    }

    fn trigger_voice(&mut self, key_id: u8, midi_pitch: f64, velocity: f32, seed: u64) {
        self.age_counter += 1;
        let age = self.age_counter;
        let idx = self
            .voices
            .iter()
            .position(|v| v.active_key == Some(key_id))
            .or_else(|| self.voices.iter().position(|v| !v.env.is_active()))
            .unwrap_or_else(|| {
                self.voices
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, v)| v.age)
                    .map(|(i, _)| i)
                    .unwrap_or(0)
            });
        let ep = DahdsrParams {
            attack_s: self.active_genome.attack_s,
            decay_s: self.active_genome.decay_s,
            sustain: self.active_genome.sustain,
            release_s: self.active_genome.release_s,
            ..Default::default()
        };
        let v = &mut self.voices[idx];
        v.active_key = Some(key_id);
        v.midi_pitch = midi_pitch;
        v.velocity = velocity.clamp(0.05, 1.0);
        v.age = age;
        v.rng = SeededRng::new(seed ^ 0xA511_E9B3);
        v.exciter_env = 1.0;
        v.env.trigger(velocity, 0.65, &ep);
    }
}

impl UniversalSynth for HyperMatrixSynth {
    fn manifest(&self) -> InstrumentManifest {
        InstrumentManifest {
            id: "hyper_matrix".into(),
            display_name: "Hyper-Matrix 16x16 Self-Rewiring".into(),
            category: "post_human".into(),
            max_polyphony: MAX_VOICES as u8,
            controls: vec![
                c(
                    "morph_x",
                    "Topology DNA X",
                    "dna",
                    f64::from(self.morph_x),
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "morph_y",
                    "Topology DNA Y",
                    "dna",
                    f64::from(self.morph_y),
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "chaos_drive",
                    "Matrix Feedback Drive",
                    "matrix",
                    f64::from(self.chaos_drive),
                    0.1,
                    2.0,
                    "",
                ),
                c(
                    "fm_depth",
                    "Audio-Rate FM Depth",
                    "matrix",
                    f64::from(self.active_genome.fm_depth),
                    0.0,
                    5.0,
                    "",
                ),
                c(
                    "delay_scale",
                    "Micro-Delay Time Scale",
                    "matrix",
                    f64::from(self.delay_scale),
                    0.1,
                    3.0,
                    "x",
                ),
                c(
                    "brightness",
                    "LP Integrator Brightness",
                    "filter",
                    f64::from(self.active_genome.brightness),
                    0.05,
                    1.0,
                    "",
                ),
                c(
                    "polish_lp_hz",
                    "Velvet LP Polish Cutoff",
                    "filter",
                    f64::from(self.polish_lp_hz),
                    220.0,
                    18000.0,
                    "Hz",
                ),
                c(
                    "polish_warmth",
                    "Velvet LP Polish Mix",
                    "filter",
                    f64::from(self.polish_warmth),
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "attack_s",
                    "Attack",
                    "env",
                    self.active_genome.attack_s,
                    0.001,
                    1.5,
                    "s",
                ),
                c(
                    "decay_s",
                    "Decay",
                    "env",
                    self.active_genome.decay_s,
                    0.02,
                    2.5,
                    "s",
                ),
                c(
                    "sustain",
                    "Sustain",
                    "env",
                    self.active_genome.sustain,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "release_s",
                    "Release",
                    "env",
                    self.active_genome.release_s,
                    0.02,
                    3.0,
                    "s",
                ),
                c(
                    "output_gain",
                    "Output Gain",
                    "output",
                    f64::from(self.output_gain),
                    0.0,
                    2.0,
                    "",
                ),
            ],
            macros: Vec::new(),
            probes: vec![
                ProbeSpec {
                    id: "lyapunov_energy".into(),
                    label: "Lyapunov RMS Governor Energy".into(),
                    unit: "rms".into(),
                    channels: 1,
                },
                ProbeSpec {
                    id: "voice_env".into(),
                    label: "Peak Voice Envelope".into(),
                    unit: "norm".into(),
                    channels: 1,
                },
                ProbeSpec {
                    id: "matrix_density".into(),
                    label: "Active Cable Density".into(),
                    unit: "ratio".into(),
                    channels: 1,
                },
            ],
        }
    }

    fn note_on(&mut self, note: u8, velocity: f32, seed: u64) {
        self.trigger_voice(note, f64::from(note), velocity, seed);
    }

    fn note_on_microtonal(&mut self, key_id: u8, midi_pitch: f64, velocity: f32, seed: u64) {
        self.trigger_voice(key_id, midi_pitch, velocity, seed);
    }

    fn note_off(&mut self, note: u8) {
        for v in &mut self.voices {
            if v.active_key == Some(note) {
                v.env.release();
                v.active_key = None;
            }
        }
    }

    fn set_param(&mut self, param_id: &str, value: &ControlValue) -> bool {
        match value {
            ControlValue::Matrix { rows, cols, data }
                if *rows == NODES && *cols == NODES && data.len() == NODES * NODES =>
            {
                if param_id == "weights" {
                    self.base_genome.weights = data.clone();
                    self.base_genome.normalize_lengths();
                    self.use_morph_pad = false;
                    self.refresh_active_genome();
                    return true;
                } else if param_id == "delays_ms" {
                    self.base_genome.delays_ms = data.clone();
                    self.base_genome.normalize_lengths();
                    self.use_morph_pad = false;
                    self.refresh_active_genome();
                    return true;
                }
            }
            ControlValue::Point2D { x, y } if param_id == "topology_xy" => {
                self.morph_x = (*x as f32).clamp(0.0, 1.0);
                self.morph_y = (*y as f32).clamp(0.0, 1.0);
                self.use_morph_pad = true;
                self.refresh_active_genome();
                return true;
            }
            ControlValue::Enum { variant } if param_id == "preset" => {
                if let Some(p) = get_hyper_matrix_preset(variant) {
                    self.base_genome = p;
                    self.use_morph_pad = false;
                    self.refresh_active_genome();
                    return true;
                }
            }
            _ => {}
        }

        let Some(v) = value.as_f64() else {
            return false;
        };
        match param_id {
            "morph_x" => {
                self.morph_x = (v as f32).clamp(0.0, 1.0);
                self.use_morph_pad = true;
                self.refresh_active_genome();
            }
            "morph_y" => {
                self.morph_y = (v as f32).clamp(0.0, 1.0);
                self.use_morph_pad = true;
                self.refresh_active_genome();
            }
            "chaos_drive" => self.chaos_drive = (v as f32).clamp(0.1, 2.0),
            "fm_depth" => self.active_genome.fm_depth = (v as f32).clamp(0.0, 5.0),
            "delay_scale" => self.delay_scale = (v as f32).clamp(0.1, 3.0),
            "brightness" => self.active_genome.brightness = (v as f32).clamp(0.05, 1.0),
            "polish_lp_hz" => self.polish_lp_hz = (v as f32).clamp(220.0, 18_000.0),
            "polish_warmth" => self.polish_warmth = (v as f32).clamp(0.0, 1.0),
            "attack_s" => self.active_genome.attack_s = v.clamp(0.001, 1.5),
            "decay_s" => self.active_genome.decay_s = v.clamp(0.02, 2.5),
            "sustain" => self.active_genome.sustain = v.clamp(0.0, 1.0),
            "release_s" => self.active_genome.release_s = v.clamp(0.02, 3.0),
            "output_gain" => self.output_gain = (v as f32).clamp(0.0, 2.0),
            _ => return false,
        }
        true
    }

    fn process_block(&mut self, sample_rate: u32, out_l: &mut [f32], out_r: &mut [f32]) {
        let sr = f64::from(sample_rate.max(8_000));
        let sr32 = sr as f32;
        let ms_to_samp = sr32 * 0.001 * self.delay_scale;
        let ep = DahdsrParams {
            attack_s: self.active_genome.attack_s,
            decay_s: self.active_genome.decay_s,
            sustain: self.active_genome.sustain,
            release_s: self.active_genome.release_s,
            ..Default::default()
        };
        let fm_depth = self.active_genome.fm_depth;
        let bright = self.active_genome.brightness;
        let drive = self.chaos_drive;
        let dc_r = 1.0 - (2.0 * std::f64::consts::PI * 15.0 / sr).min(0.05);
        let lp_fc = f64::from(self.polish_lp_hz).clamp(220.0, sr * 0.44);
        let lp_a = (1.0 - (-2.0 * std::f64::consts::PI * lp_fc / sr).exp()).clamp(0.005, 0.99);
        let warmth = f64::from(self.polish_warmth).clamp(0.0, 1.0);

        let frames = out_l.len().min(out_r.len());
        let mut peak_lyap = 0.0f32;

        for i in 0..frames {
            let mut sum_l = 0.0f32;
            let mut sum_r = 0.0f32;

            for v in &mut self.voices {
                if !v.env.is_active() {
                    continue;
                }
                let env_amp = v.env.tick(&ep, sr) as f32;
                let pitch_hz = midi_note_to_hz(v.midi_pitch) as f32;
                let noise = (v.rng.next_f32() * 2.0 - 1.0) * v.exciter_env * v.velocity;
                v.exciter_env *= 0.994;

                // Automatic Lyapunov RMS governor keeps feedback perched smoothly at edge of chaos
                let gain_gov = 1.0 / (1.0 + (v.energy_env - 0.82).max(0.0) * 2.8);

                let mut next = [0.0f32; NODES];
                let mut step_energy = 0.0f32;

                for dst in 0..NODES {
                    let row_off = dst * NODES;
                    let mut acc = if dst == 0 { noise } else { 0.0 };
                    for src in 0..NODES {
                        let w = self.active_genome.weights[row_off + src];
                        if w.abs() > 1e-4 {
                            let d_samp = self.active_genome.delays_ms[row_off + src] * ms_to_samp;
                            let delayed = v.read_delay_linear(src, d_samp);
                            acc += w * drive * gain_gov * delayed;
                        }
                    }

                    let y = match NODE_LAYOUT[dst] {
                        NodeKind::NoiseImpulse => (acc + noise).tanh(),
                        NodeKind::PhaseOsc => {
                            let ratio = OSC_RATIOS[dst];
                            let freq =
                                (pitch_hz * ratio * (1.0 + acc * fm_depth)).clamp(1.0, sr32 * 0.45);
                            v.aux[dst] = (v.aux[dst] + freq / sr32).rem_euclid(1.0);
                            (v.aux[dst] * TAU).sin()
                        }
                        NodeKind::DelayTap => acc.tanh(),
                        NodeKind::Wavefolder => (acc * FRAC_PI_2).sin(),
                        NodeKind::OnePoleLp => {
                            let alpha = (pitch_hz * (0.00025 + bright * 0.0018)).clamp(0.003, 0.92);
                            v.aux[dst] += alpha * (acc.tanh() - v.aux[dst]);
                            v.aux[dst]
                        }
                        NodeKind::SampleHold => {
                            if acc > 0.0 && v.state[dst] <= 0.0 {
                                v.aux[dst] = acc.tanh();
                            }
                            v.aux[dst]
                        }
                    };

                    let safe_y = if y.is_finite() {
                        y.clamp(-3.5, 3.5)
                    } else {
                        0.0
                    };
                    next[dst] = safe_y;
                    step_energy += safe_y * safe_y;
                }

                for (k, &val) in next.iter().enumerate() {
                    v.state[k] = val;
                    v.ring[k][v.write_idx] = val;
                }
                v.write_idx = (v.write_idx + 1) % MAX_DELAY_SAMPLES;
                let rms = (step_energy / NODES as f32).sqrt();
                v.energy_env = v.energy_env * 0.994 + rms * 0.006;
                peak_lyap = peak_lyap.max(v.energy_env);

                let mut vl = 0.0f32;
                let mut vr = 0.0f32;
                for (k, &val) in next.iter().enumerate() {
                    vl += val * self.active_genome.out_l[k];
                    vr += val * self.active_genome.out_r[k];
                }
                sum_l += vl.tanh() * env_amp * v.velocity;
                sum_r += vr.tanh() * env_amp * v.velocity;
            }

            let raw_l = f64::from((sum_l * self.output_gain * 0.72).tanh());
            let raw_r = f64::from((sum_r * self.output_gain * 0.72).tanh());
            // Phase 9 Velvet 2-pole stereo LP polish tames harsh digital fizz smoothly
            self.lp_l1 += lp_a * (raw_l - self.lp_l1);
            self.lp_l2 += lp_a * (self.lp_l1 - self.lp_l2);
            self.lp_r1 += lp_a * (raw_r - self.lp_r1);
            self.lp_r2 += lp_a * (self.lp_r1 - self.lp_r2);
            let pol_l = raw_l * (1.0 - warmth) + self.lp_l2 * warmth;
            let pol_r = raw_r * (1.0 - warmth) + self.lp_r2 * warmth;

            let clean_l = pol_l - self.dc_x_l + dc_r * self.dc_y_l;
            let clean_r = pol_r - self.dc_x_r + dc_r * self.dc_y_r;
            self.dc_x_l = pol_l;
            self.dc_y_l = clean_l;
            self.dc_x_r = pol_r;
            self.dc_y_r = clean_r;

            out_l[i] += clean_l as f32;
            out_r[i] += clean_r as f32;
        }
        self.last_lyapunov = peak_lyap;
    }

    fn read_probe(&self, probe_id: &str) -> Option<Vec<f32>> {
        match probe_id {
            "lyapunov_energy" => Some(vec![self.last_lyapunov]),
            "voice_env" => {
                let pk = self
                    .voices
                    .iter()
                    .map(|v| v.env.level() as f32)
                    .fold(0.0f32, f32::max);
                Some(vec![pk])
            }
            "matrix_density" => Some(vec![self.active_genome.density()]),
            _ => None,
        }
    }

    fn reset(&mut self) {
        self.age_counter = 0;
        self.lp_l1 = 0.0;
        self.lp_l2 = 0.0;
        self.lp_r1 = 0.0;
        self.lp_r2 = 0.0;
        self.dc_x_l = 0.0;
        self.dc_y_l = 0.0;
        self.dc_x_r = 0.0;
        self.dc_y_r = 0.0;
        self.last_lyapunov = 0.0;
        for v in &mut self.voices {
            v.reset();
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
