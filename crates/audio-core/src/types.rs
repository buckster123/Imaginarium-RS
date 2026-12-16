//! Core data model for Imaginarium Audio Forge (`AudioProject`, patterns, tracks,
//! buses, sample assets, `LockMode`, and `DuplexEvent`).

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// Canonical internal engine sample rate (aligns cleanly with video pipelines & 48 kHz masters).
pub const CANONICAL_SAMPLE_RATE: u32 = 48_000;
/// Fixed offline & live render block size in sample frames.
pub const BLOCK_SIZE: usize = 256;

pub type ProjectId = String;
pub type TrackId = String;
pub type PatternId = String;
pub type SampleId = String;
pub type BusId = String;
pub type ParamPath = String;

/// Operator dispatching a command or mutation on the unified full-duplex bus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Actor {
    #[default]
    Agent,
    Human,
}

/// Human-controllable co-editing lock policy on any canonical parameter/track path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LockMode {
    /// Agent may edit freely.
    #[default]
    Unlocked,
    /// Agent may edit, but engine returns a warning + emits `DuplexEvent::SoftGuardCrossed`.
    SoftGuard,
    /// Agent writes are rejected (`DuplexEvent::LockRejected`); human edits still succeed.
    HardLock,
}

/// Full-duplex event emitted into the project's inbox whenever humans edit, locks
/// block/warn an agent, checkpoints roll back, or audio renders finish.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum DuplexEvent {
    HumanGesture {
        at: DateTime<Utc>,
        path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        value: Option<f64>,
        detail: String,
    },
    LockChanged {
        at: DateTime<Utc>,
        actor: Actor,
        path: String,
        mode: LockMode,
    },
    LockRejected {
        at: DateTime<Utc>,
        actor: Actor,
        path: String,
        detail: String,
    },
    SoftGuardCrossed {
        at: DateTime<Utc>,
        actor: Actor,
        path: String,
        detail: String,
    },
    CheckpointCreated {
        at: DateTime<Utc>,
        checkpoint_id: String,
        label: String,
    },
    CheckpointRolledBack {
        at: DateTime<Utc>,
        checkpoint_id: String,
    },
    RenderCompleted {
        at: DateTime<Utc>,
        start_beat: f64,
        end_beat: f64,
        sha256: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        library_job_id: Option<String>,
    },
    /// Emitted when a human mic take or sample asset is ingested & analyzed in Sample Forge.
    SampleCaptured {
        at: DateTime<Utc>,
        sample_id: SampleId,
        duration_s: f64,
        root_note: u8,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        detected_notes: Vec<String>,
        transient_count: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note: Option<String>,
    },
}

/// Root project document persisted as `project.json` and mutated exclusively via `AudioCommand`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioProject {
    pub id: ProjectId,
    pub name: String,
    #[serde(default = "default_sample_rate")]
    pub sample_rate: u32,
    #[serde(default = "default_seed")]
    pub project_seed: u64,
    #[serde(default = "default_bpm_map")]
    pub bpm_map: Vec<TempoPoint>,
    #[serde(default = "default_time_sig")]
    pub time_sig: (u8, u8),
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_hint: Option<String>,
    #[serde(default)]
    pub sample_vault: BTreeMap<SampleId, SampleAsset>,
    #[serde(default)]
    pub patterns: BTreeMap<PatternId, Pattern>,
    #[serde(default)]
    pub tracks: BTreeMap<TrackId, Track>,
    #[serde(default)]
    pub buses: BTreeMap<BusId, Bus>,
    #[serde(default)]
    pub master_gain_db: f32,
    #[serde(default)]
    pub master_fx: Vec<FxSlot>,
    /// Song/track-level multi-bar automation lanes (`track.<id>.inst.<p>`, `track.<id>.fx.<fid>.<p>`,
    /// `track.<id>.gain_db`, `track.<id>.pan`, `track.<id>.send.<bid>.gain_db`, `master.gain_db`,
    /// `master.fx.<fid>.<p>`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub automation_lanes: Vec<AutomationLane>,
    /// Optional project-wide default groove template (overridable per-track via `track.groove`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub groove: Option<GrooveConfig>,
    /// User Asset Firewall manifest: explicit provenance entries for external `.nam`, `.wav` IR,
    /// `.sfz`, `.sf2`, `.clap`, or `.vst3` assets referenced by this project.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub asset_provenance: Vec<AssetProvenanceEntry>,
    /// Optional Phase 7 `Ratio-Gravity` spring-physics microtonal tuning & BPM-locked beating solver.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tuning: Option<crate::tuning::RatioGravityConfig>,
    /// Canonical parameter/track path -> active LockMode (`track.<id>`, `track.<id>.inst.<param>`, etc.).
    #[serde(default)]
    pub locks: BTreeMap<String, LockMode>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

