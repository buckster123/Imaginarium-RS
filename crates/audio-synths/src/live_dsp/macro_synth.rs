//! 8-voice polyphonic 24-engine Macro Oscillator (`MacroSynth24`) powered by
//! MIT `mi-plaits-dsp` (copyright Émilie Gillet / Oliver Rockstedt — retained per MIT license).
//! Uses brand-free user-facing naming ("Macro-24 Synth").

use audio_core::{
    ControlSpec, ControlValue, InstrumentManifest, ProbeSpec, UniversalSynth, CANONICAL_SAMPLE_RATE,
};
use mi_plaits_dsp::voice::{Modulations, Patch, Voice, NUM_ENGINES};

const MACRO_VOICES: usize = 8;
const PLAITS_CHUNK: usize = 24;

pub const MACRO_ENGINE_NAMES: [&str; NUM_ENGINES] = [
    "va_detuned",
    "waveshaper",
    "two_op_fm",
    "formant_grain",
    "harmonic_additive",
    "wavetable",
    "chord_organ",
    "speech_formant",
    "swarm_saw",
    "filtered_noise",
    "particle_dust",
    "karplus_string",
    "modal_resonator",
    "analog_bass_drum",
    "analog_snare",
    "analog_hihat",
    "va_vcf_filter",
    "phase_distortion",
    "six_op_fm_bank_a",
    "six_op_fm_bank_b",
    "six_op_fm_bank_c",
    "wave_terrain",
    "string_machine",
    "chiptune_arp",
];

struct MacroVoiceSlot {
    voice: Voice<'static>,
    note: u8,
    velocity: f32,
    gate: bool,
    trig_pending: bool,
    env: f32,
    age: u64,
}

/// 8-voice polyphonic 24-engine macro synthesizer implementing `UniversalSynth`.
pub struct MacroSynth24 {
    voices: Vec<MacroVoiceSlot>,
    engine: usize,
    harmonics: f32,
    timbre: f32,
    morph: f32,
    decay: f32,
    lpg_colour: f32,
    aux_blend: f32,
    release_s: f32,
    output_gain: f32,
    age_counter: u64,
    out_scratch: [f32; PLAITS_CHUNK],
    aux_scratch: [f32; PLAITS_CHUNK],
}

impl MacroSynth24 {
    pub fn new(engine: usize) -> Self {
        let mut voices = Vec::with_capacity(MACRO_VOICES);
        for _ in 0..MACRO_VOICES {
            let mut v = Voice::new(PLAITS_CHUNK, CANONICAL_SAMPLE_RATE as f32);
            v.init();
            voices.push(MacroVoiceSlot {
                voice: v,
                note: 48,
                velocity: 0.0,
                gate: false,
                trig_pending: false,
                env: 0.0,
                age: 0,
            });
        }
        Self {
            voices,
            engine: engine.min(NUM_ENGINES - 1),
            harmonics: 0.5,
            timbre: 0.5,
            morph: 0.5,
            decay: 0.55,
            lpg_colour: 0.45,
            aux_blend: 0.25,
            release_s: 0.25,
            output_gain: 0.85,
            age_counter: 0,
            out_scratch: [0.0; PLAITS_CHUNK],
            aux_scratch: [0.0; PLAITS_CHUNK],
        }
    }
}

impl UniversalSynth for MacroSynth24 {
    fn manifest(&self) -> InstrumentManifest {
        InstrumentManifest {
            id: "macro24".into(),
            display_name: "Macro-24 Multi-Engine Synth".into(),
            category: "macro_dsp".into(),
            max_polyphony: MACRO_VOICES as u8,
            controls: vec![
                ControlSpec {
                    id: "engine".into(),
                    label: "Synthesis Engine (0-23)".into(),
                    group: "engine".into(),
                    default: ControlValue::Int {
                        value: self.engine as i64,
                    },
                    min: Some(0.0),
                    max: Some((NUM_ENGINES - 1) as f64),
                    unit: None,
                    variants: MACRO_ENGINE_NAMES.iter().map(|s| (*s).into()).collect(),
                },
                fctrl(
                    "harmonics",
                    "Harmonics",
                    "tone",
                    f64::from(self.harmonics),
                    0.0,
                    1.0,
                ),
                fctrl("timbre", "Timbre", "tone", f64::from(self.timbre), 0.0, 1.0),
                fctrl("morph", "Morph", "tone", f64::from(self.morph), 0.0, 1.0),
                fctrl("decay", "LPG Decay", "env", f64::from(self.decay), 0.0, 1.0),
                fctrl(
                    "lpg_colour",
                    "LPG Colour",
                    "env",
                    f64::from(self.lpg_colour),
                    0.0,
                    1.0,
                ),
                fctrl(
                    "aux_blend",
                    "Stereo Aux Blend",
                    "output",
                    f64::from(self.aux_blend),
                    0.0,
                    1.0,
                ),
                fctrl(
                    "release_s",
                    "Release Time",
                    "env",
                    f64::from(self.release_s),
                    0.01,
                    4.0,
                ),
                fctrl(
                    "output_gain",
                    "Output Gain",
                    "output",
                    f64::from(self.output_gain),
                    0.0,
                    2.0,
                ),
            ],
            macros: Vec::new(),
            probes: vec![ProbeSpec {
                id: "voice_env".into(),
                label: "Peak Voice Envelope".into(),
                unit: "norm".into(),
                channels: 1,
            }],
        }
    }

