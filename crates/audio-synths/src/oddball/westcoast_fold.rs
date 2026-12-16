//! `WestCoast-Fold` — Complex Dual-Oscillator + Linear TZFM + Smooth Wavefolder +
//! Pure-Rust WDF Optical Vactrol Low-Pass Gate (`WdfOpticalVactrol`, Phase 8).
//!
//! Delivers liquid wooden bongo plucks, organic rubbery bass, and singing metallic harmonics
//! without traditional subtractive harshness.

use std::f64::consts::{FRAC_PI_2, TAU};

use audio_core::{ControlSpec, ControlValue, InstrumentManifest, ProbeSpec, UniversalSynth};

use crate::primitives::{
    midi_note_to_hz, Adaa1Fold, Adaa1Tanh, AnalogDrift, Dahdsr, DahdsrParams, DcBlocker,
    OversampleQuality, Oversampler2x, VactrolMode, WdfDiodeClipper, WdfOpticalVactrol,
};

const WC_VOICES: usize = 4;

struct WestCoastVoice {
    active_key: Option<u8>,
    midi_pitch: f64,
    velocity: f32,
    age: u64,
    car_phase: f64,
    mod_phase: f64,
    env: Dahdsr,
    vactrol: WdfOpticalVactrol,
    wdf_stage: WdfDiodeClipper,
    os_fold: Oversampler2x,
    fold_adaa1: Adaa1Fold,
    fold_adaa2: Adaa1Fold,
    drift: AnalogDrift,
    seed: u64,
}

impl WestCoastVoice {
    fn new(seed: u64) -> Self {
        Self {
            active_key: None,
            midi_pitch: 60.0,
            velocity: 0.0,
            age: 0,
            car_phase: 0.0,
            mod_phase: 0.0,
            env: Dahdsr::new(),
            vactrol: WdfOpticalVactrol::new(),
            wdf_stage: WdfDiodeClipper::default(),
            os_fold: Oversampler2x::new(),
            fold_adaa1: Adaa1Fold::new(),
            fold_adaa2: Adaa1Fold::new(),
            drift: AnalogDrift::new(seed),
            seed,
        }
    }

    fn reset(&mut self) {
        self.active_key = None;
        self.age = 0;
        self.car_phase = 0.0;
        self.mod_phase = 0.0;
        self.env.reset();
        self.vactrol.reset();
        self.wdf_stage.reset();
        self.os_fold.reset();
        self.fold_adaa1.reset();
        self.fold_adaa2.reset();
        self.drift.reset(self.seed);
    }
}

/// 4-Voice West-Coast Complex Oscillator + Oversampled ADAA Wavefolder + WDF Optical Vactrol LPG.
pub struct WestCoastFoldSynth {
    mod_ratio: f64,
    tzfm_index: f64,
    fold_amount: f64,
    fold_symmetry: f64,
    vactrol_damp: f64,
    vactrol_res: f64,
    vactrol_mode: VactrolMode,
    wdf_warmth: f64,
    env_to_fold: f64,
    decay_s: f64,
    analog_drift: f64,
    quality: OversampleQuality,
    output_gain: f64,
    voices: Vec<WestCoastVoice>,
    age_counter: u64,
    dc_l: DcBlocker,
    dc_r: DcBlocker,
    out_adaa_l: Adaa1Tanh,
    out_adaa_r: Adaa1Tanh,
    last_cond: f32,
    last_headroom: f32,
}

impl WestCoastFoldSynth {
    pub fn new() -> Self {
        Self {
            mod_ratio: 1.5,
            tzfm_index: 0.35,
            fold_amount: 0.55,
            fold_symmetry: 0.12,
            vactrol_damp: 0.42,
            vactrol_res: 0.25,
            vactrol_mode: VactrolMode::Both,
            wdf_warmth: 0.32,
            env_to_fold: 0.55,
            decay_s: 0.22,
            analog_drift: 0.0,
            quality: OversampleQuality::Studio,
            output_gain: 0.86,
            voices: (0..WC_VOICES)
                .map(|i| WestCoastVoice::new(0x5743_0001u64.wrapping_add((i as u64 + 1) * 7919)))
                .collect(),
            age_counter: 0,
            dc_l: DcBlocker::default(),
            dc_r: DcBlocker::default(),
            out_adaa_l: Adaa1Tanh::new(),
            out_adaa_r: Adaa1Tanh::new(),
            last_cond: 0.0,
            last_headroom: 0.0,
        }
    }

