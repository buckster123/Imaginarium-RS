//! Polyphonic 48 kHz WAV sampler (`SamplerSynth`), multi-slice drum kit (`SlicedKit`),
//! and lightweight Phase 1 built-in deterministic oscillator/percussion synth (`BasicSynth`),
//! all implementing `UniversalSynth` with zero heap allocations inside `process_block()`.

use std::path::Path;

use anyhow::Context;

use crate::rng::SeededRng;
use crate::synth::{ControlSpec, ControlValue, InstrumentManifest, ProbeSpec, UniversalSynth};
use crate::types::{Adsr, BasicSynthWaveform, SamplerMode, SlicePad, CANONICAL_SAMPLE_RATE};

const MAX_VOICES: usize = 32;

/// Decoded stereo 48 kHz float sample held in memory for zero-alloc voice playback.
#[derive(Debug, Clone)]
pub struct LoadedSample {
    pub left: Vec<f32>,
    pub right: Vec<f32>,
    pub source_sample_rate: u32,
    pub source_channels: u16,
}

impl LoadedSample {
    pub fn len_frames(&self) -> usize {
        self.left.len()
    }

    pub fn is_empty(&self) -> bool {
        self.left.is_empty()
    }

    pub fn duration_s(&self) -> f64 {
        self.left.len() as f64 / f64::from(CANONICAL_SAMPLE_RATE)
    }
}

/// Load a WAV file via `hound`, normalize to stereo `f32`, and resample cleanly to `48_000 Hz`
/// using 4-point Catmull-Rom cubic interpolation if `spec.sample_rate != 48_000`.
pub fn load_wav_48k(path: &Path) -> anyhow::Result<LoadedSample> {
    let reader = hound::WavReader::open(path)
        .with_context(|| format!("open WAV sample {}", path.display()))?;
    let spec = reader.spec();
    let ch = spec.channels.max(1) as usize;
    let src_sr = spec.sample_rate.max(1);

    let interleaved: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => reader
            .into_samples::<f32>()
            .collect::<Result<Vec<f32>, _>>()
            .context("decode float WAV samples")?,
        hound::SampleFormat::Int => {
            let max_val = ((1i64 << (spec.bits_per_sample.clamp(8, 32) - 1)) - 1) as f32;
            reader
                .into_samples::<i32>()
                .map(|r| r.map(|s| (s as f32 / max_val).clamp(-1.0, 1.0)))
                .collect::<Result<Vec<f32>, _>>()
                .context("decode int WAV samples")?
        }
    };

    let frames = interleaved.len() / ch;
    let mut raw_l = Vec::with_capacity(frames);
    let mut raw_r = Vec::with_capacity(frames);
    for f in 0..frames {
        let base = f * ch;
        let l = interleaved[base];
        let r = if ch >= 2 { interleaved[base + 1] } else { l };
        raw_l.push(if l.is_finite() { l } else { 0.0 });
        raw_r.push(if r.is_finite() { r } else { 0.0 });
    }

    let (left, right) = if src_sr == CANONICAL_SAMPLE_RATE || raw_l.len() < 2 {
        (raw_l, raw_r)
    } else {
        (
            resample_cubic(&raw_l, src_sr, CANONICAL_SAMPLE_RATE),
            resample_cubic(&raw_r, src_sr, CANONICAL_SAMPLE_RATE),
        )
    };

    Ok(LoadedSample {
        left,
        right,
        source_sample_rate: src_sr,
        source_channels: spec.channels,
    })
}

/// 4-point Catmull-Rom cubic interpolation at fractional sample index `pos`.
#[inline]
fn sample_cubic(buf: &[f32], pos: f64) -> f32 {
    if buf.is_empty() {
        return 0.0;
    }
    let last = buf.len() - 1;
    let i1 = (pos.floor().max(0.0) as usize).min(last);
    let t = (pos - i1 as f64).clamp(0.0, 1.0) as f32;
    let i0 = i1.saturating_sub(1);
    let i2 = (i1 + 1).min(last);
    let i3 = (i1 + 2).min(last);
    let y0 = buf[i0];
    let y1 = buf[i1];
    let y2 = buf[i2];
    let y3 = buf[i3];
    let a0 = -0.5 * y0 + 1.5 * y1 - 1.5 * y2 + 0.5 * y3;
    let a1 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
    let a2 = -0.5 * y0 + 0.5 * y2;
    let a3 = y1;
    ((a0 * t + a1) * t + a2) * t + a3
}

