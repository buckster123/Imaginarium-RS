//! Flagship `Forge-37` — Subsequent-class 4-stage nonlinear Virtual Analog synthesizer.
//!
//! Signal chain per voice (nonlinear core at 4x oversampling = 192 kHz):
//!   [Osc 1 (Tri->Saw->Sqr->Pulse) + Sub (-1 Oct) + Osc 2 (Hard Sync + Beat Hz) + White/Pink Noise]
//!     -> [Stage 1: High-Headroom Asymmetric Mixer Drive]
//!     -> [Stage 2: Post-Filter Feedback Loop (12 Hz DC blocker + tanh clamp)]
//!     -> [Stage 3: 4-Pole ZDF Nonlinear Transistor Ladder (6/12/18/24 dB multipole)]
//!     -> [Stage 4: Extended ADAA Asymmetric Multidrive]
//!     -> [Analog VCA + Soft Limiter]
//!
//! Supports Mono (Low/High/Last), Duo 2-Note Paraphonic, and Poly 4/8 modes,
//! Dual Looping DAHDSR envelopes, Dual Audio-Rate LFO Mod Buses (0.01 Hz - 1 kHz),
//! 30 starter presets, smooth preset morphing, and real-time diagnostic probes.

use std::collections::BTreeMap;

use audio_core::{
    ControlSpec, ControlValue, InstrumentManifest, MacroSpec, ProbeSpec, UniversalSynth,
    CANONICAL_SAMPLE_RATE,
};
use serde::{Deserialize, Serialize};

use crate::classic::forge37_presets::get_forge37_preset;
use crate::primitives::{
    midi_note_to_hz, AdaaMultidrive, AudioRateLfo, Dahdsr, DahdsrParams, DcBlocker, Glide,
    GlideMode, LfoWave, MorphVco, NoiseGen, NoteStack, Oversampler4x, VoiceMode, ZdfLadder,
};

const MAX_POLY_VOICES: usize = 8;

/// Complete serializable parameter state of `Forge-37` (also powers presets & morphing).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Forge37Params {
    pub voice_mode: VoiceMode,
    // Oscillators
    pub osc1_shape: f64, // 0.0 Tri -> 0.33 Saw -> 0.66 Sqr -> 1.0 Narrow Pulse
    pub osc1_level: f64, // 0.0..1.0
    pub osc2_shape: f64, // 0.0..1.0
    pub osc2_level: f64, // 0.0..1.0
    pub osc2_detune_st: f64, // -24.0..+24.0 semitones
    pub osc2_beat_hz: f64, // -15.0..+15.0 linear Hz detune
    pub hard_sync: bool,
    pub sub_level: f64,   // 0.0..1.0
    pub noise_level: f64, // 0.0..1.0
    pub noise_pink: bool,
    pub kb_reset: bool,
    pub analog_drift: f64, // 0.0..1.0
    // 4-Stage Nonlinear Gain & Ladder Filter
    pub mixer_drive: f64, // 0.0..1.0 (0.5 clean headroom -> 1.0 asymmetric drive)
    pub feedback: f64,    // 0.0..1.0
    pub cutoff_hz: f64,   // 20.0..18_000.0 Hz
    pub resonance: f64,   // 0.0..1.05
    pub slope_poles: u8,  // 1=6dB, 2=12dB, 3=18dB, 4=24dB
    pub kb_track: f64,    // 0.0..2.0 (1.0 = exact 100% 1V/oct chromatic tracking!)
    pub bass_comp: f64,   // 0.0..0.5
    pub filter_env_amt: f64, // -1.0..+1.0 (maps up to ±6 octaves)
    pub multidrive: f64,  // 0.0..1.0
    // Filter DAHDSR
    pub f_delay_s: f64,
    pub f_attack_s: f64,
    pub f_hold_s: f64,
    pub f_decay_s: f64,
    pub f_sustain: f64,
    pub f_release_s: f64,
    pub f_loop: bool,
    pub f_vel_amt: f64,
    // Amp DAHDSR
    pub a_delay_s: f64,
    pub a_attack_s: f64,
    pub a_hold_s: f64,
    pub a_decay_s: f64,
    pub a_sustain: f64,
    pub a_release_s: f64,
    pub a_loop: bool,
    pub a_vel_amt: f64,
    // Dual Audio-Rate Mod Buses (0.01 Hz .. 1000 Hz)
    pub lfo1_rate_hz: f64,
    pub lfo1_wave: LfoWave,
    pub lfo1_pitch_amt: f64,  // semitones (0.0..12.0)
    pub lfo1_filter_amt: f64, // octaves (-4.0..+4.0)
    pub lfo2_rate_hz: f64,
    pub lfo2_wave: LfoWave,
    pub lfo2_filter_amt: f64, // octaves (-4.0..+4.0)
    pub lfo2_shape_amt: f64,  // 0.0..0.5
    // Glide & Output
    pub glide_time_s: f64,
    pub glide_mode: GlideMode,
    pub glide_legato_only: bool,
    pub output_gain: f64, // 0.0..2.0
}