fn default_sample_rate() -> u32 {
    CANONICAL_SAMPLE_RATE
}
fn default_seed() -> u64 {
    0xC457_0B42_0001
}
fn default_bpm_map() -> Vec<TempoPoint> {
    vec![TempoPoint {
        beat: 0.0,
        bpm: 128.0,
    }]
}
fn default_time_sig() -> (u8, u8) {
    (4, 4)
}

impl AudioProject {
    pub fn new(id: impl Into<String>, name: impl Into<String>, bpm: f64, seed: u64) -> Self {
        let now = Utc::now();
        Self {
            id: id.into(),
            name: name.into(),
            sample_rate: CANONICAL_SAMPLE_RATE,
            project_seed: seed,
            bpm_map: vec![TempoPoint {
                beat: 0.0,
                bpm: bpm.clamp(30.0, 300.0),
            }],
            time_sig: (4, 4),
            key_hint: None,
            sample_vault: BTreeMap::new(),
            patterns: BTreeMap::new(),
            tracks: BTreeMap::new(),
            buses: BTreeMap::new(),
            master_gain_db: 0.0,
            master_fx: Vec::new(),
            automation_lanes: Vec::new(),
            groove: None,
            asset_provenance: Vec::new(),
            tuning: None,
            locks: BTreeMap::new(),
            created_at: now,
            updated_at: now,
        }
    }

    /// Return the active tempo in BPM at `beat` (stepwise lookup over sorted `bpm_map`).
    pub fn bpm_at(&self, beat: f64) -> f64 {
        let mut active = 128.0;
        for pt in &self.bpm_map {
            if pt.beat <= beat + 1e-9 {
                active = pt.bpm.clamp(30.0, 300.0);
            }
        }
        active
    }

    /// Check the strictest `LockMode` applying to `path` (exact match or ancestor prefix match).
    pub fn effective_lock(&self, path: &str) -> LockMode {
        let mut strongest = LockMode::Unlocked;
        for (locked_path, &mode) in &self.locks {
            let matches = path == locked_path
                || (path.starts_with(locked_path.as_str())
                    && path.as_bytes().get(locked_path.len()) == Some(&b'.'));
            if matches {
                match (strongest, mode) {
                    (_, LockMode::HardLock) => return LockMode::HardLock,
                    (LockMode::Unlocked, LockMode::SoftGuard) => strongest = LockMode::SoftGuard,
                    _ => {}
                }
            }
        }
        strongest
    }

