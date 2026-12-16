//! `Juno-BBD` — 8-Voice Classic Poly DCO + Sub + HPF + 4-Pole OTA LPF + Dual-LFO Stereo BBD Chorus.
//!
//! Delivers instant lush wide pads, synthwave chords, and warm analog stabs out of the box.

use audio_core::{
    ControlSpec, ControlValue, InstrumentManifest, ProbeSpec, UniversalSynth, CANONICAL_SAMPLE_RATE,
};

use crate::primitives::{
    midi_note_to_hz, Adaa1Tanh, AnalogDrift, AudioRateLfo, Dahdsr, DahdsrParams, LfoWave, MorphVco,
    NoiseGen, OversampleQuality, Oversampler2x, ZdfLadder, ZdfSvf,
};

const JUNO_VOICES: usize = 8;
const BBD_BUF_LEN: usize = 2048;

#[derive(Debug, Clone)]
struct JunoVoice {
    active_note: Option<u8>,
    note: f64,
    age: u64,
    osc: MorphVco,
    noise: NoiseGen,
    lpf: ZdfLadder,
    svf: ZdfSvf,
    hpf: ZdfSvf,
    env: Dahdsr,
    drift: AnalogDrift,
}

impl JunoVoice {
    fn new(seed: u64, sr: f64) -> Self {
        Self {
            active_note: None,
            note: 60.0,
            age: 0,
            osc: MorphVco::new(seed),
            noise: NoiseGen::new(seed ^ 0xA5A5),
            lpf: ZdfLadder::new(sr),
            svf: ZdfSvf::new(sr),
            hpf: ZdfSvf::new(sr),
            env: Dahdsr::new(),
            drift: AnalogDrift::new(seed ^ 0xD41F_7001),
        }
    }

    fn reset(&mut self, seed: u64) {
        self.active_note = None;
        self.age = 0;
        self.osc.reset(seed);
        self.noise.reset(seed ^ 0xA5A5);
        self.lpf.reset();
        self.svf.reset();
        self.hpf.reset();
        self.env.reset();
        self.drift.reset(seed ^ 0xD41F_7001);
    }
}

/// Lush 8-voice polyphonic DCO + ZDF Ladder/SVF + Stereo BBD Chorus synth implementing `UniversalSynth`.
pub struct JunoBbdSynth {
    voices: Vec<JunoVoice>,
    lfo: AudioRateLfo,
    // Dual-tap stereo BBD delay lines
    bbd_l: Vec<f64>,
    bbd_r: Vec<f64>,
    bbd_pos: usize,
    bbd_phase: f64,
    // Studio 2x ADAA output saturation
    os_l: Oversampler2x,
    os_r: Oversampler2x,
    sat_l: Adaa1Tanh,
    sat_r: Adaa1Tanh,
    // Parameters
    saw_level: f64,
    pulse_level: f64,
    pulse_width: f64,
    pwm_depth: f64,
    sub_level: f64,
    noise_level: f64,
    hpf_hz: f64,
    cutoff_hz: f64,
    resonance: f64,
    /// `0` = 24 dB/oct ZDF Ladder (default), `1` = 12 dB/oct Cytomic TPT ZDF SVF
    filter_mode: u8,
    env_amt: f64,
    lfo_rate_hz: f64,
    lfo_filter_amt: f64,
    attack_s: f64,
    decay_s: f64,
    sustain: f64,
    release_s: f64,
    /// `0` = Off, `1` = Chorus I (slow lush), `2` = Chorus II (wider), `3` = I+II (fast shimmer)
    chorus_mode: u8,
    analog_drift: f64,
    quality: OversampleQuality,
    output_gain: f64,
    age_counter: u64,
    base_seed: u64,
}