impl Default for Forge37Params {
    fn default() -> Self {
        Self {
            voice_mode: VoiceMode::MonoLast,
            osc1_shape: 0.33,
            osc1_level: 0.72,
            osc2_shape: 0.38,
            osc2_level: 0.55,
            osc2_detune_st: 0.0,
            osc2_beat_hz: 0.45,
            hard_sync: false,
            sub_level: 0.35,
            noise_level: 0.0,
            noise_pink: true,
            kb_reset: true,
            analog_drift: 0.12,
            mixer_drive: 0.48,
            feedback: 0.12,
            cutoff_hz: 1_200.0,
            resonance: 0.25,
            slope_poles: 4,
            kb_track: 0.5,
            bass_comp: 0.25,
            filter_env_amt: 0.45,
            multidrive: 0.18,
            f_delay_s: 0.0,
            f_attack_s: 0.004,
            f_hold_s: 0.0,
            f_decay_s: 0.28,
            f_sustain: 0.22,
            f_release_s: 0.16,
            f_loop: false,
            f_vel_amt: 0.35,
            a_delay_s: 0.0,
            a_attack_s: 0.003,
            a_hold_s: 0.0,
            a_decay_s: 0.22,
            a_sustain: 0.78,
            a_release_s: 0.14,
            a_loop: false,
            a_vel_amt: 0.45,
            lfo1_rate_hz: 3.5,
            lfo1_wave: LfoWave::Triangle,
            lfo1_pitch_amt: 0.0,
            lfo1_filter_amt: 0.0,
            lfo2_rate_hz: 0.6,
            lfo2_wave: LfoWave::Triangle,
            lfo2_filter_amt: 0.0,
            lfo2_shape_amt: 0.0,
            glide_time_s: 0.0,
            glide_mode: GlideMode::Exponential,
            glide_legato_only: false,
            output_gain: 0.85,
        }
    }
}

impl Forge37Params {
    /// Linearly interpolate continuous numeric fields between two presets (`alpha` in `0.0..=1.0`).
    pub fn morph(a: &Self, b: &Self, alpha: f64) -> Self {
        let t = alpha.clamp(0.0, 1.0);
        let lerp = |x: f64, y: f64| x + (y - x) * t;
        let log_lerp =
            |x: f64, y: f64| (x.max(1.0).ln() + (y.max(1.0).ln() - x.max(1.0).ln()) * t).exp();
        Self {
            voice_mode: if t < 0.5 { a.voice_mode } else { b.voice_mode },
            osc1_shape: lerp(a.osc1_shape, b.osc1_shape),
            osc1_level: lerp(a.osc1_level, b.osc1_level),
            osc2_shape: lerp(a.osc2_shape, b.osc2_shape),
            osc2_level: lerp(a.osc2_level, b.osc2_level),
            osc2_detune_st: lerp(a.osc2_detune_st, b.osc2_detune_st),
            osc2_beat_hz: lerp(a.osc2_beat_hz, b.osc2_beat_hz),
            hard_sync: if t < 0.5 { a.hard_sync } else { b.hard_sync },
            sub_level: lerp(a.sub_level, b.sub_level),
            noise_level: lerp(a.noise_level, b.noise_level),
            noise_pink: if t < 0.5 { a.noise_pink } else { b.noise_pink },
            kb_reset: if t < 0.5 { a.kb_reset } else { b.kb_reset },
            analog_drift: lerp(a.analog_drift, b.analog_drift),
            mixer_drive: lerp(a.mixer_drive, b.mixer_drive),
            feedback: lerp(a.feedback, b.feedback),
            cutoff_hz: log_lerp(a.cutoff_hz, b.cutoff_hz),
            resonance: lerp(a.resonance, b.resonance),
            slope_poles: if t < 0.5 {
                a.slope_poles
            } else {
                b.slope_poles
            },
            kb_track: lerp(a.kb_track, b.kb_track),
            bass_comp: lerp(a.bass_comp, b.bass_comp),
            filter_env_amt: lerp(a.filter_env_amt, b.filter_env_amt),
            multidrive: lerp(a.multidrive, b.multidrive),
            f_delay_s: lerp(a.f_delay_s, b.f_delay_s),
            f_attack_s: lerp(a.f_attack_s, b.f_attack_s),
            f_hold_s: lerp(a.f_hold_s, b.f_hold_s),
            f_decay_s: lerp(a.f_decay_s, b.f_decay_s),
            f_sustain: lerp(a.f_sustain, b.f_sustain),
            f_release_s: lerp(a.f_release_s, b.f_release_s),
            f_loop: if t < 0.5 { a.f_loop } else { b.f_loop },
            f_vel_amt: lerp(a.f_vel_amt, b.f_vel_amt),
            a_delay_s: lerp(a.a_delay_s, b.a_delay_s),
            a_attack_s: lerp(a.a_attack_s, b.a_attack_s),
            a_hold_s: lerp(a.a_hold_s, b.a_hold_s),
            a_decay_s: lerp(a.a_decay_s, b.a_decay_s),
            a_sustain: lerp(a.a_sustain, b.a_sustain),
            a_release_s: lerp(a.a_release_s, b.a_release_s),
            a_loop: if t < 0.5 { a.a_loop } else { b.a_loop },
            a_vel_amt: lerp(a.a_vel_amt, b.a_vel_amt),
            lfo1_rate_hz: log_lerp(a.lfo1_rate_hz.max(0.01), b.lfo1_rate_hz.max(0.01)),
            lfo1_wave: if t < 0.5 { a.lfo1_wave } else { b.lfo1_wave },
            lfo1_pitch_amt: lerp(a.lfo1_pitch_amt, b.lfo1_pitch_amt),
            lfo1_filter_amt: lerp(a.lfo1_filter_amt, b.lfo1_filter_amt),
            lfo2_rate_hz: log_lerp(a.lfo2_rate_hz.max(0.01), b.lfo2_rate_hz.max(0.01)),
            lfo2_wave: if t < 0.5 { a.lfo2_wave } else { b.lfo2_wave },
            lfo2_filter_amt: lerp(a.lfo2_filter_amt, b.lfo2_filter_amt),
            lfo2_shape_amt: lerp(a.lfo2_shape_amt, b.lfo2_shape_amt),
            glide_time_s: lerp(a.glide_time_s, b.glide_time_s),
            glide_mode: if t < 0.5 { a.glide_mode } else { b.glide_mode },
            glide_legato_only: if t < 0.5 {
                a.glide_legato_only
            } else {
                b.glide_legato_only
            },
            output_gain: lerp(a.output_gain, b.output_gain),
        }
    }

