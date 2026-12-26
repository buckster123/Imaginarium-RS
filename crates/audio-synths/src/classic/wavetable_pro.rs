//! Milestone 4 Pure-Rust Bandlimited Wavetable Synthesizer (`wavetable_pro`).
//!
//! Modern electronic / dubstep / techno / DnB / pop production powerhouse:
//! - Loads standard 2048-sample multi-frame `.wav` wavetables (Serum / Vital CC0 compatible)
//!   AND ships 6 built-in procedural 64-frame banks (`"acid_morph"`, `"cyber_glass"`,
//!   `"neuro_reese"`, `"vocal_formant"`, `"metallic_bell"`, `"analog_basic"`).
//! - Precomputes **FFT bandlimited 10-octave mipmaps** (`realfft`) on construction so
//!   high-register leads have **zero Nyquist aliasing** and **zero audio-thread FFT/heap allocs**!
//! - Dual Wavetable Oscillators (`Osc A` + `Osc B`) with spectral phase warp
//!   (`0=None`, `1=PWM`, `2=Bend`, `3=HardSync`, `4=FM_B->A`, `5=Fold`),
//!   dedicated Sub Oscillator (`-1` oct), Stereo Noise, up to **8-voice equal-power stereo unison**,
//!   Cytomic TPT ZDF 2-pole SVF (LP/BP/HP), ADAA1 saturation drive,
//!   **3× Multi-Stage Envelopes (Amp, Filter, Mod)**, and **2× LFOs** + mod matrix routing.

use std::path::Path;
use std::sync::Arc;

use audio_core::{
    ControlSpec, ControlValue, InstrumentManifest, MacroSpec, ProbeSpec, SeededRng, UniversalSynth,
};
use realfft::RealFftPlanner;

use crate::primitives::{unison_voice_spread, Adaa1Tanh, AnalogDrift, ZdfSvf};

pub const WT_FRAME_LEN: usize = 2048;
const WT_MIPMAPS: usize = 10;
const MAX_WT_VOICES: usize = 8;
const MAX_UNISON: usize = 8;

/// Built-in procedural 64-frame wavetable banks available with zero external files.
pub const WAVETABLE_BANK_NAMES: &[&str] = &[
    "analog_basic",
    "acid_morph",
    "cyber_glass",
    "neuro_reese",
    "vocal_formant",
    "metallic_bell",
];

/// Precomputed FFT-bandlimited wavetable bank (`frames[frame_idx][mip_idx][sample_idx]`).
#[derive(Debug, Clone)]
pub struct WavetableBank {
    pub name: String,
    /// `frames.len()` frames, each containing `WT_MIPMAPS` bandlimited octave tables of length `WT_FRAME_LEN`.
    frames: Vec<Vec<Vec<f32>>>,
}

impl WavetableBank {
    /// Build a bandlimited 10-octave FFT-mipmapped wavetable bank from raw `WT_FRAME_LEN`-sample frames.
    pub fn from_raw_frames(name: impl Into<String>, raw_frames: &[Vec<f32>]) -> Self {
        let mut planner = RealFftPlanner::<f32>::new();
        let fwd = planner.plan_fft_forward(WT_FRAME_LEN);
        let inv = planner.plan_fft_inverse(WT_FRAME_LEN);
        let mut scratch_f = fwd.make_scratch_vec();
        let mut scratch_i = inv.make_scratch_vec();
        let mut in_buf = fwd.make_input_vec();
        let mut spec = fwd.make_output_vec();
        let mut masked_spec = fwd.make_output_vec();
        let mut out_buf = inv.make_output_vec();

        let mut frames = Vec::with_capacity(raw_frames.len().max(1));
        let fallback;
        let slice = if raw_frames.is_empty() {
            fallback = vec![vec![0.0f32; WT_FRAME_LEN]];
            &fallback[..]
        } else {
            raw_frames
        };

        for raw in slice {
            in_buf.fill(0.0);
            let copy_n = raw.len().min(WT_FRAME_LEN);
            in_buf[..copy_n].copy_from_slice(&raw[..copy_n]);
            let _ = fwd.process_with_scratch(&mut in_buf, &mut spec, &mut scratch_f);
            // Strip DC bin so wavetables never inject DC offset
            spec[0].re = 0.0;
            spec[0].im = 0.0;

            let mut mips = Vec::with_capacity(WT_MIPMAPS);
            for mip in 0..WT_MIPMAPS {
                // Mip 0: up to 512 harmonics (C0..C1); Mip 9: fundamental only (C9+)
                let max_harm = (WT_FRAME_LEN / 2) >> mip;
                masked_spec.copy_from_slice(&spec);
                for (bin, c) in masked_spec.iter_mut().enumerate() {
                    if bin > max_harm.max(1) {
                        c.re = 0.0;
                        c.im = 0.0;
                    }
                }
                let _ = inv.process_with_scratch(&mut masked_spec, &mut out_buf, &mut scratch_i);
                let scale = 1.0 / WT_FRAME_LEN as f32;
                let mut table: Vec<f32> = out_buf.iter().map(|&x| x * scale).collect();
                // Normalize mip 0 peak gently if > 1.0, preserve relative harmonic rolloff across mips
                let peak = table.iter().map(|x| x.abs()).fold(0.0f32, f32::max);
                if peak > 1.25 {
                    let g = 1.0 / peak;
                    for s in &mut table {
                        *s *= g;
                    }
                }
                mips.push(table);
            }
            frames.push(mips);
        }

        Self {
            name: name.into(),
            frames,
        }
    }

