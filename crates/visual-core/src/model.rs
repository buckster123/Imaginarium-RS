//! Core data model for Imaginarium Visual Forge (Mk2):
//! `VisualProject`, `VisualLayer`, `LayerSource`, `VisualManifest`, `SignalBinding`,
//! stateful signal modulation evaluator, and `VisualDuplexEvent`.

use std::collections::BTreeMap;

use audio_core::{LiveTelemetryFrame, LockMode};
use serde::{Deserialize, Serialize};

use crate::safety::PhotosensitivityPolicy;

/// Canonical 2D/3D parameter value addressed by `VisualCommand::SetParam`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum VisualValue {
    Bool(bool),
    Float(f32),
    Vec2([f32; 2]),
    Vec3([f32; 3]),
    Vec4([f32; 4]),
    Text(String),
}

impl VisualValue {
    pub fn as_f32(&self) -> Option<f32> {
        match self {
            Self::Float(v) if v.is_finite() => Some(*v),
            Self::Float(_) => None,
            Self::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
            _ => None,
        }
    }

    /// True if all numeric components inside this `VisualValue` are finite (never `NaN`/`Inf`).
    pub fn is_finite_value(&self) -> bool {
        match self {
            Self::Bool(_) | Self::Text(_) => true,
            Self::Float(v) => v.is_finite(),
            Self::Vec2(a) => a.iter().all(|v| v.is_finite()),
            Self::Vec3(a) => a.iter().all(|v| v.is_finite()),
            Self::Vec4(a) => a.iter().all(|v| v.is_finite()),
        }
    }
}

/// Layer compositing blend mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlendMode {
    #[default]
    Normal,
    Add,
    Screen,
    Multiply,
    Overlay,
    Difference,
}

/// Camera rig for 3D raymarchers and Post-Human `SynthAnatomy` layers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CameraRig {
    #[serde(default = "default_cam_pos")]
    pub position: [f32; 3],
    #[serde(default)]
    pub target: [f32; 3],
    #[serde(default = "default_fov")]
    pub fov_deg: f32,
    #[serde(default)]
    pub roll_deg: f32,
}

fn default_cam_pos() -> [f32; 3] {
    [0.0, 1.5, 4.5]
}

fn default_fov() -> f32 {
    50.0
}

impl Default for CameraRig {
    fn default() -> Self {
        Self {
            position: default_cam_pos(),
            target: [0.0, 0.0, 0.0],
            fov_deg: default_fov(),
            roll_deg: 0.0,
        }
    }
}

/// Post-Human GPU modes wired directly to Audio Forge `synth_probes`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnatomyVisualMode {
    EigenHeightfield,
    PartialFlock3d,
    AirwaySculpture,
    HyperMatrixNet,
}

/// Declarative GPU 2D vector element for Vello overlay layers (Phase V3).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "shape", rename_all = "snake_case")]
pub enum VectorNode {
    Oscilloscope {
        source_signal: String,
        color_hex: String,
        y_norm: f32,
        height_norm: f32,
        stroke_px: f32,
    },
    SpectrumBars {
        color_low: String,
        color_high: String,
        y_norm: f32,
        height_norm: f32,
    },
    TextBanner {
        text: String,
        x_norm: f32,
        y_norm: f32,
        size_px: f32,
        color_hex: String,
    },
    RingPulse {
        source_signal: String,
        cx_norm: f32,
        cy_norm: f32,
        radius_norm: f32,
        color_hex: String,
    },
}