    pub fn to_param_map(&self) -> BTreeMap<String, f64> {
        let mut m = BTreeMap::new();
        m.insert("voice_mode".into(), self.voice_mode as i64 as f64);
        m.insert("osc1_shape".into(), self.osc1_shape);
        m.insert("osc1_level".into(), self.osc1_level);
        m.insert("osc2_shape".into(), self.osc2_shape);
        m.insert("osc2_level".into(), self.osc2_level);
        m.insert("osc2_detune_st".into(), self.osc2_detune_st);
        m.insert("osc2_beat_hz".into(), self.osc2_beat_hz);
        m.insert("hard_sync".into(), if self.hard_sync { 1.0 } else { 0.0 });
        m.insert("sub_level".into(), self.sub_level);
        m.insert("noise_level".into(), self.noise_level);
        m.insert("noise_pink".into(), if self.noise_pink { 1.0 } else { 0.0 });
        m.insert("kb_reset".into(), if self.kb_reset { 1.0 } else { 0.0 });
        m.insert("analog_drift".into(), self.analog_drift);
        m.insert("mixer_drive".into(), self.mixer_drive);
        m.insert("feedback".into(), self.feedback);
        m.insert("cutoff_hz".into(), self.cutoff_hz);
        m.insert("resonance".into(), self.resonance);
        m.insert("slope_poles".into(), f64::from(self.slope_poles));
        m.insert("kb_track".into(), self.kb_track);
        m.insert("bass_comp".into(), self.bass_comp);
        m.insert("filter_env_amt".into(), self.filter_env_amt);
        m.insert("multidrive".into(), self.multidrive);
        m.insert("f_attack_s".into(), self.f_attack_s);
        m.insert("f_decay_s".into(), self.f_decay_s);
        m.insert("f_sustain".into(), self.f_sustain);
        m.insert("f_release_s".into(), self.f_release_s);
        m.insert("a_attack_s".into(), self.a_attack_s);
        m.insert("a_decay_s".into(), self.a_decay_s);
        m.insert("a_sustain".into(), self.a_sustain);
        m.insert("a_release_s".into(), self.a_release_s);
        m.insert("lfo1_rate_hz".into(), self.lfo1_rate_hz);
        m.insert("lfo1_pitch_amt".into(), self.lfo1_pitch_amt);
        m.insert("lfo1_filter_amt".into(), self.lfo1_filter_amt);
        m.insert("lfo2_rate_hz".into(), self.lfo2_rate_hz);
        m.insert("lfo2_filter_amt".into(), self.lfo2_filter_amt);
        m.insert("lfo2_shape_amt".into(), self.lfo2_shape_amt);
        m.insert("glide_time_s".into(), self.glide_time_s);
        m.insert("output_gain".into(), self.output_gain);
        m
    }
}

#[derive(Debug, Clone)]
struct Forge37Voice {
    active_note: Option<u8>,
    age: u64,
    osc1: MorphVco,
    osc2: MorphVco,
    noise: NoiseGen,
    glide1: Glide,
    glide2: Glide,
    ladder: ZdfLadder,
    fb_dc: DcBlocker,
    fb_state: f64,
    multidrive: AdaaMultidrive,
    out_dc: DcBlocker,
    os: Oversampler4x,
    f_env: Dahdsr,
    a_env: Dahdsr,
    lfo1: AudioRateLfo,
    lfo2: AudioRateLfo,
    last_cutoff_hz: f64,
}

impl Forge37Voice {
    fn new(seed: u64, sr: f64) -> Self {
        let os_sr = sr * 4.0;
        Self {
            active_note: None,
            age: 0,
            osc1: MorphVco::new(seed ^ 0x1111_2222),
            osc2: MorphVco::new(seed ^ 0x3333_4444),
            noise: NoiseGen::new(seed ^ 0x5555_6666),
            glide1: Glide::new(),
            glide2: Glide::new(),
            ladder: ZdfLadder::new(os_sr),
            fb_dc: DcBlocker::new(os_sr, 12.0),
            fb_state: 0.0,
            multidrive: AdaaMultidrive::new(os_sr),
            out_dc: DcBlocker::new(sr, 10.0),
            os: Oversampler4x::new(),
            f_env: Dahdsr::new(),
            a_env: Dahdsr::new(),
            lfo1: AudioRateLfo::new(seed ^ 0x7777_8888),
            lfo2: AudioRateLfo::new(seed ^ 0x9999_aaaa),
            last_cutoff_hz: 1_200.0,
        }
    }

    fn reset(&mut self, seed: u64) {
        self.active_note = None;
        self.age = 0;
        self.osc1.reset(seed ^ 0x1111_2222);
        self.osc2.reset(seed ^ 0x3333_4444);
        self.noise.reset(seed ^ 0x5555_6666);
        self.glide1.reset();
        self.glide2.reset();
        self.ladder.reset();
        self.fb_dc.reset();
        self.fb_state = 0.0;
        self.multidrive.reset();
        self.out_dc.reset();
        self.os.reset();
        self.f_env.reset();
        self.a_env.reset();
        self.lfo1.reset(seed ^ 0x7777_8888);
        self.lfo2.reset(seed ^ 0x9999_aaaa);
    }

