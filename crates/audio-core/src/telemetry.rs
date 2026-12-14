//! Reserved Mk1 → Mk2 real-time telemetry contract (`LiveTelemetryFrame` + `LookaheadCue`).
//!
//! Vue Mix HUD consumes this stream in Audio Forge Mk1 (Phase 6), and
//! `crates/visual-forge` (Mk2 Visual Forge) subscribes to the exact same payload
//! with zero schema refactoring.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Read-only real-time frame emitted during playback or summarized at offline render end.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LiveTelemetryFrame {
    pub project_id: String,
    pub beat_pos: f64,
    pub bpm: f64,
    /// Left / right peak levels in dBFS.
    pub master_peak_db: [f32; 2],
    /// 7-band master energy snapshot (sub, bass, low_mid, mid, upper_mid, presence, air).
    pub master_bands_7: [f32; 7],
    /// Per-track RMS/envelope level (`0.0..=1.0`).
    #[serde(default)]
    pub track_envelopes: BTreeMap<String, f32>,
    /// Internal synth probe vectors keyed by `"<track_id>.<probe_id>"`.
    #[serde(default)]
    pub synth_probes: BTreeMap<String, Vec<f32>>,
    /// Optional non-causal lookahead cue (used by Chrono-Fold & Mk2 Chrono-Visuals).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lookahead: Option<LookaheadCue>,
}

/// Optional predictive lookahead cue computed ahead of upcoming section transitions.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LookaheadCue {
    pub beats_to_next_section: f64,
    pub next_section_energy_delta: f32,
    #[serde(default)]
    pub upcoming_onsets_ms: Vec<f32>,
}
