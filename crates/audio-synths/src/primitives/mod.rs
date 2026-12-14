//! Reusable pure-Rust Virtual Analog DSP primitives shared across every
//! classic, oddball, and post-human synth in `crates/audio-synths`.

pub mod env_dahdsr;
pub mod glide;
pub mod ladder_zdf;
pub mod lfo;
pub mod osc_blep;
pub mod oversample;
pub mod saturator;
pub mod voice_alloc;
pub mod wdf;

pub use env_dahdsr::{Dahdsr, DahdsrParams};
pub use glide::{midi_note_to_hz, Glide, GlideMode};
pub use ladder_zdf::ZdfLadder;
pub use lfo::{AudioRateLfo, LfoWave};
pub use osc_blep::{poly_blamp, poly_blep, MorphVco, NoiseGen};
pub use oversample::Oversampler4x;
pub use saturator::{AdaaMultidrive, DcBlocker};
pub use voice_alloc::{NoteStack, VoiceMode};
pub use wdf::{VactrolMode, WdfDiodeClipper, WdfOpticalVactrol};
