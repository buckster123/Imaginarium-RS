//! Pure-Rust studio FX modules (MIT Airwindows ports, Milestone 2 mastering/dynamics,
//! and Milestone 3 Neural Amp Modeler `nam-rs` + Zero-Latency `fft-convolver`).

pub mod airwindows;
pub mod convolver_node;
pub mod mastering;
pub mod nam_node;

pub use airwindows::{
    build_airwindows_fx, AwConsole8BusFx, AwConsole8ChannelFx, AwDensityFx, AwGalacticFx,
    AwPurestDriveFx, AwToTapeFx,
};
pub use convolver_node::{
    build_convolver_fx, load_ir_wav, synthesize_builtin_ir, ConvolverEngineKind, IrConvolverFx,
};
pub use mastering::{build_mastering_fx, DynamicEq3Fx, TruePeakLimiterFx};
pub use nam_node::{
    build_nam_fx, inspect_nam_file, inspect_nam_model, NamCaptureFx, NamCaptureMetadata,
};
