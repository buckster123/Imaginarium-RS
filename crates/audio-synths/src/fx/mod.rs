//! Pure-Rust studio FX modules (MIT Airwindows ports, Milestone 2 mastering/dynamics,
//! plus upcoming Milestone 3 NAM & IR convolver).

pub mod airwindows;
pub mod mastering;

pub use airwindows::{
    build_airwindows_fx, AwConsole8BusFx, AwConsole8ChannelFx, AwDensityFx, AwGalacticFx,
    AwPurestDriveFx, AwToTapeFx,
};
pub use mastering::{build_mastering_fx, DynamicEq3Fx, TruePeakLimiterFx};