    /// Load a standard Serum/Vital-compatible `.wav` wavetable (concatenated 2048-sample frames).
    pub fn from_wav_file(path: impl AsRef<Path>) -> anyhow::Result<Self> {
        let p = path.as_ref();
        let mut reader = hound::WavReader::open(p)
            .map_err(|e| anyhow::anyhow!("open wavetable WAV '{}': {e}", p.display()))?;
        let spec = reader.spec();
        let ch = spec.channels.max(1) as usize;
        let raw_all: Vec<f32> = match spec.sample_format {
            hound::SampleFormat::Float => reader
                .samples::<f32>()
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| anyhow::anyhow!("read float wavetable WAV: {e}"))?,
            hound::SampleFormat::Int => {
                let max_v = ((1i64 << (spec.bits_per_sample.saturating_sub(1).min(31))) - 1) as f32;
                reader
                    .samples::<i32>()
                    .map(|r| r.map(|s| s as f32 / max_v.max(1.0)))
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|e| anyhow::anyhow!("read int wavetable WAV: {e}"))?
            }
        };
        let mono: Vec<f32> = raw_all.chunks(ch).map(|c| c[0]).collect();
        let num_frames = (mono.len() / WT_FRAME_LEN).clamp(1, 256);
        let mut frames = Vec::with_capacity(num_frames);
        for f in 0..num_frames {
            let start = f * WT_FRAME_LEN;
            let end = (start + WT_FRAME_LEN).min(mono.len());
            let mut frame = vec![0.0f32; WT_FRAME_LEN];
            frame[..(end - start)].copy_from_slice(&mono[start..end]);
            frames.push(frame);
        }
        let name = p
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("custom_wt")
            .to_string();
        Ok(Self::from_raw_frames(name, &frames))
    }

    /// Generate one of the 6 built-in procedural 64-frame wavetable banks.
    pub fn builtin(name: &str) -> Self {
        let n_frames = 64usize;
        let mut raw = Vec::with_capacity(n_frames);
        for fi in 0..n_frames {
            let morph = fi as f64 / (n_frames - 1) as f64;
            let mut frame = vec![0.0f32; WT_FRAME_LEN];
            for (i, slot) in frame.iter_mut().enumerate() {
                let ph = i as f64 / WT_FRAME_LEN as f64;
                let w = std::f64::consts::TAU * ph;
                let val = match name {
                    "acid_morph" => {
                        let saw = 2.0 * ph - 1.0;
                        let sq = if ph < 0.5 { 1.0 } else { -1.0 };
                        let squelch =
                            (w * (2.0 + morph * 6.0) + (w * 3.0).sin() * morph * 2.5).sin() * 0.45;
                        ((saw * (1.0 - morph) + sq * morph + squelch) * 1.4).tanh()
                    }
                    "cyber_glass" => {
                        let idx = 0.5 + morph * 5.0;
                        let mod1 = (w * 3.0).sin() * idx;
                        let mod2 = (w * 7.0).sin() * morph * 1.8;
                        (w + mod1 + mod2).sin() * 0.8 + (w * 2.0).sin() * 0.2
                    }
                    "neuro_reese" => {
                        let saw = 2.0 * ph - 1.0;
                        let fold = (saw * (1.5 + morph * 5.0)).sin();
                        let sub = w.sin() * 0.6;
                        let growl = ((w * 2.0 + (w * 5.0).sin() * morph * 3.0).sin()) * 0.4;
                        ((fold * 0.5 + sub + growl) * 1.3).tanh()
                    }
                    "vocal_formant" => {
                        // Morphs across vowel formant clusters (oo -> ah -> ee)
                        let f1 = 3.0 + morph * 4.0;
                        let f2 = 7.0 + morph * 11.0;
                        let win = (std::f64::consts::PI * ph).sin().powi(2);
                        (w.sin() * 0.45 + (w * f1).sin() * 0.35 + (w * f2).sin() * 0.25) * win
                            + w.sin() * 0.35
                    }
                    "metallic_bell" => {
                        let mut s = w.sin() * 0.5;
                        for (h, amp) in [(2.0, 0.3), (3.0, 0.25), (5.0, 0.2), (9.0, 0.15)] {
                            s += (w * h + morph * std::f64::consts::TAU * (h * 0.37)).sin()
                                * amp
                                * (0.3 + 0.7 * morph);
                        }
                        s * 0.75
                    }
                    _ => {
                        // "analog_basic": Sine -> Triangle -> Saw -> Square -> Narrow Pulse
                        if morph < 0.33 {
                            let u = morph / 0.33;
                            let tri = 1.0 - 4.0 * (ph - 0.5).abs();
                            w.sin() * (1.0 - u) + tri * u
                        } else if morph < 0.66 {
                            let u = (morph - 0.33) / 0.33;
                            let tri = 1.0 - 4.0 * (ph - 0.5).abs();
                            let saw = 2.0 * ph - 1.0;
                            tri * (1.0 - u) + saw * u
                        } else {
                            let u = (morph - 0.66) / 0.34;
                            let saw = 2.0 * ph - 1.0;
                            let duty = 0.5 - 0.32 * u;
                            let pulse = if ph < duty { 1.0 } else { -1.0 };
                            saw * (1.0 - u) + pulse * u
                        }
                    }
                };
                *slot = val as f32;
            }
            raw.push(frame);
        }
        Self::from_raw_frames(name, &raw)
    }

    pub fn num_frames(&self) -> usize {
        self.frames.len()
    }

    /// Sample table at `phase` in `[0, 1)`, continuous `frame_pos` in `[0, 1]`, and `freq_hz`
    /// selecting the exact bandlimited FFT mipmap to prevent Nyquist aliasing!
    #[inline]
    pub fn sample(&self, phase: f64, frame_pos: f64, freq_hz: f64, sample_rate: f64) -> f32 {
        let nf = self.frames.len();
        let f_scaled = frame_pos.clamp(0.0, 1.0) * (nf.saturating_sub(1)) as f64;
        let f0 = (f_scaled.floor() as usize).min(nf - 1);
        let f1 = (f0 + 1).min(nf - 1);
        let f_frac = (f_scaled - f0 as f64) as f32;

        // Compute mip level from frequency relative to Nyquist so highest harmonic <= 0.45 * sr
        let max_allowed_harm = ((0.45 * sample_rate) / freq_hz.max(20.0)).max(1.0);
        let max_mip0 = (WT_FRAME_LEN / 2) as f64;
        let mip = if max_allowed_harm >= max_mip0 {
            0usize
        } else {
            (max_mip0 / max_allowed_harm)
                .log2()
                .ceil()
                .clamp(0.0, (WT_MIPMAPS - 1) as f64) as usize
        };

        let p = phase.rem_euclid(1.0) * WT_FRAME_LEN as f64;
        let i0 = (p.floor() as usize) & (WT_FRAME_LEN - 1);
        let i1 = (i0 + 1) & (WT_FRAME_LEN - 1);
        let frac = (p - p.floor()) as f32;

        let t0 = &self.frames[f0][mip];
        let s0 = t0[i0] + (t0[i1] - t0[i0]) * frac;
        if f0 == f1 {
            s0
        } else {
            let t1 = &self.frames[f1][mip];
            let s1 = t1[i0] + (t1[i1] - t1[i0]) * frac;
            s0 + (s1 - s0) * f_frac
        }
    }
}

