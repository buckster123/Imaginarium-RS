//! `Resonator-Modal` — 24-Mode Physical Acoustic Body & Sympathetic String Resonator (Phase 8).
//!
//! Strikes or bows a bank of 24 damped physical eigenmodes (`0 = sympathetic_strings`,
//! `1 = marimba_wood`, `2 = bronze_bell`, `3 = bowed_glass_tube`) producing lush, unmistakably
//! organic acoustic timbres with zero samples!
//! Exposes live probes: `rt60_sec`, `modal_energy`, `voice_env`.

use std::f64::consts::{PI, TAU};

use audio_core::{
    ControlSpec, ControlValue, InstrumentManifest, ProbeSpec, SeededRng, UniversalSynth,
};

use crate::primitives::{midi_note_to_hz, DcBlocker};

const MODES: usize = 24;
const RES_VOICES: usize = 4;

#[derive(Clone, Copy)]
struct ModalCell {
    y1: f64,
    y2: f64,
}

impl ModalCell {
    fn new() -> Self {
        Self { y1: 0.0, y2: 0.0 }
    }
    fn reset(&mut self) {
        self.y1 = 0.0;
        self.y2 = 0.0;
    }
}

struct ModalVoice {
    active_key: Option<u8>,
    midi_pitch: f64,
    velocity: f32,
    age: u64,
    exciter_samples: usize,
    bow_gate: bool,
    bow_env: f64,
    modes: [ModalCell; MODES],
    rng: SeededRng,
}

impl ModalVoice {
    fn new(seed: u64) -> Self {
        Self {
            active_key: None,
            midi_pitch: 60.0,
            velocity: 0.0,
            age: 0,
            exciter_samples: 0,
            bow_gate: false,
            bow_env: 0.0,
            modes: [ModalCell::new(); MODES],
            rng: SeededRng::new(seed),
        }
    }

    fn reset(&mut self) {
        self.active_key = None;
        self.age = 0;
        self.exciter_samples = 0;
        self.bow_gate = false;
        self.bow_env = 0.0;
        for m in &mut self.modes {
            m.reset();
        }
    }

    fn energy(&self) -> f64 {
        self.modes.iter().map(|m| m.y1 * m.y1).sum::<f64>()
    }
}

/// 4-Voice 24-Mode Physical Acoustic Body Synthesizer.
pub struct ResonatorModalSynth {
    geometry: i32,   // 0=Strings, 1=Marimba, 2=Bronze Bell, 3=Glass Tube
    structure: f64,  // stiffness / inharmonicity warp (0..1)
    brightness: f64, // high-mode excitation balance (0..1)
    damping: f64,    // RT60 decay speed (0=long shimmering ring, 1=dry wood)
    position: f64,   // strike point along body (0.05..0.95) -> realistic comb nulls!
    bow_amount: f64, // continuous rosin/air excitation sustain (0..1)
    output_gain: f64,
    voices: Vec<ModalVoice>,
    age_counter: u64,
    dc_l: DcBlocker,
    dc_r: DcBlocker,
    last_rt60: f32,
    last_energy: f32,
}

impl ResonatorModalSynth {
    pub fn new(seed: u64) -> Self {
        Self {
            geometry: 0,
            structure: 0.28,
            brightness: 0.62,
            damping: 0.35,
            position: 0.27,
            bow_amount: 0.0,
            output_gain: 0.88,
            voices: (0..RES_VOICES)
                .map(|i| ModalVoice::new(seed.wrapping_add(i as u64 * 1291 + 5)))
                .collect(),
            age_counter: 0,
            dc_l: DcBlocker::default(),
            dc_r: DcBlocker::default(),
            last_rt60: 1.4,
            last_energy: 0.0,
        }
    }

