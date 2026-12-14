//! `Phase-Warp` — Casio CZ-Class Phase Distortion + 4-Corner 2D XY Vector Wavetable Synth.
//!
//! Combines continuous phase-kink distortion (Saw / Square / Pulse / Double-Sine / Resonant
//! Windowed Peak with ZERO filter required!) and smooth bilinear 2D XY vector morphing
//! across 4 mathematically generated band-limited Fourier wavetables.

use audio_core::{ControlSpec, ControlValue, InstrumentManifest, ProbeSpec, UniversalSynth};

use crate::primitives::{midi_note_to_hz, Dahdsr, DahdsrParams};

const PW_VOICES: usize = 8;
const WT_SIZE: usize = 512;

#[derive(Debug, Clone)]
struct PhaseWarpVoice {
    active_note: Option<u8>,
    note: f64,
    age: u64,
    phase: f64,
    env: Dahdsr,
    warp_env: Dahdsr,
}

impl PhaseWarpVoice {
    fn new() -> Self {
        Self {
            active_note: None,
            note: 60.0,
            age: 0,
            phase: 0.0,
            env: Dahdsr::new(),
            warp_env: Dahdsr::new(),
        }
    }

    fn reset(&mut self) {
        self.active_note = None;
        self.age = 0;
        self.phase = 0.0;
        self.env.reset();
        self.warp_env.reset();
    }
}

/// 8-voice Phase Distortion + 4-Corner XY Vector Wavetable synthesizer implementing `UniversalSynth`.
pub struct PhaseWarpSynth {
    voices: Vec<PhaseWarpVoice>,
    /// 4 band-limited Fourier corner wavetables: [0]=Warm Organ, [1]=Bright Harmonic, [2]=Hollow Clav, [3]=Metallic Bell
    tables: [[f64; WT_SIZE]; 4],
    /// Phase distortion warp depth (`0.0` pure corner wavetable .. `1.0` sharp CZ kink).
    warp: f64,
    /// Envelope -> warp modulation amount (`0.0..=1.0`).
    warp_env_amt: f64,
    /// PD mode: `0` = Saw kink, `1` = Square kink, `2` = Resonant Windowed Peak!
    pd_mode: u8,
    /// Resonant peak harmonic multiplier (used when `pd_mode == 2`, `1.0..12.0`).
    res_harmonic: f64,
    /// 2D Vector XY morph coordinates (`0.0..=1.0`).
    vector_x: f64,
    vector_y: f64,
    /// Blend between PD oscillator (`0.0`) and 4-corner XY wavetable (`1.0`).
    vector_mix: f64,
    attack_s: f64,
    decay_s: f64,
    sustain: f64,
    release_s: f64,
    output_gain: f64,
    age_counter: u64,
}

impl PhaseWarpSynth {
    pub fn new() -> Self {
        Self {
            voices: (0..PW_VOICES).map(|_| PhaseWarpVoice::new()).collect(),
            tables: build_four_corner_tables(),
            warp: 0.62,
            warp_env_amt: 0.35,
            pd_mode: 0,
            res_harmonic: 4.5,
            vector_x: 0.35,
            vector_y: 0.45,
            vector_mix: 0.5,
            attack_s: 0.006,
            decay_s: 0.42,
            sustain: 0.55,
            release_s: 0.32,
            output_gain: 0.85,
            age_counter: 0,
        }
    }
}

impl Default for PhaseWarpSynth {
    fn default() -> Self {
        Self::new()
    }
}

fn build_four_corner_tables() -> [[f64; WT_SIZE]; 4] {
    let tau = 2.0 * std::f64::consts::PI;
    let [mut t0, mut t1, mut t2, mut t3] = [[0.0f64; WT_SIZE]; 4];
    for i in 0..WT_SIZE {
        let ph = (i as f64 / WT_SIZE as f64) * tau;
        // Corner 0 (0,0): Warm Sine/Organ (1st + 2nd + 3rd)
        t0[i] = 0.72 * ph.sin() + 0.22 * (2.0 * ph).sin() + 0.08 * (3.0 * ph).sin();
        // Corner 1 (1,0): Bright Saw-like additive harmonic series (1..12)
        let mut s1 = 0.0;
        for h in 1..=12 {
            s1 += (f64::from(h) * ph).sin() / f64::from(h);
        }
        t1[i] = s1 * 0.62;
        // Corner 2 (0,1): Hollow odd-harmonic Square/Clav (1,3,5,7,9,11)
        let mut s2 = 0.0;
        for h in [1, 3, 5, 7, 9, 11] {
            s2 += (f64::from(h) * ph).sin() / f64::from(h);
        }
        t2[i] = s2 * 0.75;
        // Corner 3 (1,1): Glassy high-harmonic Bell
        t3[i] = 0.45 * ph.sin()
            + 0.28 * (3.0 * ph).sin()
            + 0.24 * (5.0 * ph).sin()
            + 0.18 * (7.0 * ph).sin()
            + 0.14 * (11.0 * ph).sin();
    }
    [t0, t1, t2, t3]
}

