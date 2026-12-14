//! Classic Virtual Analog instrument fleet (Phase 4: flagship `Forge-37`; Phase 5 adds
//! `Circuit-Drums`, `Acid-Diode`, `FM-6Op`, `Phase-Warp`, `Juno-BBD`).

pub mod forge37;
pub mod forge37_presets;

pub use forge37::{Forge37Params, Forge37Synth};
pub use forge37_presets::{
    get_forge37_preset, list_forge37_presets, morph_forge37_presets, Forge37PresetInfo,
};
