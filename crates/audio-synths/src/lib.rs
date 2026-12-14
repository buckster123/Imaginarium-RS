//! Imaginarium Audio Forge — VA Primitives, Flagship `Forge-37`,
//! 24-Engine MacroSynth (`mi-plaits-dsp`), `.sf2` SoundFont (`rustysynth`),
//! Sandboxed Live Runtime DSP Script Engine, and `fundsp` FX + Sidechain Rack (Phase 4).

pub mod classic;
pub mod live_dsp;
pub mod primitives;

use std::path::{Path, PathBuf};

use audio_core::{
    register_plugin_factory, AudioPluginFactory, AudioProject, ControlValue, FxSlot,
    InstrumentManifest, SoundSource, Track, TrackFx, UniversalSynth,
};
use serde::{Deserialize, Serialize};

pub use classic::{
    get_forge37_preset, list_forge37_presets, morph_forge37_presets, Forge37Params,
    Forge37PresetInfo, Forge37Synth,
};
pub use live_dsp::{
    build_fx_from_slot, compile_dsp_script, CompiledDspScript, LiveDspSynth, MacroSynth24,
    SoundFontSynth, MACRO_ENGINE_NAMES,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SynthModelInfo {
    pub model_id: String,
    pub display_name: String,
    pub category: String,
    pub max_polyphony: u8,
    pub preset_count: usize,
    pub description: String,
}

/// List all registered native Phase 4 synth models.
pub fn list_synth_models() -> Vec<SynthModelInfo> {
    vec![
        SynthModelInfo {
            model_id: "forge37".into(),
            display_name: "Forge-37 Paraphonic Analog".into(),
            category: "va_classic".into(),
            max_polyphony: 8,
            preset_count: list_forge37_presets().len(),
            description: "4-stage nonlinear Virtual Analog synth (4x oversampled PolyBLEP/BLAMP VCOs, Hard Sync, 4-pole ZDF Transistor Ladder 6/12/18/24 dB, ADAA Multidrive, Mono/Duo/Poly, 30 presets + morphing).".into(),
        },
        SynthModelInfo {
            model_id: "macro24".into(),
            display_name: "Macro-24 Multi-Engine Synth".into(),
            category: "macro_dsp".into(),
            max_polyphony: 8,
            preset_count: MACRO_ENGINE_NAMES.len(),
            description: "8-voice polyphonic 24-engine macro oscillator (VA, FM, Waveshaper, Wavetable, Chord, Speech, Swarm, Modal, Karplus String, Analog Drums, 6-Op FM, Phase Distortion, Wave Terrain).".into(),
        },
        SynthModelInfo {
            model_id: "live_dsp".into(),
            display_name: "Live Runtime DSP Script".into(),
            category: "live_dsp".into(),
            max_polyphony: 8,
            preset_count: 0,
            description: "Sandboxed algebraic FunDSP-style live script synth; hot-evaluate custom math expressions with auto-extracted param() controls.".into(),
        },
        SynthModelInfo {
            model_id: "soundfont".into(),
            display_name: "SoundFont (.sf2) Synth".into(),
            category: "sampler_sf2".into(),
            max_polyphony: 64,
            preset_count: 0,
            description: "Pure-Rust .sf2 SoundFont synthesizer (rustysynth).".into(),
        },
    ]
}

/// Inspect the full self-describing `InstrumentManifest` for any registered synth model.
pub fn inspect_synth_manifest(model_id: &str) -> Option<InstrumentManifest> {
    match model_id.trim().to_ascii_lowercase().as_str() {
        "forge37" => Some(Forge37Synth::new(Forge37Params::default(), 42).manifest()),
        "macro24" => Some(MacroSynth24::new(0).manifest()),
        "live_dsp" => LiveDspSynth::compile(
            "(saw(freq) + 0.5 * sine(freq * 0.5)) >> moog(param(\"cutoff\", 1200), param(\"q\", 0.4)) * env()",
            &Default::default(),
            42,
        )
        .ok()
        .map(|s| s.manifest()),
        _ => None,
    }
}

/// Concrete factory registered into `audio-core` so every offline render and sub-50ms
/// audition automatically instantiates Phase 4 synths & `fundsp` FX + sidechains.
pub struct BuiltinSynthFactory;

impl AudioPluginFactory for BuiltinSynthFactory {
    fn build_synth(
        &self,
        project: &AudioProject,
        track: &Track,
        project_dir: &Path,
    ) -> Option<anyhow::Result<Box<dyn UniversalSynth>>> {
        match &track.source {
            SoundSource::NativeSynth {
                model_id,
                preset,
                params,
            } => {
                let id = model_id.trim().to_ascii_lowercase();
                let res: anyhow::Result<Box<dyn UniversalSynth>> = match id.as_str() {
                    "forge37" => {
                        let base = preset
                            .as_deref()
                            .and_then(get_forge37_preset)
                            .unwrap_or_default();
                        let mut synth = Forge37Synth::new(base, project.project_seed);
                        for (k, &v) in params {
                            let _ = synth.set_param(k, &ControlValue::Float { value: v });
                        }
                        Ok(Box::new(synth))
                    }
                    "macro24" => {
                        let eng = preset
                            .as_deref()
                            .and_then(|name| {
                                MACRO_ENGINE_NAMES
                                    .iter()
                                    .position(|n| n.eq_ignore_ascii_case(name))
                            })
                            .or_else(|| params.get("engine").map(|&v| v.round() as usize))
                            .unwrap_or(0);
                        let mut synth = MacroSynth24::new(eng);
                        for (k, &v) in params {
                            let _ = synth.set_param(k, &ControlValue::Float { value: v });
                        }
                        Ok(Box::new(synth))
                    }
                    other => Err(anyhow::anyhow!(
                        "unknown NativeSynth model_id '{other}' (available: forge37, macro24)"
                    )),
                };
                Some(res)
            }
            SoundSource::LiveDsp { script, params } => {
                let res = LiveDspSynth::compile(script, params, project.project_seed)
                    .map(|s| Box::new(s) as Box<dyn UniversalSynth>);
                Some(res)
            }
            SoundSource::SoundFont {
                sf2_path,
                bank,
                program,
                params,
            } => {
                let p = PathBuf::from(sf2_path);
                let full = if p.is_absolute() {
                    p
                } else {
                    project_dir.join(p)
                };
                let res = SoundFontSynth::from_file(&full, *bank, *program).map(|mut s| {
                    for (k, &v) in params {
                        let _ = s.set_param(k, &ControlValue::Float { value: v });
                    }
                    Box::new(s) as Box<dyn UniversalSynth>
                });
                Some(res)
            }
            _ => None,
        }
    }

    fn build_fx(&self, slot: &FxSlot, sample_rate: u32) -> Option<Box<dyn TrackFx>> {
        build_fx_from_slot(slot, sample_rate)
    }
}

/// Register all Phase 4 native synths, live DSP script engine, SoundFont host, and
/// `fundsp` FX + sidechain rack with `audio-core` (safe to call repeatedly).
pub fn register_builtin_synths() {
    register_plugin_factory(Box::new(BuiltinSynthFactory));
}