    /// Physical eigenfrequency ratio of mode `m` (`0..MODES`) for selected geometry + stiffness.
    #[inline]
    fn mode_ratio(&self, m: usize) -> f64 {
        let k = (m + 1) as f64;
        let stiff = self.structure * 0.025;
        match self.geometry {
            // 1 = Marimba / Free-Free Bar (1.0, 2.756, 5.404, 8.933...)
            1 => {
                const BAR: [f64; 8] = [1.0, 2.756, 5.404, 8.933, 13.34, 18.64, 24.8, 31.8];
                let base = if m < BAR.len() {
                    BAR[m]
                } else {
                    (k + 0.5).powi(2) * 0.44
                };
                base * (1.0 + stiff * k * 0.25)
            }
            // 2 = Bronze Temple Bell (iconic minor-third hum/prime/tierce/quint/nominal partials!)
            2 => {
                const BELL: [f64; 10] = [
                    0.5, 1.0, 1.183, 1.506, 2.0, 2.514, 2.662, 3.011, 4.166, 5.433,
                ];
                let base = if m < BELL.len() {
                    BELL[m]
                } else {
                    1.0 + k * 0.62 + k * k * 0.03
                };
                base * (1.0 + stiff * k * 0.4)
            }
            // 3 = Glass Tube / Odd-harmonic crystalline resonant air column
            3 => (2.0 * m as f64 + 1.0) * (1.0 + stiff * k * k * 0.15),
            // 0 = Sympathetic Stiff Strings (piano/harp dispersion `k * sqrt(1 + B*k^2)`)
            _ => k * (1.0 + (stiff * 0.45) * k * k).sqrt(),
        }
    }

    fn trigger_voice(&mut self, key_id: u8, midi_pitch: f64, velocity: f32, seed: u64) {
        self.age_counter += 1;
        let idx = self
            .voices
            .iter()
            .position(|v| v.energy() < 1e-6 && !v.bow_gate)
            .unwrap_or_else(|| {
                self.voices
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, v)| v.age)
                    .map(|(i, _)| i)
                    .unwrap_or(0)
            });
        let v = &mut self.voices[idx];
        v.active_key = Some(key_id);
        v.midi_pitch = midi_pitch;
        v.velocity = velocity.clamp(0.05, 1.0);
        v.age = self.age_counter;
        v.exciter_samples = 144; // 3 ms warm felt mallet burst @ 48 kHz
        v.bow_gate = true;
        v.rng = SeededRng::new(seed ^ 0x90DA_0001);
    }
}

