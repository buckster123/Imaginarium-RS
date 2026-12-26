//! Pure-Rust `.sf2` SoundFont synthesizer powered by MIT `rustysynth 1.3`,
//! wrapped behind `audio_core::UniversalSynth`.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::sync::Arc;

use anyhow::Context;
use audio_core::{
    ControlSpec, ControlValue, InstrumentManifest, ProbeSpec, UniversalSynth, BLOCK_SIZE,
    CANONICAL_SAMPLE_RATE,
};
use rustysynth::{SoundFont, Synthesizer, SynthesizerSettings};

/// Pure-Rust `.sf2` SoundFont player implementing `UniversalSynth`.
pub struct SoundFontSynth {
    synth: Synthesizer,
    bank: i32,
    program: i32,
    output_gain: f32,
    last_peak: f32,
    scratch_l: [f32; BLOCK_SIZE],
    scratch_r: [f32; BLOCK_SIZE],
}

impl SoundFontSynth {
    pub fn from_file(sf2_path: &Path, bank: i32, program: i32) -> anyhow::Result<Self> {
        let file = File::open(sf2_path)
            .with_context(|| format!("open SoundFont file {}", sf2_path.display()))?;
        let mut reader = BufReader::new(file);
        let sf = Arc::new(
            SoundFont::new(&mut reader)
                .map_err(|e| anyhow::anyhow!("parse SoundFont {}: {e}", sf2_path.display()))?,
        );
        let settings = SynthesizerSettings::new(CANONICAL_SAMPLE_RATE as i32);
        let mut synth = Synthesizer::new(&sf, &settings)
            .map_err(|e| anyhow::anyhow!("init rustysynth: {e}"))?;
        // Bank Select CC 0 + Program Change on MIDI channel 0
        synth.process_midi_message(0, 0xB0, 0, bank.clamp(0, 127));
        synth.process_midi_message(0, 0xC0, program.clamp(0, 127), 0);

        Ok(Self {
            synth,
            bank,
            program,
            output_gain: 1.0,
            last_peak: 0.0,
            scratch_l: [0.0; BLOCK_SIZE],
            scratch_r: [0.0; BLOCK_SIZE],
        })
    }
}

impl UniversalSynth for SoundFontSynth {
    fn manifest(&self) -> InstrumentManifest {
        InstrumentManifest {
            id: "soundfont".into(),
            display_name: "SoundFont (.sf2) Synth".into(),
            category: "sampler_sf2".into(),
            max_polyphony: 64,
            controls: vec![
                ControlSpec {
                    id: "bank".into(),
                    label: "MIDI Bank".into(),
                    group: "program".into(),
                    default: ControlValue::Int {
                        value: i64::from(self.bank),
                    },
                    min: Some(0.0),
                    max: Some(127.0),
                    unit: None,
                    variants: Vec::new(),
                },
                ControlSpec {
                    id: "program".into(),
                    label: "MIDI Program".into(),
                    group: "program".into(),
                    default: ControlValue::Int {
                        value: i64::from(self.program),
                    },
                    min: Some(0.0),
                    max: Some(127.0),
                    unit: None,
                    variants: Vec::new(),
                },
                ControlSpec {
                    id: "output_gain".into(),
                    label: "Output Gain".into(),
                    group: "output".into(),
                    default: ControlValue::Float {
                        value: f64::from(self.output_gain),
                    },
                    min: Some(0.0),
                    max: Some(2.0),
                    unit: None,
                    variants: Vec::new(),
                },
            ],
            macros: Vec::new(),
            probes: vec![ProbeSpec {
                id: "voice_env".into(),
                label: "Peak Output Level".into(),
                unit: "norm".into(),
                channels: 1,
            }],
        }
    }

    fn note_on(&mut self, note: u8, velocity: f32, _seed: u64) {
        let vel = (velocity.clamp(0.0, 1.0) * 127.0).round() as i32;
        self.synth.note_on(0, i32::from(note), vel.clamp(1, 127));
    }

    fn note_off(&mut self, note: u8) {
        self.synth.note_off(0, i32::from(note));
    }

    fn set_param(&mut self, param_id: &str, value: &ControlValue) -> bool {
        let Some(v) = value.as_f64() else {
            return false;
        };
        if !v.is_finite() {
            return false;
        }
        match param_id {
            "bank" => {
                self.bank = (v.round() as i32).clamp(0, 127);
                self.synth.process_midi_message(0, 0xB0, 0, self.bank);
                self.synth.process_midi_message(0, 0xC0, self.program, 0);
            }
            "program" => {
                self.program = (v.round() as i32).clamp(0, 127);
                self.synth.process_midi_message(0, 0xC0, self.program, 0);
            }
            "output_gain" => self.output_gain = (v as f32).clamp(0.0, 2.0),
            _ => return false,
        }
        true
    }

    fn process_block(&mut self, _sample_rate: u32, out_l: &mut [f32], out_r: &mut [f32]) {
        let total = out_l.len().min(out_r.len());
        let mut pk = 0.0f32;
        let mut pos = 0usize;
        while pos < total {
            let n = BLOCK_SIZE.min(total - pos);
            self.scratch_l[..n].fill(0.0);
            self.scratch_r[..n].fill(0.0);
            self.synth
                .render(&mut self.scratch_l[..n], &mut self.scratch_r[..n]);
            for i in 0..n {
                let l = self.scratch_l[i] * self.output_gain;
                let r = self.scratch_r[i] * self.output_gain;
                if l.is_finite() {
                    out_l[pos + i] += l;
                    pk = pk.max(l.abs());
                }
                if r.is_finite() {
                    out_r[pos + i] += r;
                    pk = pk.max(r.abs());
                }
            }
            pos += n;
        }
        self.last_peak = pk.min(1.0);
    }

    fn read_probe(&self, probe_id: &str) -> Option<Vec<f32>> {
        if probe_id == "voice_env" {
            Some(vec![self.last_peak])
        } else {
            None
        }
    }

    fn reset(&mut self) {
        self.synth.reset();
        self.synth.process_midi_message(0, 0xB0, 0, self.bank);
        self.synth.process_midi_message(0, 0xC0, self.program, 0);
        self.last_peak = 0.0;
    }
}
