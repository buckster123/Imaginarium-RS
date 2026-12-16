//! Pure-Rust studio FX modules (MIT Airwindows ports, plus upcoming Phase 3 NAM & IR convolver).

pub mod airwindows;

pub use airwindows::{
    build_airwindows_fx, AwConsole8BusFx, AwConsole8ChannelFx, AwDensityFx, AwGalacticFx,
    AwPurestDriveFx, AwToTapeFx,
};