    #[allow(clippy::too_many_arguments)]
    fn trigger(
        &mut self,
        note1: u8,
        note2: u8,
        velocity: f32,
        legato: bool,
        retrigger_envs: bool,
        p: &Forge37Params,
        sr: f64,
        age: u64,
    ) {
        self.active_note = Some(note1);
        self.age = age;
        self.glide1.set_target(
            f64::from(note1),
            p.glide_time_s,
            p.glide_mode,
            legato,
            p.glide_legato_only,
            sr,
        );
        self.glide2.set_target(
            f64::from(note2),
            p.glide_time_s,
            p.glide_mode,
            legato,
            p.glide_legato_only,
            sr,
        );
        if retrigger_envs {
            if p.kb_reset {
                self.osc1.kb_reset();
                self.osc2.kb_reset();
                self.lfo1.kb_reset();
                self.lfo2.kb_reset();
            }
            let fp = DahdsrParams {
                delay_s: p.f_delay_s,
                attack_s: p.f_attack_s,
                hold_s: p.f_hold_s,
                decay_s: p.f_decay_s,
                sustain: p.f_sustain,
                release_s: p.f_release_s,
                loop_env: p.f_loop,
                reset_on_trigger: true,
            };
            let ap = DahdsrParams {
                delay_s: p.a_delay_s,
                attack_s: p.a_attack_s,
                hold_s: p.a_hold_s,
                decay_s: p.a_decay_s,
                sustain: p.a_sustain,
                release_s: p.a_release_s,
                loop_env: p.a_loop,
                reset_on_trigger: true,
            };
            self.f_env.trigger(velocity, p.f_vel_amt, &fp);
            self.a_env.trigger(velocity, p.a_vel_amt, &ap);
            // Seed ladder pole 0 directly into limit-cycle regime so pure self-oscillation locks pitch instantaneously
            if p.osc1_level < 1e-4
                && p.osc2_level < 1e-4
                && p.sub_level < 1e-4
                && p.resonance >= 0.95
            {
                self.ladder.excite(0.42);
            }
        }
    }

    #[inline(always)]
    fn tick(&mut self, p: &Forge37Params, sr: f64) -> f64 {
        if !self.a_env.is_active() {
            return 0.0;
        }
        let fp = DahdsrParams {
            delay_s: p.f_delay_s,
            attack_s: p.f_attack_s,
            hold_s: p.f_hold_s,
            decay_s: p.f_decay_s,
            sustain: p.f_sustain,
            release_s: p.f_release_s,
            loop_env: p.f_loop,
            reset_on_trigger: true,
        };
        let ap = DahdsrParams {
            delay_s: p.a_delay_s,
            attack_s: p.a_attack_s,
            hold_s: p.a_hold_s,
            decay_s: p.a_decay_s,
            sustain: p.a_sustain,
            release_s: p.a_release_s,
            loop_env: p.a_loop,
            reset_on_trigger: true,
        };
        let f_env_val = self.f_env.tick(&fp, sr);
        let a_env_val = self.a_env.tick(&ap, sr);

        let n1 = self.glide1.tick(p.glide_time_s, p.glide_mode, sr);
        let n2 = self.glide2.tick(p.glide_time_s, p.glide_mode, sr);

        let os_sr = sr * 4.0;
        self.ladder.fs_oversampled = os_sr;
        self.ladder.resonance = p.resonance;
        self.ladder.slope_poles = p.slope_poles.clamp(1, 4);
        self.ladder.bass_comp = p.bass_comp;
        // Stage 1 Mixer Drive scales smoothly from clean 0.50 -> hot 1.0
        let mix_gain = if p.mixer_drive <= 0.5 {
            0.5 + p.mixer_drive
        } else {
            1.0 + (p.mixer_drive - 0.5) * 4.5
        };
        self.ladder.drive = mix_gain;

        // Keyboard tracking relative to C3 (MIDI 48 -> 130.8128 Hz or A4=69; use C4=60 reference
        // so cutoff_hz == 261.6256 Hz at kb_track=1.0 tracks note frequency 1:1!)
        let kb_oct = ((n1 - 60.0) / 12.0) * p.kb_track.clamp(0.0, 2.0);
        let env_oct = f_env_val * p.filter_env_amt * 5.0;

        let mut os_out = [0.0f64; 4];
        for slot in &mut os_out {
            // Audio-rate LFOs run at 4x oversampled rate for razor-clean 1 kHz filter FM!
            let l1 = self.lfo1.tick(p.lfo1_rate_hz, p.lfo1_wave, 0.0, os_sr);
            let l2 = self.lfo2.tick(p.lfo2_rate_hz, p.lfo2_wave, 0.0, os_sr);

            let pitch_mod_st = l1 * p.lfo1_pitch_amt;
            let f1_hz = midi_note_to_hz(n1 + pitch_mod_st);
            let f2_hz = midi_note_to_hz(n2 + p.osc2_detune_st + pitch_mod_st);

            let s1 = (p.osc1_shape + l2 * p.lfo2_shape_amt).clamp(0.0, 1.0);
            let s2 = (p.osc2_shape + l2 * p.lfo2_shape_amt).clamp(0.0, 1.0);

            let (o1, sub, wrap1) = self.osc1.tick(f1_hz, 0.0, s1, p.analog_drift, os_sr, None);
            let sync_arg = if p.hard_sync { wrap1 } else { None };
            let (o2, _, _) =
                self.osc2
                    .tick(f2_hz, p.osc2_beat_hz, s2, p.analog_drift, os_sr, sync_arg);

            let nz = if p.noise_level > 1e-4 {
                if p.noise_pink {
                    self.noise.tick_pink()
                } else {
                    self.noise.tick_white()
                }
            } else {
                0.0
            };

            // Sum oscillators + Sub + Noise + Stage 2 Post-Filter Feedback Loop
            let fb_sig =
                self.fb_dc.tick(self.fb_state).tanh() * (p.feedback.clamp(0.0, 1.0) * 1.15);
            let mix = o1 * p.osc1_level
                + o2 * p.osc2_level
                + sub * p.sub_level
                + nz * p.noise_level
                + fb_sig;

            // Compute instantaneous cutoff (base * 2^(kb + env + audio-rate LFO FM))
            let fm_oct = l1 * p.lfo1_filter_amt + l2 * p.lfo2_filter_amt;
            let eff_cut =
                (p.cutoff_hz * (2.0f64).powf(kb_oct + env_oct + fm_oct)).clamp(16.0, os_sr * 0.40);
            self.ladder.cutoff_hz = eff_cut;
            self.last_cutoff_hz = eff_cut;

            // Stage 3: 4-Pole ZDF Transistor Ladder
            let filt = self.ladder.tick(mix);
            self.fb_state = filt;

            // Stage 4: Extended ADAA Asymmetric Multidrive
            let driven = self.multidrive.tick(filt, p.multidrive);
            *slot = driven;
        }

        // Decimate 4x -> 1x (48 kHz), apply VCA envelope + DC block + soft safety ceiling
        let decimated = self
            .os
            .decimate_4(os_out[0], os_out[1], os_out[2], os_out[3]);
        let vca = self.out_dc.tick(decimated) * a_env_val * p.output_gain.clamp(0.0, 2.0);
        if vca.is_finite() {
            (vca * 0.95).tanh()
        } else {
            0.0
        }
    }
}

