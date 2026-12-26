//! Imaginarium Audio Forge — VA Primitives, Flagship `Forge-37`,
//! 24-Engine MacroSynth (`mi-plaits-dsp`), `.sf2` SoundFont (`rustysynth`),
//! Sandboxed Live Runtime DSP Script Engine, and `fundsp` FX + Sidechain Rack (Phase 4).

pub mod classic;
pub mod fx;
pub mod live_dsp;
pub mod novel;
pub mod oddball;
pub mod primitives;

use std::path::{Path, PathBuf};

use audio_core::{
    register_plugin_factory, AudioPluginFactory, AudioProject, ControlValue, FxSlot,
    InstrumentManifest, SoundSource, Track, TrackFx, UniversalSynth,
};
use serde::{Deserialize, Serialize};

pub use classic::{
    get_fm6op_preset, get_forge37_preset, list_forge37_presets, morph_forge37_presets,
    parse_syx_bank, AcidDiodeSynth, CircuitDrumsSynth, Fm6OpPatch, Fm6OpSynth, Forge37Params,
    Forge37PresetInfo, Forge37Synth, JunoBbdSynth, PhaseWarpSynth, WarpMode, WavetableBank,
    WavetableProSynth, FM6OP_PRESET_NAMES, WAVETABLE_BANK_NAMES, WT_FRAME_LEN,
};
pub use fx::{
    build_airwindows_fx, build_convolver_fx, build_mastering_fx, build_nam_fx, inspect_nam_file,
    inspect_nam_model, load_ir_wav, synthesize_builtin_ir, AwConsole8BusFx, AwConsole8ChannelFx,
    AwDensityFx, AwGalacticFx, AwPurestDriveFx, AwToTapeFx, ConvolverEngineKind, DynamicEq3Fx,
    IrConvolverFx, NamCaptureFx, NamCaptureMetadata, TruePeakLimiterFx,
};
pub use live_dsp::{
    build_fx_from_slot, compile_dsp_script, CompiledDspScript, LiveDspSynth, MacroSynth24,
    SoundFontSynth, MACRO_ENGINE_NAMES,
};
pub use novel::{
    analyze_acoustic_dna, breed_chimera_genome, evolve_hyper_matrix, get_chimera_preset,
    get_hyper_matrix_preset, render_chimera_audition_wav, AcousticDna, AttackProfile,
    ChimeraGenome, ChimeraSpliceSynth, ChronoFoldFx, ChronoMode, EigenMeshSynth, EvolveMetrics,
    EvolveRequest, EvolveResult, EvolveTarget, EvolvedCandidate, HyperMatrixGenome,
    HyperMatrixSynth, PartialFlockSynth, CHIMERA_PRESETS, HYPER_MATRIX_PRESETS,
};
pub use oddball::{
    AetherCloudFx, AetherCloudSynth, AirwayVoxSynth, ChaosAttractorSynth, ChipFmSynth,
    ResonatorModalSynth, SubharmonicSwarmSynth, WestCoastFoldSynth,
};
pub use primitives::{
    adaa1_diode, adaa1_fold, adaa1_softclip, adaa1_tanh, unison_voice_spread, Adaa1Diode,
    Adaa1Fold, Adaa1SoftClip, Adaa1Tanh, Adaa2SoftClip, AnalogDrift, OversampleQuality,
    Oversampler2x, Oversampler4x, SvfOutputs, VactrolMode, WdfDiodeClipper, WdfOpticalVactrol,
    ZdfSvf,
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

/// List all registered native Phase 4 + Phase 5 synth models.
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
            model_id: "circuit_drums".into(),
            display_name: "Circuit-Drums Analog Drum Lab".into(),
            category: "analog_drums".into(),
            max_polyphony: 10,
            preset_count: 0,
            description: "Pure-circuit analog drum synthesizer (bridged-T kick & toms, dual-osc + noise snare, 4-tap clap, 6-osc metallic Schmitt-trigger hats with choke, rimshot, cowbell; GM MIDI notes 36..56).".into(),
        },
        SynthModelInfo {
            model_id: "acid_diode".into(),
            display_name: "Acid-Diode 18dB Bassline".into(),
            category: "va_classic".into(),
            max_polyphony: 1,
            preset_count: 0,
            description: "Monophonic acid bassline synthesizer with 4x oversampled 18 dB/oct nonlinear diode ladder filter, constant-time legato slide, velocity>=0.85 accent capacitor sweep, and ADAA overdrive.".into(),
        },
        SynthModelInfo {
            model_id: "fm_6op".into(),
            display_name: "FM-6Op 6-Operator Phase Modulation".into(),
            category: "fm_classic".into(),
            max_polyphony: 8,
            preset_count: FM6OP_PRESET_NAMES.len(),
            description: "8-voice polyphonic 6-operator 32-algorithm FM synthesizer with OP6 self-feedback, 8 built-in patches, and pure-Rust 4104-byte 32-voice .syx cartridge bank parser.".into(),
        },
        SynthModelInfo {
            model_id: "phase_warp".into(),
            display_name: "Phase-Warp PD + XY Vector".into(),
            category: "digital_classic".into(),
            max_polyphony: 8,
            preset_count: 0,
            description: "8-voice Phase Distortion (saw/square/resonant-peak piecewise phase warping) morphed seamlessly with a 4-corner 2D XY vector wavetable engine.".into(),
        },
        SynthModelInfo {
            model_id: "juno_bbd".into(),
            display_name: "Poly-BBD DCO + Stereo Chorus".into(),
            category: "va_classic".into(),
            max_polyphony: 8,
            preset_count: 0,
            description: "8-voice polyphonic DCO (saw + PWM + sub-octave + noise) into HPF, 4-pole OTA LPF, and dual-LFO bucket-brigade stereo chorus.".into(),
        },
        SynthModelInfo {
            model_id: "wavetable_pro".into(),
            display_name: "Wavetable-Pro Dual Bandlimited Synth".into(),
            category: "wavetable".into(),
            max_polyphony: 8,
            preset_count: WAVETABLE_BANK_NAMES.len(),
            description: "8-voice dual-oscillator FFT-mipmapped wavetable synthesizer (loads 2048-sample Serum/Vital .wav tables + 6 built-in 64-frame banks, PWM/Bend/HardSync/FM/Fold warp, 8-voice stereo unison, Cytomic ZDF SVF, ADAA1 drive, 3x MSEG + 2x LFO).".into(),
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
            model_id: "hyper_matrix".into(),
            display_name: "Hyper-Matrix 16x16 Self-Rewiring".into(),
            category: "post_human".into(),
            max_polyphony: 4,
            preset_count: HYPER_MATRIX_PRESETS.len(),
            description: "Post-Human 16-node continuous-topology audio-rate network (256 weights + 256 micro-delays) with Lyapunov RMS governor, Velvet LP polish, 2D DNA morphing, and rayon evolutionary genome breeding.".into(),
        },
        SynthModelInfo {
            model_id: "partial_flock".into(),
            display_name: "Partial-Flock 256-Partial Harmonic Ecology".into(),
            category: "post_human".into(),
            max_polyphony: 6,
            preset_count: 0,
            description: "Post-Human 256-partial autonomous Boids additive ecology with Attractor Lattices and Zero-EQ Spectral Anti-Collision Repulsor Fields (preset='repulsor:<track_id>').".into(),
        },
        SynthModelInfo {
            model_id: "eigen_mesh".into(),
            display_name: "Eigen-Mesh 32×32 2D FDTD Acoustic Matter".into(),
            category: "post_human".into(),
            max_polyphony: 1,
            preset_count: 0,
            description: "Post-Human 32x32 pure-Rust 2D FDTD wave-equation acoustic matter with live-sculpted tension/damping maps, cross-track drum excitation (preset='exciter:<track_id>'), and orbiting stereo Doppler pickups.".into(),
        },
        SynthModelInfo {
            model_id: "chimera_splice".into(),
            display_name: "Chimera-Splice 4-Gene Sub-Acoustic DNA".into(),
            category: "post_human".into(),
            max_polyphony: 6,
            preset_count: CHIMERA_PRESETS.len(),
            description: "Post-Human 4-gene sub-acoustic DNA cross-breeding synth (Excitation/Residual + Pitch Contour + Cepstral Body Formants + Overtone Roughness; mounts via built-in presets or 'chimera:<b64>').".into(),
        },
        SynthModelInfo {
            model_id: "airway_vox".into(),
            display_name: "Airway-Vox Physical Vocal Tract".into(),
            category: "physical_vocal".into(),
            max_polyphony: 6,
            preset_count: 0,
            description: "6-voice physical-modeling vocal tract & alien syrinx (Rosenberg glottal exciter, 4-formant tract parameterized by tongue X/Y, lip rounding, nasal coupling, tract scale).".into(),
        },
        SynthModelInfo {
            model_id: "westcoast_fold".into(),
            display_name: "WestCoast-Fold Wavefolder + WDF LPG".into(),
            category: "west_coast".into(),
            max_polyphony: 4,
            preset_count: 0,
            description: "4-voice complex dual-oscillator with linear TZFM, 2-stage smooth trigonometric wavefolder, WDF diode warmth, and nonlinear CdS optical vactrol Low-Pass Gate.".into(),
        },
        SynthModelInfo {
            model_id: "resonator_modal".into(),
            display_name: "Resonator-Modal 24-Mode Physical Body".into(),
            category: "physical_modal".into(),
            max_polyphony: 4,
            preset_count: 0,
            description: "4-voice 24-mode damped physical acoustic body (sympathetic strings, wood marimba bar, bronze temple bell, glass tube) with mallet/bow excitation and RT60 probe.".into(),
        },
        SynthModelInfo {
            model_id: "aether_cloud".into(),
            display_name: "Aether-Cloud Granular Texture Engine".into(),
            category: "granular_cloud".into(),
            max_polyphony: 6,
            preset_count: 0,
            description: "6-voice ethereal granular cloud pad & real-time 16-grain Hann-windowed shimmer/freeze texture diffuser (also available as aether_cloud TrackFx).".into(),
        },
        SynthModelInfo {
            model_id: "chip_fm".into(),
            display_name: "Chip-FM 4-Op Console & Ring-Mod".into(),
            category: "retro_chip".into(),
            max_polyphony: 6,
            preset_count: 0,
            description: "6-voice 4-operator hardware-grit console FM + 8-bit pulse/saw ring-mod voice with configurable DAC bit-depth quantization and 12 dB SVF.".into(),
        },
        SynthModelInfo {
            model_id: "subharmonic_swarm".into(),
            display_name: "Subharmonic-Swarm Undertone & 8-Osc Cloud".into(),
            category: "oddball_swarm".into(),
            max_polyphony: 4,
            preset_count: 0,
            description: "4-voice undertone series divider (f/2, f/3, f/4, f/5, f/7) blended with an 8-oscillator wide stereo detune swarm through a 24 dB ZDF ladder.".into(),
        },
        SynthModelInfo {
            model_id: "chaos_attractor".into(),
            display_name: "Chaos-Attractor RK4 Resonator".into(),
            category: "oddball_chaos".into(),
            max_polyphony: 1,
            preset_count: 0,
            description: "4x oversampled RK4 Lorenz/Rossler/Chua strange attractor coupled to a musical pitch-locking stereo waveguide resonator and velvet LP polish filter.".into(),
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
        "circuit_drums" => Some(CircuitDrumsSynth::new(42).manifest()),
        "acid_diode" => Some(AcidDiodeSynth::new(42).manifest()),
        "fm_6op" => Some(Fm6OpSynth::new(Fm6OpPatch::default()).manifest()),
        "phase_warp" => Some(PhaseWarpSynth::new().manifest()),
        "juno_bbd" | "poly_bbd" => Some(JunoBbdSynth::new(42).manifest()),
        "wavetable_pro" | "wt_pro" => {
            Some(WavetableProSynth::new("analog_basic", "neuro_reese", 42).manifest())
        }
        "macro24" => Some(MacroSynth24::new(0).manifest()),
        "hyper_matrix" => Some(HyperMatrixSynth::new(HyperMatrixGenome::default(), 42).manifest()),
        "partial_flock" => Some(PartialFlockSynth::new(42).manifest()),
        "eigen_mesh" => Some(EigenMeshSynth::new(42).manifest()),
        "chimera_splice" => Some(ChimeraSpliceSynth::new(ChimeraGenome::default(), 42).manifest()),
        "airway_vox" => Some(AirwayVoxSynth::new(42).manifest()),
        "westcoast_fold" => Some(WestCoastFoldSynth::new().manifest()),
        "resonator_modal" => Some(ResonatorModalSynth::new(42).manifest()),
        "aether_cloud" => Some(AetherCloudSynth::new(42).manifest()),
        "chip_fm" => Some(ChipFmSynth::new().manifest()),
        "subharmonic_swarm" => Some(SubharmonicSwarmSynth::new().manifest()),
        "chaos_attractor" => Some(ChaosAttractorSynth::new().manifest()),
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
/// audition automatically instantiates Phase 4+5 synths & `fundsp` FX + sidechains.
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
                    "circuit_drums" => {
                        let mut synth = CircuitDrumsSynth::new(project.project_seed);
                        for (k, &v) in params {
                            let _ = synth.set_param(k, &ControlValue::Float { value: v });
                        }
                        Ok(Box::new(synth))
                    }
                    "acid_diode" => {
                        let mut synth = AcidDiodeSynth::new(project.project_seed);
                        for (k, &v) in params {
                            let _ = synth.set_param(k, &ControlValue::Float { value: v });
                        }
                        Ok(Box::new(synth))
                    }
                    "fm_6op" => resolve_fm6op_patch(preset.as_deref(), project_dir).map(|patch| {
                        let mut synth = Fm6OpSynth::new(patch);
                        for (k, &v) in params {
                            let _ = synth.set_param(k, &ControlValue::Float { value: v });
                        }
                        Box::new(synth) as Box<dyn UniversalSynth>
                    }),
                    "phase_warp" => {
                        let mut synth = PhaseWarpSynth::new();
                        for (k, &v) in params {
                            let _ = synth.set_param(k, &ControlValue::Float { value: v });
                        }
                        Ok(Box::new(synth))
                    }
                    "juno_bbd" | "poly_bbd" => {
                        let mut synth = JunoBbdSynth::new(project.project_seed);
                        for (k, &v) in params {
                            let _ = synth.set_param(k, &ControlValue::Float { value: v });
                        }
                        Ok(Box::new(synth))
                    }
                    "wavetable_pro" | "wt_pro" => {
                        let bank_spec = preset.as_deref().unwrap_or("neuro_reese");
                        let init: anyhow::Result<WavetableProSynth> =
                            if bank_spec.to_ascii_lowercase().ends_with(".wav") {
                                let p = PathBuf::from(bank_spec);
                                let full = if p.is_absolute() {
                                    p
                                } else {
                                    project_dir.join(p)
                                };
                                let mut s = WavetableProSynth::new(
                                    "analog_basic",
                                    "cyber_glass",
                                    project.project_seed,
                                );
                                s.load_wavetable_a(&full).map(|()| s)
                            } else {
                                Ok(WavetableProSynth::new(
                                    bank_spec,
                                    "cyber_glass",
                                    project.project_seed,
                                ))
                            };
                        init.map(|mut synth| {
                            for (k, &v) in params {
                                let _ = synth.set_param(k, &ControlValue::Float { value: v });
                            }
                            Box::new(synth) as Box<dyn UniversalSynth>
                        })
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
                    "hyper_matrix" => HyperMatrixSynth::from_preset_spec(
                        preset.as_deref(),
                        project.project_seed,
                    )
                    .map(|mut synth| {
                        for (k, &v) in params {
                            let _ = synth.set_param(k, &ControlValue::Float { value: v });
                        }
                        Box::new(synth) as Box<dyn UniversalSynth>
                    }),
                    "partial_flock" => {
                        let mut synth = PartialFlockSynth::new(project.project_seed);
                        for (k, &v) in params {
                            let _ = synth.set_param(k, &ControlValue::Float { value: v });
                        }
                        Ok(Box::new(synth))
                    }
                    "eigen_mesh" => {
                        let mut synth = EigenMeshSynth::new(project.project_seed);
                        for (k, &v) in params {
                            let _ = synth.set_param(k, &ControlValue::Float { value: v });
                        }
                        Ok(Box::new(synth))
                    }
                    "chimera_splice" => ChimeraSpliceSynth::from_preset_spec(
                        preset.as_deref(),
                        project.project_seed,
                    )
                    .map(|mut synth| {
                        for (k, &v) in params {
                            let _ = synth.set_param(k, &ControlValue::Float { value: v });
                        }
                        Box::new(synth) as Box<dyn UniversalSynth>
                    }),
                    "airway_vox" => {
                        let mut synth = AirwayVoxSynth::new(project.project_seed);
                        for (k, &v) in params {
                            let _ = synth.set_param(k, &ControlValue::Float { value: v });
                        }
                        Ok(Box::new(synth))
                    }
                    "westcoast_fold" => {
                        let mut synth = WestCoastFoldSynth::new();
                        for (k, &v) in params {
                            let _ = synth.set_param(k, &ControlValue::Float { value: v });
                        }
                        Ok(Box::new(synth))
                    }
                    "resonator_modal" => {
                        let mut synth = ResonatorModalSynth::new(project.project_seed);
                        for (k, &v) in params {
                            let _ = synth.set_param(k, &ControlValue::Float { value: v });
                        }
                        Ok(Box::new(synth))
                    }
                    "aether_cloud" => {
                        let mut synth = AetherCloudSynth::new(project.project_seed);
                        for (k, &v) in params {
                            let _ = synth.set_param(k, &ControlValue::Float { value: v });
                        }
                        Ok(Box::new(synth))
                    }
                    "chip_fm" => {
                        let mut synth = ChipFmSynth::new();
                        for (k, &v) in params {
                            let _ = synth.set_param(k, &ControlValue::Float { value: v });
                        }
                        Ok(Box::new(synth))
                    }
                    "subharmonic_swarm" => {
                        let mut synth = SubharmonicSwarmSynth::new();
                        for (k, &v) in params {
                            let _ = synth.set_param(k, &ControlValue::Float { value: v });
                        }
                        Ok(Box::new(synth))
                    }
                    "chaos_attractor" => {
                        let mut synth = ChaosAttractorSynth::new();
                        for (k, &v) in params {
                            let _ = synth.set_param(k, &ControlValue::Float { value: v });
                        }
                        Ok(Box::new(synth))
                    }
                    other => Err(anyhow::anyhow!(
                        "unknown NativeSynth model_id '{other}' (available: forge37, circuit_drums, acid_diode, fm_6op, phase_warp, juno_bbd, macro24, hyper_matrix, partial_flock, eigen_mesh, chimera_splice, airway_vox, westcoast_fold, resonator_modal, aether_cloud, chip_fm, subharmonic_swarm, chaos_attractor)"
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
        let kind = slot.kind.trim().to_ascii_lowercase();
        let chrono_mode = match kind.as_str() {
            "chrono_pre_reverb" | "pre_reverb" => Some(ChronoMode::PreReverb),
            "chrono_carve" | "predictive_carve" => Some(ChronoMode::PredictiveCarve),
            "chrono_lens" | "time_lens" => Some(ChronoMode::TimeLens),
            "chrono_fold" => {
                let m = slot.params.get("mode").copied().unwrap_or(0.0).round() as i32;
                Some(match m {
                    1 => ChronoMode::PredictiveCarve,
                    2 => ChronoMode::TimeLens,
                    _ => ChronoMode::PreReverb,
                })
            }
            _ => None,
        };
        if let Some(mode) = chrono_mode {
            let mix = slot.params.get("mix").copied().unwrap_or(0.55) as f32;
            let decay = slot.params.get("decay").copied().unwrap_or(0.76) as f32;
            let lookahead_ms = slot.params.get("lookahead_ms").copied().unwrap_or(24.0) as f32;
            let depth = slot.params.get("depth").copied().unwrap_or(0.78) as f32;
            let threshold = slot.params.get("threshold").copied().unwrap_or(0.08) as f32;
            return Some(Box::new(ChronoFoldFx::new(
                mode,
                sample_rate,
                mix,
                decay,
                lookahead_ms,
                depth,
                threshold,
            )));
        }
        if kind == "aether_cloud" || kind == "granular_cloud" {
            let grain_ms = slot.params.get("grain_ms").copied().unwrap_or(95.0);
            let density = slot.params.get("density").copied().unwrap_or(0.65);
            let pitch_shift_st = slot.params.get("pitch_shift_st").copied().unwrap_or(12.0);
            let spread = slot.params.get("spread").copied().unwrap_or(0.85);
            let freeze = slot.params.get("freeze").copied().unwrap_or(0.0) >= 0.5;
            let feedback = slot.params.get("feedback").copied().unwrap_or(0.32);
            let mix = slot.params.get("mix").copied().unwrap_or(0.55);
            return Some(Box::new(AetherCloudFx::new(
                sample_rate,
                grain_ms,
                density,
                pitch_shift_st,
                spread,
                freeze,
                feedback,
                mix,
            )));
        }
        build_fx_from_slot(slot, sample_rate)
    }
}

/// Resolve an `FM-6Op` preset string:
/// - `None` -> default `epiano_tines`
/// - `"syx:<path>#<index_or_name>"` -> parses a 4104-byte 32-voice `.syx` cartridge bank
/// - built-in preset name (`epiano_tines`, `woody_fm_bass`, `crystalline_bell`, etc.)
fn resolve_fm6op_patch(preset: Option<&str>, project_dir: &Path) -> anyhow::Result<Fm6OpPatch> {
    let Some(spec) = preset.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(Fm6OpPatch::default());
    };
    if let Some(rest) = spec.strip_prefix("syx:") {
        let (path_part, selector) = match rest.split_once('#') {
            Some((p, s)) => (p.trim(), s.trim()),
            None => (rest.trim(), "0"),
        };
        let p = PathBuf::from(path_part);
        let full = if p.is_absolute() {
            p
        } else {
            project_dir.join(p)
        };
        let bytes = std::fs::read(&full)
            .map_err(|e| anyhow::anyhow!("failed to read .syx bank {}: {e}", full.display()))?;
        let bank = parse_syx_bank(&bytes)?;
        if let Ok(idx) = selector.parse::<usize>() {
            return bank.get(idx).cloned().ok_or_else(|| {
                anyhow::anyhow!(".syx patch index {idx} out of range 0..{}", bank.len())
            });
        }
        return bank
            .into_iter()
            .find(|p| p.name.eq_ignore_ascii_case(selector))
            .ok_or_else(|| {
                anyhow::anyhow!(".syx patch '{selector}' not found in {}", full.display())
            });
    }
    Ok(get_fm6op_preset(spec).unwrap_or_default())
}

/// Register all Phase 4+5 native synths, live DSP script engine, SoundFont host, and
/// `fundsp` FX + sidechain rack with `audio-core` (safe to call repeatedly).
pub fn register_builtin_synths() {
    register_plugin_factory(Box::new(BuiltinSynthFactory));
}

#[cfg(test)]
mod s3_dsp_safety_tests {
    use super::*;

    #[test]
    fn wavetable_pro_reset_determinism_and_live_dsp_nan_clamp_safety() {
        let mut wt = WavetableProSynth::new("basic_shapes", "formant_vocal", 0xABCD);
        let _ = wt.set_param("noise_level", &ControlValue::Float { value: 0.25 });
        let _ = wt.set_param("unison_voices", &ControlValue::Float { value: 4.0 });
        let _ = wt.set_param("unison_detune", &ControlValue::Float { value: 25.0 });
        wt.note_on(60, 0.9, 123);
        let mut l1 = vec![0.0f32; 512];
        let mut r1 = vec![0.0f32; 512];
        wt.process_block(48_000, &mut l1, &mut r1);

        wt.reset();
        wt.note_on(60, 0.9, 123);
        let mut l2 = vec![0.0f32; 512];
        let mut r2 = vec![0.0f32; 512];
        wt.process_block(48_000, &mut l2, &mut r2);
        assert_eq!(
            l1, l2,
            "WavetableProSynth::reset() must reseed rng & drift deterministically"
        );
        assert_eq!(r1, r2);

        // LiveDspSynth must never panic or emit NaN when clamp() / filters receive extreme or zero-div expressions.
        let mut dsp = LiveDspSynth::compile(
            "let mod_sig = sine(freq * 2.0) / 0.0; (saw(freq) + mod_sig) >> lowpass(1200, 0.8) >> clamp(1.0, -1.0)",
            &std::collections::BTreeMap::new(),
            77,
        )
        .unwrap();
        assert!(!dsp.set_param("cutoff", &ControlValue::Float { value: f64::NAN }));
        dsp.note_on_microtonal(60, 60.386, 0.85, 99);
        let mut dl = vec![0.0f32; 512];
        let mut dr = vec![0.0f32; 512];
        dsp.process_block(48_000, &mut dl, &mut dr);
        assert!(dl.iter().all(|s| s.is_finite()) && dr.iter().all(|s| s.is_finite()));
        assert!(dl.iter().any(|&s| s.abs() > 1e-4));
    }
}