impl JunoBbdSynth {
    pub fn new(seed: u64) -> Self {
        let sr = f64::from(CANONICAL_SAMPLE_RATE);
        let voices = (0..JUNO_VOICES)
            .map(|i| JunoVoice::new(seed.wrapping_add((i as u64 + 1) * 6151), sr))
            .collect();
        Self {
            voices,
            lfo: AudioRateLfo::new(seed ^ 0x3141_5926),
            bbd_l: vec![0.0; BBD_BUF_LEN],
            bbd_r: vec![0.0; BBD_BUF_LEN],
            bbd_pos: 0,
            bbd_phase: 0.0,
            os_l: Oversampler2x::new(),
            os_r: Oversampler2x::new(),
            sat_l: Adaa1Tanh::new(),
            sat_r: Adaa1Tanh::new(),
            saw_level: 0.72,
            pulse_level: 0.55,
            pulse_width: 0.5,
            pwm_depth: 0.25,
            sub_level: 0.35,
            noise_level: 0.03,
            hpf_hz: 90.0,
            cutoff_hz: 1_850.0,
            resonance: 0.22,
            filter_mode: 0,
            env_amt: 0.48,
            lfo_rate_hz: 0.85,
            lfo_filter_amt: 0.15,
            attack_s: 0.04,
            decay_s: 0.65,
            sustain: 0.72,
            release_s: 0.55,
            chorus_mode: 2,
            analog_drift: 0.0,
            quality: OversampleQuality::Studio,
            output_gain: 0.85,
            age_counter: 0,
            base_seed: seed,
        }
    }
}