/// Flagship `Forge-37` synthesizer implementing `audio_core::UniversalSynth`.
#[derive(Debug, Clone)]
pub struct Forge37Synth {
    pub params: Forge37Params,
    voices: Vec<Forge37Voice>,
    stack: NoteStack,
    age_counter: u64,
    base_seed: u64,
    sample_rate: f64,
    min_cutoff_probe: f32,
    max_cutoff_probe: f32,
}

impl Forge37Synth {
    pub fn new(params: Forge37Params, seed: u64) -> Self {
        let sr = f64::from(CANONICAL_SAMPLE_RATE);
        let voices = (0..MAX_POLY_VOICES)
            .map(|i| Forge37Voice::new(seed.wrapping_add((i as u64 + 1) * 0x9E37_79B9), sr))
            .collect();
        Self {
            params,
            voices,
            stack: NoteStack::new(),
            age_counter: 0,
            base_seed: seed,
            sample_rate: sr,
            min_cutoff_probe: 20_000.0,
            max_cutoff_probe: 0.0,
        }
    }

    pub fn from_preset(preset_name: &str, seed: u64) -> Self {
        let params = get_forge37_preset(preset_name).unwrap_or_default();
        Self::new(params, seed)
    }

    pub fn apply_macro(&mut self, macro_id: &str, value: f64) -> bool {
        let v = value.clamp(0.0, 1.0);
        match macro_id {
            "warmth" => {
                self.params.mixer_drive = 0.35 + v * 0.45;
                self.params.feedback = 0.05 + v * 0.45;
                self.params.analog_drift = 0.05 + v * 0.35;
                true
            }
            "bite" => {
                self.params.multidrive = v * 0.85;
                self.params.resonance = 0.15 + v * 0.65;
                self.params.osc2_shape = 0.33 + v * 0.55;
                true
            }
            "growl" => {
                self.params.feedback = 0.25 + v * 0.70;
                self.params.sub_level = 0.30 + v * 0.65;
                self.params.multidrive = 0.25 + v * 0.70;
                true
            }
            "openness" => {
                self.params.cutoff_hz = 120.0 * (120.0f64).powf(v); // 120 Hz .. 14.4 kHz
                self.params.filter_env_amt = 0.15 + v * 0.65;
                true
            }
            _ => false,
        }
    }
}

