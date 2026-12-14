//! `Airway-Vox` — Physical-Modeling Vocal Tract & Alien Syrinx Synthesizer (Phase 8).
//!
//! Zero samples, zero neural weights: Rosenberg-B glottal pulse exciter (lung pressure,
//! vocal fold tension, aspiration breath noise, micro-vibrato) driving a 4-formant physical
//! vocal tract + nasal resonance chamber parameterized directly by physical anatomy
//! (`tongue_x`, `tongue_y`, `lip_rounding`, `nasal_coupling`, `tract_scale`).
//! Exposes live acoustic probes: `formants_hz` (`[F1, F2, F3]`), `voicing_ratio`, `voice_env`.

use std::f64::consts::{PI, TAU};

use audio_core::{
    ControlSpec, ControlValue, InstrumentManifest, ProbeSpec, SeededRng, UniversalSynth,
};

use crate::primitives::{midi_note_to_hz, Dahdsr, DahdsrParams, DcBlocker};

const VOX_VOICES: usize = 6;

#[derive(Clone)]
struct BandpassResonator {
    ic1: f64,
    ic2: f64,
}

impl BandpassResonator {
    fn new() -> Self {
        Self { ic1: 0.0, ic2: 0.0 }
    }
    fn reset(&mut self) {
        self.ic1 = 0.0;
        self.ic2 = 0.0;
    }
    /// TPT/SVF resonant bandpass (unconditionally stable under fast formant sweeps!).
    #[inline]
    fn process(&mut self, input: f64, freq_hz: f64, q: f64, sr: f64) -> f64 {
        let f = freq_hz.clamp(80.0, sr * 0.42);
        let g = (PI * f / sr).tan();
        let k = 1.0 / q.clamp(1.2, 24.0);
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        let a3 = g * a2;
        let v3 = input - self.ic2;
        let v1 = a1 * self.ic1 + a2 * v3;
        let v2 = self.ic2 + a2 * self.ic1 + a3 * v3;
        self.ic1 = (2.0 * v1 - self.ic1).clamp(-4.0, 4.0);
        self.ic2 = (2.0 * v2 - self.ic2).clamp(-4.0, 4.0);
        v1
    }
}

struct VoxVoice {
    active_key: Option<u8>,
    midi_pitch: f64,
    velocity: f32,
    age: u64,
    time_s: f64,
    phase: f64,
    phase_l: f64,
    phase_r: f64,
    vib_phase: f64,
    env: Dahdsr,
    f1: BandpassResonator,
    f2: BandpassResonator,
    f3: BandpassResonator,
    f4: BandpassResonator,
    nasal: BandpassResonator,
    velvet_l: f64,
    velvet_r: f64,
    rng: SeededRng,
}

impl VoxVoice {
    fn new(seed: u64) -> Self {
        Self {
            active_key: None,
            midi_pitch: 60.0,
            velocity: 0.0,
            age: 0,
            time_s: 0.0,
            phase: 0.0,
            phase_l: 0.31,
            phase_r: 0.67,
            vib_phase: 0.0,
            env: Dahdsr::new(),
            f1: BandpassResonator::new(),
            f2: BandpassResonator::new(),
            f3: BandpassResonator::new(),
            f4: BandpassResonator::new(),
            nasal: BandpassResonator::new(),
            velvet_l: 0.0,
            velvet_r: 0.0,
            rng: SeededRng::new(seed),
        }
    }

    fn reset(&mut self) {
        self.active_key = None;
        self.age = 0;
        self.time_s = 0.0;
        self.phase = 0.0;
        self.phase_l = 0.31;
        self.phase_r = 0.67;
        self.vib_phase = 0.0;
        self.env.reset();
        self.f1.reset();
        self.f2.reset();
        self.f3.reset();
        self.f4.reset();
        self.nasal.reset();
        self.velvet_l = 0.0;
        self.velvet_r = 0.0;
    }
}