impl UniversalSynth for JunoBbdSynth {
    fn manifest(&self) -> InstrumentManifest {
        InstrumentManifest {
            id: "juno_bbd".into(),
            display_name: "Poly-BBD DCO + Stereo Chorus".into(),
            category: "va_classic".into(),
            max_polyphony: JUNO_VOICES as u8,
            controls: vec![
                c(
                    "saw_level",
                    "DCO Saw Level",
                    "dco",
                    self.saw_level,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "pulse_level",
                    "DCO Pulse Level",
                    "dco",
                    self.pulse_level,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "pulse_width",
                    "Pulse Width",
                    "dco",
                    self.pulse_width,
                    0.1,
                    0.9,
                    "",
                ),
                c(
                    "pwm_depth",
                    "PWM Depth",
                    "dco",
                    self.pwm_depth,
                    0.0,
                    0.45,
                    "",
                ),
                c(
                    "sub_level",
                    "Sub Osc Level",
                    "dco",
                    self.sub_level,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "noise_level",
                    "Noise Level",
                    "dco",
                    self.noise_level,
                    0.0,
                    0.5,
                    "",
                ),
                c(
                    "hpf_hz",
                    "HPF Cutoff",
                    "filter",
                    self.hpf_hz,
                    20.0,
                    800.0,
                    "Hz",
                ),
                c(
                    "cutoff_hz",
                    "OTA LPF Cutoff",
                    "filter",
                    self.cutoff_hz,
                    80.0,
                    16000.0,
                    "Hz",
                ),
                c(
                    "resonance",
                    "Resonance",
                    "filter",
                    self.resonance,
                    0.0,
                    0.96,
                    "",
                ),
                c(
                    "env_amt",
                    "Filter Env Amt",
                    "filter",
                    self.env_amt,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "lfo_rate_hz",
                    "LFO Rate",
                    "mod",
                    self.lfo_rate_hz,
                    0.05,
                    20.0,
                    "Hz",
                ),
                c(
                    "lfo_filter_amt",
                    "LFO -> Filter",
                    "mod",
                    self.lfo_filter_amt,
                    0.0,
                    2.0,
                    "oct",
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
                    "chorus_mode",
                    "BBD Chorus Mode (0-3)",
                    "fx",
                    f64::from(self.chorus_mode),
                    0.0,
                    3.0,
                    "mode",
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
                label: "Peak Poly Envelope".into(),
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
        let v = &mut self.voices[idx];
        v.active_note = Some(key_id);
        v.note = midi_pitch;
        v.age = self.age_counter;
        v.env.trigger(velocity, 0.4, &ep);
    }

    fn note_off(&mut self, note: u8) {
        for v in &mut self.voices {
            if v.active_note == Some(note) {
                v.env.release();
                v.active_note = None;
            }
        }
    }

    fn set_param(&mut self, param_id: &str, value: &ControlValue) -> bool {
        let Some(v) = value.as_f64() else {
            return false;
        };
        match param_id {
            "saw_level" => self.saw_level = v.clamp(0.0, 1.0),
            "pulse_level" => self.pulse_level = v.clamp(0.0, 1.0),
            "pulse_width" => self.pulse_width = v.clamp(0.1, 0.9),
            "pwm_depth" => self.pwm_depth = v.clamp(0.0, 0.45),
            "sub_level" => self.sub_level = v.clamp(0.0, 1.0),
            "noise_level" => self.noise_level = v.clamp(0.0, 0.5),
            "hpf_hz" => self.hpf_hz = v.clamp(20.0, 800.0),
            "cutoff" => self.cutoff_hz = 80.0 * (200.0f64).powf(v.clamp(0.0, 1.0)),
            "cutoff_hz" => self.cutoff_hz = v.clamp(80.0, 16000.0),
            "resonance" => self.resonance = v.clamp(0.0, 0.96),
            "env_amt" => self.env_amt = v.clamp(0.0, 1.0),
            "lfo_rate_hz" => self.lfo_rate_hz = v.clamp(0.05, 20.0),
            "lfo_filter_amt" => self.lfo_filter_amt = v.clamp(0.0, 2.0),
            "attack_s" => self.attack_s = v.clamp(0.002, 4.0),
            "decay_s" => self.decay_s = v.clamp(0.01, 6.0),
            "sustain" => self.sustain = v.clamp(0.0, 1.0),
            "release_s" => self.release_s = v.clamp(0.01, 6.0),
            "chorus_mode" => self.chorus_mode = (v.round() as i64).clamp(0, 3) as u8,
            "filter_mode" => self.filter_mode = (v.round() as i64).clamp(0, 1) as u8,
            "analog_drift" => self.analog_drift = v.clamp(0.0, 1.0),
            "quality" => self.quality = OversampleQuality::from_param(v),
            "output_gain" => self.output_gain = v.clamp(0.0, 2.0),
            _ => return false,
        }
        true
    }

    fn process_block(&mut self, sample_rate: u32, out_l: &mut [f32], out_r: &mut [f32]) {
        let sr = f64::from(sample_rate.max(8_000));
        let ep = DahdsrParams {
            attack_s: self.attack_s,
            decay_s: self.decay_s,
            sustain: self.sustain,
            release_s: self.release_s,
            ..Default::default()
        };
        let (bbd_rate, bbd_depth_ms, bbd_mix) = match self.chorus_mode {
            0 => (0.0, 0.0, 0.0),
            1 => (0.51, 2.6, 0.45),
            2 => (0.86, 3.8, 0.52),
            _ => (1.95, 2.2, 0.58),
        };

        for i in 0..out_l.len().min(out_r.len()) {
            let lfo_val = self.lfo.tick(self.lfo_rate_hz, LfoWave::Triangle, 0.0, sr);
            let mut mono = 0.0f64;

            for v in &mut self.voices {
                if !v.env.is_active() {
                    continue;
                }
                let v_ep = if self.analog_drift > 1e-4 {
                    DahdsrParams {
                        decay_s: ep.decay_s * v.drift.decay_scale(self.analog_drift),
                        ..ep.clone()
                    }
                } else {
                    ep.clone()
                };
                let e = v.env.tick(&v_ep, sr);
                let hz = midi_note_to_hz(v.note) * v.drift.tick_pitch_ratio(self.analog_drift);
                let pw = (self.pulse_width + lfo_val * self.pwm_depth).clamp(0.08, 0.92);
                let (saw, sub, _) = v.osc.tick(hz, 0.0, 0.3333, 0.03, sr, None);
                let pulse = if v.osc.phase < pw { 0.5 } else { -0.5 };
                let nz = if self.noise_level > 1e-4 {
                    v.noise.tick_white() * self.noise_level
                } else {
                    0.0
                };
                let raw =
                    saw * self.saw_level + pulse * self.pulse_level + sub * self.sub_level + nz;

                // TPT ZDF 2-pole HPF (clean analog sub-cleanup)
                let hp = if self.hpf_hz > 18.0 {
                    v.hpf.set_sample_rate(sr);
                    v.hpf.set_params(self.hpf_hz, 0.0);
                    v.hpf.process_hp(raw)
                } else {
                    raw
                };

                // 4-pole ZDF Ladder OR 2-pole Cytomic TPT ZDF SVF
                let cut = (self.cutoff_hz
                    * v.drift.cutoff_scale(self.analog_drift)
                    * (2.0f64).powf(e * self.env_amt * 4.0 + lfo_val * self.lfo_filter_amt))
                .clamp(40.0, sr * 0.42);
                let filt = if self.filter_mode == 1 {
                    v.svf.set_sample_rate(sr);
                    v.svf.set_params(cut, self.resonance);
                    v.svf.process_lp(hp * 0.65)
                } else {
                    v.lpf.fs_oversampled = sr;
                    v.lpf.cutoff_hz = cut;
                    v.lpf.resonance = self.resonance;
                    v.lpf.tick(hp * 0.65)
                };
                mono += filt * e * 0.35;
            }

            // Dual opposite-phase LFO Stereo BBD Chorus
            self.bbd_l[self.bbd_pos] = mono;
            self.bbd_r[self.bbd_pos] = mono;
            let (sl, sr_out) = if bbd_mix > 0.0 {
                self.bbd_phase = (self.bbd_phase + bbd_rate / sr).fract();
                let tri = if self.bbd_phase < 0.5 {
                    4.0 * self.bbd_phase - 1.0
                } else {
                    3.0 - 4.0 * self.bbd_phase
                };
                let base_d = 0.0045 * sr;
                let depth_s = (bbd_depth_ms * 0.001) * sr;
                let dl = read_frac(&self.bbd_l, self.bbd_pos, base_d + tri * depth_s);
                let dr = read_frac(&self.bbd_r, self.bbd_pos, base_d - tri * depth_s);
                (
                    mono * (1.0 - bbd_mix * 0.4) + dl * bbd_mix,
                    mono * (1.0 - bbd_mix * 0.4) + dr * bbd_mix,
                )
            } else {
                (mono, mono)
            };
            self.bbd_pos = (self.bbd_pos + 1) % BBD_BUF_LEN;

            let (out_sample_l, out_sample_r) = match self.quality {
                OversampleQuality::Studio => {
                    let sat_l = &mut self.sat_l;
                    let sat_r = &mut self.sat_r;
                    (
                        self.os_l
                            .process_sample(sl * self.output_gain, |x| sat_l.process(x)),
                        self.os_r
                            .process_sample(sr_out * self.output_gain, |x| sat_r.process(x)),
                    )
                }
                OversampleQuality::Draft => (
                    self.sat_l.process(sl * self.output_gain),
                    self.sat_r.process(sr_out * self.output_gain),
                ),
            };
            out_l[i] += out_sample_l as f32;
            out_r[i] += out_sample_r as f32;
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
        self.bbd_l.fill(0.0);
        self.bbd_r.fill(0.0);
        self.bbd_pos = 0;
        self.bbd_phase = 0.0;
        self.os_l.reset();
        self.os_r.reset();
        self.sat_l.reset();
        self.sat_r.reset();
        self.lfo.reset(self.base_seed ^ 0x3141_5926);
        for (i, v) in self.voices.iter_mut().enumerate() {
            v.reset(self.base_seed.wrapping_add((i as u64 + 1) * 6151));
        }
    }
}

#[inline(always)]
fn read_frac(buf: &[f64], write_pos: usize, delay_samples: f64) -> f64 {
    let len = buf.len();
    let d = delay_samples.clamp(1.0, (len - 2) as f64);
    let idx_f = (write_pos as f64 + len as f64 - d) % len as f64;
    let i0 = idx_f.floor() as usize % len;
    let i1 = (i0 + 1) % len;
    let frac = idx_f - idx_f.floor();
    buf[i0] * (1.0 - frac) + buf[i1] * frac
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