impl UniversalSynth for Forge37Synth {
    fn manifest(&self) -> InstrumentManifest {
        InstrumentManifest {
            id: "forge37".into(),
            display_name: "Forge-37 Paraphonic Analog".into(),
            category: "va_classic".into(),
            max_polyphony: MAX_POLY_VOICES as u8,
            controls: vec![
                ctrl(
                    "cutoff_hz",
                    "Filter Cutoff",
                    "filter",
                    self.params.cutoff_hz,
                    20.0,
                    18000.0,
                    "Hz",
                ),
                ctrl(
                    "resonance",
                    "Resonance",
                    "filter",
                    self.params.resonance,
                    0.0,
                    1.05,
                    "",
                ),
                ctrl(
                    "slope_poles",
                    "Filter Slope (1-4)",
                    "filter",
                    f64::from(self.params.slope_poles),
                    1.0,
                    4.0,
                    "poles",
                ),
                ctrl(
                    "kb_track",
                    "KB Track",
                    "filter",
                    self.params.kb_track,
                    0.0,
                    2.0,
                    "ratio",
                ),
                ctrl(
                    "bass_comp",
                    "Bass Comp",
                    "filter",
                    self.params.bass_comp,
                    0.0,
                    0.5,
                    "",
                ),
                ctrl(
                    "filter_env_amt",
                    "Filter EG Amt",
                    "filter",
                    self.params.filter_env_amt,
                    -1.0,
                    1.0,
                    "",
                ),
                ctrl(
                    "mixer_drive",
                    "Mixer Drive",
                    "gain",
                    self.params.mixer_drive,
                    0.0,
                    1.0,
                    "",
                ),
                ctrl(
                    "feedback",
                    "Filter Feedback",
                    "gain",
                    self.params.feedback,
                    0.0,
                    1.0,
                    "",
                ),
                ctrl(
                    "multidrive",
                    "Multidrive",
                    "gain",
                    self.params.multidrive,
                    0.0,
                    1.0,
                    "",
                ),
                ctrl(
                    "osc1_shape",
                    "Osc 1 Shape",
                    "osc",
                    self.params.osc1_shape,
                    0.0,
                    1.0,
                    "",
                ),
                ctrl(
                    "osc1_level",
                    "Osc 1 Level",
                    "osc",
                    self.params.osc1_level,
                    0.0,
                    1.0,
                    "",
                ),
                ctrl(
                    "osc2_shape",
                    "Osc 2 Shape",
                    "osc",
                    self.params.osc2_shape,
                    0.0,
                    1.0,
                    "",
                ),
                ctrl(
                    "osc2_level",
                    "Osc 2 Level",
                    "osc",
                    self.params.osc2_level,
                    0.0,
                    1.0,
                    "",
                ),
                ctrl(
                    "osc2_detune_st",
                    "Osc 2 Detune",
                    "osc",
                    self.params.osc2_detune_st,
                    -24.0,
                    24.0,
                    "st",
                ),
                ctrl(
                    "osc2_beat_hz",
                    "Osc 2 Beat Freq",
                    "osc",
                    self.params.osc2_beat_hz,
                    -15.0,
                    15.0,
                    "Hz",
                ),
                ctrl(
                    "hard_sync",
                    "Hard Sync",
                    "osc",
                    if self.params.hard_sync { 1.0 } else { 0.0 },
                    0.0,
                    1.0,
                    "bool",
                ),
                ctrl(
                    "sub_level",
                    "Sub Osc Level",
                    "osc",
                    self.params.sub_level,
                    0.0,
                    1.0,
                    "",
                ),
                ctrl(
                    "noise_level",
                    "Noise Level",
                    "osc",
                    self.params.noise_level,
                    0.0,
                    1.0,
                    "",
                ),
                ctrl(
                    "analog_drift",
                    "Analog Drift",
                    "osc",
                    self.params.analog_drift,
                    0.0,
                    1.0,
                    "",
                ),
                ctrl(
                    "f_attack_s",
                    "Filter Attack",
                    "env",
                    self.params.f_attack_s,
                    0.001,
                    4.0,
                    "s",
                ),
                ctrl(
                    "f_decay_s",
                    "Filter Decay",
                    "env",
                    self.params.f_decay_s,
                    0.005,
                    6.0,
                    "s",
                ),
                ctrl(
                    "f_sustain",
                    "Filter Sustain",
                    "env",
                    self.params.f_sustain,
                    0.0,
                    1.0,
                    "",
                ),
                ctrl(
                    "f_release_s",
                    "Filter Release",
                    "env",
                    self.params.f_release_s,
                    0.005,
                    6.0,
                    "s",
                ),
                ctrl(
                    "a_attack_s",
                    "Amp Attack",
                    "env",
                    self.params.a_attack_s,
                    0.001,
                    4.0,
                    "s",
                ),
                ctrl(
                    "a_decay_s",
                    "Amp Decay",
                    "env",
                    self.params.a_decay_s,
                    0.005,
                    6.0,
                    "s",
                ),
                ctrl(
                    "a_sustain",
                    "Amp Sustain",
                    "env",
                    self.params.a_sustain,
                    0.0,
                    1.0,
                    "",
                ),
                ctrl(
                    "a_release_s",
                    "Amp Release",
                    "env",
                    self.params.a_release_s,
                    0.005,
                    6.0,
                    "s",
                ),
                ctrl(
                    "lfo1_rate_hz",
                    "Mod 1 Rate",
                    "mod",
                    self.params.lfo1_rate_hz,
                    0.01,
                    1000.0,
                    "Hz",
                ),
                ctrl(
                    "lfo1_pitch_amt",
                    "Mod 1 Pitch",
                    "mod",
                    self.params.lfo1_pitch_amt,
                    0.0,
                    12.0,
                    "st",
                ),
                ctrl(
                    "lfo1_filter_amt",
                    "Mod 1 Filter",
                    "mod",
                    self.params.lfo1_filter_amt,
                    -4.0,
                    4.0,
                    "oct",
                ),
                ctrl(
                    "lfo2_rate_hz",
                    "Mod 2 Rate",
                    "mod",
                    self.params.lfo2_rate_hz,
                    0.01,
                    1000.0,
                    "Hz",
                ),
                ctrl(
                    "lfo2_filter_amt",
                    "Mod 2 Filter",
                    "mod",
                    self.params.lfo2_filter_amt,
                    -4.0,
                    4.0,
                    "oct",
                ),
                ctrl(
                    "lfo2_shape_amt",
                    "Mod 2 Shape",
                    "mod",
                    self.params.lfo2_shape_amt,
                    0.0,
                    0.5,
                    "",
                ),
                ctrl(
                    "glide_time_s",
                    "Glide Time",
                    "voice",
                    self.params.glide_time_s,
                    0.0,
                    2.0,
                    "s",
                ),
                ctrl(
                    "voice_mode",
                    "Voice Mode (0-5)",
                    "voice",
                    self.params.voice_mode as i64 as f64,
                    0.0,
                    5.0,
                    "enum",
                ),
                ctrl(
                    "output_gain",
                    "Output Gain",
                    "gain",
                    self.params.output_gain,
                    0.0,
                    2.0,
                    "",
                ),
            ],
            macros: vec![
                MacroSpec {
                    id: "warmth".into(),
                    label: "Analog Warmth".into(),
                    description: "Scales mixer drive, filter feedback, and subtle thermal drift"
                        .into(),
                    targets: vec![
                        "mixer_drive".into(),
                        "feedback".into(),
                        "analog_drift".into(),
                    ],
                },
                MacroSpec {
                    id: "bite".into(),
                    label: "Multidrive Bite".into(),
                    description: "Pushes asymmetric ADAA Multidrive, resonance, and pulse width"
                        .into(),
                    targets: vec!["multidrive".into(), "resonance".into(), "osc2_shape".into()],
                },
                MacroSpec {
                    id: "growl".into(),
                    label: "Sub Growl".into(),
                    description: "Thickens sub oscillator, feedback loop, and saturation".into(),
                    targets: vec!["feedback".into(), "sub_level".into(), "multidrive".into()],
                },
                MacroSpec {
                    id: "openness".into(),
                    label: "Filter Openness".into(),
                    description: "Log-sweeps ladder cutoff and filter envelope depth".into(),
                    targets: vec!["cutoff_hz".into(), "filter_env_amt".into()],
                },
            ],
            probes: vec![
                ProbeSpec {
                    id: "voice_env".into(),
                    label: "Peak Amp Envelope".into(),
                    unit: "norm".into(),
                    channels: 1,
                },
                ProbeSpec {
                    id: "ladder_headroom".into(),
                    label: "Ladder Saturation Load".into(),
                    unit: "norm".into(),
                    channels: 1,
                },
                ProbeSpec {
                    id: "effective_cutoff_hz".into(),
                    label: "Modulated Cutoff [min, max]".into(),
                    unit: "Hz".into(),
                    channels: 2,
                },
            ],
        }
    }

