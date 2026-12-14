//! `Chip-FM` — Retro 4-Operator Quantized Hardware-Grit FM + 8-Bit Ring-Mod/Sync Chip Filter (Phase 8).
//!
//! Combines classic 4-operator console/arcade FM (quantized phase/DAC grit + 4 classic algorithms)
//! with a 3-waveform Ring-Mod/Sync chip voice through a 12 dB multimode SVF filter.

use std::f64::consts::{PI, TAU};

use audio_core::{ControlSpec, ControlValue, InstrumentManifest, ProbeSpec, UniversalSynth};

use crate::primitives::{midi_note_to_hz, Dahdsr, DahdsrParams, DcBlocker};

const CHIP_VOICES: usize = 6;

struct ChipVoice {
    active_key: Option<u8>,
    midi_pitch: f64,
    velocity: f32,
    age: u64,
    phases: [f64; 4],
    fb_prev: f64,
    env: Dahdsr,
    mod_env: Dahdsr,
    svf_ic1: f64,
    svf_ic2: f64,
}

impl ChipVoice {
    fn new() -> Self {
        Self {
            active_key: None,
            midi_pitch: 60.0,
            velocity: 0.0,
            age: 0,
            phases: [0.0; 4],
            fb_prev: 0.0,
            env: Dahdsr::new(),
            mod_env: Dahdsr::new(),
            svf_ic1: 0.0,
            svf_ic2: 0.0,
        }
    }
    fn reset(&mut self) {
        self.active_key = None;
        self.age = 0;
        self.phases = [0.0; 4];
        self.fb_prev = 0.0;
        self.env.reset();
        self.mod_env.reset();
        self.svf_ic1 = 0.0;
        self.svf_ic2 = 0.0;
    }
}

/// 6-Voice Retro 4-Op FM + Ring-Mod/Sync Chip Synthesizer.
pub struct ChipFmSynth {
    mode: i32,      // 0 = 4-Op Console FM, 1 = 8-Bit Ring-Mod + Pulse/Saw SVF
    algorithm: i32, // 0..3 (4-op FM routing)
    op2_ratio: f64,
    op3_ratio: f64,
    op4_ratio: f64,
    mod_depth: f64,
    feedback: f64,
    pulse_width: f64,
    ring_mod: f64,
    dac_bits: f64, // 6..16 bit hardware DAC quantization!
    cutoff_hz: f64,
    resonance: f64,
    decay_s: f64,
    sustain: f64,
    output_gain: f64,
    voices: Vec<ChipVoice>,
    age_counter: u64,
    dc_l: DcBlocker,
    dc_r: DcBlocker,
}

impl ChipFmSynth {
    pub fn new() -> Self {
        Self {
            mode: 0,
            algorithm: 0,
            op2_ratio: 2.0,
            op3_ratio: 1.0,
            op4_ratio: 3.0,
            mod_depth: 0.68,
            feedback: 0.35,
            pulse_width: 0.25,
            ring_mod: 0.25,
            dac_bits: 10.0,
            cutoff_hz: 6_500.0,
            resonance: 0.28,
            decay_s: 0.28,
            sustain: 0.42,
            output_gain: 0.85,
            voices: (0..CHIP_VOICES).map(|_| ChipVoice::new()).collect(),
            age_counter: 0,
            dc_l: DcBlocker::default(),
            dc_r: DcBlocker::default(),
        }
    }

    fn trigger_voice(&mut self, key_id: u8, midi_pitch: f64, velocity: f32) {
        self.age_counter += 1;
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
            attack_s: 0.002,
            decay_s: self.decay_s,
            sustain: self.sustain,
            release_s: 0.14,
            ..Default::default()
        };
        let mp = DahdsrParams {
            attack_s: 0.001,
            decay_s: (self.decay_s * 0.65).max(0.03),
            sustain: 0.18,
            release_s: 0.1,
            ..Default::default()
        };
        let v = &mut self.voices[idx];
        v.active_key = Some(key_id);
        v.midi_pitch = midi_pitch;
        v.velocity = velocity.clamp(0.05, 1.0);
        v.age = self.age_counter;
        v.phases = [0.0; 4];
        v.fb_prev = 0.0;
        v.env.trigger(velocity, 0.7, &ep);
        v.mod_env.trigger(velocity, 0.7, &mp);
    }
}

impl Default for ChipFmSynth {
    fn default() -> Self {
        Self::new()
    }
}

#[inline]
fn quantize_dac(x: f64, bits: f64) -> f64 {
    if bits >= 15.5 {
        return x;
    }
    let levels = 2.0f64.powf(bits.clamp(5.0, 16.0) - 1.0);
    (x * levels).round() / levels
}

