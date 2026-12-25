//! `Acid-Diode` — 18 dB/oct Nonlinear Diode-Ladder Bassline Synth with Constant-Time
//! Legato Slide, Accent Capacitor Sweep, and ADAA Overdrive (4x oversampled @ 192 kHz).
//!
//! Clean-room MIT math inspired by classic diode-ladder acid bassline topology
//! (note velocity >= 0.85 triggers the signature Accent sweep!).

use audio_core::{
    ControlSpec, ControlValue, InstrumentManifest, ProbeSpec, UniversalSynth, CANONICAL_SAMPLE_RATE,
};

use crate::primitives::{
    midi_note_to_hz, Adaa1Tanh, AdaaMultidrive, AnalogDrift, DcBlocker, Glide, GlideMode, MorphVco,
    NoteStack, OversampleQuality, Oversampler4x, VoiceMode,
};

/// 4-stage asymmetric diode-ladder filter (18 dB/oct resonant rolloff with natural
/// sub thinning and squelchy midrange self-resonance, running at 4x oversampling).
#[derive(Debug, Clone)]
struct DiodeLadder {
    s: [f64; 4],
    hp_z: f64,
}

impl DiodeLadder {
    fn new() -> Self {
        Self {
            s: [0.0; 4],
            hp_z: 0.0,
        }
    }

    fn reset(&mut self) {
        self.s = [0.0; 4];
        self.hp_z = 0.0;
    }

    #[inline(always)]
    fn tick(&mut self, input: f64, cutoff_hz: f64, resonance: f64, os_sr: f64) -> f64 {
        let fc = cutoff_hz.clamp(30.0, os_sr * 0.38);
        let g = (std::f64::consts::PI * fc / os_sr).tan();
        // Diode ladder has asymmetric pole coefficients (first pole at 2*wc, next 3 at wc)
        // producing the unmistakable 18 dB/oct squelch and high-pass feedback bite!
        let g1 = (2.0 * g) / (1.0 + 2.0 * g);
        let g2 = g / (1.0 + g);
        let k = resonance.clamp(0.0, 1.0) * 14.5;

        // High-pass the feedback path slightly (~90 Hz) like the classic diode ladder cap
        self.hp_z += 0.003 * (self.s[3] - self.hp_z);
        let fb = (self.s[3] - self.hp_z).tanh();
        let u = (input - k * fb * 0.26).tanh();

        // Pole 1 (2x cutoff) + 3 coupled diode poles
        let v0 = (u - self.s[0]) * g1;
        let y0 = (v0 + self.s[0]).tanh();
        self.s[0] = y0 + v0;

        let mut x = y0;
        for pole in &mut self.s[1..4] {
            let v = (x - *pole) * g2;
            let y = (v + *pole).tanh();
            *pole = y + v;
            x = y;
        }
        // Tap 3rd/4th blend for classic 18 dB/oct acid bite
        0.35 * self.s[2] + 0.65 * self.s[3]
    }
}

/// Pure-Rust `Acid-Diode` bassline synthesizer implementing `UniversalSynth`.
pub struct AcidDiodeSynth {
    osc: MorphVco,
    ladder: DiodeLadder,
    drive_fx: AdaaMultidrive,
    dc: DcBlocker,
    os: Oversampler4x,
    glide: Glide,
    stack: NoteStack,
    // State
    amp_env: f64,
    filt_env: f64,
    accent_env: f64,
    gate: bool,
    // Parameters
    waveform: f64,     // 0.0 = Saw (0.33), 1.0 = Hollow Square (0.66)
    cutoff_hz: f64,    // 60..6000 Hz
    resonance: f64,    // 0.0..1.0
    env_mod: f64,      // 0.0..1.0
    decay_s: f64,      // 0.05..1.5 s
    accent_amt: f64,   // 0.0..1.0
    slide_time_s: f64, // 0.01..0.25 s (constant-time legato slide)
    overdrive: f64,    // 0.0..1.0
    analog_drift: f64, // 0.0..1.0
    quality: OversampleQuality,
    output_gain: f64,
    drift: AnalogDrift,
    out_adaa: Adaa1Tanh,
    base_seed: u64,
    sample_rate: f64,
    peak_accent: f32,
}