    /// Collect deduplicated provenance records for all external assets referenced by this project
    /// (`.nam` captures, `.wav` IRs, `.sf2`/`.sfz` instruments, external samples, `.clap`/`.vst3` plugins).
    /// Returns an empty vector when the project is 100% Built-in Pure-Rust.
    pub fn collect_asset_provenance(&self) -> Vec<AssetProvenanceEntry> {
        let mut out: Vec<AssetProvenanceEntry> = self.asset_provenance.clone();
        let mut push_unique = |kind: &str, path: &str, license_hint: Option<&str>| {
            if path.is_empty() || path.starts_with("builtin:") {
                return;
            }
            if !out.iter().any(|e| e.kind == kind && e.path == path) {
                out.push(AssetProvenanceEntry {
                    kind: kind.to_string(),
                    path: path.to_string(),
                    license_hint: license_hint.map(str::to_string),
                });
            }
        };

        for sample in self.sample_vault.values() {
            push_unique("sample", &sample.file_path, Some("user_supplied"));
        }
        for track in self.tracks.values() {
            match &track.source {
                SoundSource::SoundFont { sf2_path, .. } => {
                    push_unique("sf2", sf2_path, Some("user_supplied"));
                }
                SoundSource::SfzInstrument { sfz_path, .. } => {
                    push_unique("sfz", sfz_path, Some("user_supplied"));
                }
                SoundSource::ClapPlugin { plugin_path, .. } => {
                    let kind = if plugin_path.to_ascii_lowercase().ends_with(".vst3") {
                        "vst3"
                    } else {
                        "clap"
                    };
                    push_unique(kind, plugin_path, Some("user_supplied"));
                }
                _ => {}
            }
            for slot in &track.fx {
                if let Some(ref p) = slot.asset_path {
                    let k = match slot.kind.to_ascii_lowercase().as_str() {
                        "nam_capture" | "nam" => "nam_capture",
                        "ir_convolver" | "convolver" | "ir" => "ir_wav",
                        _ => "fx_asset",
                    };
                    push_unique(k, p, Some("user_supplied"));
                }
            }
        }
        for bus in self.buses.values() {
            for slot in &bus.fx {
                if let Some(ref p) = slot.asset_path {
                    let k = match slot.kind.to_ascii_lowercase().as_str() {
                        "nam_capture" | "nam" => "nam_capture",
                        "ir_convolver" | "convolver" | "ir" => "ir_wav",
                        _ => "fx_asset",
                    };
                    push_unique(k, p, Some("user_supplied"));
                }
            }
        }
        for slot in &self.master_fx {
            if let Some(ref p) = slot.asset_path {
                let k = match slot.kind.to_ascii_lowercase().as_str() {
                    "nam_capture" | "nam" => "nam_capture",
                    "ir_convolver" | "convolver" | "ir" => "ir_wav",
                    _ => "fx_asset",
                };
                push_unique(k, p, Some("user_supplied"));
            }
        }
        out
    }

    /// Returns `true` when this project uses zero external third-party files/plugins.
    pub fn is_pure_builtin(&self) -> bool {
        self.collect_asset_provenance().is_empty()
    }
}