/// Spectral phase warp modes matching modern wavetable synths.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WarpMode {
    None = 0,
    Pwm = 1,
    Bend = 2,
    HardSync = 3,
    FmBtoA = 4,
    Fold = 5,
}

impl WarpMode {
    fn from_index(idx: i64) -> Self {
        match idx.clamp(0, 5) {
            1 => Self::Pwm,
            2 => Self::Bend,
            3 => Self::HardSync,
            4 => Self::FmBtoA,
            5 => Self::Fold,
            _ => Self::None,
        }
    }
}

#[inline]
fn apply_phase_warp(phase: f64, mode: WarpMode, amt: f64, osc_b_sample: f64) -> f64 {
    let p = phase.rem_euclid(1.0);
    let a = amt.clamp(0.0, 1.0);
    if a < 1e-4 || mode == WarpMode::None {
        return p;
    }
    match mode {
        WarpMode::None => p,
        WarpMode::Pwm => {
            let split = 0.5 - 0.42 * a;
            if p < split {
                (p / split) * 0.5
            } else {
                0.5 + ((p - split) / (1.0 - split)) * 0.5
            }
        }
        WarpMode::Bend => {
            let exp = 1.0 + a * 3.5;
            p.powf(exp)
        }
        WarpMode::HardSync => (p * (1.0 + a * 6.0)).rem_euclid(1.0),
        WarpMode::FmBtoA => (p + osc_b_sample * a * 0.45).rem_euclid(1.0),
        WarpMode::Fold => p, // Wavefolding applied post-table lookup via ADAA/sine fold
    }
}