impl UniversalSynth for ResonatorModalSynth {
    fn manifest(&self) -> InstrumentManifest {
        InstrumentManifest {
            id: "resonator_modal".into(),
            display_name: "Resonator-Modal 24-Mode Physical Body".into(),
            category: "physical_modal".into(),
            max_polyphony: RES_VOICES as u8,
            controls: vec![
                c(
                    "geometry",
                    "Body (0=Strings,1=Marimba,2=Bell,3=Glass)",
                    "body",
                    f64::from(self.geometry),
                    0.0,
                    3.0,
                    "",
                ),
                c(
                    "structure",
                    "Material Stiffness",
                    "body",
                    self.structure,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "brightness",
                    "Mallet Brightness",
                    "exciter",
                    self.brightness,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "damping",
                    "Body Damping",
                    "body",
                    self.damping,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "position",
                    "Strike Position",
                    "exciter",
                    self.position,
                    0.05,
                    0.95,
                    "",
                ),
                c(
                    "bow_amount",
                    "Continuous Bow Sustain",
                    "exciter",
                    self.bow_amount,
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
                    id: "rt60_sec".into(),
                    label: "Fundamental RT60 Decay".into(),
                    unit: "s".into(),
                    channels: 1,
                },
                ProbeSpec {
                    id: "modal_energy".into(),
                    label: "Active Modal Body Energy".into(),
                    unit: "rms".into(),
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
                v.bow_gate = false;
                v.active_key = None;
            }
        }
    }

    fn set_param(&mut self, param_id: &str, value: &ControlValue) -> bool {
        let Some(v) = value.as_f64() else {
            return false;
        };
        match param_id {
            "geometry" => self.geometry = (v.round() as i32).clamp(0, 3),
            "structure" => self.structure = v.clamp(0.0, 1.0),
            "brightness" => self.brightness = v.clamp(0.0, 1.0),
            "damping" => self.damping = v.clamp(0.0, 1.0),
            "position" => self.position = v.clamp(0.05, 0.95),
            "bow_amount" => self.bow_amount = v.clamp(0.0, 1.0),
            "output_gain" => self.output_gain = v.clamp(0.0, 2.0),
            _ => return false,
        }
        true
    }

    fn process_block(&mut self, sample_rate: u32, out_l: &mut [f32], out_r: &mut [f32]) {
        let sr = f64::from(sample_rate.max(8_000));
        let base_rt60 = 0.22 + (1.0 - self.damping) * 3.4;
        self.last_rt60 = base_rt60 as f32;

        // Precompute mode ratios & strike-position amplitudes once per block!
        let mut ratios = [1.0f64; MODES];
        let mut mode_gains = [0.0f64; MODES];
        for m in 0..MODES {
            ratios[m] = self.mode_ratio(m);
            let k = (m + 1) as f64;
            let pos_coupling = (PI * k * self.position).sin().abs().max(0.12);
            let tilt = 1.0 / k.powf(1.45 - self.brightness * 0.85);
            mode_gains[m] = pos_coupling * tilt;
        }

        let frames = out_l.len().min(out_r.len());
        let mut max_e = 0.0f32;

        for i in 0..frames {
            let mut sum_l = 0.0f64;
            let mut sum_r = 0.0f64;

            for v in &mut self.voices {
                let mut exc = 0.0f64;
                if v.exciter_samples > 0 {
                    // Half-sine felt mallet impulse + subtle filtered strike wood noise
                    let u = 1.0 - (v.exciter_samples as f64 / 144.0);
                    let mallet = (PI * u).sin();
                    let grit =
                        (f64::from(v.rng.next_f32()) * 2.0 - 1.0) * (0.15 + self.brightness * 0.45);
                    exc += (mallet * 0.75 + mallet * grit) * f64::from(v.velocity) * 0.35;
                    v.exciter_samples -= 1;
                }
                if self.bow_amount > 0.01 {
                    let target = if v.bow_gate { self.bow_amount } else { 0.0 };
                    v.bow_env += (target - v.bow_env) * 0.0015;
                    if v.bow_env > 1e-4 {
                        let rosin = (f64::from(v.rng.next_f32()) * 2.0 - 1.0) * v.bow_env * 0.025;
                        exc += rosin * f64::from(v.velocity);
                    }
                }
                if exc.abs() < 1e-8 && v.energy() < 1e-9 {
                    continue;
                }

                let f0 = midi_note_to_hz(v.midi_pitch);
                let mut vl = 0.0f64;
                let mut vr = 0.0f64;

                for m in 0..MODES {
                    let fm = f0 * ratios[m];
                    if fm >= sr * 0.43 {
                        continue;
                    }
                    // High modes naturally damp faster than low modes (physical air/internal friction!)
                    let mode_rt60 = (base_rt60 / (1.0 + (m as f64) * 0.22)).max(0.04);
                    let r = (-6.907755 / (mode_rt60 * sr)).exp().clamp(0.85, 0.99996);
                    let omega = TAU * fm / sr;
                    let a1 = 2.0 * r * omega.cos();
                    let a2 = r * r;
                    let gain_in = (1.0 - r) * mode_gains[m] * 3.8;

                    let cell = &mut v.modes[m];
                    let y = (a1 * cell.y1 - a2 * cell.y2 + exc * gain_in).clamp(-3.0, 3.0);
                    cell.y2 = cell.y1;
                    cell.y1 = y;

                    // Alternate odd/even modes slightly L/R for gorgeous natural stereo body width!
                    if m % 2 == 0 {
                        vl += y * 0.62;
                        vr += y * 0.38;
                    } else {
                        vl += y * 0.38;
                        vr += y * 0.62;
                    }
                }
                max_e = max_e.max(v.energy().sqrt() as f32);
                sum_l += vl;
                sum_r += vr;
            }

            let l = self.dc_l.process((sum_l * self.output_gain).tanh(), sr);
            let r = self.dc_r.process((sum_r * self.output_gain).tanh(), sr);
            out_l[i] += l as f32;
            out_r[i] += r as f32;
        }
        self.last_energy = max_e;
    }

    fn read_probe(&self, probe_id: &str) -> Option<Vec<f32>> {
        match probe_id {
            "rt60_sec" => Some(vec![self.last_rt60]),
            "modal_energy" => Some(vec![self.last_energy]),
            "voice_env" => Some(vec![self.last_energy.min(1.0)]),
            _ => None,
        }
    }

    fn reset(&mut self) {
        self.age_counter = 0;
        self.dc_l.reset();
        self.dc_r.reset();
        self.last_energy = 0.0;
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