/// Visual generator/source mounted on a `VisualLayer`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LayerSource {
    /// Built-in original MIT/Apache WGSL showcase preset (`obsidian_meridian`, etc.).
    BuiltinPreset {
        preset_id: String,
        #[serde(default)]
        uniforms: BTreeMap<String, VisualValue>,
    },
    /// Live agent-authored WGSL fragment shader validated off-thread by `naga`.
    LiveWgsl {
        code: String,
        #[serde(default = "default_fs_entry")]
        entry_point: String,
        /// `0` = stateless, `1..=2` = ping-pong feedback persistence buffers.
        #[serde(default)]
        feedback_taps: u8,
        #[serde(default)]
        uniforms: BTreeMap<String, VisualValue>,
    },
    /// Pro VJ ISF v2.0 shader (GLSL -> naga -> WGSL with auto-extracted INPUTS).
    IsfShader {
        isf_path: String,
        #[serde(default)]
        inputs: BTreeMap<String, VisualValue>,
    },
    /// Post-Human GPU modes wired directly to Audio Forge synth physics.
    SynthAnatomy {
        mode: AnatomyVisualMode,
        source_track: String,
        #[serde(default = "default_palette")]
        palette: [String; 4],
        #[serde(default)]
        camera: CameraRig,
    },
    /// GPU 2D Vector / Oscilloscope / Kinetic Typography via Vello.
    VectorOverlay {
        #[serde(default)]
        elements: Vec<VectorNode>,
    },
    /// Library video/image plate or live OMT/Syphon/Spout texture input.
    MediaFeed {
        source_uri: String,
        #[serde(default)]
        time_stretch_to_bpm: bool,
    },
}

fn default_fs_entry() -> String {
    "fs_main".to_string()
}

fn default_palette() -> [String; 4] {
    [
        "#070A11".to_string(),
        "#EEBA58".to_string(),
        "#F27A3E".to_string(),
        "#48DAF4".to_string(),
    ]
}

/// One composited visual layer in a `VisualProject`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VisualLayer {
    pub id: String,
    pub name: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_one")]
    pub opacity: f32,
    #[serde(default)]
    pub blend_mode: BlendMode,
    #[serde(default)]
    pub camera: CameraRig,
    pub source: LayerSource,
    /// Auto-extracted parameter manifest for live MCP/Vue slider generation.
    #[serde(default)]
    pub manifest: VisualManifest,
}

fn default_true() -> bool {
    true
}

fn default_one() -> f32 {
    1.0
}

/// Auto-extracted shader/layer parameter manifest (parallel to `InstrumentManifest`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct VisualManifest {
    #[serde(default)]
    pub params: Vec<VisualParamSpec>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VisualParamKind {
    Float,
    Int,
    Bool,
    Color,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VisualParamSpec {
    pub name: String,
    pub label: String,
    pub kind: VisualParamKind,
    pub min: f32,
    pub max: f32,
    pub default: f32,
}

/// Signal-shaping curve for audio-to-GPU bindings.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MappingCurve {
    #[default]
    Linear,
    Exp {
        power: f32,
    },
    Smoothstep,
    AttackRelease {
        attack_ms: f32,
        release_ms: f32,
    },
}

/// Maps any Audio Forge telemetry band, stem, synth probe, or `LookaheadCue` onto a GPU parameter path.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SignalBinding {
    pub id: String,
    /// e.g. `"audio.band.sub"`, `"audio.track.bass"`, `"audio.probe.eigen_bell.mesh_grid_8x8"`,
    /// `"lookahead.drop_urgency"`, `"lookahead.beats_to_section"`.
    pub source_signal: String,
    /// Canonical target path, e.g. `"scene.layer.bg.uniform.warp_amt"` or `"scene.layer.bg.opacity"`.
    pub target_path: String,
    #[serde(default)]
    pub curve: MappingCurve,
    /// Output range `[min_out, max_out]`.
    #[serde(default = "default_range")]
    pub range: (f32, f32),
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_range() -> (f32, f32) {
    (0.0, 1.0)
}

/// Named scene preset that crossfades layer opacities/params on beat.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MacroCue {
    pub name: String,
    #[serde(default)]
    pub param_targets: BTreeMap<String, VisualValue>,
}

/// Optional DMX512 / WLED fixture record (driven natively in Phase V5).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DmxFixture {
    pub id: String,
    pub universe: u16,
    pub start_channel: u16,
    pub channel_count: u8,
    #[serde(default)]
    pub channels: Vec<u8>,
}