    fn note_on(&mut self, note: u8, velocity: f32, _seed: u64) {
        self.age_counter = self.age_counter.wrapping_add(1);
        let age = self.age_counter;
        if self.params.voice_mode.is_poly() {
            let max_v = self.params.voice_mode.max_poly().min(MAX_POLY_VOICES);
            // Reuse idle voice or steal oldest
            let idx = (0..max_v)
                .find(|&i| !self.voices[i].a_env.is_active())
                .unwrap_or_else(|| (0..max_v).min_by_key(|&i| self.voices[i].age).unwrap_or(0));
            self.voices[idx].trigger(
                note,
                note,
                velocity,
                false,
                true,
                &self.params,
                self.sample_rate,
                age,
            );
        } else {
            let was_held = !self.stack.is_empty();
            self.stack.push(note, velocity);
            if let Some((n1, n2, vel)) = self.stack.resolve_mono_duo(self.params.voice_mode) {
                let retrigger = !was_held || self.params.voice_mode != VoiceMode::DuoParaphonic;
                self.voices[0].trigger(
                    n1,
                    n2,
                    vel,
                    was_held,
                    retrigger,
                    &self.params,
                    self.sample_rate,
                    age,
                );
            }
        }
    }

    fn note_off(&mut self, note: u8) {
        if self.params.voice_mode.is_poly() {
            for v in &mut self.voices {
                if v.active_note == Some(note) {
                    v.f_env.release();
                    v.a_env.release();
                    v.active_note = None;
                }
            }
        } else {
            self.stack.remove(note);
            if let Some((n1, n2, vel)) = self.stack.resolve_mono_duo(self.params.voice_mode) {
                self.voices[0].trigger(
                    n1,
                    n2,
                    vel,
                    true,
                    false,
                    &self.params,
                    self.sample_rate,
                    self.age_counter,
                );
            } else {
                self.voices[0].f_env.release();
                self.voices[0].a_env.release();
                self.voices[0].active_note = None;
            }
        }
    }