fn resample_cubic(src: &[f32], from_sr: u32, to_sr: u32) -> Vec<f32> {
    let ratio = f64::from(from_sr) / f64::from(to_sr);
    let out_len = ((src.len() as f64) / ratio).round().max(1.0) as usize;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        out.push(sample_cubic(src, i as f64 * ratio));
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EnvStage {
    Idle,
    Attack,
    Decay,
    Sustain,
    Release,
}

#[derive(Debug, Clone, Copy)]
struct EnvState {
    stage: EnvStage,
    level: f32,
}

impl EnvState {
    const fn new() -> Self {
        Self {
            stage: EnvStage::Idle,
            level: 0.0,
        }
    }

    fn trigger(&mut self) {
        self.stage = EnvStage::Attack;
        self.level = 0.0;
    }

    fn release(&mut self) {
        if self.stage != EnvStage::Idle {
            self.stage = EnvStage::Release;
        }
    }

    #[inline]
    fn tick(&mut self, adsr: &Adsr, sr: f32) -> f32 {
        match self.stage {
            EnvStage::Idle => 0.0,
            EnvStage::Attack => {
                let inc = 1.0 / (adsr.attack_s.max(0.0005) * sr);
                self.level += inc;
                if self.level >= 1.0 {
                    self.level = 1.0;
                    self.stage = EnvStage::Decay;
                }
                self.level
            }
            EnvStage::Decay => {
                let dec = (1.0 - adsr.sustain.clamp(0.0, 1.0)) / (adsr.decay_s.max(0.001) * sr);
                self.level -= dec;
                if self.level <= adsr.sustain {
                    self.level = adsr.sustain.clamp(0.0, 1.0);
                    self.stage = EnvStage::Sustain;
                }
                self.level
            }
            EnvStage::Sustain => self.level,
            EnvStage::Release => {
                let rel = self.level.max(0.05) / (adsr.release_s.max(0.001) * sr);
                self.level -= rel;
                if self.level <= 1e-4 {
                    self.level = 0.0;
                    self.stage = EnvStage::Idle;
                }
                self.level
            }
        }
    }

    fn is_active(&self) -> bool {
        self.stage != EnvStage::Idle
    }
}

// ---------------------------------------------------------------------------
// Polyphonic WAV Sampler & SlicedKit (implements UniversalSynth)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
struct SamplerVoice {
    active: bool,
    note: u8,
    velocity: f32,
    pos: f64,
    rate: f64,
    start: usize,
    end: usize,
    reverse: bool,
    gain: f32,
    pan: f32,
    choke_group: Option<u8>,
    loop_enabled: bool,
    loop_start: usize,
    loop_end: usize,
    cutoff_hz: f32,
    slice_attack_s: f32,
    slice_decay_s: f32,
    elapsed_samples: usize,
    lp_l1: f32,
    lp_l2: f32,
    lp_r1: f32,
    lp_r2: f32,
    env: EnvState,
    age: u64,
}

impl SamplerVoice {
    const fn empty() -> Self {
        Self {
            active: false,
            note: 0,
            velocity: 0.0,
            pos: 0.0,
            rate: 1.0,
            start: 0,
            end: 0,
            reverse: false,
            gain: 1.0,
            pan: 0.0,
            choke_group: None,
            loop_enabled: false,
            loop_start: 0,
            loop_end: 0,
            cutoff_hz: 0.0,
            slice_attack_s: 0.0,
            slice_decay_s: 0.0,
            elapsed_samples: 0,
            lp_l1: 0.0,
            lp_l2: 0.0,
            lp_r1: 0.0,
            lp_r2: 0.0,
            env: EnvState::new(),
            age: 0,
        }
    }
}

pub struct SamplerSynth {
    sample: LoadedSample,
    root_note: u8,
    mode: SamplerMode,
    slices: Option<Vec<SlicePad>>,
    adsr: Adsr,
    voices: [SamplerVoice; MAX_VOICES],
    age_counter: u64,
    last_env_peak: f32,
}

impl SamplerSynth {
    pub fn new_chromatic(
        sample: LoadedSample,
        root_note: u8,
        mode: SamplerMode,
        adsr: Adsr,
    ) -> Self {
        Self {
            sample,
            root_note,
            mode,
            slices: None,
            adsr,
            voices: [SamplerVoice::empty(); MAX_VOICES],
            age_counter: 0,
            last_env_peak: 0.0,
        }
    }

    pub fn new_sliced_kit(sample: LoadedSample, slices: Vec<SlicePad>) -> Self {
        Self {
            sample,
            root_note: 60,
            mode: SamplerMode::OneShot,
            slices: Some(slices),
            adsr: Adsr {
                attack_s: 0.001,
                decay_s: 0.05,
                sustain: 1.0,
                release_s: 0.03,
            },
            voices: [SamplerVoice::empty(); MAX_VOICES],
            age_counter: 0,
            last_env_peak: 0.0,
        }
    }

    fn alloc_voice_slot(&mut self) -> usize {
        if let Some(idx) = self.voices.iter().position(|v| !v.active) {
            return idx;
        }
        // Steal oldest active voice cleanly (zero allocations)
        self.voices
            .iter()
            .enumerate()
            .min_by_key(|(_, v)| v.age)
            .map(|(i, _)| i)
            .unwrap_or(0)
    }
}

impl UniversalSynth for SamplerSynth {
    fn manifest(&self) -> InstrumentManifest {
        InstrumentManifest {
            id: if self.slices.is_some() {
                "sliced_kit".into()
            } else {
                "sampler".into()
            },
            display_name: if self.slices.is_some() {
                "Audio Forge Sliced Kit".into()
            } else {
                "Audio Forge Chromatic Sampler".into()
            },
            category: "sampler".into(),
            max_polyphony: MAX_VOICES as u8,
            controls: vec![
                ControlSpec {
                    id: "attack_s".into(),
                    label: "Attack".into(),
                    group: "Envelope".into(),
                    default: ControlValue::Float {
                        value: f64::from(self.adsr.attack_s),
                    },
                    min: Some(0.0005),
                    max: Some(5.0),
                    unit: Some("s".into()),
                    variants: vec![],
                },
                ControlSpec {
                    id: "decay_s".into(),
                    label: "Decay".into(),
                    group: "Envelope".into(),
                    default: ControlValue::Float {
                        value: f64::from(self.adsr.decay_s),
                    },
                    min: Some(0.001),
                    max: Some(5.0),
                    unit: Some("s".into()),
                    variants: vec![],
                },
                ControlSpec {
                    id: "sustain".into(),
                    label: "Sustain".into(),
                    group: "Envelope".into(),
                    default: ControlValue::Float {
                        value: f64::from(self.adsr.sustain),
                    },
                    min: Some(0.0),
                    max: Some(1.0),
                    unit: None,
                    variants: vec![],
                },
                ControlSpec {
                    id: "release_s".into(),
                    label: "Release".into(),
                    group: "Envelope".into(),
                    default: ControlValue::Float {
                        value: f64::from(self.adsr.release_s),
                    },
                    min: Some(0.001),
                    max: Some(10.0),
                    unit: Some("s".into()),
                    variants: vec![],
                },
            ],
            macros: vec![],
            probes: vec![ProbeSpec {
                id: "voice_env".into(),
                label: "Active Voice Envelope".into(),
                unit: "norm".into(),
                channels: 1,
            }],
        }
    }

    fn note_on(&mut self, note: u8, velocity: f32, _seed: u64) {
        if self.sample.is_empty() {
            return;
        }
        let total = self.sample.len_frames();
        self.age_counter = self.age_counter.wrapping_add(1);
        let age = self.age_counter;

        if let Some(slices) = &self.slices {
            if slices.is_empty() {
                return;
            }
            let pad = slices[(note as usize) % slices.len()].clone();
            if let Some(cg) = pad.choke_group {
                for v in &mut self.voices {
                    if v.active && v.choke_group == Some(cg) {
                        v.env.release();
                    }
                }
            }
            let start = pad.start_frame.min(total.saturating_sub(1));
            let end = pad.end_frame.min(total).max(start + 1);
            let slot = self.alloc_voice_slot();
            let mut env = EnvState::new();
            env.trigger();
            self.voices[slot] = SamplerVoice {
                active: true,
                note,
                velocity: velocity.clamp(0.0, 1.0),
                pos: if pad.reverse {
                    (end - 1) as f64
                } else {
                    start as f64
                },
                rate: 2.0_f64.powf(f64::from(pad.pitch_st) / 12.0),
                start,
                end,
                reverse: pad.reverse,
                gain: db_to_lin(pad.gain_db),
                pan: pad.pan.clamp(-1.0, 1.0),
                choke_group: pad.choke_group,
                loop_enabled: false,
                loop_start: start,
                loop_end: end,
                cutoff_hz: pad.cutoff_hz,
                slice_attack_s: pad.attack_s.max(0.0),
                slice_decay_s: pad.decay_s.max(0.0),
                elapsed_samples: 0,
                lp_l1: 0.0,
                lp_l2: 0.0,
                lp_r1: 0.0,
                lp_r2: 0.0,
                env,
                age,
            };
        } else {
            let slot = self.alloc_voice_slot();
            let semi = f64::from(note as i32 - self.root_note as i32);
            let rate = 2.0_f64.powf(semi / 12.0);
            let (loop_enabled, loop_start, loop_end) = match self.mode {
                SamplerMode::OneShot => (false, 0, total),
                SamplerMode::SustainedLoop {
                    loop_start_frame,
                    loop_end_frame,
                } => {
                    let ls = loop_start_frame.min(total.saturating_sub(2));
                    let le = if loop_end_frame > ls + 1 {
                        loop_end_frame.min(total)
                    } else {
                        total
                    };
                    (le > ls + 1, ls, le)
                }
            };
            let mut env = EnvState::new();
            env.trigger();
            self.voices[slot] = SamplerVoice {
                active: true,
                note,
                velocity: velocity.clamp(0.0, 1.0),
                pos: 0.0,
                rate,
                start: 0,
                end: total,
                reverse: false,
                gain: 1.0,
                pan: 0.0,
                choke_group: None,
                loop_enabled,
                loop_start,
                loop_end,
                cutoff_hz: 0.0,
                slice_attack_s: 0.0,
                slice_decay_s: 0.0,
                elapsed_samples: 0,
                lp_l1: 0.0,
                lp_l2: 0.0,
                lp_r1: 0.0,
                lp_r2: 0.0,
                env,
                age,
            };
        }
    }

    fn note_off(&mut self, note: u8) {
        // One-shot drum hits ring through naturally; sustained loops release cleanly on note_off.
        if matches!(self.mode, SamplerMode::SustainedLoop { .. }) {
            for v in &mut self.voices {
                if v.active && v.note == note {
                    v.env.release();
                }
            }
        }
    }

    fn set_param(&mut self, param_id: &str, value: &ControlValue) -> bool {
        let Some(v) = value.as_f64() else {
            return false;
        };
        match param_id {
            "attack_s" => self.adsr.attack_s = (v as f32).clamp(0.0005, 5.0),
            "decay_s" => self.adsr.decay_s = (v as f32).clamp(0.001, 5.0),
            "sustain" => self.adsr.sustain = (v as f32).clamp(0.0, 1.0),
            "release_s" => self.adsr.release_s = (v as f32).clamp(0.001, 10.0),
            _ => return false,
        }
        true
    }

    fn process_block(&mut self, sample_rate: u32, out_l: &mut [f32], out_r: &mut [f32]) {
        let n = out_l.len().min(out_r.len());
        let sr = sample_rate.max(1) as f32;
        let sr_scale = f64::from(CANONICAL_SAMPLE_RATE) / f64::from(sample_rate.max(1));
        let mut block_peak = 0.0f32;

        for i in 0..n {
            let mut sum_l = 0.0f32;
            let mut sum_r = 0.0f32;
            for v in &mut self.voices {
                if !v.active {
                    continue;
                }
                let env_val = v.env.tick(&self.adsr, sr);
                if !v.env.is_active() {
                    v.active = false;
                    continue;
                }
                let mut sl = sample_cubic(&self.sample.left, v.pos);
                let mut sr_s = sample_cubic(&self.sample.right, v.pos);
                // Optional per-slice 2-pole warm low-pass filter
                if v.cutoff_hz >= 40.0 && v.cutoff_hz < sr * 0.45 {
                    let a = (1.0 - (-std::f32::consts::TAU * v.cutoff_hz / sr).exp())
                        .clamp(0.005, 0.99);
                    v.lp_l1 += a * (sl - v.lp_l1);
                    v.lp_l2 += a * (v.lp_l1 - v.lp_l2);
                    v.lp_r1 += a * (sr_s - v.lp_r1);
                    v.lp_r2 += a * (v.lp_r1 - v.lp_r2);
                    sl = v.lp_l2;
                    sr_s = v.lp_r2;
                }
                // Optional per-slice attack / decay envelope shaping
                let mut slice_env = 1.0f32;
                let t_s = v.elapsed_samples as f32 / sr;
                if v.slice_attack_s > 0.0002 && t_s < v.slice_attack_s {
                    slice_env *= (t_s / v.slice_attack_s).clamp(0.0, 1.0);
                }
                if v.slice_decay_s > 0.002 {
                    let dec = (-t_s / v.slice_decay_s).exp();
                    slice_env *= dec;
                    if dec < 1e-4 {
                        v.active = false;
                    }
                }
                v.elapsed_samples = v.elapsed_samples.saturating_add(1);
                let amp = env_val * slice_env * v.velocity * v.gain;
                let (pl, pr) = equal_power_pan(v.pan);
                sum_l += sl * amp * pl;
                sum_r += sr_s * amp * pr;
                block_peak = block_peak.max(env_val * v.velocity);

                let step = v.rate * sr_scale;
                if v.reverse {
                    v.pos -= step;
                    if v.pos < v.start as f64 {
                        v.active = false;
                    }
                } else {
                    v.pos += step;
                    if v.loop_enabled && v.env.stage != EnvStage::Release {
                        let loop_len = (v.loop_end - v.loop_start) as f64;
                        if v.pos >= v.loop_end as f64 && loop_len > 1.0 {
                            v.pos =
                                v.loop_start as f64 + ((v.pos - v.loop_start as f64) % loop_len);
                        }
                    } else if v.pos >= (v.end as f64) - 1.0 {
                        v.active = false;
                    }
                }
            }
            out_l[i] += sum_l;
            out_r[i] += sum_r;
        }
        self.last_env_peak = block_peak;
    }

    fn read_probe(&self, probe_id: &str) -> Option<Vec<f32>> {
        if probe_id == "voice_env" {
            Some(vec![self.last_env_peak])
        } else {
            None
        }
    }

    fn reset(&mut self) {
        self.voices = [SamplerVoice::empty(); MAX_VOICES];
        self.age_counter = 0;
        self.last_env_peak = 0.0;
    }
}

// ---------------------------------------------------------------------------
// Phase 1 Built-In Deterministic BasicSynth (Zero External Samples Needed!)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
struct BasicVoice {
    active: bool,
    note: u8,
    velocity: f32,
    freq_hz: f32,
    phase: f32,
    elapsed_s: f32,
    lp_state: f32,
    hp_prev_in: f32,
    hp_state: f32,
    rng: SeededRng,
    env: EnvState,
    age: u64,
}

impl BasicVoice {
    const fn empty() -> Self {
        Self {
            active: false,
            note: 0,
            velocity: 0.0,
            freq_hz: 110.0,
            phase: 0.0,
            elapsed_s: 0.0,
            lp_state: 0.0,
            hp_prev_in: 0.0,
            hp_state: 0.0,
            rng: SeededRng::new(1),
            env: EnvState::new(),
            age: 0,
        }
    }
}

pub struct BasicSynth {
    waveform: BasicSynthWaveform,
    adsr: Adsr,
    cutoff: f32,
    voices: [BasicVoice; MAX_VOICES],
    age_counter: u64,
    last_env_peak: f32,
}

impl BasicSynth {
    pub fn new(waveform: BasicSynthWaveform, adsr: Adsr, cutoff: f32) -> Self {
        Self {
            waveform,
            adsr,
            cutoff: cutoff.clamp(0.0, 1.0),
            voices: [BasicVoice::empty(); MAX_VOICES],
            age_counter: 0,
            last_env_peak: 0.0,
        }
    }

    fn alloc_voice_slot(&mut self) -> usize {
        if let Some(idx) = self.voices.iter().position(|v| !v.active) {
            return idx;
        }
        self.voices
            .iter()
            .enumerate()
            .min_by_key(|(_, v)| v.age)
            .map(|(i, _)| i)
            .unwrap_or(0)
    }
}

impl UniversalSynth for BasicSynth {
    fn manifest(&self) -> InstrumentManifest {
        InstrumentManifest {
            id: "basic_synth".into(),
            display_name: "Audio Forge Phase-1 Basic Synth".into(),
            category: "synth".into(),
            max_polyphony: MAX_VOICES as u8,
            controls: vec![
                ControlSpec {
                    id: "cutoff".into(),
                    label: "Filter Cutoff".into(),
                    group: "Filter".into(),
                    default: ControlValue::Float {
                        value: f64::from(self.cutoff),
                    },
                    min: Some(0.0),
                    max: Some(1.0),
                    unit: Some("norm".into()),
                    variants: vec![],
                },
                ControlSpec {
                    id: "attack_s".into(),
                    label: "Attack".into(),
                    group: "Envelope".into(),
                    default: ControlValue::Float {
                        value: f64::from(self.adsr.attack_s),
                    },
                    min: Some(0.0005),
                    max: Some(5.0),
                    unit: Some("s".into()),
                    variants: vec![],
                },
                ControlSpec {
                    id: "decay_s".into(),
                    label: "Decay".into(),
                    group: "Envelope".into(),
                    default: ControlValue::Float {
                        value: f64::from(self.adsr.decay_s),
                    },
                    min: Some(0.001),
                    max: Some(5.0),
                    unit: Some("s".into()),
                    variants: vec![],
                },
                ControlSpec {
                    id: "sustain".into(),
                    label: "Sustain".into(),
                    group: "Envelope".into(),
                    default: ControlValue::Float {
                        value: f64::from(self.adsr.sustain),
                    },
                    min: Some(0.0),
                    max: Some(1.0),
                    unit: None,
                    variants: vec![],
                },
                ControlSpec {
                    id: "release_s".into(),
                    label: "Release".into(),
                    group: "Envelope".into(),
                    default: ControlValue::Float {
                        value: f64::from(self.adsr.release_s),
                    },
                    min: Some(0.001),
                    max: Some(10.0),
                    unit: Some("s".into()),
                    variants: vec![],
                },
            ],
            macros: vec![],
            probes: vec![ProbeSpec {
                id: "voice_env".into(),
                label: "Active Voice Envelope".into(),
                unit: "norm".into(),
                channels: 1,
            }],
        }
    }

    fn note_on(&mut self, note: u8, velocity: f32, seed: u64) {
        let slot = self.alloc_voice_slot();
        self.age_counter = self.age_counter.wrapping_add(1);
        let mut env = EnvState::new();
        env.trigger();
        self.voices[slot] = BasicVoice {
            active: true,
            note,
            velocity: velocity.clamp(0.0, 1.0),
            freq_hz: midi_to_hz(note),
            phase: 0.0,
            elapsed_s: 0.0,
            lp_state: 0.0,
            hp_prev_in: 0.0,
            hp_state: 0.0,
            rng: SeededRng::new(seed),
            env,
            age: self.age_counter,
        };
    }

    fn note_off(&mut self, note: u8) {
        for v in &mut self.voices {
            if v.active && v.note == note {
                v.env.release();
            }
        }
    }

    fn set_param(&mut self, param_id: &str, value: &ControlValue) -> bool {
        let Some(v) = value.as_f64() else {
            return false;
        };
        match param_id {
            "cutoff" => self.cutoff = (v as f32).clamp(0.0, 1.0),
            "attack_s" => self.adsr.attack_s = (v as f32).clamp(0.0005, 5.0),
            "decay_s" => self.adsr.decay_s = (v as f32).clamp(0.001, 5.0),
            "sustain" => self.adsr.sustain = (v as f32).clamp(0.0, 1.0),
            "release_s" => self.adsr.release_s = (v as f32).clamp(0.001, 10.0),
            _ => return false,
        }
        true
    }

    fn process_block(&mut self, sample_rate: u32, out_l: &mut [f32], out_r: &mut [f32]) {
        let n = out_l.len().min(out_r.len());
        let sr = sample_rate.max(1) as f32;
        let dt = 1.0 / sr;
        let fc = 120.0 * (16_000.0_f32 / 120.0).powf(self.cutoff);
        let lp_alpha = (std::f32::consts::TAU * fc * dt / (std::f32::consts::TAU * fc * dt + 1.0))
            .clamp(0.001, 0.99);
        let mut block_peak = 0.0f32;

        for i in 0..n {
            let mut sum = 0.0f32;
            for v in &mut self.voices {
                if !v.active {
                    continue;
                }
                let raw = match self.waveform {
                    BasicSynthWaveform::SubSine => {
                        let env_val = v.env.tick(&self.adsr, sr);
                        if !v.env.is_active() {
                            v.active = false;
                            continue;
                        }
                        v.phase = (v.phase + v.freq_hz * dt) % 1.0;
                        let s = (v.phase * std::f32::consts::TAU).sin();
                        block_peak = block_peak.max(env_val * v.velocity);
                        s * env_val * v.velocity * 0.55
                    }
                    BasicSynthWaveform::WarmSaw => {
                        let env_val = v.env.tick(&self.adsr, sr);
                        if !v.env.is_active() {
                            v.active = false;
                            continue;
                        }
                        v.phase = (v.phase + v.freq_hz * dt) % 1.0;
                        let saw = 2.0 * v.phase - 1.0;
                        v.lp_state += lp_alpha * (saw - v.lp_state);
                        block_peak = block_peak.max(env_val * v.velocity);
                        v.lp_state * env_val * v.velocity * 0.42
                    }
                    BasicSynthWaveform::PulseSquare => {
                        let env_val = v.env.tick(&self.adsr, sr);
                        if !v.env.is_active() {
                            v.active = false;
                            continue;
                        }
                        v.phase = (v.phase + v.freq_hz * dt) % 1.0;
                        let sq = if v.phase < 0.5 { 1.0 } else { -1.0 };
                        v.lp_state += lp_alpha * (sq - v.lp_state);
                        block_peak = block_peak.max(env_val * v.velocity);
                        v.lp_state * env_val * v.velocity * 0.38
                    }
                    BasicSynthWaveform::KickDrum => {
                        let amp = (-v.elapsed_s * 7.5).exp();
                        if amp < 1e-4 {
                            v.active = false;
                            continue;
                        }
                        let pitch = 48.0 + 135.0 * (-v.elapsed_s * 34.0).exp();
                        v.phase = (v.phase + pitch * dt) % 1.0;
                        let click = (-v.elapsed_s * 140.0).exp() * 0.35;
                        let body = (v.phase * std::f32::consts::TAU).sin();
                        block_peak = block_peak.max(amp * v.velocity);
                        (body + click).tanh() * amp * v.velocity * 0.85
                    }
                    BasicSynthWaveform::SnareNoise => {
                        let body_amp = (-v.elapsed_s * 22.0).exp();
                        let noise_amp = (-v.elapsed_s * 13.0).exp();
                        if noise_amp < 1e-4 {
                            v.active = false;
                            continue;
                        }
                        v.phase = (v.phase + 185.0 * dt) % 1.0;
                        let body = (v.phase * std::f32::consts::TAU).sin() * body_amp * 0.45;
                        let noise = v.rng.next_bipolar() * noise_amp * 0.65;
                        v.lp_state += lp_alpha * (noise - v.lp_state);
                        block_peak = block_peak.max(noise_amp * v.velocity);
                        (body + v.lp_state) * v.velocity * 0.72
                    }
                    BasicSynthWaveform::ClosedHat => {
                        let amp = (-v.elapsed_s * 42.0).exp();
                        if amp < 1e-4 {
                            v.active = false;
                            continue;
                        }
                        let noise = v.rng.next_bipolar();
                        // Simple 1-pole high-pass (~7 kHz) for crisp hi-hat shimmer
                        let hp = 0.88 * (v.hp_state + noise - v.hp_prev_in);
                        v.hp_prev_in = noise;
                        v.hp_state = hp;
                        block_peak = block_peak.max(amp * v.velocity);
                        hp * amp * v.velocity * 0.45
                    }
                };
                v.elapsed_s += dt;
                sum += raw;
            }
            out_l[i] += sum;
            out_r[i] += sum;
        }
        self.last_env_peak = block_peak;
    }

    fn read_probe(&self, probe_id: &str) -> Option<Vec<f32>> {
        if probe_id == "voice_env" {
            Some(vec![self.last_env_peak])
        } else {
            None
        }
    }

    fn reset(&mut self) {
        self.voices = [BasicVoice::empty(); MAX_VOICES];
        self.age_counter = 0;
        self.last_env_peak = 0.0;
    }
}

#[inline]
pub fn midi_to_hz(note: u8) -> f32 {
    440.0 * 2.0_f32.powf((f32::from(note) - 69.0) / 12.0)
}

#[inline]
pub fn db_to_lin(db: f32) -> f32 {
    if db <= -95.0 {
        0.0
    } else {
        10.0_f32.powf(db / 20.0)
    }
}

#[inline]
pub fn equal_power_pan(pan: f32) -> (f32, f32) {
    let p = (pan.clamp(-1.0, 1.0) + 1.0) * 0.25 * std::f32::consts::PI;
    (p.cos(), p.sin())
}
