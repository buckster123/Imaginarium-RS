//! Oddball, Physical Modeling & Retro Chip Synth Fleet (Phase 8):
//! - `Airway-Vox`: Physical vocal tract & alien syrinx (`formants_hz`, `voicing_ratio`)
//! - `WestCoast-Fold`: Complex dual-osc TZFM + wavefolder + WDF optical vactrol LPG
//! - `Resonator-Modal`: 24-mode damped physical acoustic body (strings, marimba, bell, glass)
//! - `Aether-Cloud`: Real-time 16-grain stereo texture & freeze synth + `TrackFx` diffuser
//! - `Chip-FM`: 4-op quantized console FM + 8-bit ring-mod/pulse SVF chip voice
//! - `Subharmonic-Swarm`: Undertone dividers (`f/2..f/7`) + 8-osc ribbon detune swarm
//! - `Chaos-Attractor`: 4x oversampled RK4 Lorenz/Rössler/Chua strange attractor + pitch-lock

pub mod aether_cloud;
pub mod airway_vox;
pub mod chaos_attractor;
pub mod chip_fm;
pub mod resonator_modal;
pub mod subharmonic_swarm;
pub mod westcoast_fold;

pub use aether_cloud::{AetherCloudFx, AetherCloudSynth};
pub use airway_vox::AirwayVoxSynth;
pub use chaos_attractor::ChaosAttractorSynth;
pub use chip_fm::ChipFmSynth;
pub use resonator_modal::ResonatorModalSynth;
pub use subharmonic_swarm::SubharmonicSwarmSynth;
pub use westcoast_fold::WestCoastFoldSynth;