/// 4-stage Multi-Stage Envelope Generator (MSEG: Attack -> Hold -> Decay -> Sustain -> Release).
#[derive(Debug, Clone, Copy)]
struct MsegEnv {
    stage: u8, // 0=Idle, 1=Attack, 2=Decay, 3=Sustain, 4=Release
    level: f64,
}

impl MsegEnv {
    const fn new() -> Self {
        Self {
            stage: 0,
            level: 0.0,
        }
    }

    fn trigger(&mut self) {
        self.stage = 1;
    }

    fn release(&mut self) {
        if self.stage != 0 {
            self.stage = 4;
        }
    }

    #[inline]
    fn tick(&mut self, sr: f64, attack_s: f64, decay_s: f64, sustain: f64, release_s: f64) -> f64 {
        match self.stage {
            0 => 0.0,
            1 => {
                self.level += 1.0 / (attack_s.max(0.001) * sr);
                if self.level >= 1.0 {
                    self.level = 1.0;
                    self.stage = 2;
                }
                self.level
            }
            2 => {
                let target = sustain.clamp(0.0, 1.0);
                let coeff = (-4.5 / (decay_s.max(0.002) * sr)).exp();
                self.level = target + (self.level - target) * coeff;
                if (self.level - target).abs() < 1e-4 {
                    self.level = target;
                    self.stage = 3;
                }
                self.level
            }
            3 => sustain.clamp(0.0, 1.0),
            _ => {
                let coeff = (-5.5 / (release_s.max(0.002) * sr)).exp();
                self.level *= coeff;
                if self.level < 1e-4 {
                    self.level = 0.0;
                    self.stage = 0;
                }
                self.level
            }
        }
    }

    fn is_active(&self) -> bool {
        self.stage != 0
    }
}

struct WtVoice {
    active: bool,
    note: u8,
    midi_pitch: f64,
    velocity: f64,
    phases_a: [f64; MAX_UNISON],
    phases_b: [f64; MAX_UNISON],
    phase_sub: f64,
    env_amp: MsegEnv,
    env_flt: MsegEnv,
    env_mod: MsegEnv,
    svf_l: ZdfSvf,
    svf_r: ZdfSvf,
    adaa_l: Adaa1Tanh,
    adaa_r: Adaa1Tanh,
    drift: AnalogDrift,
    age: u64,
}

impl WtVoice {
    fn new(sr: f64, seed: u64) -> Self {
        Self {
            active: false,
            note: 60,
            midi_pitch: 60.0,
            velocity: 0.0,
            phases_a: [0.0; MAX_UNISON],
            phases_b: [0.0; MAX_UNISON],
            phase_sub: 0.0,
            env_amp: MsegEnv::new(),
            env_flt: MsegEnv::new(),
            env_mod: MsegEnv::new(),
            svf_l: ZdfSvf::new(sr),
            svf_r: ZdfSvf::new(sr),
            adaa_l: Adaa1Tanh::new(),
            adaa_r: Adaa1Tanh::new(),
            drift: AnalogDrift::new(seed),
            age: 0,
        }
    }
}

/// Pure-Rust Bandlimited Dual-Oscillator Wavetable Synthesizer (`wavetable_pro`).
pub struct WavetableProSynth {
    bank_a: Arc<WavetableBank>,
    bank_b: Arc<WavetableBank>,
    voices: Vec<WtVoice>,
    age_counter: u64,
    base_seed: u64,
    rng: SeededRng,
    lfo1_phase: f64,
    lfo2_phase: f64,
    // Oscillator & Warp params
    wt_pos_a: f64,
    wt_pos_b: f64,
    osc_mix: f64,
    semi_b: f64,
    detune_b_cents: f64,
    warp_mode: WarpMode,
    warp_amt: f64,
    sub_level: f64,
    noise_level: f64,
    // Stereo Unison
    unison_voices: usize,
    unison_detune_cents: f64,
    unison_spread: f64,
    analog_drift: f64,
    // Filter & Drive
    cutoff_hz: f64,
    resonance: f64,
    filter_mode: i64, // 0=LP, 1=BP, 2=HP
    env_to_cutoff: f64,
    drive: f64,
    // 3x MSEG envelopes
    amp_attack: f64,
    amp_decay: f64,
    amp_sustain: f64,
    amp_release: f64,
    flt_attack: f64,
    flt_decay: f64,
    flt_sustain: f64,
    flt_release: f64,
    mod_attack: f64,
    mod_decay: f64,
    // 2x LFOs + Mod Matrix
    lfo1_rate_hz: f64,
    lfo1_to_wt_a: f64,
    lfo2_rate_hz: f64,
    lfo2_to_cutoff: f64,
    mod_env_to_warp: f64,
    // Probes
    last_wt_pos: f32,
    last_cutoff_norm: f32,
}