    fn note_on(&mut self, note: u8, velocity: f32, _seed: u64) {
        self.age_counter = self.age_counter.wrapping_add(1);
        let idx = self
            .voices
            .iter()
            .position(|v| !v.gate && v.env < 1e-3)
            .unwrap_or_else(|| {
                self.voices
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, v)| v.age)
                    .map(|(i, _)| i)
                    .unwrap_or(0)
            });
        let v = &mut self.voices[idx];
        v.note = note;
        v.velocity = velocity.clamp(0.05, 1.0);
        v.gate = true;
        v.trig_pending = true;
        v.env = 1.0;
        v.age = self.age_counter;
    }

    fn note_off(&mut self, note: u8) {
        for v in &mut self.voices {
            if v.gate && v.note == note {
                v.gate = false;
            }
        }
    }

    fn set_param(&mut self, param_id: &str, value: &ControlValue) -> bool {
        if let ControlValue::Enum { variant } = value {
            if param_id == "engine" {
                if let Some(idx) = MACRO_ENGINE_NAMES
                    .iter()
                    .position(|n| n.eq_ignore_ascii_case(variant))
                {
                    self.engine = idx;
                    return true;
                }
            }
        }
        let Some(v) = value.as_f64() else {
            return false;
        };
        if !v.is_finite() {
            return false;
        }
        match param_id {
            "engine" => self.engine = (v.round() as usize).min(NUM_ENGINES - 1),
            "harmonics" => self.harmonics = (v as f32).clamp(0.0, 1.0),
            "timbre" => self.timbre = (v as f32).clamp(0.0, 1.0),
            "morph" => self.morph = (v as f32).clamp(0.0, 1.0),
            "decay" => self.decay = (v as f32).clamp(0.0, 1.0),
            "lpg_colour" => self.lpg_colour = (v as f32).clamp(0.0, 1.0),
            "aux_blend" => self.aux_blend = (v as f32).clamp(0.0, 1.0),
            "release_s" => self.release_s = (v as f32).clamp(0.01, 4.0),
            "output_gain" => self.output_gain = (v as f32).clamp(0.0, 2.0),
            _ => return false,
        }
        true
    }

    fn process_block(&mut self, sample_rate: u32, out_l: &mut [f32], out_r: &mut [f32]) {
        let frames = out_l.len().min(out_r.len());
        let rel_coeff = (-1.0 / (self.release_s.max(0.01) * sample_rate.max(8_000) as f32)).exp();
        let gain = self.output_gain * 0.48;
        let aux_mix = self.aux_blend;

        let mut offset = 0usize;
        while offset < frames {
            let chunk = PLAITS_CHUNK.min(frames - offset);
            for slot in &mut self.voices {
                if !slot.gate && slot.env < 1e-4 {
                    continue;
                }
                let patch = Patch {
                    note: f32::from(slot.note),
                    harmonics: self.harmonics,
                    timbre: self.timbre,
                    morph: self.morph,
                    engine: self.engine,
                    decay: self.decay,
                    lpg_colour: self.lpg_colour,
                    ..Patch::default()
                };
                let mods = Modulations {
                    trigger: if slot.trig_pending { 1.0 } else { 0.0 },
                    trigger_patched: true,
                    level: slot.velocity,
                    level_patched: true,
                    ..Modulations::default()
                };
                slot.trig_pending = false;

                self.out_scratch[..chunk].fill(0.0);
                self.aux_scratch[..chunk].fill(0.0);
                slot.voice.render(
                    &patch,
                    &mods,
                    &mut self.out_scratch[..chunk],
                    &mut self.aux_scratch[..chunk],
                );

                for k in 0..chunk {
                    if !slot.gate {
                        slot.env *= rel_coeff;
                    }
                    let main_s = if self.out_scratch[k].is_finite() {
                        self.out_scratch[k]
                    } else {
                        0.0
                    };
                    let aux_s = if self.aux_scratch[k].is_finite() {
                        self.aux_scratch[k]
                    } else {
                        0.0
                    };
                    let scale = slot.env * slot.velocity * gain;
                    // Main on left/center, subtle stereo width via aux signal
                    out_l[offset + k] +=
                        (main_s * (1.0 - 0.35 * aux_mix) + aux_s * 0.35 * aux_mix) * scale;
                    out_r[offset + k] +=
                        (main_s * (1.0 - 0.65 * aux_mix) + aux_s * 0.65 * aux_mix) * scale;
                }
            }
            offset += chunk;
        }
    }

    fn read_probe(&self, probe_id: &str) -> Option<Vec<f32>> {
        if probe_id == "voice_env" {
            let peak = self.voices.iter().map(|v| v.env).fold(0.0f32, f32::max);
            Some(vec![peak])
        } else {
            None
        }
    }

    fn reset(&mut self) {
        self.age_counter = 0;
        for slot in &mut self.voices {
            slot.gate = false;
            slot.trig_pending = false;
            slot.env = 0.0;
            slot.voice.init();
        }
    }
}

fn fctrl(id: &str, label: &str, group: &str, default: f64, min: f64, max: f64) -> ControlSpec {
    ControlSpec {
        id: id.into(),
        label: label.into(),
        group: group.into(),
        default: ControlValue::Float { value: default },
        min: Some(min),
        max: Some(max),
        unit: None,
        variants: Vec::new(),
    }
}
