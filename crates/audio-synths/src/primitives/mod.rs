//! Reusable pure-Rust Virtual Analog DSP primitives shared across every
//! classic, oddball, and post-human synth in `crates/audio-synths`.

pub mod adaa;
pub mod drift;
pub mod env_dahdsr;
pub mod glide;
pub mod ladder_zdf;
pub mod lfo;
pub mod osc_blep;
pub mod oversample;
pub mod saturator;
pub mod svf_zdf;
pub mod voice_alloc;
pub mod wdf;

pub use adaa::{
    adaa1_diode, adaa1_fold, adaa1_softclip, adaa1_tanh, Adaa1Diode, Adaa1Fold, Adaa1SoftClip,
    Adaa1Tanh, Adaa2SoftClip,
};
pub use drift::{unison_voice_spread, AnalogDrift};
pub use env_dahdsr::{Dahdsr, DahdsrParams};
pub use glide::{midi_note_to_hz, Glide, GlideMode};
pub use ladder_zdf::ZdfLadder;
pub use lfo::{AudioRateLfo, LfoWave};
pub use osc_blep::{poly_blamp, poly_blep, MorphVco, NoiseGen};
pub use oversample::{OversampleQuality, Oversampler2x, Oversampler4x};
pub use saturator::{AdaaMultidrive, DcBlocker};
pub use svf_zdf::{SvfOutputs, ZdfSvf};
pub use voice_alloc::{NoteStack, VoiceMode};
pub use wdf::{VactrolMode, WdfDiodeClipper, WdfOpticalVactrol};
