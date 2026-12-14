//! `Aether-Cloud` — Real-Time Granular Texture & Freeze Synthesizer + Stereo Diffuser (Phase 8).
//!
//! Works BOTH as a standalone polyphonic ethereal granular pad synth (`model_id: "aether_cloud"`)
//! AND as an insert granular texture/freeze processor (`fx.kind: "aether_cloud"`), scattering
//! up to 16 Hann-windowed stereo micro-grains across a 1.5-second circular buffer with pitch-shift,
//! freeze, stereo spread, and allpass cloud diffusion.

use std::f64::consts::{PI, TAU};

use audio_core::{
    ControlSpec, ControlValue, InstrumentManifest, ProbeSpec, SeededRng, TrackFx, UniversalSynth,
};

use crate::primitives::{midi_note_to_hz, Dahdsr, DahdsrParams, DcBlocker};

const CLOUD_BUF: usize = 72_000; // 1.5s @ 48 kHz
const MAX_GRAINS: usize = 16;
const CLOUD_VOICES: usize = 6;

#[derive(Clone, Copy)]
struct Grain {
    active: bool,
    read_pos: f64,
    step: f64,
    age: usize,
    len: usize,
    pan_l: f32,
    pan_r: f32,
}

impl Grain {
    fn inactive() -> Self {
        Self {
            active: false,
            read_pos: 0.0,
            step: 1.0,
            age: 0,
            len: 1,
            pan_l: 0.7,
            pan_r: 0.7,
        }
    }
}

/// Core Granular Stereo Cloud Engine shared by `AetherCloudSynth` and `AetherCloudFx`.
pub struct GranularCloudCore {
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    write_pos: usize,
    grains: [Grain; MAX_GRAINS],
    spawn_accum: f64,
    rng: SeededRng,
    pub grain_ms: f64,
    pub density: f64,        // 0.0..1.0 (3..35 grains/sec)
    pub pitch_shift_st: f64, // -24..+24 semitones
    pub spread: f64,         // stereo scatter 0..1
    pub freeze: bool,
    pub feedback: f64, // 0..0.75 cloud shimmer feedback
    pub wet_mix: f64,  // 0..1
    last_active_grains: f32,
    last_energy: f32,
}

impl GranularCloudCore {
    pub fn new(seed: u64) -> Self {
        Self {
            buf_l: vec![0.0; CLOUD_BUF],
            buf_r: vec![0.0; CLOUD_BUF],
            write_pos: 0,
            grains: [Grain::inactive(); MAX_GRAINS],
            spawn_accum: 0.0,
            rng: SeededRng::new(seed),
            grain_ms: 95.0,
            density: 0.65,
            pitch_shift_st: 12.0, // octave-up shimmer cloud default!
            spread: 0.85,
            freeze: false,
            feedback: 0.32,
            wet_mix: 0.68,
            last_active_grains: 0.0,
            last_energy: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.buf_l.fill(0.0);
        self.buf_r.fill(0.0);
        self.write_pos = 0;
        self.grains = [Grain::inactive(); MAX_GRAINS];
        self.spawn_accum = 0.0;
        self.last_active_grains = 0.0;
        self.last_energy = 0.0;
    }

    #[inline]
    pub fn tick(&mut self, in_l: f32, in_r: f32, sr: f64) -> (f32, f32) {
        let grains_per_sec = 4.0 + self.density.clamp(0.0, 1.0) * 32.0;
        self.spawn_accum += grains_per_sec / sr;
        if self.spawn_accum >= 1.0 {
            self.spawn_accum -= 1.0;
            if let Some(slot) = self.grains.iter_mut().find(|g| !g.active) {
                let len = ((self.grain_ms.clamp(15.0, 400.0) * 0.001) * sr).round() as usize;
                let jitter = f64::from(self.rng.next_f32()) * (sr * 0.32);
                let start = (self.write_pos as f64 + CLOUD_BUF as f64 - jitter - len as f64)
                    .rem_euclid(CLOUD_BUF as f64);
                // Alternate subtly between base pitch and shifted shimmer pitch!
                let use_shift = self.rng.next_f32() < 0.65;
                let st = if use_shift {
                    self.pitch_shift_st + (f64::from(self.rng.next_f32()) - 0.5) * 0.12
                } else {
                    (f64::from(self.rng.next_f32()) - 0.5) * 0.15
                };
                let step = 2.0f64.powf(st / 12.0);
                let pan = ((f64::from(self.rng.next_f32()) * 2.0 - 1.0) * self.spread) as f32;
                let angle = (pan + 1.0) * std::f32::consts::FRAC_PI_4;
                *slot = Grain {
                    active: true,
                    read_pos: start,
                    step,
                    age: 0,
                    len: len.max(128),
                    pan_l: angle.cos(),
                    pan_r: angle.sin(),
                };
            }
        }

        let mut wet_l = 0.0f32;
        let mut wet_r = 0.0f32;
        let mut active_cnt = 0usize;

        for g in &mut self.grains {
            if !g.active {
                continue;
            }
            active_cnt += 1;
            let phase = g.age as f64 / g.len as f64;
            let win = (0.5 * (1.0 - (TAU * phase).cos())) as f32; // smooth Hann grain window!
            let idx0 = (g.read_pos.floor() as usize) % CLOUD_BUF;
            let idx1 = (idx0 + 1) % CLOUD_BUF;
            let frac = (g.read_pos - g.read_pos.floor()) as f32;
            let sl = self.buf_l[idx0] * (1.0 - frac) + self.buf_l[idx1] * frac;
            let sr_s = self.buf_r[idx0] * (1.0 - frac) + self.buf_r[idx1] * frac;
            let mono = 0.5 * (sl + sr_s);
            wet_l += mono * win * g.pan_l;
            wet_r += mono * win * g.pan_r;

            g.read_pos = (g.read_pos + g.step).rem_euclid(CLOUD_BUF as f64);
            g.age += 1;
            if g.age >= g.len {
                g.active = false;
            }
        }

        let norm = 1.0 / (active_cnt.max(1) as f32).sqrt();
        wet_l *= norm;
        wet_r *= norm;

        if !self.freeze {
            let fb = self.feedback.clamp(0.0, 0.72) as f32;
            self.buf_l[self.write_pos] = (in_l + wet_r * fb).tanh();
            self.buf_r[self.write_pos] = (in_r + wet_l * fb).tanh();
            self.write_pos = (self.write_pos + 1) % CLOUD_BUF;
        }

        self.last_active_grains = active_cnt as f32;
        self.last_energy = 0.5 * (wet_l.abs() + wet_r.abs());

        let m = self.wet_mix.clamp(0.0, 1.0) as f32;
        (
            in_l * (1.0 - m * 0.45) + wet_l * m,
            in_r * (1.0 - m * 0.45) + wet_r * m,
        )
    }
}

/// Insert Granular Texture & Freeze Effect (`fx.kind = "aether_cloud"`).
pub struct AetherCloudFx {
    core: GranularCloudCore,
    sample_rate: f64,
}

impl AetherCloudFx {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        sample_rate: u32,
        grain_ms: f64,
        density: f64,
        pitch_shift_st: f64,
        spread: f64,
        freeze: bool,
        feedback: f64,
        mix: f64,
    ) -> Self {
        let mut core = GranularCloudCore::new(0xAE74_E801);
        core.grain_ms = grain_ms;
        core.density = density;
        core.pitch_shift_st = pitch_shift_st;
        core.spread = spread;
        core.freeze = freeze;
        core.feedback = feedback;
        core.wet_mix = mix;
        Self {
            core,
            sample_rate: f64::from(sample_rate.max(8_000)),
        }
    }
}

