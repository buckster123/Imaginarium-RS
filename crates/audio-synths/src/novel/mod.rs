//! Post-Human Instruments (Phase 7 + Phase 9):
//! - `Hyper-Matrix`: 16×16 continuous-topology audio-rate self-rewiring synth + Lyapunov RMS governor + Velvet LP polish
//! - `evolve`: Parallel `rayon` closed-loop evolutionary sound discovery (`audio_evolve_instrument`)
//! - `Chrono-Fold`: Non-causal retrocausal offline FX (`pre_reverb`, `predictive_carve`, `time_lens`)
//! - `Partial-Flock`: 256-partial autonomous Boids harmonic ecology + Zero-EQ Spectral Anti-Collision Repulsor Field
//! - `Eigen-Mesh`: Live-sculpted 32×32 pure-Rust 2D FDTD wave-equation acoustic matter + orbiting stereo Doppler pickups
//! - `Chimera-Splice`: 4-gene sub-acoustic DNA cross-breeding (`realfft` sinusoidal/residual/cepstral/pitch)

pub mod chimera_splice;
pub mod chrono_fold;
pub mod eigen_mesh;
pub mod evolve;
pub mod hyper_matrix;
pub mod partial_flock;

pub use chimera_splice::{
    analyze_acoustic_dna, breed_chimera_genome, get_chimera_preset, render_chimera_audition_wav,
    AcousticDna, ChimeraGenome, ChimeraSpliceSynth, CHIMERA_PRESETS,
};
pub use chrono_fold::{ChronoFoldFx, ChronoMode};
pub use eigen_mesh::EigenMeshSynth;
pub use evolve::{
    evolve_hyper_matrix, AttackProfile, EvolveMetrics, EvolveRequest, EvolveResult, EvolveTarget,
    EvolvedCandidate,
};
pub use hyper_matrix::{
    get_hyper_matrix_preset, HyperMatrixGenome, HyperMatrixSynth, HYPER_MATRIX_PRESETS,
};
pub use partial_flock::PartialFlockSynth;