    fn trigger_voice(&mut self, key_id: u8, midi_pitch: f64, velocity: f32) {
        self.age_counter += 1;
        let idx = self
            .voices
            .iter()
            .position(|v| !v.env.is_active() && v.vactrol.conductance() < 0.005)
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
            sustain: 0.25,
            release_s: 0.18,
            ..Default::default()
        };
        let v = &mut self.voices[idx];
        v.active_key = Some(key_id);
        v.midi_pitch = midi_pitch;
        v.velocity = velocity.clamp(0.05, 1.0);
        v.age = self.age_counter;
        v.env.trigger(velocity, 0.75, &ep);
        // Strike the optical vactrol LED for iconic West-Coast wooden LPG ping!
        v.vactrol.strike(f64::from(velocity));
    }
}

impl Default for WestCoastFoldSynth {
    fn default() -> Self {
        Self::new()
    }
}

/// Smooth 2-stage ADAA trigonometric wavefolder (zero discontinuous folds + antiderivative antialiasing).
#[inline]
fn smooth_wavefold_adaa(
    x: f64,
    fold: f64,
    sym: f64,
    f1: &mut Adaa1Fold,
    f2: &mut Adaa1Fold,
) -> f64 {
    let drive = 1.0 + fold.clamp(0.0, 1.0) * 5.2;
    let biased = x * drive + sym.clamp(-0.6, 0.6) * 0.65;
    let s1 = f1.process(biased * FRAC_PI_2);
    let s2 = f2.process(s1 * (1.0 + fold * 1.45) * FRAC_PI_2);
    0.55 * s1 + 0.45 * s2
}