impl WavetableProSynth {
    pub fn new(bank_a_name: &str, bank_b_name: &str, seed: u64) -> Self {
        let bank_a = Arc::new(WavetableBank::builtin(bank_a_name));
        let bank_b = Arc::new(WavetableBank::builtin(bank_b_name));
        Self::with_banks(bank_a, bank_b, seed)
    }

    pub fn with_banks(bank_a: Arc<WavetableBank>, bank_b: Arc<WavetableBank>, seed: u64) -> Self {
        let sr = 48_000.0;
        let voices = (0..MAX_WT_VOICES)
            .map(|i| WtVoice::new(sr, seed.wrapping_add((i as u64 + 1) * 0x9E37_79B9)))
            .collect();
        Self {
            bank_a,
            bank_b,
            voices,
            age_counter: 0,
            base_seed: seed,
            rng: SeededRng::new(seed ^ 0x77A7_E001),
            lfo1_phase: 0.0,
            lfo2_phase: 0.0,
            wt_pos_a: 0.35,
            wt_pos_b: 0.55,
            osc_mix: 0.35,
            semi_b: 0.0,
            detune_b_cents: 7.0,
            warp_mode: WarpMode::None,
            warp_amt: 0.0,
            sub_level: 0.25,
            noise_level: 0.02,
            unison_voices: 4,
            unison_detune_cents: 16.0,
            unison_spread: 0.85,
            analog_drift: 0.15,
            cutoff_hz: 6800.0,
            resonance: 0.25,
            filter_mode: 0,
            env_to_cutoff: 0.45,
            drive: 0.2,
            amp_attack: 0.008,
            amp_decay: 0.25,
            amp_sustain: 0.72,
            amp_release: 0.22,
            flt_attack: 0.01,
            flt_decay: 0.35,
            flt_sustain: 0.25,
            flt_release: 0.20,
            mod_attack: 0.015,
            mod_decay: 0.40,
            lfo1_rate_hz: 0.75,
            lfo1_to_wt_a: 0.18,
            lfo2_rate_hz: 2.0,
            lfo2_to_cutoff: 0.0,
            mod_env_to_warp: 0.0,
            last_wt_pos: 0.35,
            last_cutoff_norm: 0.5,
        }
    }

    pub fn load_wavetable_a(&mut self, path: impl AsRef<Path>) -> anyhow::Result<()> {
        self.bank_a = Arc::new(WavetableBank::from_wav_file(path)?);
        Ok(())
    }

    fn alloc_voice(&mut self) -> usize {
        if let Some(i) = self.voices.iter().position(|v| !v.active) {
            return i;
        }
        self.voices
            .iter()
            .enumerate()
            .min_by_key(|(_, v)| v.age)
            .map(|(i, _)| i)
            .unwrap_or(0)
    }

    fn trigger_voice(&mut self, note: u8, midi_pitch: f64, velocity: f32, seed: u64) {
        self.age_counter = self.age_counter.wrapping_add(1);
        let slot = self.alloc_voice();
        let mut r = SeededRng::new(seed ^ 0xA11A_5512);
        let v = &mut self.voices[slot];
        v.active = true;
        v.note = note;
        v.midi_pitch = midi_pitch;
        v.velocity = f64::from(velocity.clamp(0.05, 1.0));
        v.phase_sub = 0.0;
        for u in 0..MAX_UNISON {
            // Deterministic phase spread for lush supersaw/unison without transient click cancellation
            v.phases_a[u] = if u == 0 { 0.0 } else { f64::from(r.next_f32()) };
            v.phases_b[u] = f64::from(r.next_f32());
        }
        v.env_amp.trigger();
        v.env_flt.trigger();
        v.env_mod.trigger();
        v.svf_l.reset();
        v.svf_r.reset();
        v.adaa_l.reset();
        v.adaa_r.reset();
        v.age = self.age_counter;
    }
}