impl UniversalSynth for ChipFmSynth {
    fn manifest(&self) -> InstrumentManifest {
        InstrumentManifest {
            id: "chip_fm".into(),
            display_name: "Chip-FM 4-Op Console & Ring-Mod".into(),
            category: "retro_chip".into(),
            max_polyphony: CHIP_VOICES as u8,
            controls: vec![
                c(
                    "mode",
                    "Engine (0=4-Op FM, 1=Ring-Mod Chip)",
                    "chip",
                    f64::from(self.mode),
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "algorithm",
                    "FM Algorithm (0-3)",
                    "fm",
                    f64::from(self.algorithm),
                    0.0,
                    3.0,
                    "",
                ),
                c(
                    "op2_ratio",
                    "OP2 Ratio",
                    "fm",
                    self.op2_ratio,
                    0.5,
                    12.0,
                    "x",
                ),
                c(
                    "op3_ratio",
                    "OP3 Ratio",
                    "fm",
                    self.op3_ratio,
                    0.5,
                    12.0,
                    "x",
                ),
                c(
                    "op4_ratio",
                    "OP4 Ratio",
                    "fm",
                    self.op4_ratio,
                    0.5,
                    12.0,
                    "x",
                ),
                c(
                    "mod_depth",
                    "FM Mod Depth",
                    "fm",
                    self.mod_depth,
                    0.0,
                    1.5,
                    "",
                ),
                c(
                    "feedback",
                    "OP4 Feedback",
                    "fm",
                    self.feedback,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "pulse_width",
                    "Pulse Duty",
                    "chip",
                    self.pulse_width,
                    0.08,
                    0.92,
                    "",
                ),
                c(
                    "ring_mod",
                    "Ring-Mod Blend",
                    "chip",
                    self.ring_mod,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "dac_bits",
                    "Hardware DAC Bit Depth",
                    "chip",
                    self.dac_bits,
                    6.0,
                    16.0,
                    "bit",
                ),
                c(
                    "cutoff_hz",
                    "12dB SVF Cutoff",
                    "filter",
                    self.cutoff_hz,
                    120.0,
                    14_000.0,
                    "Hz",
                ),
                c(
                    "resonance",
                    "SVF Resonance",
                    "filter",
                    self.resonance,
                    0.0,
                    0.9,
                    "",
                ),
                c("decay_s", "Decay", "env", self.decay_s, 0.02, 1.5, "s"),
                c("sustain", "Sustain", "env", self.sustain, 0.0, 1.0, ""),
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
                    id: "chip_mode".into(),
                    label: "Active Chip Engine Mode".into(),
                    unit: "idx".into(),
                    channels: 1,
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

    fn note_on(&mut self, note: u8, velocity: f32, _seed: u64) {
        self.trigger_voice(note, f64::from(note), velocity);
    }

    fn note_on_microtonal(&mut self, key_id: u8, midi_pitch: f64, velocity: f32, _seed: u64) {
        self.trigger_voice(key_id, midi_pitch, velocity);
    }

    fn note_off(&mut self, note: u8) {
        for v in &mut self.voices {
            if v.active_key == Some(note) {
                v.env.release();
                v.mod_env.release();
                v.active_key = None;
            }
        }
    }

    fn set_param(&mut self, param_id: &str, value: &ControlValue) -> bool {
        let Some(v) = value.as_f64() else {
            return false;
        };
        match param_id {
            "mode" => self.mode = (v.round() as i32).clamp(0, 1),
            "algorithm" => self.algorithm = (v.round() as i32).clamp(0, 3),
            "op2_ratio" => self.op2_ratio = v.clamp(0.5, 12.0),
            "op3_ratio" => self.op3_ratio = v.clamp(0.5, 12.0),
            "op4_ratio" => self.op4_ratio = v.clamp(0.5, 12.0),
            "mod_depth" => self.mod_depth = v.clamp(0.0, 1.5),
            "feedback" => self.feedback = v.clamp(0.0, 1.0),
            "pulse_width" => self.pulse_width = v.clamp(0.08, 0.92),
            "ring_mod" => self.ring_mod = v.clamp(0.0, 1.0),
            "dac_bits" => self.dac_bits = v.clamp(6.0, 16.0),
            "cutoff_hz" => self.cutoff_hz = v.clamp(120.0, 14_000.0),
            "resonance" => self.resonance = v.clamp(0.0, 0.9),
            "decay_s" => self.decay_s = v.clamp(0.02, 1.5),
            "sustain" => self.sustain = v.clamp(0.0, 1.0),
            "output_gain" => self.output_gain = v.clamp(0.0, 2.0),
            _ => return false,
        }
        true
    }

    fn process_block(&mut self, sample_rate: u32, out_l: &mut [f32], out_r: &mut [f32]) {
        let sr = f64::from(sample_rate.max(8_000));
        let dt = 1.0 / sr;
        let ep = DahdsrParams {
            attack_s: 0.002,
            decay_s: self.decay_s,
            sustain: self.sustain,
            release_s: 0.14,
            ..Default::default()
        };
        let mp = DahdsrParams {
            attack_s: 0.001,
            decay_s: (self.decay_s * 0.65).max(0.03),
            sustain: 0.18,
            release_s: 0.1,
            ..Default::default()
        };
        let g_svf = (PI * self.cutoff_hz.clamp(80.0, sr * 0.42) / sr).tan();
        let k_svf = 2.0 - self.resonance * 1.82;
        let a1 = 1.0 / (1.0 + g_svf * (g_svf + k_svf));
        let a2 = g_svf * a1;
        let a3 = g_svf * a2;

        let frames = out_l.len().min(out_r.len());
        for i in 0..frames {
            let mut sum_l = 0.0f64;
            let mut sum_r = 0.0f64;
            for (vi, v) in self.voices.iter_mut().enumerate() {
                if !v.env.is_active() {
                    continue;
                }
                let e = v.env.tick(&ep, sr);
                let me = v.mod_env.tick(&mp, sr);
                let f0 = midi_note_to_hz(v.midi_pitch);
                let ratios = [1.0, self.op2_ratio, self.op3_ratio, self.op4_ratio];
                for (k, &r) in ratios.iter().enumerate() {
                    v.phases[k] = (v.phases[k] + (f0 * r).min(sr * 0.45) * dt).fract();
                }

                let raw = if self.mode == 0 {
                    // 4-Operator Quantized Console FM!
                    let m = self.mod_depth * (0.25 + 0.75 * me) * 3.8;
                    let op4 = (v.phases[3] * TAU + v.fb_prev * self.feedback * 2.8).sin();
                    v.fb_prev = 0.5 * (v.fb_prev + op4);
                    match self.algorithm {
                        1 => {
                            let op3 = (v.phases[2] * TAU + op4 * m).sin();
                            let op2 = (v.phases[1] * TAU).sin();
                            (v.phases[0] * TAU + (op2 + op3) * m * 0.6).sin()
                        }
                        2 => {
                            let op3 = (v.phases[2] * TAU + op4 * m).sin();
                            let op2 = (v.phases[1] * TAU).sin();
                            let op1 = (v.phases[0] * TAU + op2 * m).sin();
                            0.55 * (op1 + op3)
                        }
                        3 => {
                            let op3 = (v.phases[2] * TAU).sin();
                            let op2 = (v.phases[1] * TAU).sin();
                            let op1 = (v.phases[0] * TAU + op4 * m).sin();
                            0.42 * (op1 + op2 + op3)
                        }
                        _ => {
                            // Classic 4->3->2->1 FM bass/lead stack!
                            let op3 = (v.phases[2] * TAU + op4 * m * 0.85).sin();
                            let op2 = (v.phases[1] * TAU + op3 * m * 0.85).sin();
                            (v.phases[0] * TAU + op2 * m).sin()
                        }
                    }
                } else {
                    // Classic 8-bit Pulse + Saw + Triangle Ring-Mod!
                    let pulse = if v.phases[0] < self.pulse_width {
                        1.0
                    } else {
                        -1.0
                    };
                    let saw = 2.0 * v.phases[0] - 1.0;
                    let tri2 = 1.0 - 4.0 * (v.phases[1] - 0.5).abs();
                    let base = 0.55 * pulse + 0.45 * saw;
                    base * (1.0 - self.ring_mod) + (base * tri2) * self.ring_mod
                };

                let q_sig = quantize_dac(raw * e * f64::from(v.velocity), self.dac_bits);
                // Smooth 12 dB SVF lowpass tames retro aliasing nicely
                let v3 = q_sig - v.svf_ic2;
                let v1 = a1 * v.svf_ic1 + a2 * v3;
                let v2 = v.svf_ic2 + a2 * v.svf_ic1 + a3 * v3;
                v.svf_ic1 = (2.0 * v1 - v.svf_ic1).clamp(-4.0, 4.0);
                v.svf_ic2 = (2.0 * v2 - v.svf_ic2).clamp(-4.0, 4.0);

                let pan = ((vi as f64 / (CHIP_VOICES - 1) as f64) - 0.5) * 0.42;
                sum_l += v2 * (1.0 - pan * 0.5);
                sum_r += v2 * (1.0 + pan * 0.5);
            }
            let l = self
                .dc_l
                .process((sum_l * self.output_gain * 0.72).tanh(), sr);
            let r = self
                .dc_r
                .process((sum_r * self.output_gain * 0.72).tanh(), sr);
            out_l[i] += l as f32;
            out_r[i] += r as f32;
        }
    }

    fn read_probe(&self, probe_id: &str) -> Option<Vec<f32>> {
        match probe_id {
            "chip_mode" => Some(vec![self.mode as f32]),
            "voice_env" => {
                let pk = self
                    .voices
                    .iter()
                    .map(|v| v.env.level() as f32)
                    .fold(0.0f32, f32::max);
                Some(vec![pk])
            }
            _ => None,
        }
    }

    fn reset(&mut self) {
        self.age_counter = 0;
        self.dc_l.reset();
        self.dc_r.reset();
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