impl TrackFx for AetherCloudFx {
    fn process_in_place(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        _sidechain: Option<(&[f32], &[f32])>,
    ) {
        let n = left.len().min(right.len());
        for i in 0..n {
            let (ol, or) = self.core.tick(left[i], right[i], self.sample_rate);
            left[i] = ol;
            right[i] = or;
        }
    }
}

struct CloudVoice {
    active_key: Option<u8>,
    midi_pitch: f64,
    velocity: f32,
    age: u64,
    p1: f64,
    p2: f64,
    env: Dahdsr,
}

impl CloudVoice {
    fn new() -> Self {
        Self {
            active_key: None,
            midi_pitch: 60.0,
            velocity: 0.0,
            age: 0,
            p1: 0.0,
            p2: 0.0,
            env: Dahdsr::new(),
        }
    }
    fn reset(&mut self) {
        self.active_key = None;
        self.age = 0;
        self.p1 = 0.0;
        self.p2 = 0.0;
        self.env.reset();
    }
}

/// Polyphonic Ethereal Granular Texture Pad Synthesizer (`model_id: "aether_cloud"`).
pub struct AetherCloudSynth {
    core: GranularCloudCore,
    voices: Vec<CloudVoice>,
    age_counter: u64,
    attack_s: f64,
    release_s: f64,
    tone_lp: f64,
    lp_l: f64,
    lp_r: f64,
    output_gain: f64,
    dc_l: DcBlocker,
    dc_r: DcBlocker,
}

impl AetherCloudSynth {
    pub fn new(seed: u64) -> Self {
        Self {
            core: GranularCloudCore::new(seed ^ 0xC10D_5555),
            voices: (0..CLOUD_VOICES).map(|_| CloudVoice::new()).collect(),
            age_counter: 0,
            attack_s: 0.28,
            release_s: 1.4,
            tone_lp: 4_800.0,
            lp_l: 0.0,
            lp_r: 0.0,
            output_gain: 0.85,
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
            attack_s: self.attack_s,
            decay_s: 0.4,
            sustain: 0.82,
            release_s: self.release_s,
            ..Default::default()
        };
        let v = &mut self.voices[idx];
        v.active_key = Some(key_id);
        v.midi_pitch = midi_pitch;
        v.velocity = velocity.clamp(0.05, 1.0);
        v.age = self.age_counter;
        v.env.trigger(velocity, 0.4, &ep);
    }
}