#[inline(always)]
fn sample_table(tbl: &[f64; WT_SIZE], phase: f64) -> f64 {
    let p = phase.rem_euclid(1.0) * WT_SIZE as f64;
    let i0 = (p.floor() as usize) % WT_SIZE;
    let i1 = (i0 + 1) % WT_SIZE;
    let frac = p - p.floor();
    tbl[i0] * (1.0 - frac) + tbl[i1] * frac
}

/// Classic Casio CZ Phase Distortion phase-kink warping (smooth, filterless harmonic sweep).
#[inline(always)]
fn eval_phase_distortion(phase: f64, warp: f64, mode: u8, res_h: f64) -> f64 {
    let tau = 2.0 * std::f64::consts::PI;
    let w = warp.clamp(0.0, 0.96);
    match mode {
        // 0: CZ Sawtooth kink — compresses first half toward 0, stretches second half
        0 => {
            let knee = 0.5 * (1.0 - w * 0.92);
            let warped = if phase < knee {
                0.5 * (phase / knee.max(1e-4))
            } else {
                0.5 + 0.5 * ((phase - knee) / (1.0 - knee).max(1e-4))
            };
            -(tau * warped).cos()
        }
        // 1: CZ Square kink — flat-top double knee
        1 => {
            let knee = 0.5 * (1.0 - w * 0.9);
            let half = phase < 0.5;
            let p = if half {
                phase * 2.0
            } else {
                (phase - 0.5) * 2.0
            };
            let warped = if p < knee {
                0.5 * (p / knee.max(1e-4))
            } else {
                0.5
            };
            let full = if half { warped } else { 0.5 + warped };
            -(tau * full).cos()
        }
        // 2: CZ Resonant Windowed Peak (windowed harmonic sine = filterless resonant sweep!)
        _ => {
            let win = 1.0 - phase; // descending saw window eliminates click at phase wrap
            let carrier = (tau * phase * (1.0 + w * res_h)).cos();
            (carrier * win) * 1.15
        }
    }
}

impl UniversalSynth for PhaseWarpSynth {
    fn manifest(&self) -> InstrumentManifest {
        InstrumentManifest {
            id: "phase_warp".into(),
            display_name: "Phase-Warp PD + XY Vector".into(),
            category: "digital_classic".into(),
            max_polyphony: PW_VOICES as u8,
            controls: vec![
                c(
                    "warp",
                    "Phase Distortion Warp",
                    "pd",
                    self.warp,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "warp_env_amt",
                    "Env -> Warp",
                    "pd",
                    self.warp_env_amt,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "pd_mode",
                    "PD Shape (0=Saw,1=Sqr,2=Res)",
                    "pd",
                    f64::from(self.pd_mode),
                    0.0,
                    2.0,
                    "mode",
                ),
                c(
                    "res_harmonic",
                    "Resonant Peak Harmonic",
                    "pd",
                    self.res_harmonic,
                    1.0,
                    12.0,
                    "x",
                ),
                c(
                    "vector_x",
                    "Vector XY (X)",
                    "vector",
                    self.vector_x,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "vector_y",
                    "Vector XY (Y)",
                    "vector",
                    self.vector_y,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "vector_mix",
                    "PD <-> Vector Mix",
                    "vector",
                    self.vector_mix,
                    0.0,
                    1.0,
                    "",
                ),
                c("attack_s", "Attack", "env", self.attack_s, 0.002, 4.0, "s"),
                c("decay_s", "Decay", "env", self.decay_s, 0.01, 6.0, "s"),
                c("sustain", "Sustain", "env", self.sustain, 0.0, 1.0, ""),
                c(
                    "release_s",
                    "Release",
                    "env",
                    self.release_s,
                    0.01,
                    6.0,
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
            probes: vec![ProbeSpec {
                id: "voice_env".into(),
                label: "Peak Envelope".into(),
                unit: "norm".into(),
                channels: 1,
            }],
        }
    }

    fn note_on(&mut self, note: u8, velocity: f32, seed: u64) {
        self.note_on_microtonal(note, f64::from(note), velocity, seed);
    }

    fn note_on_microtonal(&mut self, key_id: u8, midi_pitch: f64, velocity: f32, _seed: u64) {
        self.age_counter = self.age_counter.wrapping_add(1);
        let idx = self
            .voices
            .iter()
            .position(|v| !v.env.is_active())
            .unwrap_or_else(|| {
                self.voices
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, v)| v.age)
                    .map(|(i, _)| i)
                    .unwrap_or(0)
            });
        let ep = DahdsrParams {
            attack_s: self.attack_s,
            decay_s: self.decay_s,
            sustain: self.sustain,
            release_s: self.release_s,
            ..Default::default()
        };
        let wp = DahdsrParams {
            attack_s: self.attack_s,
            decay_s: (self.decay_s * 0.7).max(0.03),
            sustain: 0.15,
            release_s: self.release_s,
            ..Default::default()
        };
        let v = &mut self.voices[idx];
        v.active_note = Some(key_id);
        v.note = midi_pitch;
        v.age = self.age_counter;
        v.phase = 0.0;
        v.env.trigger(velocity, 0.5, &ep);
        v.warp_env.trigger(velocity, 0.5, &wp);
    }