    fn set_param(&mut self, param_id: &str, value: &ControlValue) -> bool {
        if let ControlValue::Enum { variant } = value {
            if param_id == "preset" {
                if let Some(p) = get_forge37_preset(variant) {
                    self.params = p;
                    return true;
                }
            }
        }
        let Some(v) = value.as_f64() else {
            return false;
        };
        if self.apply_macro(param_id, v) {
            return true;
        }
        match param_id {
            "cutoff" => {
                // Normalized 0..1 convenience alias (maps 40 Hz .. 16 kHz log)
                self.params.cutoff_hz = 40.0 * (400.0f64).powf(v.clamp(0.0, 1.0));
            }
            "cutoff_hz" => self.params.cutoff_hz = v.clamp(20.0, 18_000.0),
            "resonance" => self.params.resonance = v.clamp(0.0, 1.05),
            "slope_poles" => self.params.slope_poles = (v.round() as i64).clamp(1, 4) as u8,
            "kb_track" => self.params.kb_track = v.clamp(0.0, 2.0),
            "bass_comp" => self.params.bass_comp = v.clamp(0.0, 0.5),
            "filter_env_amt" => self.params.filter_env_amt = v.clamp(-1.0, 1.0),
            "mixer_drive" => self.params.mixer_drive = v.clamp(0.0, 1.0),
            "feedback" => self.params.feedback = v.clamp(0.0, 1.0),
            "multidrive" => self.params.multidrive = v.clamp(0.0, 1.0),
            "osc1_shape" => self.params.osc1_shape = v.clamp(0.0, 1.0),
            "osc1_level" => self.params.osc1_level = v.clamp(0.0, 1.0),
            "osc2_shape" => self.params.osc2_shape = v.clamp(0.0, 1.0),
            "osc2_level" => self.params.osc2_level = v.clamp(0.0, 1.0),
            "osc2_detune_st" => self.params.osc2_detune_st = v.clamp(-24.0, 24.0),
            "osc2_beat_hz" => self.params.osc2_beat_hz = v.clamp(-15.0, 15.0),
            "hard_sync" => self.params.hard_sync = v >= 0.5,
            "sub_level" => self.params.sub_level = v.clamp(0.0, 1.0),
            "noise_level" => self.params.noise_level = v.clamp(0.0, 1.0),
            "noise_pink" => self.params.noise_pink = v >= 0.5,
            "kb_reset" => self.params.kb_reset = v >= 0.5,
            "analog_drift" => self.params.analog_drift = v.clamp(0.0, 1.0),
            "f_delay_s" => self.params.f_delay_s = v.clamp(0.0, 2.0),
            "f_attack_s" => self.params.f_attack_s = v.clamp(0.001, 4.0),
            "f_hold_s" => self.params.f_hold_s = v.clamp(0.0, 2.0),
            "f_decay_s" => self.params.f_decay_s = v.clamp(0.005, 6.0),
            "f_sustain" => self.params.f_sustain = v.clamp(0.0, 1.0),
            "f_release_s" => self.params.f_release_s = v.clamp(0.005, 6.0),
            "f_loop" => self.params.f_loop = v >= 0.5,
            "f_vel_amt" => self.params.f_vel_amt = v.clamp(0.0, 1.0),
            "a_delay_s" => self.params.a_delay_s = v.clamp(0.0, 2.0),
            "a_attack_s" => self.params.a_attack_s = v.clamp(0.001, 4.0),
            "a_hold_s" => self.params.a_hold_s = v.clamp(0.0, 2.0),
            "a_decay_s" => self.params.a_decay_s = v.clamp(0.005, 6.0),
            "a_sustain" => self.params.a_sustain = v.clamp(0.0, 1.0),
            "a_release_s" => self.params.a_release_s = v.clamp(0.005, 6.0),
            "a_loop" => self.params.a_loop = v >= 0.5,
            "a_vel_amt" => self.params.a_vel_amt = v.clamp(0.0, 1.0),
            "lfo1_rate_hz" => self.params.lfo1_rate_hz = v.clamp(0.01, 1000.0),
            "lfo1_wave" => self.params.lfo1_wave = LfoWave::from_index(v.round() as i64),
            "lfo1_pitch_amt" => self.params.lfo1_pitch_amt = v.clamp(0.0, 12.0),
            "lfo1_filter_amt" => self.params.lfo1_filter_amt = v.clamp(-4.0, 4.0),
            "lfo2_rate_hz" => self.params.lfo2_rate_hz = v.clamp(0.01, 1000.0),
            "lfo2_wave" => self.params.lfo2_wave = LfoWave::from_index(v.round() as i64),
            "lfo2_filter_amt" => self.params.lfo2_filter_amt = v.clamp(-4.0, 4.0),
            "lfo2_shape_amt" => self.params.lfo2_shape_amt = v.clamp(0.0, 0.5),
            "glide_time_s" => self.params.glide_time_s = v.clamp(0.0, 2.0),
            "glide_mode" => self.params.glide_mode = GlideMode::from_index(v.round() as i64),
            "glide_legato_only" => self.params.glide_legato_only = v >= 0.5,
            "voice_mode" => self.params.voice_mode = VoiceMode::from_index(v.round() as i64),
            "output_gain" => self.params.output_gain = v.clamp(0.0, 2.0),
            _ => return false,
        }
        true
    }

    fn process_block(&mut self, sample_rate: u32, out_l: &mut [f32], out_r: &mut [f32]) {
        let sr = f64::from(sample_rate.max(8_000));
        self.sample_rate = sr;
        let active_count = if self.params.voice_mode.is_poly() {
            self.params.voice_mode.max_poly().min(MAX_POLY_VOICES)
        } else {
            1
        };
        let poly_scale = if active_count > 1 { 0.45 } else { 1.0 };

        for i in 0..out_l.len().min(out_r.len()) {
            let mut sum_l = 0.0f64;
            let mut sum_r = 0.0f64;
            for vi in 0..active_count {
                let s = self.voices[vi].tick(&self.params, sr) * poly_scale;
                if self.voices[vi].a_env.is_active() {
                    let c = self.voices[vi].last_cutoff_hz as f32;
                    self.min_cutoff_probe = self.min_cutoff_probe.min(c);
                    self.max_cutoff_probe = self.max_cutoff_probe.max(c);
                }
                // Subtle stereo spread across poly voices
                let pan = if active_count == 1 {
                    0.0
                } else {
                    ((vi as f64 / (active_count - 1) as f64) - 0.5) * 0.45
                };
                sum_l += s * (1.0 - pan * 0.5);
                sum_r += s * (1.0 + pan * 0.5);
            }
            out_l[i] += sum_l as f32;
            out_r[i] += sum_r as f32;
        }
    }

    fn read_probe(&self, probe_id: &str) -> Option<Vec<f32>> {
        match probe_id {
            "voice_env" => {
                let peak = self
                    .voices
                    .iter()
                    .map(|v| v.a_env.level() as f32)
                    .fold(0.0f32, f32::max);
                Some(vec![peak])
            }
            "ladder_headroom" => {
                let peak = self
                    .voices
                    .iter()
                    .map(|v| v.ladder.saturation_headroom())
                    .fold(0.0f32, f32::max);
                Some(vec![peak])
            }
            "effective_cutoff_hz" => {
                let lo = if self.max_cutoff_probe > 0.0 {
                    self.min_cutoff_probe
                } else {
                    self.params.cutoff_hz as f32
                };
                let hi = self.max_cutoff_probe.max(self.params.cutoff_hz as f32);
                Some(vec![(lo * 10.0).round() / 10.0, (hi * 10.0).round() / 10.0])
            }
            _ => None,
        }
    }

    fn reset(&mut self) {
        self.stack.clear();
        self.age_counter = 0;
        self.min_cutoff_probe = 20_000.0;
        self.max_cutoff_probe = 0.0;
        for (i, v) in self.voices.iter_mut().enumerate() {
            v.reset(self.base_seed.wrapping_add((i as u64 + 1) * 0x9E37_79B9));
        }
    }
}

fn ctrl(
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