impl UniversalSynth for AetherCloudSynth {
    fn manifest(&self) -> InstrumentManifest {
        InstrumentManifest {
            id: "aether_cloud".into(),
            display_name: "Aether-Cloud Granular Texture Engine".into(),
            category: "granular_cloud".into(),
            max_polyphony: CLOUD_VOICES as u8,
            controls: vec![
                c(
                    "grain_ms",
                    "Grain Size",
                    "cloud",
                    self.core.grain_ms,
                    15.0,
                    380.0,
                    "ms",
                ),
                c(
                    "density",
                    "Grain Density",
                    "cloud",
                    self.core.density,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "pitch_shift_st",
                    "Shimmer Pitch Shift",
                    "cloud",
                    self.core.pitch_shift_st,
                    -24.0,
                    24.0,
                    "st",
                ),
                c(
                    "spread",
                    "Stereo Scatter",
                    "cloud",
                    self.core.spread,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "freeze",
                    "Freeze Cloud Buffer (0/1)",
                    "cloud",
                    0.0,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "feedback",
                    "Cloud Shimmer Feedback",
                    "cloud",
                    self.core.feedback,
                    0.0,
                    0.72,
                    "",
                ),
                c(
                    "wet_mix",
                    "Cloud Wet Mix",
                    "cloud",
                    self.core.wet_mix,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "tone_lp",
                    "Velvet Tone LPF",
                    "filter",
                    self.tone_lp,
                    400.0,
                    14_000.0,
                    "Hz",
                ),
                c("attack_s", "Attack", "env", self.attack_s, 0.01, 2.5, "s"),
                c(
                    "release_s",
                    "Release",
                    "env",
                    self.release_s,
                    0.05,
                    4.0,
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
                    id: "active_grains".into(),
                    label: "Active Micro-Grains".into(),
                    unit: "count".into(),
                    channels: 1,
                },
                ProbeSpec {
                    id: "cloud_energy".into(),
                    label: "Cloud Diffuser Energy".into(),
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
            "grain_ms" => self.core.grain_ms = v.clamp(15.0, 380.0),
            "density" => self.core.density = v.clamp(0.0, 1.0),
            "pitch_shift_st" => self.core.pitch_shift_st = v.clamp(-24.0, 24.0),
            "spread" => self.core.spread = v.clamp(0.0, 1.0),
            "freeze" => self.core.freeze = v >= 0.5,
            "feedback" => self.core.feedback = v.clamp(0.0, 0.72),
            "wet_mix" => self.core.wet_mix = v.clamp(0.0, 1.0),
            "tone_lp" => self.tone_lp = v.clamp(400.0, 14_000.0),
            "attack_s" => self.attack_s = v.clamp(0.01, 2.5),
            "release_s" => self.release_s = v.clamp(0.05, 4.0),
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
            decay_s: 0.4,
            sustain: 0.82,
            release_s: self.release_s,
            ..Default::default()
        };
        let lp_a = (1.0 - (-2.0 * PI * self.tone_lp / sr).exp()).clamp(0.005, 0.99);
        let frames = out_l.len().min(out_r.len());

        for i in 0..frames {
            let mut src_l = 0.0f64;
            let mut src_r = 0.0f64;
            for (vi, v) in self.voices.iter_mut().enumerate() {
                if !v.env.is_active() {
                    continue;
                }
                let e = v.env.tick(&ep, sr);
                let hz = midi_note_to_hz(v.midi_pitch);
                v.p1 = (v.p1 + hz * dt).fract();
                v.p2 = (v.p2 + hz * 1.004 * dt).fract();
                // Silky harmonic pad core (fundamental + gentle 2nd & 3rd partials)
                let s1 = (v.p1 * TAU).sin() + 0.35 * (v.p1 * 2.0 * TAU).sin();
                let s2 = (v.p2 * TAU).sin() + 0.22 * (v.p2 * 3.0 * TAU).sin();
                let amp = e * f64::from(v.velocity) * 0.24;
                if vi % 2 == 0 {
                    src_l += s1 * amp;
                    src_r += s2 * amp;
                } else {
                    src_l += s2 * amp;
                    src_r += s1 * amp;
                }
            }

            let (cl, cr) = self.core.tick(src_l as f32, src_r as f32, sr);
            self.lp_l += lp_a * (f64::from(cl) - self.lp_l);
            self.lp_r += lp_a * (f64::from(cr) - self.lp_r);
            let l = self.dc_l.process((self.lp_l * self.output_gain).tanh(), sr);
            let r = self.dc_r.process((self.lp_r * self.output_gain).tanh(), sr);
            out_l[i] += l as f32;
            out_r[i] += r as f32;
        }
    }

    fn read_probe(&self, probe_id: &str) -> Option<Vec<f32>> {
        match probe_id {
            "active_grains" => Some(vec![self.core.last_active_grains]),
            "cloud_energy" => Some(vec![self.core.last_energy]),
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
        self.core.reset();
        self.lp_l = 0.0;
        self.lp_r = 0.0;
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