    fn note_off(&mut self, note: u8) {
        for v in &mut self.voices {
            if v.active_note == Some(note) {
                v.env.release();
                v.warp_env.release();
                v.active_note = None;
            }
        }
    }

    fn set_param(&mut self, param_id: &str, value: &ControlValue) -> bool {
        if let ControlValue::Point2D { x, y } = value {
            if param_id == "vector_xy" {
                self.vector_x = x.clamp(0.0, 1.0);
                self.vector_y = y.clamp(0.0, 1.0);
                return true;
            }
        }
        let Some(v) = value.as_f64() else {
            return false;
        };
        match param_id {
            "warp" => self.warp = v.clamp(0.0, 1.0),
            "warp_env_amt" => self.warp_env_amt = v.clamp(0.0, 1.0),
            "pd_mode" => self.pd_mode = (v.round() as i64).clamp(0, 2) as u8,
            "res_harmonic" => self.res_harmonic = v.clamp(1.0, 12.0),
            "vector_x" => self.vector_x = v.clamp(0.0, 1.0),
            "vector_y" => self.vector_y = v.clamp(0.0, 1.0),
            "vector_mix" => self.vector_mix = v.clamp(0.0, 1.0),
            "attack_s" => self.attack_s = v.clamp(0.002, 4.0),
            "decay_s" => self.decay_s = v.clamp(0.01, 6.0),
            "sustain" => self.sustain = v.clamp(0.0, 1.0),
            "release_s" => self.release_s = v.clamp(0.01, 6.0),
            "output_gain" => self.output_gain = v.clamp(0.0, 2.0),
            _ => return false,
        }
        true
    }

    fn process_block(&mut self, sample_rate: u32, out_l: &mut [f32], out_r: &mut [f32]) {
        let sr = f64::from(sample_rate.max(8_000));
        let dt = 1.0 / sr;
        let ep = DahdsrParams {
            attack_s: self.attack_s,
            decay_s: self.decay_s,
            sustain: self.sustain,
            release_s: self.release_s,
            ..Default::default()
        };
        let wp = DahdsrParams {
            attack_s: self.attack_s,
            decay_s: (self.decay_s * 0.7).max(0.03),
            sustain: 0.15,
            release_s: self.release_s,
            ..Default::default()
        };
        let vx = self.vector_x;
        let vy = self.vector_y;

        for i in 0..out_l.len().min(out_r.len()) {
            let mut sum_l = 0.0f64;
            let mut sum_r = 0.0f64;
            for (vi, v) in self.voices.iter_mut().enumerate() {
                if !v.env.is_active() {
                    continue;
                }
                let e = v.env.tick(&ep, sr);
                let we = v.warp_env.tick(&wp, sr);
                let hz = midi_note_to_hz(v.note);
                v.phase = (v.phase + hz * dt).fract();

                let eff_warp = (self.warp + we * self.warp_env_amt).clamp(0.0, 0.98);
                let pd_s =
                    eval_phase_distortion(v.phase, eff_warp, self.pd_mode, self.res_harmonic);

                // Bilinear 4-corner XY wavetable interpolation
                let c0 = sample_table(&self.tables[0], v.phase);
                let c1 = sample_table(&self.tables[1], v.phase);
                let c2 = sample_table(&self.tables[2], v.phase);
                let c3 = sample_table(&self.tables[3], v.phase);
                let top = c0 * (1.0 - vx) + c1 * vx;
                let bot = c2 * (1.0 - vx) + c3 * vx;
                let wt_s = top * (1.0 - vy) + bot * vy;

                let s = (pd_s * (1.0 - self.vector_mix) + wt_s * self.vector_mix) * e * 0.48;
                let pan = ((vi as f64 / (PW_VOICES - 1) as f64) - 0.5) * 0.45;
                sum_l += s * (1.0 - pan * 0.5);
                sum_r += s * (1.0 + pan * 0.5);
            }
            out_l[i] += (sum_l * self.output_gain).tanh() as f32;
            out_r[i] += (sum_r * self.output_gain).tanh() as f32;
        }
    }

    fn read_probe(&self, probe_id: &str) -> Option<Vec<f32>> {
        if probe_id == "voice_env" {
            let pk = self
                .voices
                .iter()
                .map(|v| v.env.level() as f32)
                .fold(0.0f32, f32::max);
            Some(vec![pk])
        } else {
            None
        }
    }

    fn reset(&mut self) {
        self.age_counter = 0;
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