/// User Asset Firewall provenance entry recorded in `AudioProject` and checkpoints.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssetProvenanceEntry {
    /// Asset kind: `"nam_capture"`, `"ir_wav"`, `"sfz"`, `"sf2"`, `"wavetable"`, `"sample"`, `"clap"`, `"vst3"`.
    pub kind: String,
    /// File path or external asset identifier.
    pub path: String,
    /// Optional license hint (`"cc0"`, `"mit"`, `"user_supplied"`, `"commercial"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license_hint: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TempoPoint {
    pub beat: f64,
    pub bpm: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SampleAsset {
    pub id: SampleId,
    /// Relative path inside project directory or absolute path to cooked 48 kHz WAV file.
    pub file_path: String,
    /// Optional immutable raw source WAV path for non-destructive `SampleOp` re-cooking.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_file_path: Option<String>,
    /// Optional `library:{job_id}` provenance reference when ingested from Imaginarium Library.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library_ref: Option<String>,
    #[serde(default)]
    pub sample_rate: u32,
    #[serde(default)]
    pub channels: u16,
    #[serde(default)]
    pub duration_s: f64,
    #[serde(default = "default_root_note")]
    pub root_note: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detected_pitch_hz: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimated_bpm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loop_start_frame: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loop_end_frame: Option<usize>,
    /// Ordered non-destructive `SampleOp` recipe chain (serialized JSON for crate decoupling).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recipe: Vec<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

fn default_root_note() -> u8 {
    60
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Adsr {
    #[serde(default = "default_attack_s")]
    pub attack_s: f32,
    #[serde(default = "default_decay_s")]
    pub decay_s: f32,
    #[serde(default = "default_sustain")]
    pub sustain: f32,
    #[serde(default = "default_release_s")]
    pub release_s: f32,
}

fn default_attack_s() -> f32 {
    0.004
}
fn default_decay_s() -> f32 {
    0.12
}
fn default_sustain() -> f32 {
    0.75
}
fn default_release_s() -> f32 {
    0.08
}

impl Default for Adsr {
    fn default() -> Self {
        Self {
            attack_s: default_attack_s(),
            decay_s: default_decay_s(),
            sustain: default_sustain(),
            release_s: default_release_s(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum SamplerMode {
    #[default]
    OneShot,
    SustainedLoop {
        #[serde(default)]
        loop_start_frame: usize,
        #[serde(default)]
        loop_end_frame: usize,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SlicePad {
    pub start_frame: usize,
    pub end_frame: usize,
    #[serde(default)]
    pub pitch_st: f32,
    #[serde(default)]
    pub gain_db: f32,
    #[serde(default)]
    pub pan: f32,
    #[serde(default)]
    pub reverse: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choke_group: Option<u8>,
    /// Optional per-slice low-pass filter cutoff in Hz (`0.0` = bypass, `80.0..=20000.0`).
    #[serde(default)]
    pub cutoff_hz: f32,
    /// Optional per-slice attack fade-in in seconds (default `0.002`).
    #[serde(default = "default_slice_attack_s")]
    pub attack_s: f32,
    /// Optional per-slice decay envelope in seconds (`0.0` = full natural slice duration).
    #[serde(default)]
    pub decay_s: f32,
    /// Optional time-stretch ratio metadata recorded by BPM-synced WSOLA slicing (default `1.0`).
    #[serde(default = "default_slice_stretch_ratio")]
    pub stretch_ratio: f32,
}

fn default_slice_attack_s() -> f32 {
    0.002
}
fn default_slice_stretch_ratio() -> f32 {
    1.0
}

/// Phase 1 built-in deterministic oscillator voice preset (lets agents compose
/// full beats/basslines even with zero external samples before Phase 4 VA synths arrive).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BasicSynthWaveform {
    #[default]
    SubSine,
    WarmSaw,
    PulseSquare,
    KickDrum,
    SnareNoise,
    ClosedHat,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SoundSource {
    /// Polyphonic chromatic WAV sampler (auto-resampled to 48 kHz via cubic interpolation).
    Sampler {
        sample_id: SampleId,
        #[serde(default = "default_root_note")]
        root_note: u8,
        #[serde(default)]
        mode: SamplerMode,
        #[serde(default)]
        adsr: Adsr,
    },
    /// Multi-slice drum break / vocal chop kit mapped across MIDI notes (`note % slices.len()`).
    SlicedKit {
        sample_id: SampleId,
        slices: Vec<SlicePad>,
    },
    /// Lightweight Phase 1 built-in deterministic synth/percussion generator (zero external samples).
    BasicSynth {
        #[serde(default)]
        waveform: BasicSynthWaveform,
        #[serde(default)]
        adsr: Adsr,
        /// Low-pass cutoff normalized `0.0..=1.0` (maps `120 Hz .. 16 kHz`).
        #[serde(default = "default_cutoff")]
        cutoff: f32,
        /// Extra params keyed by canonical name (writable via `SetParam`).
        #[serde(default)]
        params: BTreeMap<String, f64>,
    },
    /// Native pure-Rust synthesizer from `crates/audio-synths` (e.g. `"forge37"`, `"macro24"`).
    NativeSynth {
        model_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        preset: Option<String>,
        #[serde(default)]
        params: BTreeMap<String, f64>,
    },
    /// Sandboxed Live Runtime DSP algebraic expression synth (`fundsp`/ZDF live script).
    LiveDsp {
        script: String,
        #[serde(default)]
        params: BTreeMap<String, f64>,
    },
    /// Pure-Rust `.sf2` SoundFont synthesizer (`rustysynth`).
    SoundFont {
        sf2_path: String,
        #[serde(default)]
        bank: i32,
        #[serde(default)]
        program: i32,
        #[serde(default)]
        params: BTreeMap<String, f64>,
    },
    /// Pure-Rust `.sfz` multi-sampled instrument (velocity layers, round-robins, release triggers, choke groups).
    SfzInstrument {
        sfz_path: String,
        #[serde(default)]
        params: BTreeMap<String, f64>,
    },
    /// External CLAP plugin hosted offline via `crates/audio-clap` (`clack-host`).
    ClapPlugin {
        plugin_path: String,
        plugin_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        state_b64: Option<String>,
        #[serde(default)]
        params: BTreeMap<String, f64>,
    },
}

fn default_cutoff() -> f32 {
    0.85
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClipPlacement {
    pub pattern_id: PatternId,
    pub start_beat: f64,
    #[serde(default = "default_repeats")]
    pub repeats: u32,
}

fn default_repeats() -> u32 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FxSlot {
    pub id: String,
    pub kind: String,
    #[serde(default)]
    pub bypassed: bool,
    /// Optional sidechain key source track ID (e.g. `"kick"` ducking `"bass"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sidechain_source: Option<TrackId>,
    /// Optional external or built-in asset path (e.g., `.nam` neural capture or `.wav` IR file).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset_path: Option<String>,
    #[serde(default)]
    pub params: BTreeMap<String, f64>,
}

/// Parallel aux send feeding a shared stereo Return bus (e.g., short room, galactic hall,
/// tempo-synced dub delay, or parallel drum crush).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuxSend {
    pub bus_id: BusId,
    /// Send level in dB (`-96.0..=+12.0`, default `-12.0`).
    #[serde(default = "default_send_gain_db")]
    pub gain_db: f32,
    /// When `true`, taps track audio before the track volume fader (`gain_db`).
    #[serde(default)]
    pub pre_fader: bool,
    #[serde(default)]
    pub bypassed: bool,
}

fn default_send_gain_db() -> f32 {
    -12.0
}

/// Deterministic groove, swing, micro-timing, and velocity humanization template.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GrooveConfig {
    /// Swing percentage on off-beat subdivisions (`50.0` = straight, `58.0..=66.0` = classic swing).
    #[serde(default = "default_swing_pct")]
    pub swing_pct: f32,
    /// Subdivision grid affected by swing in beats (`0.25` = 16th-note swing, `0.5` = 8th-note).
    #[serde(default = "default_swing_grid_beats")]
    pub swing_grid_beats: f64,
    /// Deterministic seeded timing jitter in milliseconds (`0.0..=25.0`).
    #[serde(default)]
    pub micro_jitter_ms: f32,
    /// Deterministic seeded velocity humanization depth (`0.0..=0.5`).
    #[serde(default)]
    pub velocity_humanize: f32,
    /// Constant groove pocket shift in ms (`-30.0..=30.0`; negative pushes ahead, positive lays back).
    #[serde(default)]
    pub push_pull_ms: f32,
}

fn default_swing_pct() -> f32 {
    50.0
}
fn default_swing_grid_beats() -> f64 {
    0.25
}

impl Default for GrooveConfig {
    fn default() -> Self {
        Self {
            swing_pct: default_swing_pct(),
            swing_grid_beats: default_swing_grid_beats(),
            micro_jitter_ms: 0.0,
            velocity_humanize: 0.0,
            push_pull_ms: 0.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Track {
    pub id: TrackId,
    pub name: String,
    pub source: SoundSource,
    #[serde(default)]
    pub clips: Vec<ClipPlacement>,
    #[serde(default)]
    pub gain_db: f32,
    #[serde(default)]
    pub pan: f32,
    #[serde(default)]
    pub mute: bool,
    #[serde(default)]
    pub solo: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bus_id: Option<BusId>,
    /// Parallel aux sends feeding shared Return buses in `project.buses`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sends: Vec<AuxSend>,
    /// Optional per-track groove / swing / micro-timing humanization (overrides `project.groove`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub groove: Option<GrooveConfig>,
    #[serde(default)]
    pub fx: Vec<FxSlot>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Bus {
    pub id: BusId,
    pub name: String,
    #[serde(default)]
    pub gain_db: f32,
    #[serde(default)]
    pub pan: f32,
    #[serde(default)]
    pub mute: bool,
    #[serde(default)]
    pub fx: Vec<FxSlot>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pattern {
    pub id: PatternId,
    pub length_beats: f64,
    #[serde(default = "default_steps_per_beat")]
    pub steps_per_beat: u8,
    #[serde(default)]
    pub events: Vec<NoteEvent>,
    #[serde(default)]
    pub automation: BTreeMap<ParamPath, Vec<AutomationPoint>>,
}

fn default_steps_per_beat() -> u8 {
    4
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NoteEvent {
    pub beat: f64,
    #[serde(default = "default_note_dur")]
    pub duration_beats: f64,
    pub note: u8,
    #[serde(default = "default_velocity")]
    pub velocity: f32,
    /// Deterministic seeded trigger chance (`0.0..=1.0`, default `1.0`).
    #[serde(default = "default_probability")]
    pub probability: f32,
    /// Sub-step retrigger count (`1` = normal, `2..=8` = ratchet).
    #[serde(default = "default_ratchet")]
    pub ratchet: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expression: Option<NoteExpression>,
}

fn default_note_dur() -> f64 {
    0.5
}
fn default_velocity() -> f32 {
    0.85
}
fn default_probability() -> f32 {
    1.0
}
fn default_ratchet() -> u8 {
    1
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NoteExpression {
    #[serde(default)]
    pub pitch_bend_st: f32,
    #[serde(default)]
    pub timbre: f32,
    #[serde(default)]
    pub pan: f32,
}

/// Interpolation curve used between consecutive automation breakpoints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutomationCurve {
    #[default]
    Linear,
    /// Exponential-feel ease-in curve (`u^2`) ideal for filter sweeps and gain fades.
    Exp,
    /// Smoothstep S-curve (`3u^2 - 2u^3`) with zero derivative at endpoints.
    SCurve,
    /// Sample-and-hold step transition (holds previous value until next breakpoint).
    Step,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutomationPoint {
    pub beat: f64,
    pub value: f64,
    #[serde(default)]
    pub curve: AutomationCurve,
}

/// Song-timeline automation lane spanning multiple clips/bars for any canonical parameter path.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutomationLane {
    pub id: String,
    pub target: ParamPath,
    #[serde(default)]
    pub points: Vec<AutomationPoint>,
    #[serde(default)]
    pub bypassed: bool,
}

/// Evaluate a sorted (or unsorted) list of `AutomationPoint`s at song `beat`.
/// Returns `None` if `points` is empty.
pub fn eval_automation_curve(points: &[AutomationPoint], beat: f64) -> Option<f64> {
    if points.is_empty() {
        return None;
    }
    // Fast path assuming points are sorted by beat (maintained by `UpsertAutomationLane`).
    if beat <= points[0].beat {
        return Some(points[0].value);
    }
    let last = &points[points.len() - 1];
    if beat >= last.beat {
        return Some(last.value);
    }
    // Find segment [p0, p1] containing `beat`.
    let idx = points.partition_point(|p| p.beat <= beat);
    let p0 = &points[idx.saturating_sub(1)];
    let p1 = &points[idx.min(points.len() - 1)];
    let span = p1.beat - p0.beat;
    if span <= 1e-12 {
        return Some(p1.value);
    }
    let u = ((beat - p0.beat) / span).clamp(0.0, 1.0);
    let shaped = match p0.curve {
        AutomationCurve::Linear => u,
        AutomationCurve::Exp => {
            // If both endpoints are strictly positive, use true exponential interpolation;
            // otherwise fall back to smooth quadratic ease-in.
            if p0.value > 1e-6 && p1.value > 1e-6 {
                return Some(p0.value * (p1.value / p0.value).powf(u));
            }
            u * u
        }
        AutomationCurve::SCurve => u * u * (3.0 - 2.0 * u),
        AutomationCurve::Step => 0.0,
    };
    Some(p0.value + (p1.value - p0.value) * shaped)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckpointMeta {
    pub checkpoint_id: String,
    pub label: String,
    pub created_at: DateTime<Utc>,
    pub track_count: usize,
    pub pattern_count: usize,
}