impl AcidDiodeSynth {
    pub fn new(seed: u64) -> Self {
        let sr = f64::from(CANONICAL_SAMPLE_RATE);
        Self {
            osc: MorphVco::new(seed),
            ladder: DiodeLadder::new(),
            drive_fx: AdaaMultidrive::new(sr * 4.0),
            dc: DcBlocker::new(sr, 12.0),
            os: Oversampler4x::new(),
            glide: Glide::new(),
            stack: NoteStack::new(),
            amp_env: 0.0,
            filt_env: 0.0,
            accent_env: 0.0,
            gate: false,
            waveform: 0.0,
            cutoff_hz: 380.0,
            resonance: 0.78,
            env_mod: 0.72,
            decay_s: 0.24,
            accent_amt: 0.75,
            slide_time_s: 0.065,
            overdrive: 0.35,
            analog_drift: 0.0,
            quality: OversampleQuality::Studio,
            output_gain: 0.92,
            drift: AnalogDrift::new(seed ^ 0xAC1D_0303),
            out_adaa: Adaa1Tanh::new(),
            base_seed: seed,
            sample_rate: sr,
            peak_accent: 0.0,
        }
    }
}

impl UniversalSynth for AcidDiodeSynth {
    fn manifest(&self) -> InstrumentManifest {
        InstrumentManifest {
            id: "acid_diode".into(),
            display_name: "Acid-Diode 18dB Bassline".into(),
            category: "va_classic".into(),
            max_polyphony: 1,
            controls: vec![
                c(
                    "waveform",
                    "Saw / Square Morph",
                    "osc",
                    self.waveform,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "cutoff_hz",
                    "Diode Cutoff",
                    "filter",
                    self.cutoff_hz,
                    60.0,
                    6000.0,
                    "Hz",
                ),
                c(
                    "resonance",
                    "Resonance",
                    "filter",
                    self.resonance,
                    0.0,
                    1.0,
                    "",
                ),
                c("env_mod", "Env Mod", "filter", self.env_mod, 0.0, 1.0, ""),
                c(
                    "decay_s",
                    "Filter Decay",
                    "env",
                    self.decay_s,
                    0.05,
                    1.5,
                    "s",
                ),
                c(
                    "accent_amt",
                    "Accent Depth",
                    "env",
                    self.accent_amt,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "slide_time_s",
                    "Legato Slide Time",
                    "voice",
                    self.slide_time_s,
                    0.01,
                    0.25,
                    "s",
                ),
                c(
                    "overdrive",
                    "Diode Overdrive",
                    "gain",
                    self.overdrive,
                    0.0,
                    1.0,
                    "",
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
                    id: "voice_env".into(),
                    label: "Amp Envelope".into(),
                    unit: "norm".into(),
                    channels: 1,
                },
                ProbeSpec {
                    id: "accent_level".into(),
                    label: "Peak Accent Capacitor Charge".into(),
                    unit: "norm".into(),
                    channels: 1,
                },
            ],
        }
    }

    fn note_on(&mut self, note: u8, velocity: f32, _seed: u64) {
        let legato = !self.stack.is_empty();
        self.stack.push(note, velocity);
        self.glide.set_target(
            f64::from(note),
            self.slide_time_s,
            GlideMode::ConstTime,
            legato,
            true,
            self.sample_rate,
        );
        self.gate = true;
        if !legato {
            self.amp_env = 1.0;
            self.filt_env = 1.0;
        }
        // Iconic velocity-triggered Accent (>= 0.85 charges the accent RC capacitor on both fresh hits & accented slides!)
        if velocity >= 0.85 {
            let charge = ((f64::from(velocity) - 0.80) / 0.20).clamp(0.0, 1.0) * self.accent_amt;
            self.accent_env = (self.accent_env + charge).min(1.35);
            self.peak_accent = self.peak_accent.max(self.accent_env as f32);
        }
    }

    fn note_off(&mut self, note: u8) {
        self.stack.remove(note);
        if let Some((n, _, _)) = self.stack.resolve_mono_duo(VoiceMode::MonoLast) {
            self.glide.set_target(
                f64::from(n),
                self.slide_time_s,
                GlideMode::ConstTime,
                true,
                true,
                self.sample_rate,
            );
        } else {
            self.gate = false;
        }
    }