/// 6-Voice Physical Vocal Tract & Alien Syrinx Synthesizer.
pub struct AirwayVoxSynth {
    tongue_x: f64,       // 0.0 = back (/u/,/o/), 1.0 = front (/i/,/e/)
    tongue_y: f64,       // 0.0 = open (/a/), 1.0 = closed (/i/,/u/)
    lip_rounding: f64,   // 0.0 = spread, 1.0 = rounded (lowers F2/F3 smoothly)
    nasal_coupling: f64, // 0.0..1.0 velopharyngeal nasal resonance
    tract_scale: f64,    // 0.5 = small child/bird syrinx, 1.0 = human, 2.2 = 12-ft giant/alien
    fold_tension: f64,   // glottal open quotient / harmonic brightness (0..1)
    breathiness: f64,    // turbulent glottal aspiration noise (0..1)
    vibrato_depth: f64,  // semitones (0..0.6)
    vibrato_hz: f64,     // 3..8 Hz
    attack_s: f64,
    release_s: f64,
    output_gain: f64,
    voices: Vec<VoxVoice>,
    age_counter: u64,
    dc_l: DcBlocker,
    dc_r: DcBlocker,
    last_formants: [f32; 3],
    last_voicing: f32,
}

impl AirwayVoxSynth {
    pub fn new(seed: u64) -> Self {
        Self {
            tongue_x: 0.45,
            tongue_y: 0.35,
            lip_rounding: 0.35,
            nasal_coupling: 0.18,
            tract_scale: 1.0,
            fold_tension: 0.58,
            breathiness: 0.16,
            vibrato_depth: 0.14,
            vibrato_hz: 5.4,
            attack_s: 0.055,
            release_s: 0.32,
            output_gain: 0.88,
            voices: (0..VOX_VOICES)
                .map(|i| VoxVoice::new(seed.wrapping_add(i as u64 * 1013 + 9)))
                .collect(),
            age_counter: 0,
            dc_l: DcBlocker::default(),
            dc_r: DcBlocker::default(),
            last_formants: [620.0, 1450.0, 2650.0],
            last_voicing: 0.84,
        }
    }

    /// Map physical vocal tract anatomy (`tongue_x`, `tongue_y`, `lip_rounding`, `tract_scale`)
    /// smoothly to formant frequencies `(F1, F2, F3, F4)` in Hz!
    fn compute_formants(&self) -> (f64, f64, f64, f64) {
        let tx = self.tongue_x.clamp(0.0, 1.0);
        let ty = self.tongue_y.clamp(0.0, 1.0);
        let lip = self.lip_rounding.clamp(0.0, 1.0);
        let scale = 1.0 / self.tract_scale.clamp(0.45, 2.5);

        // Classic IPA vowel quadrilateral mapping:
        // Open (/a/: ty=0) -> F1 ~ 760 Hz; Closed (/i/,/u/: ty=1) -> F1 ~ 280 Hz
        let f1 = (780.0 - ty * 500.0 - lip * 75.0) * scale;
        // Back (/u/,/o/: tx=0) -> F2 ~ 750 Hz; Front (/i/,/e/: tx=1) -> F2 ~ 2300 Hz
        let f2 = (780.0 + tx * 1550.0 - lip * 420.0) * scale;
        let f3 = (2450.0 + tx * 550.0 - lip * 320.0) * scale;
        let f4 = (3550.0 - lip * 240.0) * scale;
        (
            f1.clamp(140.0, 2400.0),
            f2.clamp(350.0, 4800.0),
            f3.clamp(900.0, 6500.0),
            f4.clamp(1500.0, 8200.0),
        )
    }

    fn trigger_voice(&mut self, key_id: u8, midi_pitch: f64, velocity: f32, seed: u64) {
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
            decay_s: 0.25,
            sustain: 0.86,
            release_s: self.release_s,
            ..Default::default()
        };
        let v = &mut self.voices[idx];
        v.active_key = Some(key_id);
        v.midi_pitch = midi_pitch;
        v.velocity = velocity.clamp(0.05, 1.0);
        v.age = self.age_counter;
        v.time_s = 0.0;
        v.rng = SeededRng::new(seed ^ 0x51A7_0001);
        v.phase_l = f64::from(v.rng.next_f32());
        v.phase_r = f64::from(v.rng.next_f32());
        v.env.trigger(velocity, 0.55, &ep);
    }
}

/// Rosenberg-B differentiable glottal pulse wave (warm, natural vocal harmonic rolloff!).
#[inline]
fn rosenberg_glottal(phase: f64, tension: f64) -> f64 {
    let tp = 0.42 - tension * 0.16; // glottal opening peak
    let tn = 0.18 - tension * 0.08; // sharp glottal closure
    if phase < tp {
        let u = phase / tp;
        0.5 * (1.0 - (PI * u).cos())
    } else if phase < tp + tn {
        let u = (phase - tp) / tn;
        (PI * 0.5 * u).cos()
    } else {
        0.0
    }
}