/// Top-level Visual Forge project persisted as JSON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VisualProject {
    pub id: String,
    pub name: String,
    pub resolution: (u32, u32),
    pub target_fps: u32,
    pub seed: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linked_audio_project: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linked_audio_source: Option<String>,
    #[serde(default)]
    pub safety: PhotosensitivityPolicy,
    #[serde(default)]
    pub layers: Vec<VisualLayer>,
    #[serde(default)]
    pub bindings: Vec<SignalBinding>,
    #[serde(default)]
    pub macro_cues: BTreeMap<String, MacroCue>,
    #[serde(default)]
    pub dmx_fixtures: Vec<DmxFixture>,
    #[serde(default)]
    pub locks: BTreeMap<String, LockMode>,
    #[serde(default)]
    pub active_cue: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

impl VisualProject {
    pub fn new(
        name: impl Into<String>,
        resolution: (u32, u32),
        target_fps: u32,
        seed: u64,
    ) -> Self {
        let now = chrono::Utc::now().to_rfc3339();
        let w = resolution.0.clamp(160, 3840) & !1;
        let h = resolution.1.clamp(90, 2160) & !1;
        Self {
            id: ulid::Ulid::new().to_string(),
            name: name.into(),
            resolution: (w.max(160), h.max(90)),
            target_fps: target_fps.clamp(12, 120),
            seed,
            linked_audio_project: None,
            linked_audio_source: None,
            safety: PhotosensitivityPolicy::default(),
            layers: Vec::new(),
            bindings: Vec::new(),
            macro_cues: BTreeMap::new(),
            dmx_fixtures: Vec::new(),
            locks: BTreeMap::new(),
            active_cue: None,
            created_at: now.clone(),
            updated_at: now,
        }
    }

    /// Resolve effective lock mode by walking parent path prefixes (exact match wins,
    /// falling back to dot-separated prefixes like `scene.layer.bg`).
    pub fn effective_lock(&self, path: &str) -> LockMode {
        if let Some(&m) = self.locks.get(path) {
            return m;
        }
        let mut cur = path;
        while let Some(idx) = cur.rfind('.') {
            cur = &cur[..idx];
            if let Some(&m) = self.locks.get(cur) {
                return m;
            }
        }
        LockMode::Unlocked
    }
}

/// Full-duplex event emitted by Visual Forge for human <-> agent synchronization.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum VisualDuplexEvent {
    HumanGesture {
        at: String,
        path: String,
        value: VisualValue,
        detail: String,
    },
    LockChanged {
        at: String,
        path: String,
        mode: LockMode,
    },
    LockRejected {
        at: String,
        path: String,
        detail: String,
    },
    SoftGuardCrossed {
        at: String,
        path: String,
        detail: String,
    },
    CheckpointCreated {
        at: String,
        checkpoint_id: String,
        label: String,
    },
    ShaderCompiled {
        at: String,
        layer_id: String,
        param_count: usize,
    },
    ShaderError {
        at: String,
        layer_id: String,
        error: String,
    },
    SafetyClamped {
        at: String,
        exposure_gain: f32,
        general_flashes_1s: u8,
        red_flashes_1s: u8,
    },
    RenderCompleted {
        at: String,
        library_job_id: String,
        frames: u32,
        pass: String,
    },
    EngineDiagnostic {
        at: String,
        message: String,
    },
}

