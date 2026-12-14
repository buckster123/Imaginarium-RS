//! Live Runtime DSP & Open-Source Synthesis Modules:
//! - `MacroSynth24` (`mi-plaits-dsp` MIT 24-engine macro oscillator)
//! - `SoundFontSynth` (`rustysynth` MIT `.sf2` player)
//! - `LiveDspSynth` (sandboxed pure-Rust FunDSP-style algebraic live DSP script engine)
//! - `build_fx_from_slot` (`fundsp` studio FX + latency-aligned sidechain compressor)

pub mod fx_rack;
pub mod macro_synth;
pub mod script_eval;
pub mod soundfont;

pub use fx_rack::build_fx_from_slot;
pub use macro_synth::{MacroSynth24, MACRO_ENGINE_NAMES};
pub use script_eval::{compile_dsp_script, CompiledDspScript, LiveDspSynth};
pub use soundfont::SoundFontSynth;
