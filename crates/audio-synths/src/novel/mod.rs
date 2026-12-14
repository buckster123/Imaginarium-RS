//! Post-Human Tier 1 (Phase 7):
//! - `Hyper-Matrix`: 16x16 continuous-topology audio-rate self-rewiring synth + Lyapunov RMS governor
//! - `evolve`: Parallel `rayon` closed-loop evolutionary sound discovery (`audio_evolve_instrument`)
//! - `Chrono-Fold`: Non-causal retrocausal offline FX (`pre_reverb`, `predictive_carve`, `time_lens`)

pub mod chrono_fold;
pub mod evolve;
pub mod hyper_matrix;

pub use chrono_fold::{ChronoFoldFx, ChronoMode};
pub use evolve::{
    evolve_hyper_matrix, AttackProfile, EvolveMetrics, EvolveRequest, EvolveResult, EvolveTarget,
    EvolvedCandidate,
};
pub use hyper_matrix::{
    get_hyper_matrix_preset, HyperMatrixGenome, HyperMatrixSynth, HYPER_MATRIX_PRESETS,
};