impl UniversalSynth for WavetableProSynth {
    fn manifest(&self) -> InstrumentManifest {
        InstrumentManifest {
            id: "wavetable_pro".into(),
            display_name: "Wavetable-Pro Dual Bandlimited Synthesizer".into(),
            category: "wavetable".into(),
            max_polyphony: MAX_WT_VOICES as u8,
            controls: vec![
                ControlSpec {
                    id: "wt_pos_a".into(),
                    label: "Osc A Wavetable Pos".into(),
                    group: "Oscillators".into(),
                    default: ControlValue::Float { value: 0.35 },
                    min: Some(0.0),
                    max: Some(1.0),
                    unit: None,
                    variants: vec![],
                },
                ControlSpec {
                    id: "wt_pos_b".into(),
                    label: "Osc B Wavetable Pos".into(),
                    group: "Oscillators".into(),
                    default: ControlValue::Float { value: 0.55 },
                    min: Some(0.0),
                    max: Some(1.0),
                    unit: None,
                    variants: vec![],
                },
                ControlSpec {
                    id: "osc_mix".into(),
                    label: "Osc A/B Mix".into(),
                    group: "Oscillators".into(),
                    default: ControlValue::Float { value: 0.35 },
                    min: Some(0.0),
                    max: Some(1.0),
                    unit: None,
                    variants: vec![],
                },
                ControlSpec {
                    id: "warp_mode".into(),
                    label: "Spectral Warp Mode".into(),
                    group: "Warp".into(),
                    default: ControlValue::Int { value: 0 },
                    min: Some(0.0),
                    max: Some(5.0),
                    unit: None,
                    variants: vec![
                        "none".into(),
                        "pwm".into(),
                        "bend".into(),
                        "hard_sync".into(),
                        "fm_b_to_a".into(),
                        "fold".into(),
                    ],
                },
                ControlSpec {
                    id: "warp_amt".into(),
                    label: "Warp Amount".into(),
                    group: "Warp".into(),
                    default: ControlValue::Float { value: 0.0 },
                    min: Some(0.0),
                    max: Some(1.0),
                    unit: None,
                    variants: vec![],
                },
                ControlSpec {
                    id: "unison_voices".into(),
                    label: "Unison Voices".into(),
                    group: "Unison".into(),
                    default: ControlValue::Int { value: 4 },
                    min: Some(1.0),
                    max: Some(8.0),
                    unit: None,
                    variants: vec![],
                },
                ControlSpec {
                    id: "unison_detune".into(),
                    label: "Unison Detune".into(),
                    group: "Unison".into(),
                    default: ControlValue::Float { value: 16.0 },
                    min: Some(0.0),
                    max: Some(60.0),
                    unit: Some("cents".into()),
                    variants: vec![],
                },
                ControlSpec {
                    id: "cutoff_hz".into(),
                    label: "Filter Cutoff".into(),
                    group: "Filter".into(),
                    default: ControlValue::Float { value: 6800.0 },
                    min: Some(40.0),
                    max: Some(20_000.0),
                    unit: Some("Hz".into()),
                    variants: vec![],
                },
                ControlSpec {
                    id: "resonance".into(),
                    label: "Filter Resonance".into(),
                    group: "Filter".into(),
                    default: ControlValue::Float { value: 0.25 },
                    min: Some(0.0),
                    max: Some(0.95),
                    unit: None,
                    variants: vec![],
                },
                ControlSpec {
                    id: "drive".into(),
                    label: "ADAA Drive".into(),
                    group: "Filter".into(),
                    default: ControlValue::Float { value: 0.2 },
                    min: Some(0.0),
                    max: Some(1.0),
                    unit: None,
                    variants: vec![],
                },
            ],
            macros: vec![MacroSpec {
                id: "morph_sweep".into(),
                label: "Morph Sweep".into(),
                description: "Simultaneously sweeps wavetable position A/B and filter cutoff"
                    .into(),
                targets: vec!["wt_pos_a".into(), "wt_pos_b".into(), "cutoff_hz".into()],
            }],
            probes: vec![
                ProbeSpec {
                    id: "wt_pos".into(),
                    label: "Modulated Wavetable Position".into(),
                    unit: "norm".into(),
                    channels: 1,
                },
                ProbeSpec {
                    id: "filter_cutoff".into(),
                    label: "Modulated Filter Cutoff".into(),
                    unit: "norm".into(),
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
            if v.active && v.note == note {
                v.env_amp.release();
                v.env_flt.release();
                v.env_mod.release();
            }
        }
    }

    fn set_param(&mut self, param_id: &str, value: &ControlValue) -> bool {
        let Some(v) = value.as_f64() else {
            return false;
        };
        if !v.is_finite() {
            return false;
        }
        match param_id {
            "wt_pos_a" | "wt_pos" => self.wt_pos_a = v.clamp(0.0, 1.0),
            "wt_pos_b" => self.wt_pos_b = v.clamp(0.0, 1.0),
            "osc_mix" => self.osc_mix = v.clamp(0.0, 1.0),
            "semi_b" => self.semi_b = v.clamp(-24.0, 24.0),
            "detune_b" => self.detune_b_cents = v.clamp(-50.0, 50.0),
            "warp_mode" => self.warp_mode = WarpMode::from_index(v.round() as i64),
            "warp_amt" => self.warp_amt = v.clamp(0.0, 1.0),
            "sub_level" => self.sub_level = v.clamp(0.0, 1.0),
            "noise_level" => self.noise_level = v.clamp(0.0, 1.0),
            "unison_voices" | "unison" => self.unison_voices = (v.round() as usize).clamp(1, 8),
            "unison_detune" => self.unison_detune_cents = v.clamp(0.0, 60.0),
            "unison_spread" => self.unison_spread = v.clamp(0.0, 1.0),
            "analog_drift" => self.analog_drift = v.clamp(0.0, 1.0),
            "cutoff_hz" | "cutoff" => self.cutoff_hz = v.clamp(40.0, 20_000.0),
            "resonance" => self.resonance = v.clamp(0.0, 0.95),
            "filter_mode" => self.filter_mode = (v.round() as i64).clamp(0, 2),
            "env_to_cutoff" => self.env_to_cutoff = v.clamp(-1.0, 1.0),
            "drive" => self.drive = v.clamp(0.0, 1.0),
            "attack_s" | "amp_attack" => self.amp_attack = v.clamp(0.001, 5.0),
            "decay_s" | "amp_decay" => self.amp_decay = v.clamp(0.002, 10.0),
            "sustain" | "amp_sustain" => self.amp_sustain = v.clamp(0.0, 1.0),
            "release_s" | "amp_release" => self.amp_release = v.clamp(0.002, 10.0),
            "flt_attack" => self.flt_attack = v.clamp(0.001, 5.0),
            "flt_decay" => self.flt_decay = v.clamp(0.002, 10.0),
            "flt_sustain" => self.flt_sustain = v.clamp(0.0, 1.0),
            "flt_release" => self.flt_release = v.clamp(0.002, 10.0),
            "lfo1_rate" => self.lfo1_rate_hz = v.clamp(0.02, 30.0),
            "lfo1_to_wt_a" => self.lfo1_to_wt_a = v.clamp(-1.0, 1.0),
            "lfo2_rate" => self.lfo2_rate_hz = v.clamp(0.02, 30.0),
            "lfo2_to_cutoff" => self.lfo2_to_cutoff = v.clamp(-1.0, 1.0),
            "mod_env_to_warp" => self.mod_env_to_warp = v.clamp(-1.0, 1.0),
            _ => return false,
        }
        true
    }

    fn process_block(&mut self, sample_rate: u32, out_l: &mut [f32], out_r: &mut [f32]) {
        let n = out_l.len().min(out_r.len());
        let sr = f64::from(sample_rate.max(8_000));
        let u_cnt = self.unison_voices.clamp(1, MAX_UNISON);
        let drive_gain = 1.0 + self.drive * 4.5;

        for i in 0..n {
            // Advance 2x global LFOs
            self.lfo1_phase = (self.lfo1_phase + self.lfo1_rate_hz / sr).rem_euclid(1.0);
            self.lfo2_phase = (self.lfo2_phase + self.lfo2_rate_hz / sr).rem_euclid(1.0);
            let lfo1 = (std::f64::consts::TAU * self.lfo1_phase).sin();
            let lfo2 = (std::f64::consts::TAU * self.lfo2_phase).sin();

            let mod_wt_a = (self.wt_pos_a + lfo1 * self.lfo1_to_wt_a * 0.5).clamp(0.0, 1.0);
            self.last_wt_pos = mod_wt_a as f32;

            let mut mix_l = 0.0f64;
            let mut mix_r = 0.0f64;

            for v in &mut self.voices {
                if !v.active {
                    continue;
                }
                let amp_e = v.env_amp.tick(
                    sr,
                    self.amp_attack,
                    self.amp_decay,
                    self.amp_sustain,
                    self.amp_release,
                );
                if !v.env_amp.is_active() {
                    v.active = false;
                    continue;
                }
                let flt_e = v.env_flt.tick(
                    sr,
                    self.flt_attack,
                    self.flt_decay,
                    self.flt_sustain,
                    self.flt_release,
                );
                let mod_e = v
                    .env_mod
                    .tick(sr, self.mod_attack, self.mod_decay, 0.0, 0.1);

                let drift_mul = v.drift.tick_pitch_ratio(self.analog_drift);
                let base_freq = 440.0 * 2.0f64.powf((v.midi_pitch - 69.0) / 12.0) * drift_mul;
                let freq_b_ratio = 2.0f64.powf((self.semi_b + self.detune_b_cents / 100.0) / 12.0);
                let eff_warp = (self.warp_amt + mod_e * self.mod_env_to_warp).clamp(0.0, 1.0);

                let mut vl = 0.0f64;
                let mut vr = 0.0f64;

                for u in 0..u_cnt {
                    // `unison_voice_spread` already returns `(pitch_ratio, pan_l_norm, pan_r_norm)`.
                    let (u_ratio, pan_l, pan_r) =
                        unison_voice_spread(u, u_cnt, self.unison_detune_cents, self.unison_spread);
                    let f_a = base_freq * u_ratio;
                    let f_b = f_a * freq_b_ratio;

                    v.phases_a[u] = (v.phases_a[u] + f_a / sr).rem_euclid(1.0);
                    v.phases_b[u] = (v.phases_b[u] + f_b / sr).rem_euclid(1.0);

                    let sb = f64::from(self.bank_b.sample(v.phases_b[u], self.wt_pos_b, f_b, sr));
                    let ph_a = apply_phase_warp(v.phases_a[u], self.warp_mode, eff_warp, sb);
                    let mut sa = f64::from(self.bank_a.sample(ph_a, mod_wt_a, f_a, sr));
                    if self.warp_mode == WarpMode::Fold && eff_warp > 1e-4 {
                        sa = (sa * (1.0 + eff_warp * 3.5)).sin();
                    }

                    let osc_out = sa * (1.0 - self.osc_mix) + sb * self.osc_mix;
                    vl += osc_out * pan_l;
                    vr += osc_out * pan_r;
                }

                // Dedicated clean sub (-1 oct) + stereo air noise
                v.phase_sub = (v.phase_sub + (base_freq * 0.5) / sr).rem_euclid(1.0);
                let sub = (std::f64::consts::TAU * v.phase_sub).sin() * self.sub_level;
                let nl = (f64::from(self.rng.next_f32()) * 2.0 - 1.0) * self.noise_level;
                let nr = (f64::from(self.rng.next_f32()) * 2.0 - 1.0) * self.noise_level;
                vl += sub + nl;
                vr += sub + nr;

                // Modulated Cytomic ZDF SVF filter + ADAA1 output saturation
                let cut_oct = flt_e * self.env_to_cutoff * 4.0 + lfo2 * self.lfo2_to_cutoff * 2.0;
                let eff_cut = (self.cutoff_hz * 2.0f64.powf(cut_oct)).clamp(35.0, sr * 0.45);
                self.last_cutoff_norm = ((eff_cut / 20_000.0).clamp(0.0, 1.0)) as f32;

                v.svf_l.set_sample_rate(sr);
                v.svf_r.set_sample_rate(sr);
                v.svf_l.set_params(eff_cut, self.resonance);
                v.svf_r.set_params(eff_cut, self.resonance);
                let fl = v.svf_l.process_all(vl);
                let fr = v.svf_r.process_all(vr);
                let (mut yl, mut yr) = match self.filter_mode {
                    1 => (fl.band, fr.band),
                    2 => (fl.high, fr.high),
                    _ => (fl.low, fr.low),
                };

                if self.drive > 1e-4 {
                    yl = v.adaa_l.process(yl * drive_gain) / drive_gain.sqrt();
                    yr = v.adaa_r.process(yr * drive_gain) / drive_gain.sqrt();
                }

                let gain = amp_e * v.velocity * 0.42;
                mix_l += yl * gain;
                mix_r += yr * gain;
            }

            out_l[i] += if mix_l.is_finite() { mix_l as f32 } else { 0.0 };
            out_r[i] += if mix_r.is_finite() { mix_r as f32 } else { 0.0 };
        }
    }

    fn read_probe(&self, probe_id: &str) -> Option<Vec<f32>> {
        match probe_id {
            "wt_pos" => Some(vec![self.last_wt_pos]),
            "filter_cutoff" => Some(vec![self.last_cutoff_norm]),
            _ => None,
        }
    }

    fn reset(&mut self) {
        self.age_counter = 0;
        self.rng = SeededRng::new(self.base_seed ^ 0x77A7_E001);
        for (i, v) in self.voices.iter_mut().enumerate() {
            v.active = false;
            v.env_amp = MsegEnv::new();
            v.env_flt = MsegEnv::new();
            v.env_mod = MsegEnv::new();
            v.svf_l.reset();
            v.svf_r.reset();
            v.adaa_l.reset();
            v.adaa_r.reset();
            v.drift = AnalogDrift::new(self.base_seed.wrapping_add((i as u64 + 1) * 0x9E37_79B9));
        }
        self.lfo1_phase = 0.0;
        self.lfo2_phase = 0.0;
    }
}
