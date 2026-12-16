//! Canonical `UniversalSynth` trait, self-describing `InstrumentManifest`,
//! `ControlValue`, and `ProbeSpec` contract shared by every native synth, live DSP
//! script, and CLAP plugin adapter across Audio Forge Phases 1–9.

use serde::{Deserialize, Serialize};

/// Canonical polymorphic parameter value exchanged across MCP, CLI, HTTP, WebSocket,
/// automation lanes, and the Vue Auto-Rack.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ControlValue {
    Float {
        value: f64,
    },
    Int {
        value: i64,
    },
    Bool {
        value: bool,
    },
    Enum {
        variant: String,
    },
    Point2D {
        x: f64,
        y: f64,
    },
    Curve {
        points: Vec<(f64, f64)>,
    },
    Matrix {
        rows: usize,
        cols: usize,
        data: Vec<f32>,
    },
}

impl ControlValue {
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Float { value } => Some(*value),
            Self::Int { value } => Some(*value as f64),
            Self::Bool { value } => Some(if *value { 1.0 } else { 0.0 }),
            _ => None,
        }
    }
}

/// Self-describing parameter specification emitted in `InstrumentManifest`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ControlSpec {
    pub id: String,
    pub label: String,
    pub group: String,
    pub default: ControlValue,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variants: Vec<String>,
}

/// High-level semantic macro mapping one friendly control to multiple internal params.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MacroSpec {
    pub id: String,
    pub label: String,
    pub description: String,
    pub targets: Vec<String>,
}

/// Internal diagnostic probe exposed by an instrument (e.g., ladder saturation headroom,
/// voice polyphony count, formant frequencies, chaotic Lyapunov energy).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProbeSpec {
    pub id: String,
    pub label: String,
    pub unit: String,
    pub channels: usize,
}

/// Complete self-describing topology manifest for any instrument or CLAP wrapper.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstrumentManifest {
    pub id: String,
    pub display_name: String,
    pub category: String,
    pub max_polyphony: u8,
    pub controls: Vec<ControlSpec>,
    #[serde(default)]
    pub macros: Vec<MacroSpec>,
    #[serde(default)]
    pub probes: Vec<ProbeSpec>,
}

/// Canonical instrument trait implemented by all built-in samplers, VA classics,
/// oddball physical models, post-human synths, live DSP scripts, and CLAP wrappers.
pub trait UniversalSynth: Send {
    /// Emit this instrument's self-describing control, macro, and probe manifest.
    fn manifest(&self) -> InstrumentManifest;

    /// Trigger a note (`note` in `0..=127`, `velocity` in `0.0..=1.0`, deterministic `seed`).
    fn note_on(&mut self, note: u8, velocity: f32, seed: u64);

    /// Trigger a microtonal note with exact fractional MIDI pitch (`midi_pitch`, e.g. `64.1369`
    /// for pure just intonation or BPM-locked acoustic beating) while matching `key_id` on `note_off`.
    /// Defaults to standard `note_on(key_id, ...)` for synths that don't override fractional tuning.
    fn note_on_microtonal(&mut self, key_id: u8, midi_pitch: f64, velocity: f32, seed: u64) {
        let _ = midi_pitch;
        self.note_on(key_id, velocity, seed);
    }

    /// Release an active note.
    fn note_off(&mut self, note: u8);

    /// Apply a canonical parameter mutation by control ID.
    fn set_param(&mut self, param_id: &str, value: &ControlValue) -> bool;

    /// Render one deterministic stereo block (`out_l.len() == out_r.len()`).
    /// Must perform **zero heap allocations** and never emit `NaN` or `Inf`.
    fn process_block(&mut self, sample_rate: u32, out_l: &mut [f32], out_r: &mut [f32]);

    /// Optional cross-track audio sidechain input fed prior to each block during rendering
    /// (powers `Partial-Flock` zero-EQ Spectral Anti-Collision Repulsor Fields and `Eigen-Mesh`
    /// live cross-track excitation). Default is a no-op.
    fn feed_sidechain_block(&mut self, _sample_rate: u32, _sc_l: &[f32], _sc_r: &[f32]) {}

    /// Read an internal diagnostic probe by ID (powers full-duplex audition & Mk2 visuals).
    fn read_probe(&self, _probe_id: &str) -> Option<Vec<f32>> {
        None
    }

    /// Reset all voices, envelopes, and filter states cleanly for deterministic re-renders.
    fn reset(&mut self);
}

/// Stereo track/bus effect processor with optional latency-aligned sidechain key input
/// AND optional full-timeline retrocausal offline pass (Phase 7 `Chrono-Fold`).
pub trait TrackFx: Send {
    fn process_in_place(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        sidechain: Option<(&[f32], &[f32])>,
    );

    /// Optional full-timeline offline pass with full future lookahead (`left.len() == right.len()`).
    /// Return `true` if handled in-place across the entire track buffer (skipping forward block loop).
    fn process_offline_full(
        &mut self,
        _left: &mut [f32],
        _right: &mut [f32],
        _sidechain: Option<(&[f32], &[f32])>,
    ) -> bool {
        false
    }

    /// Optional real-time parameter update for song-level FX automation lanes.
    /// Returns `true` if `param_id` was recognized and applied.
    fn set_param(&mut self, _param_id: &str, _value: f64) -> bool {
        false
    }
}

/// Pluggable factory registered by `crates/audio-synths` (and future `crates/audio-clap`)
/// so `audio-core` can instantiate native VA synths, live DSP scripts, SoundFonts, and
/// `fundsp` FX without circular crate dependencies.
pub trait AudioPluginFactory: Send + Sync {
    fn build_synth(
        &self,
        project: &crate::types::AudioProject,
        track: &crate::types::Track,
        project_dir: &std::path::Path,
    ) -> Option<anyhow::Result<Box<dyn UniversalSynth>>>;

    fn build_fx(&self, slot: &crate::types::FxSlot, sample_rate: u32) -> Option<Box<dyn TrackFx>>;
}

static PLUGIN_FACTORY: std::sync::OnceLock<Box<dyn AudioPluginFactory>> =
    std::sync::OnceLock::new();

/// Register the workspace's synth & FX factory (idempotent; first registration wins).
pub fn register_plugin_factory(factory: Box<dyn AudioPluginFactory>) {
    let _ = PLUGIN_FACTORY.set(factory);
}

/// Access the registered plugin factory, if any.
pub fn plugin_factory() -> Option<&'static dyn AudioPluginFactory> {
    PLUGIN_FACTORY.get().map(|b| b.as_ref())
}
