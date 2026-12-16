//! Classic Virtual Analog & Digital Instrument Fleet (Phase 4 + Phase 5):
//! - `Forge-37`: Paraphonic 4-stage nonlinear VA flagship (30 presets + morphing)
//! - `Circuit-Drums`: Pure-circuit 808/909 analog drum synthesizer
//! - `Acid-Diode`: 18 dB/oct nonlinear diode ladder + slide + velocity accent
//! - `FM-6Op`: 6-operator 32-algorithm FM + `.syx` cartridge parser
//! - `Phase-Warp`: CZ-class Phase Distortion + 4-corner 2D XY Vector Wavetable
//! - `Juno-BBD`: 8-voice DCO + HPF + OTA LPF + Dual-LFO Stereo BBD Chorus

pub mod acid_diode;
pub mod circuit_drums;
pub mod fm_6op;
pub mod forge37;
pub mod forge37_presets;
pub mod juno_bbd;
pub mod phase_warp;
pub mod wavetable_pro;

pub use acid_diode::AcidDiodeSynth;
pub use circuit_drums::CircuitDrumsSynth;
pub use fm_6op::{get_fm6op_preset, parse_syx_bank, Fm6OpPatch, Fm6OpSynth, FM6OP_PRESET_NAMES};
pub use forge37::{Forge37Params, Forge37Synth};
pub use forge37_presets::{
    get_forge37_preset, list_forge37_presets, morph_forge37_presets, Forge37PresetInfo,
};
pub use juno_bbd::JunoBbdSynth;
pub use phase_warp::PhaseWarpSynth;
pub use wavetable_pro::{
    WarpMode, WavetableBank, WavetableProSynth, WAVETABLE_BANK_NAMES, WT_FRAME_LEN,
};