/// Read a normalized `0.0..=1.0` scalar signal from a `LiveTelemetryFrame`.
pub fn sample_telemetry_signal(frame: &LiveTelemetryFrame, signal: &str) -> f32 {
    match signal {
        "audio.band.sub" => frame.master_bands_7[0].clamp(0.0, 1.0),
        "audio.band.bass" => frame.master_bands_7[1].clamp(0.0, 1.0),
        "audio.band.low_mid" => frame.master_bands_7[2].clamp(0.0, 1.0),
        "audio.band.mid" => frame.master_bands_7[3].clamp(0.0, 1.0),
        "audio.band.upper_mid" => frame.master_bands_7[4].clamp(0.0, 1.0),
        "audio.band.presence" => frame.master_bands_7[5].clamp(0.0, 1.0),
        "audio.band.air" => frame.master_bands_7[6].clamp(0.0, 1.0),
        "audio.master.peak_l" => ((frame.master_peak_db[0] + 60.0) / 60.0).clamp(0.0, 1.0),
        "audio.master.peak_r" => ((frame.master_peak_db[1] + 60.0) / 60.0).clamp(0.0, 1.0),
        "audio.beat_frac" => (frame.beat_pos.fract() as f32).clamp(0.0, 1.0),
        "audio.bpm" => ((frame.bpm as f32) / 200.0).clamp(0.0, 1.0),
        "lookahead.beats_to_section" => frame
            .lookahead
            .as_ref()
            .map(|l| (l.beats_to_next_section as f32 / 16.0).clamp(0.0, 1.0))
            .unwrap_or(1.0),
        "lookahead.energy_delta" => frame
            .lookahead
            .as_ref()
            .map(|l| ((l.next_section_energy_delta + 1.0) * 0.5).clamp(0.0, 1.0))
            .unwrap_or(0.5),
        "lookahead.drop_urgency" => frame
            .lookahead
            .as_ref()
            .map(|l| {
                // Smooth 0..1 anticipation ramp over the final 8 beats leading into a positive energy drop.
                if l.next_section_energy_delta <= 0.05 || l.beats_to_next_section > 8.0 {
                    0.0
                } else {
                    let prox = (1.0 - (l.beats_to_next_section as f32 / 8.0)).clamp(0.0, 1.0);
                    let intensity = (l.next_section_energy_delta * 2.0).clamp(0.25, 1.0);
                    (prox * prox * intensity).clamp(0.0, 1.0)
                }
            })
            .unwrap_or(0.0),
        _ => {
            if let Some(tid) = signal.strip_prefix("audio.track.") {
                return frame
                    .track_envelopes
                    .get(tid)
                    .copied()
                    .unwrap_or(0.0)
                    .clamp(0.0, 1.0);
            }
            if let Some(rest) = signal.strip_prefix("audio.probe.") {
                // Support optional `[index]` suffix, otherwise RMS magnitude of probe vector.
                if let Some((key, idx_str)) = rest.split_once('[') {
                    if let Ok(idx) = idx_str.trim_end_matches(']').parse::<usize>() {
                        return frame
                            .synth_probes
                            .get(key)
                            .and_then(|v| v.get(idx))
                            .copied()
                            .unwrap_or(0.0)
                            .clamp(0.0, 1.0);
                    }
                }
                if let Some(vec) = frame.synth_probes.get(rest) {
                    if vec.is_empty() {
                        return 0.0;
                    }
                    let rms = (vec.iter().map(|v| v * v).sum::<f32>() / vec.len() as f32).sqrt();
                    return rms.clamp(0.0, 1.0);
                }
            }
            0.0
        }
    }
}

/// Stateful evaluator for all enabled `SignalBinding`s in a `VisualProject`.
#[derive(Debug, Clone, Default)]
pub struct SignalBindingEvaluator {
    smoothed: BTreeMap<String, f32>,
}

impl SignalBindingEvaluator {
    pub fn evaluate(
        &mut self,
        project: &VisualProject,
        frame: &LiveTelemetryFrame,
        dt_ms: f32,
    ) -> BTreeMap<String, f32> {
        let mut out = BTreeMap::new();
        let dt = dt_ms.max(0.5);
        for b in &project.bindings {
            if !b.enabled {
                continue;
            }
            let raw = sample_telemetry_signal(frame, &b.source_signal).clamp(0.0, 1.0);
            let shaped = match b.curve {
                MappingCurve::Linear => raw,
                MappingCurve::Exp { power } => raw.powf(power.clamp(0.1, 8.0)),
                MappingCurve::Smoothstep => raw * raw * (3.0 - 2.0 * raw),
                MappingCurve::AttackRelease {
                    attack_ms,
                    release_ms,
                } => {
                    let prev = self.smoothed.get(&b.id).copied().unwrap_or(raw);
                    let tau = if raw > prev {
                        attack_ms.max(1.0)
                    } else {
                        release_ms.max(1.0)
                    };
                    let coeff = 1.0 - (-dt / tau).exp();
                    let next = prev + (raw - prev) * coeff;
                    self.smoothed.insert(b.id.clone(), next);
                    next
                }
            };
            let mapped = b.range.0 + (b.range.1 - b.range.0) * shaped;
            out.insert(b.target_path.clone(), mapped);
        }
        out
    }
}