    fn set_param(&mut self, param_id: &str, value: &ControlValue) -> bool {
        let Some(v) = value.as_f64() else {
            return false;
        };
        match param_id {
            "waveform" => self.waveform = v.clamp(0.0, 1.0),
            "cutoff" => self.cutoff_hz = 60.0 * (100.0f64).powf(v.clamp(0.0, 1.0)),
            "cutoff_hz" => self.cutoff_hz = v.clamp(60.0, 6000.0),
            "resonance" => self.resonance = v.clamp(0.0, 1.0),
            "env_mod" => self.env_mod = v.clamp(0.0, 1.0),
            "decay_s" => self.decay_s = v.clamp(0.05, 1.5),
            "accent_amt" | "accent" => self.accent_amt = v.clamp(0.0, 1.0),
            "slide_time_s" => self.slide_time_s = v.clamp(0.01, 0.25),
            "overdrive" => self.overdrive = v.clamp(0.0, 1.0),
            "analog_drift" => self.analog_drift = v.clamp(0.0, 1.0),
            "quality" => self.quality = OversampleQuality::from_param(v),
            "output_gain" => self.output_gain = v.clamp(0.0, 2.0),
            _ => return false,
        }
        true
    }

    fn process_block(&mut self, sample_rate: u32, out_l: &mut [f32], out_r: &mut [f32]) {
        let sr = f64::from(sample_rate.max(8_000));
        self.sample_rate = sr;
        let os_sr = sr * 4.0;
        let dt = 1.0 / sr;

        // Accented notes snap faster on decay (classic hardware accent circuit behavior!)
        let eff_decay = self.decay_s * (1.0 - 0.45 * self.accent_env.min(1.0));
        let filt_coeff = (-dt / eff_decay.max(0.03)).exp();
        let acc_coeff = (-dt / 0.14).exp();
        let amp_rel = (-dt / 0.045).exp();
        let shape = 0.3333 + self.waveform * 0.3334; // Saw (0.33) <-> Square (0.66)

        for i in 0..out_l.len().min(out_r.len()) {
            if !self.gate {
                self.amp_env *= amp_rel;
            } else {
                self.amp_env = (self.amp_env * 0.9999).max(0.82);
            }
            self.filt_env *= filt_coeff;
            self.accent_env *= acc_coeff;

            if self.amp_env < 1e-4 {
                continue;
            }

            let note = self.glide.tick(self.slide_time_s, GlideMode::ConstTime, sr);
            let hz = midi_note_to_hz(note) * self.drift.tick_pitch_ratio(self.analog_drift);
            let env_oct = (self.filt_env * self.env_mod * 4.2) + (self.accent_env * 2.4);
            let eff_cut = (self.cutoff_hz
                * self.drift.cutoff_scale(self.analog_drift)
                * (2.0f64).powf(env_oct))
            .clamp(40.0, os_sr * 0.36);
            let eff_res = (self.resonance + self.accent_env * 0.12).clamp(0.0, 1.0);
            let eff_drive = (self.overdrive + self.accent_env * 0.25).clamp(0.0, 1.0);

            let dec = match self.quality {
                OversampleQuality::Studio => {
                    let mut os_buf = [0.0f64; 4];
                    for slot in &mut os_buf {
                        let (vco, _, _) = self.osc.tick(hz, 0.0, shape, 0.04, os_sr, None);
                        let filt = self.ladder.tick(vco * 1.15, eff_cut, eff_res, os_sr);
                        *slot = self.drive_fx.tick(filt, eff_drive);
                    }
                    self.os
                        .decimate_4(os_buf[0], os_buf[1], os_buf[2], os_buf[3])
                }
                OversampleQuality::Draft => {
                    let (vco, _, _) = self.osc.tick(hz, 0.0, shape, 0.04, sr, None);
                    let filt = self
                        .ladder
                        .tick(vco * 1.15, eff_cut.min(sr * 0.40), eff_res, sr);
                    self.drive_fx.tick(filt, eff_drive)
                }
            };
            let vca = self.dc.tick(dec)
                * self.amp_env
                * (1.0 + 0.35 * self.accent_env)
                * self.output_gain;
            let s = self.out_adaa.process(vca * 0.95) as f32;
            out_l[i] += s;
            out_r[i] += s;
        }
    }

    fn read_probe(&self, probe_id: &str) -> Option<Vec<f32>> {
        match probe_id {
            "voice_env" => Some(vec![self.amp_env as f32]),
            "accent_level" => Some(vec![self.peak_accent]),
            _ => None,
        }
    }

    fn reset(&mut self) {
        self.osc.reset(self.base_seed);
        self.ladder.reset();
        self.drive_fx.reset();
        self.dc.reset();
        self.os.reset();
        self.glide.reset();
        self.drift.reset(self.base_seed ^ 0xAC1D_0303);
        self.out_adaa.reset();
        self.stack.clear();
        self.amp_env = 0.0;
        self.filt_env = 0.0;
        self.accent_env = 0.0;
        self.gate = false;
        self.peak_accent = 0.0;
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