impl UniversalSynth for AirwayVoxSynth {
    fn manifest(&self) -> InstrumentManifest {
        InstrumentManifest {
            id: "airway_vox".into(),
            display_name: "Airway-Vox Physical Vocal Tract".into(),
            category: "physical_vocal".into(),
            max_polyphony: VOX_VOICES as u8,
            controls: vec![
                c(
                    "tongue_x",
                    "Tongue Front/Back",
                    "tract",
                    self.tongue_x,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "tongue_y",
                    "Tongue Open/Close",
                    "tract",
                    self.tongue_y,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "lip_rounding",
                    "Lip Rounding",
                    "tract",
                    self.lip_rounding,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "nasal_coupling",
                    "Nasal Coupling",
                    "tract",
                    self.nasal_coupling,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "tract_scale",
                    "Vocal Tract Length",
                    "tract",
                    self.tract_scale,
                    0.45,
                    2.4,
                    "x",
                ),
                c(
                    "fold_tension",
                    "Vocal Fold Tension",
                    "glottis",
                    self.fold_tension,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "breathiness",
                    "Aspiration Breath",
                    "glottis",
                    self.breathiness,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "vibrato_depth",
                    "Vibrato Depth",
                    "mod",
                    self.vibrato_depth,
                    0.0,
                    0.6,
                    "st",
                ),
                c(
                    "vibrato_hz",
                    "Vibrato Rate",
                    "mod",
                    self.vibrato_hz,
                    2.0,
                    9.0,
                    "Hz",
                ),
                c("attack_s", "Attack", "env", self.attack_s, 0.005, 1.5, "s"),
                c(
                    "release_s",
                    "Release",
                    "env",
                    self.release_s,
                    0.02,
                    2.5,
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
                    id: "formants_hz".into(),
                    label: "Simulated Formants [F1, F2, F3]".into(),
                    unit: "Hz".into(),
                    channels: 3,
                },
                ProbeSpec {
                    id: "voicing_ratio".into(),
                    label: "Glottal Voicing Ratio".into(),
                    unit: "norm".into(),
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
        if let ControlValue::Point2D { x, y } = value {
            if param_id == "tongue_xy" {
                self.tongue_x = x.clamp(0.0, 1.0);
                self.tongue_y = y.clamp(0.0, 1.0);
                return true;
            }
        }
        let Some(v) = value.as_f64() else {
            return false;
        };
        match param_id {
            "tongue_x" => self.tongue_x = v.clamp(0.0, 1.0),
            "tongue_y" => self.tongue_y = v.clamp(0.0, 1.0),
            "lip_rounding" => self.lip_rounding = v.clamp(0.0, 1.0),
            "nasal_coupling" => self.nasal_coupling = v.clamp(0.0, 1.0),
            "tract_scale" => self.tract_scale = v.clamp(0.45, 2.4),
            "fold_tension" => self.fold_tension = v.clamp(0.0, 1.0),
            "breathiness" => self.breathiness = v.clamp(0.0, 1.0),
            "vibrato_depth" => self.vibrato_depth = v.clamp(0.0, 0.6),
            "vibrato_hz" => self.vibrato_hz = v.clamp(2.0, 9.0),
            "attack_s" => self.attack_s = v.clamp(0.005, 1.5),
            "release_s" => self.release_s = v.clamp(0.02, 2.5),
            "output_gain" => self.output_gain = v.clamp(0.0, 2.0),
            _ => return false,
        }
        true
    }

    fn process_block(&mut self, sample_rate: u32, out_l: &mut [f32], out_r: &mut [f32]) {
        let sr = f64::from(sample_rate.max(8_000));
        let dt = 1.0 / sr;
        let (f1, f2, f3, f4) = self.compute_formants();
        self.last_formants = [f1 as f32, f2 as f32, f3 as f32];
        self.last_voicing = (1.0 - self.breathiness * 0.85).clamp(0.0, 1.0) as f32;

        let ep = DahdsrParams {
            attack_s: self.attack_s,
            decay_s: 0.25,
            sustain: 0.86,
            release_s: self.release_s,
            ..Default::default()
        };
        let lp_a = (1.0 - (-TAU * 4200.0 / sr).exp()).clamp(0.02, 0.95);
        let frames = out_l.len().min(out_r.len());

        for i in 0..frames {
            let mut sum_l = 0.0f64;
            let mut sum_r = 0.0f64;
            for (vi, v) in self.voices.iter_mut().enumerate() {
                if !v.env.is_active() {
                    continue;
                }
                let env_amp = v.env.tick(&ep, sr);
                v.time_s += dt;
                v.vib_phase = (v.vib_phase + self.vibrato_hz * dt).fract();
                // Mk1.1 Organic Singer Vibrato: blooms smoothly over 380 ms (locks pitch on attack!)
                let vib_ramp = (v.time_s / 0.38).min(1.0);
                let vib = (v.vib_phase * TAU).sin() * self.vibrato_depth * vib_ramp;
                let hz = midi_note_to_hz(v.midi_pitch + vib).clamp(30.0, sr * 0.35);

                // Mk1.1 3-Singer Nordic Chamber Choir Ensemble (-7.5¢ L, 0¢ C, +7.5¢ R)
                let prev_g = rosenberg_glottal(v.phase, self.fold_tension);
                v.phase = (v.phase + hz * dt).fract();
                let cur_g = rosenberg_glottal(v.phase, self.fold_tension);
                let glottal_c = (cur_g - prev_g) * 5.2 + (cur_g - 0.35) * 0.75;

                let prev_l = rosenberg_glottal(v.phase_l, self.fold_tension * 0.92);
                v.phase_l = (v.phase_l + hz * 0.99567 * dt).fract();
                let cur_l = rosenberg_glottal(v.phase_l, self.fold_tension * 0.92);
                let glottal_l = (cur_l - prev_l) * 4.2 + (cur_l - 0.35) * 0.65;

                let prev_r = rosenberg_glottal(v.phase_r, self.fold_tension * 0.92);
                v.phase_r = (v.phase_r + hz * 1.00434 * dt).fract();
                let cur_r = rosenberg_glottal(v.phase_r, self.fold_tension * 0.92);
                let glottal_r = (cur_r - prev_r) * 4.2 + (cur_r - 0.35) * 0.65;

                let glottal_flow = glottal_c * 0.56 + (glottal_l + glottal_r) * 0.22;
                let breath = (f64::from(v.rng.next_f32()) * 2.0 - 1.0) * self.breathiness * 0.36;
                let exc = glottal_flow * (1.0 - self.breathiness * 0.40) + breath;

                // Warm rounded formant resonators (smoother Q prevents metallic 'Speak & Spell' ring!)
                let y1 = v.f1.process(exc, f1, 5.2, sr) * 1.25;
                let y2 = v.f2.process(exc, f2, 7.2, sr) * 0.68;
                let y3 = v.f3.process(exc, f3, 9.5, sr) * 0.30;
                let y4 = v.f4.process(exc, f4, 11.0, sr) * 0.14;
                let yn = v
                    .nasal
                    .process(exc, 275.0 / self.tract_scale.clamp(0.5, 2.0), 4.8, sr)
                    * self.nasal_coupling
                    * 0.75;
                // Sub-chest fundamental warmth (human vocal body glue)
                let chest = (v.phase * TAU).sin() * 0.24
                    + ((v.phase_l * TAU).sin() + (v.phase_r * TAU).sin()) * 0.08;

                let core = y1 + y2 + y3 + y4 + yn + chest;
                let stereo_diff = (glottal_l - glottal_r) * 0.26;
                let raw_l = (core + stereo_diff) * env_amp * f64::from(v.velocity) * 0.44;
                let raw_r = (core - stereo_diff) * env_amp * f64::from(v.velocity) * 0.44;
                v.velvet_l += lp_a * (raw_l - v.velvet_l);
                v.velvet_r += lp_a * (raw_r - v.velvet_r);

                let pan = ((vi as f64 / (VOX_VOICES - 1) as f64) - 0.5) * 0.55;
                sum_l += v.velvet_l * (1.0 - pan * 0.45);
                sum_r += v.velvet_r * (1.0 + pan * 0.45);
            }
            let l = self.dc_l.process((sum_l * self.output_gain).tanh(), sr);
            let r = self.dc_r.process((sum_r * self.output_gain).tanh(), sr);
            out_l[i] += l as f32;
            out_r[i] += r as f32;
        }
    }

    fn read_probe(&self, probe_id: &str) -> Option<Vec<f32>> {
        match probe_id {
            "formants_hz" => Some(self.last_formants.to_vec()),
            "voicing_ratio" => Some(vec![self.last_voicing]),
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