impl UniversalSynth for WestCoastFoldSynth {
    fn manifest(&self) -> InstrumentManifest {
        InstrumentManifest {
            id: "westcoast_fold".into(),
            display_name: "WestCoast-Fold Wavefolder + WDF LPG".into(),
            category: "west_coast".into(),
            max_polyphony: WC_VOICES as u8,
            controls: vec![
                c(
                    "mod_ratio",
                    "Modulator Ratio",
                    "osc",
                    self.mod_ratio,
                    0.25,
                    8.0,
                    "x",
                ),
                c(
                    "tzfm_index",
                    "Linear TZFM Index",
                    "osc",
                    self.tzfm_index,
                    0.0,
                    2.5,
                    "",
                ),
                c(
                    "fold_amount",
                    "Wavefolder Depth",
                    "folder",
                    self.fold_amount,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "fold_symmetry",
                    "Folder Symmetry",
                    "folder",
                    self.fold_symmetry,
                    -0.6,
                    0.6,
                    "",
                ),
                c(
                    "env_to_fold",
                    "Env → Fold Depth",
                    "folder",
                    self.env_to_fold,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "vactrol_damp",
                    "Vactrol Decay Damping",
                    "lpg",
                    self.vactrol_damp,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "vactrol_res",
                    "LPG Resonance",
                    "lpg",
                    self.vactrol_res,
                    0.0,
                    0.85,
                    "",
                ),
                c(
                    "vactrol_mode",
                    "LPG Mode (0=Both,1=LPF,2=VCA)",
                    "lpg",
                    0.0,
                    0.0,
                    2.0,
                    "",
                ),
                c(
                    "wdf_warmth",
                    "WDF Diode Warmth",
                    "wdf",
                    self.wdf_warmth,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "decay_s",
                    "Envelope Decay",
                    "env",
                    self.decay_s,
                    0.03,
                    1.5,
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
                    id: "vactrol_conductance".into(),
                    label: "CdS Vactrol Conductance".into(),
                    unit: "norm".into(),
                    channels: 1,
                },
                ProbeSpec {
                    id: "fold_headroom".into(),
                    label: "Peak Wavefolder Level".into(),
                    unit: "lin".into(),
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
                v.active_key = None;
            }
        }
    }

    fn set_param(&mut self, param_id: &str, value: &ControlValue) -> bool {
        let Some(v) = value.as_f64() else {
            return false;
        };
        match param_id {
            "mod_ratio" => self.mod_ratio = v.clamp(0.25, 8.0),
            "tzfm_index" => self.tzfm_index = v.clamp(0.0, 2.5),
            "fold_amount" => self.fold_amount = v.clamp(0.0, 1.0),
            "fold_symmetry" => self.fold_symmetry = v.clamp(-0.6, 0.6),
            "env_to_fold" => self.env_to_fold = v.clamp(0.0, 1.0),
            "vactrol_damp" => self.vactrol_damp = v.clamp(0.0, 1.0),
            "vactrol_res" => self.vactrol_res = v.clamp(0.0, 0.85),
            "vactrol_mode" => {
                self.vactrol_mode = match v.round() as i32 {
                    1 => VactrolMode::Lpf,
                    2 => VactrolMode::Vca,
                    _ => VactrolMode::Both,
                };
            }
            "wdf_warmth" => self.wdf_warmth = v.clamp(0.0, 1.0),
            "decay_s" => self.decay_s = v.clamp(0.03, 1.5),
            "analog_drift" => self.analog_drift = v.clamp(0.0, 1.0),
            "quality" => self.quality = OversampleQuality::from_param(v),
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
            sustain: 0.25,
            release_s: 0.18,
            ..Default::default()
        };
        let frames = out_l.len().min(out_r.len());
        let mut pk_cond = 0.0f32;
        let mut pk_fold = 0.0f32;

        for i in 0..frames {
            let mut sum_l = 0.0f64;
            let mut sum_r = 0.0f64;
            for (vi, v) in self.voices.iter_mut().enumerate() {
                if !v.env.is_active() && v.vactrol.conductance() < 0.002 {
                    continue;
                }
                let env_amp = v.env.tick(&ep, sr);
                let drift_mul = v.drift.tick_pitch_ratio(self.analog_drift);
                let base_hz = (midi_note_to_hz(v.midi_pitch) * drift_mul).clamp(20.0, sr * 0.4);
                let mod_hz = (base_hz * self.mod_ratio).clamp(5.0, sr * 0.42);
                v.mod_phase = (v.mod_phase + mod_hz * dt).fract();
                let mod_sig = (v.mod_phase * TAU).sin();

                // True linear Through-Zero FM (frequency can cross zero smoothly!)
                let inst_hz = base_hz * (1.0 + mod_sig * self.tzfm_index * (0.4 + 0.6 * env_amp));
                v.car_phase = (v.car_phase + inst_hz * dt).rem_euclid(1.0);
                let pure_sine = (v.car_phase * TAU).sin();

                let dyn_fold =
                    (self.fold_amount + env_amp * self.env_to_fold * 0.65).clamp(0.0, 1.0);
                let sym = self.fold_symmetry;
                let folded = match self.quality {
                    OversampleQuality::Studio => {
                        let f1 = &mut v.fold_adaa1;
                        let f2 = &mut v.fold_adaa2;
                        v.os_fold.process_sample(pure_sine, |s| {
                            smooth_wavefold_adaa(s, dyn_fold, sym, f1, f2)
                        })
                    }
                    OversampleQuality::Draft => smooth_wavefold_adaa(
                        pure_sine,
                        dyn_fold,
                        sym,
                        &mut v.fold_adaa1,
                        &mut v.fold_adaa2,
                    ),
                };
                pk_fold = pk_fold.max(folded.abs() as f32);

                // WDF diode warmth stage
                let warmed = if self.wdf_warmth > 0.01 {
                    v.wdf_stage.process(
                        folded,
                        self.wdf_warmth * 0.75,
                        self.fold_symmetry * 0.3,
                        sr,
                    )
                } else {
                    folded
                };

                // WDF Optical Vactrol Low-Pass Gate!
                let gated = v.vactrol.process(
                    warmed,
                    env_amp * f64::from(v.velocity),
                    self.vactrol_damp,
                    self.vactrol_res,
                    self.vactrol_mode,
                    sr,
                );
                pk_cond = pk_cond.max(v.vactrol.conductance());

                let pan = ((vi as f64 / (WC_VOICES - 1) as f64) - 0.5) * 0.45;
                sum_l += gated * (1.0 - pan * 0.5);
                sum_r += gated * (1.0 + pan * 0.5);
            }
            let l = self
                .dc_l
                .process(self.out_adaa_l.process(sum_l * self.output_gain * 0.78), sr);
            let r = self
                .dc_r
                .process(self.out_adaa_r.process(sum_r * self.output_gain * 0.78), sr);
            out_l[i] += l as f32;
            out_r[i] += r as f32;
        }
        self.last_cond = pk_cond;
        self.last_headroom = pk_fold;
    }

    fn read_probe(&self, probe_id: &str) -> Option<Vec<f32>> {
        match probe_id {
            "vactrol_conductance" => Some(vec![self.last_cond]),
            "fold_headroom" => Some(vec![self.last_headroom]),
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
        self.out_adaa_l.reset();
        self.out_adaa_r.reset();
        self.last_cond = 0.0;
        self.last_headroom = 0.0;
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
