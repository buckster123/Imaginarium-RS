//! Thin bridge connecting `visual-core` + `visual-engine` + `audio-analyze`
//! (Imaginarium Visual Forge Mk2) to Imaginarium's `Config`, `Library`
//! (`library:{job_id}` zero-copy export), and `JobStore`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use chrono::Utc;
use serde::{Deserialize, Serialize};

use audio_analyze::{extract_telemetry_from_wav, render_project_telemetry_track};
use audio_core::{Actor, LiveTelemetryFrame, LookaheadCue};
use visual_core::{
    apply_visual_command, BlendMode, LayerSource, SafetyDecision, VisualCheckpointMeta,
    VisualCommand, VisualCommandOutcome, VisualDuplexEvent, VisualForgeStore, VisualLayer,
    VisualManifest, VisualProject,
};
use visual_engine::{
    anatomy_wgsl, builtin_isf_source, compile_browser_shader_bundle, evolve_visual_look,
    list_anatomy_presets, list_builtin_isf_shaders, list_builtin_presets, preset_wgsl,
    transpile_isf_to_wgsl, validate_wgsl, BrowserShaderBundle, BuiltinIsfShader,
    BuiltinVisualPreset, ClipRenderStats, HeadlessVisualRenderer, IsfTranspileResult,
    RenderPassKind, SynthAnatomyPresetInfo, VisionTelemetry, VisualEvolveMetrics,
    VisualEvolveRequest, VisualEvolveTarget, WgslDiagnostic,
};

use crate::audio_forge::open_forge_store;
use crate::config::Config;
use crate::error::{Error, Result};
use crate::jobs::JobStore;
use crate::library::{parse_library_ref, resolve_job_asset, Library};

/// Open the Visual Forge project store under `{data_home}/visual-forge`.
pub fn open_visual_store(cfg: &Config) -> Result<VisualForgeStore> {
    VisualForgeStore::open(cfg.data_home.join("visual-forge"))
        .map_err(|e| Error::other(format!("open visual-forge store: {e}")))
}

/// List all built-in original MIT/Apache-2.0 WGSL showcase presets.
pub fn visual_list_presets() -> Vec<BuiltinVisualPreset> {
    list_builtin_presets()
}

/// List all 4 Post-Human `SynthAnatomy` GPU modes (`EigenHeightfield`, `PartialFlock3d`,
/// `AirwaySculpture`, `HyperMatrixNet`).
pub fn visual_list_anatomy_presets() -> Vec<SynthAnatomyPresetInfo> {
    list_anatomy_presets()
}

/// List built-in MIT/Apache-2.0 ISF v2.0 showcase shaders.
pub fn visual_list_isf_shaders() -> Vec<BuiltinIsfShader> {
    list_builtin_isf_shaders()
}

/// Resolve an ISF source string from either a built-in ID (`isf_chromatic_vortex`),
/// inline ISF code (starting with `/*`), or a local `.fs` file path, then transpile to WGSL.
pub fn visual_transpile_isf(source_or_path: &str) -> Result<IsfTranspileResult> {
    let raw = if let Some(builtin) = builtin_isf_source(source_or_path.trim()) {
        builtin.to_string()
    } else if source_or_path.trim_start().starts_with("/*") {
        source_or_path.to_string()
    } else {
        std::fs::read_to_string(source_or_path)
            .map_err(|e| Error::other(format!("read ISF shader '{source_or_path}': {e}")))?
    };
    transpile_isf_to_wgsl(&raw).map_err(|e| Error::other(e.to_string()))
}

/// Result of loading an ISF v2.0 shader onto a Visual Forge layer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisualLoadIsfResult {
    pub project_id: String,
    pub layer_id: String,
    pub source_ref: String,
    pub compiled: bool,
    pub metadata: visual_engine::IsfMetadata,
    pub manifest: VisualManifest,
    pub persistent_passes: usize,
}

/// Transpile a built-in, file-backed, or inline ISF v2.0 shader via `naga 30` (`glsl-in -> wgsl-out`)
/// and mount it live onto `layer_id` in `project_id`!
pub fn visual_load_isf_on_layer(
    cfg: &Config,
    project_id: &str,
    layer_id: &str,
    source_or_path: &str,
    actor: Actor,
) -> Result<VisualLoadIsfResult> {
    let tr = visual_transpile_isf(source_or_path)?;
    let store = open_visual_store(cfg)?;
    let mut proj = store
        .load_project(project_id)
        .map_err(|e| Error::other(e.to_string()))?;

    let is_inline = source_or_path.trim_start().starts_with("/*");
    let source = if is_inline {
        LayerSource::LiveWgsl {
            code: tr.wgsl.clone(),
            entry_point: "fs_main".to_string(),
            feedback_taps: if tr.persistent_passes > 1 { 2 } else { 1 },
            uniforms: BTreeMap::new(),
        }
    } else {
        LayerSource::IsfShader {
            isf_path: source_or_path.trim().to_string(),
            inputs: BTreeMap::new(),
        }
    };
    let name = if tr.metadata.description.is_empty() {
        format!("ISF ({layer_id})")
    } else {
        tr.metadata.description.chars().take(48).collect()
    };
    let cmd = VisualCommand::UpsertLayer {
        layer: VisualLayer {
            id: layer_id.to_string(),
            name,
            enabled: true,
            opacity: 1.0,
            blend_mode: BlendMode::Normal,
            camera: Default::default(),
            source,
            manifest: tr.manifest.clone(),
        },
    };
    let outcome = apply_visual_command(&mut proj, actor, &cmd);
    let mut events = outcome.events;
    events.push(VisualDuplexEvent::ShaderCompiled {
        at: Utc::now().to_rfc3339(),
        layer_id: layer_id.to_string(),
        param_count: tr.manifest.params.len(),
    });
    store
        .save_project(&proj)
        .map_err(|e| Error::other(format!("save visual project: {e}")))?;
    store
        .append_events(project_id, &events)
        .map_err(|e| Error::other(format!("append visual events: {e}")))?;

    Ok(VisualLoadIsfResult {
        project_id: project_id.to_string(),
        layer_id: layer_id.to_string(),
        source_ref: if is_inline {
            "inline_isf".to_string()
        } else {
            source_or_path.trim().to_string()
        },
        compiled: true,
        metadata: tr.metadata,
        manifest: tr.manifest,
        persistent_passes: tr.persistent_passes,
    })
}

/// Request to create a new Visual Forge project.
#[derive(Debug, Clone, Deserialize)]
pub struct VisualCreateProjectRequest {
    pub name: String,
    #[serde(default = "default_width")]
    pub width: u32,
    #[serde(default = "default_height")]
    pub height: u32,
    #[serde(default = "default_fps")]
    pub fps: u32,
    #[serde(default = "default_seed")]
    pub seed: u64,
    /// Optional built-in WGSL preset mounted automatically on layer `"bg"`
    /// (defaults to `"obsidian_meridian"`; pass `"none"` for an empty layer stack).
    #[serde(default)]
    pub preset_id: Option<String>,
    #[serde(default)]
    pub audio_project_id: Option<String>,
    #[serde(default)]
    pub audio_source: Option<String>,
}

fn default_width() -> u32 {
    1920
}

fn default_height() -> u32 {
    1080
}

fn default_fps() -> u32 {
    60
}

fn default_seed() -> u64 {
    42
}

/// Result of applying a batch of `VisualCommand`s to a project.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisualCommandsResult {
    pub project_id: String,
    pub applied_count: usize,
    pub rejected_count: usize,
    pub outcomes: Vec<VisualCommandOutcome>,
    pub project: VisualProject,
}

/// Result of `visual_eval_wgsl_on_layer` (off-thread `naga` validation + hot-swap).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisualEvalWgslResult {
    pub project_id: String,
    pub layer_id: String,
    pub compiled: bool,
    pub applied: bool,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub diagnostics: Vec<WgslDiagnostic>,
    pub manifest: VisualManifest,
}

/// Request to capture a single headless GPU frame + `VisionTelemetry` to the Library.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct VisualCaptureRequest {
    #[serde(default)]
    pub time_sec: f32,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    #[serde(default)]
    pub audio_project_id: Option<String>,
    #[serde(default)]
    pub audio_source: Option<String>,
    #[serde(default)]
    pub bpm: Option<f64>,
}

/// Result of `visual_capture_frame_to_library`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisualCaptureLibraryResult {
    pub project_id: String,
    pub job_id: String,
    pub library_ref: String,
    pub content_url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_path: Option<String>,
    pub adapter_name: String,
    pub backend: String,
    pub telemetry: VisionTelemetry,
    pub safety: SafetyDecision,
}

/// Request to render a deterministic audio-reactive GPU video clip to the Library
/// (supports Phase V4 multi-pass: `beauty`, `beauty_alpha` VP9 WebM, `edges`, `depth`, `flow`).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct VisualRenderRequest {
    #[serde(default)]
    pub audio_project_id: Option<String>,
    #[serde(default)]
    pub audio_source: Option<String>,
    /// Start offset in seconds for `audio_source` (default `0.0`).
    #[serde(default)]
    pub start_s: f64,
    /// Duration in seconds (default `10.0` for synthetic or capped audio slice; max `120.0`).
    #[serde(default)]
    pub duration_s: Option<f64>,
    /// Start beat when rendering from an Audio Forge `audio_project_id` (default `0.0`).
    #[serde(default)]
    pub start_beat: Option<f64>,
    /// End beat when rendering from an Audio Forge `audio_project_id` (default project length).
    #[serde(default)]
    pub end_beat: Option<f64>,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    #[serde(default)]
    pub fps: Option<u32>,
    #[serde(default)]
    pub bpm: Option<f64>,
    #[serde(default)]
    pub note: Option<String>,
    /// Primary output pass (`beauty` default | `beauty_alpha` | `edges` | `depth` | `flow`).
    #[serde(default)]
    pub pass: RenderPassKind,
    /// Optional extra passes rendered simultaneously in the SAME GPU sweep!
    #[serde(default)]
    pub extra_passes: Vec<RenderPassKind>,
    /// Luma-key floor for `beauty_alpha` VP9 WebM transparency (default `0.06`).
    #[serde(default)]
    pub alpha_luma_threshold: Option<f32>,
}

/// Exported library asset for an individual render pass.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisualPassExport {
    pub pass: String,
    pub job_id: String,
    pub library_ref: String,
    pub content_url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_path: Option<String>,
}

/// Result of `visual_render_clip_to_library`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisualRenderLibraryResult {
    pub project_id: String,
    pub pass: String,
    pub job_id: String,
    pub library_ref: String,
    pub content_url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_source_used: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra_pass_exports: BTreeMap<String, VisualPassExport>,
    pub stats: ClipRenderStats,
}

/// Exported candidate look from `visual_evolve_look_to_library`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisualEvolveCandidateExport {
    pub rank: usize,
    pub name: String,
    pub fitness: f32,
    pub uniforms: BTreeMap<String, f32>,
    pub metrics: VisualEvolveMetrics,
    pub preview_library_ref: String,
    pub preview_content_url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview_local_path: Option<String>,
}

/// Result of `visual_evolve_look_to_library` (`imaginarium_visual_evolve`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisualEvolveLibraryResult {
    pub project_id: String,
    pub layer_id: String,
    pub adapter_name: String,
    pub backend: String,
    pub generations: usize,
    pub population: usize,
    pub total_evaluated: usize,
    pub elapsed_ms: f64,
    pub target_profile: VisualEvolveTarget,
    pub mounted_winner: bool,
    pub candidates: Vec<VisualEvolveCandidateExport>,
}

/// Active layer dual-backend shader bundle (raw WGSL for WebGPU + `naga 30` GLSL ES 3.00
/// for WebGL2 + editable `user_code` for the Vue Live WGSL Editor).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectShaderBundle {
    pub project_id: String,
    pub layer_id: String,
    pub source_kind: String,
    pub user_code: String,
    pub entry_point: String,
    pub feedback_taps: u8,
    pub bundle: BrowserShaderBundle,
}

/// Build the dual-backend `ProjectShaderBundle` for a Visual Forge project's active layer.
pub fn visual_project_shader_bundle_for(proj: &VisualProject) -> Result<ProjectShaderBundle> {
    let (layer_id, source_kind, user_code, entry_point, feedback_taps) = if let Some(layer) = proj
        .layers
        .iter()
        .find(|l| l.enabled && !matches!(l.source, LayerSource::VectorOverlay { .. }))
    {
        match &layer.source {
            LayerSource::LiveWgsl {
                code,
                entry_point,
                feedback_taps,
                ..
            } => (
                layer.id.clone(),
                "live_wgsl".to_string(),
                code.clone(),
                entry_point.clone(),
                (*feedback_taps).min(2),
            ),
            LayerSource::BuiltinPreset { preset_id, .. } => {
                let src = preset_wgsl(preset_id)
                    .or_else(|| preset_wgsl("obsidian_meridian"))
                    .unwrap_or("");
                (
                    layer.id.clone(),
                    format!("preset:{preset_id}"),
                    src.to_string(),
                    "fs_main".to_string(),
                    1,
                )
            }
            LayerSource::SynthAnatomy { mode, .. } => (
                layer.id.clone(),
                format!("anatomy:{mode:?}"),
                anatomy_wgsl(*mode).to_string(),
                "fs_main".to_string(),
                1,
            ),
            LayerSource::IsfShader { isf_path, .. } => {
                let tr = visual_transpile_isf(isf_path)?;
                (
                    layer.id.clone(),
                    format!("isf:{isf_path}"),
                    tr.wgsl,
                    "fs_main".to_string(),
                    1,
                )
            }
            _ => (
                layer.id.clone(),
                "preset:obsidian_meridian".to_string(),
                preset_wgsl("obsidian_meridian").unwrap_or("").to_string(),
                "fs_main".to_string(),
                1,
            ),
        }
    } else {
        (
            "bg".to_string(),
            "preset:obsidian_meridian".to_string(),
            preset_wgsl("obsidian_meridian").unwrap_or("").to_string(),
            "fs_main".to_string(),
            1,
        )
    };

    let bundle = compile_browser_shader_bundle(&user_code, &entry_point)
        .map_err(|e| Error::other(format!("compile browser shader bundle: {e}")))?;

    Ok(ProjectShaderBundle {
        project_id: proj.id.clone(),
        layer_id,
        source_kind,
        user_code,
        entry_point,
        feedback_taps,
        bundle,
    })
}

pub fn visual_project_shader_bundle(cfg: &Config, project_id: &str) -> Result<ProjectShaderBundle> {
    let proj = visual_get_project(cfg, project_id)?;
    visual_project_shader_bundle_for(&proj)
}

/// Resolve an audio file path on disk for streaming a project's linked audio track to
/// the browser VJ Stage (`GET /v1/visual-forge/projects/{id}/audio`).
pub fn visual_project_audio_path(
    cfg: &Config,
    project_id: &str,
    library: &Library,
) -> Result<Option<PathBuf>> {
    let proj = visual_get_project(cfg, project_id)?;
    if let Some(src) = proj.linked_audio_source.as_deref() {
        if !src.trim().is_empty() {
            return Ok(Some(resolve_audio_path(src, library)?));
        }
    }
    if let Some(apid) = proj.linked_audio_project.as_deref() {
        if !apid.trim().is_empty() {
            let astore = open_forge_store(cfg)?;
            let aproj = astore
                .load_project(apid)
                .map_err(|e| Error::other(e.to_string()))?;
            let adir = astore
                .project_dir(apid)
                .map_err(|e| Error::other(e.to_string()))?;
            let cache_wav = adir.join("visual_stage_preview.wav");
            let end_b = audio_project_end_beat(&aproj).min(128.0);
            let opts = audio_core::RenderOptions {
                start_beat: 0.0,
                end_beat: end_b,
                render_stems: false,
            };
            let (out, _) = audio_core::render_project_with_buffers(
                &aproj,
                &opts,
                &adir.join("samples"),
                false,
            )
            .map_err(|e| Error::other(format!("render audio project preview: {e}")))?;
            std::fs::write(&cache_wav, &out.master_wav)?;
            return Ok(Some(cache_wav));
        }
    }
    Ok(None)
}

/// Create and persist a new Visual Forge project, optionally seeded with a built-in preset.
pub fn visual_create_project(
    cfg: &Config,
    req: &VisualCreateProjectRequest,
) -> Result<VisualProject> {
    let store = open_visual_store(cfg)?;
    let w = (req.width.clamp(64, 3840)) & !1;
    let h = (req.height.clamp(64, 2160)) & !1;
    let fps = req.fps.clamp(12, 120);
    let mut proj = VisualProject::new(&req.name, (w, h), fps, req.seed);
    proj.linked_audio_project = req.audio_project_id.clone();
    proj.linked_audio_source = req.audio_source.clone();

    let preset_choice = req.preset_id.as_deref().unwrap_or("obsidian_meridian");
    if !preset_choice.eq_ignore_ascii_case("none") {
        let code = preset_wgsl(preset_choice).ok_or_else(|| {
            let names: Vec<String> = list_builtin_presets().into_iter().map(|p| p.id).collect();
            Error::invalid_mode(format!(
                "unknown visual preset '{preset_choice}' (available: {}, or 'none')",
                names.join(", ")
            ))
        })?;
        let manifest = visual_core::extract_wgsl_manifest(code);
        let title = list_builtin_presets()
            .into_iter()
            .find(|p| p.id == preset_choice)
            .map(|p| p.name)
            .unwrap_or_else(|| preset_choice.to_string());
        proj.layers.push(VisualLayer {
            id: "bg".into(),
            name: title,
            enabled: true,
            opacity: 1.0,
            blend_mode: BlendMode::Normal,
            camera: Default::default(),
            source: LayerSource::BuiltinPreset {
                preset_id: preset_choice.to_string(),
                uniforms: BTreeMap::new(),
            },
            manifest,
        });
    }

    store
        .save_project(&proj)
        .map_err(|e| Error::other(format!("save visual project: {e}")))?;
    Ok(proj)
}

pub fn visual_get_project(cfg: &Config, project_id: &str) -> Result<VisualProject> {
    let store = open_visual_store(cfg)?;
    store
        .load_project(project_id)
        .map_err(|e| Error::other(e.to_string()))
}

pub fn visual_list_projects(cfg: &Config) -> Result<Vec<VisualProject>> {
    let store = open_visual_store(cfg)?;
    store
        .list_projects()
        .map_err(|e| Error::other(e.to_string()))
}

/// Apply one or more `VisualCommand`s atomically, validating any inline WGSL via `naga`
/// before persisting, and recording all resulting `VisualDuplexEvent`s.
pub fn visual_apply_commands(
    cfg: &Config,
    project_id: &str,
    actor: Actor,
    commands: &[VisualCommand],
) -> Result<VisualCommandsResult> {
    let store = open_visual_store(cfg)?;
    let mut proj = store
        .load_project(project_id)
        .map_err(|e| Error::other(e.to_string()))?;

    let mut outcomes = Vec::with_capacity(commands.len());
    let mut all_events = Vec::new();
    let mut applied_count = 0usize;
    let mut rejected_count = 0usize;

    for cmd in commands {
        // Guard EvalWgslShader through naga before mutating the layer!
        if let VisualCommand::EvalWgslShader {
            layer_id,
            code,
            entry_point,
            ..
        } = cmd
        {
            let check = validate_wgsl(code, entry_point);
            if !check.compiled {
                let err_msg = check
                    .diagnostics
                    .iter()
                    .map(|d| format!("line {}:{} — {}", d.line, d.col, d.message))
                    .collect::<Vec<_>>()
                    .join("; ");
                let ev = VisualDuplexEvent::ShaderError {
                    at: Utc::now().to_rfc3339(),
                    layer_id: layer_id.clone(),
                    error: err_msg.clone(),
                };
                all_events.push(ev.clone());
                outcomes.push(VisualCommandOutcome {
                    applied: false,
                    summary: format!("WGSL validation failed on '{layer_id}': {err_msg}"),
                    events: vec![ev],
                });
                rejected_count += 1;
                continue;
            }
        }

        let outcome = apply_visual_command(&mut proj, actor, cmd);
        if outcome.applied {
            applied_count += 1;
        } else {
            rejected_count += 1;
        }
        all_events.extend(outcome.events.iter().cloned());
        outcomes.push(outcome);
    }

    store
        .save_project(&proj)
        .map_err(|e| Error::other(format!("save visual project: {e}")))?;
    store
        .append_events(project_id, &all_events)
        .map_err(|e| Error::other(format!("append visual events: {e}")))?;

    Ok(VisualCommandsResult {
        project_id: project_id.to_string(),
        applied_count,
        rejected_count,
        outcomes,
        project: proj,
    })
}

/// Self-healing WGSL evaluation entrypoint: validates with `naga` first, returns exact
/// user-line diagnostics on failure without touching the live layer, or hot-swaps and
/// extracts `@param(...)` sliders on success.
pub fn visual_eval_wgsl_on_layer(
    cfg: &Config,
    project_id: &str,
    layer_id: &str,
    code: &str,
    entry_point: &str,
    feedback_taps: u8,
    actor: Actor,
) -> Result<VisualEvalWgslResult> {
    let store = open_visual_store(cfg)?;
    let mut proj = store
        .load_project(project_id)
        .map_err(|e| Error::other(e.to_string()))?;

    let entry = if entry_point.trim().is_empty() {
        "fs_main"
    } else {
        entry_point.trim()
    };
    let check = validate_wgsl(code, entry);
    if !check.compiled {
        let err_msg = check
            .diagnostics
            .iter()
            .map(|d| format!("line {}:{} — {}", d.line, d.col, d.message))
            .collect::<Vec<_>>()
            .join("; ");
        let _ = store.append_events(
            project_id,
            &[VisualDuplexEvent::ShaderError {
                at: Utc::now().to_rfc3339(),
                layer_id: layer_id.to_string(),
                error: err_msg.clone(),
            }],
        );
        return Ok(VisualEvalWgslResult {
            project_id: project_id.to_string(),
            layer_id: layer_id.to_string(),
            compiled: false,
            applied: false,
            summary: format!("naga rejected WGSL: {err_msg}"),
            diagnostics: check.diagnostics,
            manifest: check.manifest,
        });
    }

    let cmd = VisualCommand::EvalWgslShader {
        layer_id: layer_id.to_string(),
        code: code.to_string(),
        entry_point: entry.to_string(),
        feedback_taps: feedback_taps.min(2),
    };
    let outcome = apply_visual_command(&mut proj, actor, &cmd);
    store
        .save_project(&proj)
        .map_err(|e| Error::other(format!("save visual project: {e}")))?;
    store
        .append_events(project_id, &outcome.events)
        .map_err(|e| Error::other(format!("append visual events: {e}")))?;

    Ok(VisualEvalWgslResult {
        project_id: project_id.to_string(),
        layer_id: layer_id.to_string(),
        compiled: true,
        applied: outcome.applied,
        summary: outcome.summary,
        diagnostics: Vec::new(),
        manifest: check.manifest,
    })
}

pub fn visual_checkpoint_create(
    cfg: &Config,
    project_id: &str,
    label: &str,
) -> Result<VisualCheckpointMeta> {
    let store = open_visual_store(cfg)?;
    let proj = store
        .load_project(project_id)
        .map_err(|e| Error::other(e.to_string()))?;
    store
        .create_checkpoint(&proj, label)
        .map_err(|e| Error::other(e.to_string()))
}

pub fn visual_checkpoint_list(cfg: &Config, project_id: &str) -> Result<Vec<VisualCheckpointMeta>> {
    let store = open_visual_store(cfg)?;
    store
        .list_checkpoints(project_id)
        .map_err(|e| Error::other(e.to_string()))
}

pub fn visual_checkpoint_rollback(
    cfg: &Config,
    project_id: &str,
    checkpoint_id: &str,
) -> Result<VisualProject> {
    let store = open_visual_store(cfg)?;
    store
        .rollback_checkpoint(project_id, checkpoint_id)
        .map_err(|e| Error::other(e.to_string()))
}

pub fn visual_read_events(
    cfg: &Config,
    project_id: &str,
    unread_only: bool,
    mark_read: bool,
) -> Result<Vec<VisualDuplexEvent>> {
    let store = open_visual_store(cfg)?;
    store
        .read_events(project_id, unread_only, mark_read)
        .map_err(|e| Error::other(e.to_string()))
}

/// Resolve an audio source string (`library:{job_id}` or local filesystem path).
fn resolve_audio_path(source: &str, library: &Library) -> Result<PathBuf> {
    if let Some((jid, idx)) = parse_library_ref(source) {
        return resolve_job_asset(&library.root, &jid, idx).ok_or_else(|| {
            Error::other(format!(
                "visual audio_source '{source}' could not be resolved in library"
            ))
        });
    }
    let p = PathBuf::from(source);
    if !p.is_file() {
        return Err(Error::other(format!(
            "visual audio_source file not found: {}",
            p.display()
        )));
    }
    Ok(p)
}

/// Decode any audio file (MP3/WAV/FLAC/OGG/M4A) slice `[start_s .. start_s + dur_s]`
/// to a clean on-disk PCM16 stereo WAV so `hound` + `extract_telemetry_from_wav`
/// never hit streaming RIFF `0xFFFFFFFF` header issues.
fn decode_audio_to_temp_wav(src: &Path, start_s: f64, dur_s: Option<f64>) -> Result<PathBuf> {
    let tmp_path = std::env::temp_dir().join(format!("imaginarium_vf_{}.wav", ulid::Ulid::new()));
    let mut args: Vec<std::ffi::OsString> =
        ["-nostdin", "-y", "-hide_banner", "-loglevel", "error"]
            .into_iter()
            .map(std::ffi::OsString::from)
            .collect();
    if start_s > 0.001 {
        args.push(std::ffi::OsString::from("-ss"));
        args.push(std::ffi::OsString::from(format!("{start_s:.3}")));
    }
    args.push(std::ffi::OsString::from("-i"));
    args.push(src.as_os_str().to_os_string());
    if let Some(d) = dur_s {
        args.push(std::ffi::OsString::from("-t"));
        args.push(std::ffi::OsString::from(format!(
            "{:.3}",
            d.clamp(0.25, MAX_VISUAL_CLIP_DURATION_S)
        )));
    }
    args.extend(
        ["-ar", "44100", "-ac", "2", "-c:a", "pcm_s16le"]
            .into_iter()
            .map(std::ffi::OsString::from),
    );
    args.push(tmp_path.as_os_str().to_os_string());
    let out = crate::subprocess::run_ffmpeg_bounded(
        args,
        std::time::Duration::from_secs(120),
        crate::subprocess::DEFAULT_MAX_STDOUT_BYTES,
    )?;
    if !out.status.success() {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(Error::other(format!(
            "ffmpeg audio decode failed: {}",
            String::from_utf8_lossy(&out.stderr)
        )));
    }
    Ok(tmp_path)
}

/// Maximum duration (seconds) rendered per Visual Forge clip export to bound disk/CPU/RAM.
const MAX_VISUAL_CLIP_DURATION_S: f64 = 180.0;

/// RAII cleanup guard ensuring temporary WAV/MP4/WebM render artifacts in `/tmp`
/// are unlinked on both normal completion and early `?` error returns.
struct TempFileCleanupGuard(Vec<PathBuf>);

impl TempFileCleanupGuard {
    fn new() -> Self {
        Self(Vec::new())
    }

    fn track(&mut self, path: PathBuf) {
        self.0.push(path);
    }
}

impl Drop for TempFileCleanupGuard {
    fn drop(&mut self) {
        for p in &self.0 {
            let _ = std::fs::remove_file(p);
        }
    }
}

fn synthetic_telemetry_frame_at(project_id: &str, t: f64, bpm: f64) -> LiveTelemetryFrame {
    let bpm = if bpm.is_finite() && bpm >= 40.0 {
        bpm
    } else {
        128.0
    };
    let t = if t.is_finite() { t.max(0.0) } else { 0.0 };
    let beat = t * (bpm / 60.0);
    let beat_frac = beat.fract() as f32;
    let kick = (-beat_frac * 5.0).exp();
    let bass = (0.35 + 0.55 * kick + 0.1 * ((t * 2.0).sin() as f32 * 0.5 + 0.5)).clamp(0.0, 1.0);
    let mid = (0.30 + 0.35 * ((t * 3.1).sin() as f32 * 0.5 + 0.5)).clamp(0.0, 1.0);
    let hi = (0.25 + 0.55 * (-((beat * 2.0).fract() as f32) * 6.0).exp()).clamp(0.0, 1.0);
    let bar_rem = 16.0 - (beat % 16.0);
    let peak_db = -18.0 + 14.0 * kick;
    LiveTelemetryFrame {
        project_id: project_id.to_string(),
        beat_pos: beat,
        bpm,
        master_peak_db: [peak_db, peak_db - 0.3],
        master_bands_7: [
            (0.2 + 0.78 * kick).clamp(0.0, 1.0),
            bass,
            (bass * 0.65 + mid * 0.35).clamp(0.0, 1.0),
            mid,
            (mid * 0.6 + hi * 0.4).clamp(0.0, 1.0),
            hi,
            (hi * 0.85).clamp(0.0, 1.0),
        ],
        track_envelopes: BTreeMap::new(),
        synth_probes: BTreeMap::new(),
        lookahead: Some(LookaheadCue {
            beats_to_next_section: bar_rem,
            next_section_energy_delta: if bar_rem < 4.0 { 0.45 } else { 0.0 },
            upcoming_onsets_ms: vec![((1.0 - beat_frac) * (60_000.0 / bpm as f32)).min(250.0)],
        }),
    }
}

/// Generate lively synthetic rhythmic telemetry when no audio track is linked yet.
fn build_synthetic_telemetry(
    project_id: &str,
    fps: u32,
    duration_s: f64,
    bpm: f64,
) -> Vec<LiveTelemetryFrame> {
    let dur = if duration_s.is_finite() {
        duration_s.clamp(0.25, MAX_VISUAL_CLIP_DURATION_S)
    } else {
        8.0
    };
    let n_frames = ((dur * fps as f64).round() as usize).max(1);
    let mut out = Vec::with_capacity(n_frames);
    for i in 0..n_frames {
        let t = i as f64 / fps as f64;
        out.push(synthetic_telemetry_frame_at(project_id, t, bpm));
    }
    out
}

/// Compute total length in beats from an Audio Forge project's arrangement clips.
fn audio_project_end_beat(aproj: &audio_core::AudioProject) -> f64 {
    let max_b = aproj
        .tracks
        .values()
        .flat_map(|t| t.clips.iter())
        .map(|c| {
            let pat_len = aproj
                .patterns
                .get(&c.pattern_id)
                .map(|p| p.length_beats)
                .unwrap_or(4.0);
            c.start_beat + pat_len * f64::from(c.repeats.max(1))
        })
        .fold(0.0f64, f64::max);
    if max_b > 0.0 {
        max_b
    } else {
        16.0
    }
}

/// Capture a single headless GPU frame at `req.time_sec`, compute `VisionTelemetry`,
/// and save the PNG into the Imaginarium `Library` (`library:{job_id}`).
pub fn visual_capture_frame_to_library(
    cfg: &Config,
    project_id: &str,
    req: &VisualCaptureRequest,
    library: &Library,
    jobs: &JobStore,
) -> Result<VisualCaptureLibraryResult> {
    let store = open_visual_store(cfg)?;
    let proj = store
        .load_project(project_id)
        .map_err(|e| Error::other(e.to_string()))?;

    let audio_pid = req
        .audio_project_id
        .as_deref()
        .or(proj.linked_audio_project.as_deref());
    let audio_src = req
        .audio_source
        .as_deref()
        .or(proj.linked_audio_source.as_deref());
    let bpm_hint = req.bpm.unwrap_or(128.0);

    // Resolve telemetry sample at `req.time_sec`
    let telemetry_frame = if let Some(apid) = audio_pid {
        let astore = open_forge_store(cfg)?;
        let aproj = astore
            .load_project(apid)
            .map_err(|e| Error::other(e.to_string()))?;
        let adir = astore
            .project_dir(apid)
            .map_err(|e| Error::other(e.to_string()))?;
        let bpm = aproj.bpm_at(0.0).max(40.0);
        let target_beat = (f64::from(req.time_sec.max(0.0)) * bpm / 60.0).max(0.0);
        let start_b = (target_beat - 2.0).max(0.0);
        let end_b = (start_b + 4.0).min(audio_project_end_beat(&aproj).max(4.0));
        let (_out, frames) =
            render_project_telemetry_track(&aproj, start_b, end_b, &adir.join("samples"), 24)
                .map_err(|e| Error::other(format!("extract audio project telemetry: {e}")))?;
        frames
            .get(frames.len() / 2)
            .cloned()
            .unwrap_or_else(|| build_synthetic_telemetry(project_id, 24, 1.0, bpm)[0].clone())
    } else if let Some(src_str) = audio_src {
        let resolved = resolve_audio_path(src_str, library)?;
        let tmp_wav =
            decode_audio_to_temp_wav(&resolved, f64::from(req.time_sec.max(0.0)), Some(1.0))?;
        let frames_res = extract_telemetry_from_wav(&tmp_wav, 24, bpm_hint);
        let _ = std::fs::remove_file(&tmp_wav);
        let frames = frames_res.map_err(|e| Error::other(format!("extract wav telemetry: {e}")))?;
        frames
            .first()
            .cloned()
            .unwrap_or_else(|| build_synthetic_telemetry(project_id, 24, 1.0, bpm_hint)[0].clone())
    } else {
        let t = if req.time_sec.is_finite() {
            f64::from(req.time_sec.max(0.0))
        } else {
            0.0
        };
        synthetic_telemetry_frame_at(project_id, t, bpm_hint)
    };

    let cap = HeadlessVisualRenderer::with_shared(|renderer| {
        renderer.capture_frame(
            &proj,
            req.time_sec.max(0.0),
            &telemetry_frame,
            req.width,
            req.height,
        )
    })
    .map_err(|e| Error::other(format!("visual capture_frame: {e}")))?;

    let filename = format!("visual_{}_{:.2}s.png", proj.id, req.time_sec.max(0.0));
    let note = format!(
        "Visual Forge capture '{}' @ {:.2}s ({}x{}, {})",
        proj.name,
        req.time_sec.max(0.0),
        cap.telemetry.width,
        cap.telemetry.height,
        cap.adapter_name
    );
    let provenance = serde_json::json!({
        "engine": "visual-forge-mk2",
        "project_id": proj.id,
        "adapter": cap.adapter_name,
        "backend": cap.backend,
        "time_sec": req.time_sec,
        "vision_telemetry": cap.telemetry,
        "safety": cap.safety,
    });
    let job = library.import_bytes(
        jobs,
        &cap.png_bytes,
        &filename,
        Some(&note),
        None,
        Some(&provenance),
    )?;
    let jid = job.job_id.to_string();
    let local_path = resolve_job_asset(&library.root, &jid, 0).map(|p| p.display().to_string());

    Ok(VisualCaptureLibraryResult {
        project_id: proj.id,
        job_id: jid.clone(),
        library_ref: format!("library:{jid}"),
        content_url: format!("/v1/library/{jid}/content"),
        local_path,
        adapter_name: cap.adapter_name,
        backend: cap.backend,
        telemetry: cap.telemetry,
        safety: cap.safety,
    })
}

/// Deterministically render a Visual Forge project to H.264 High MP4 on the GPU
/// (driven by Audio Forge project stems, any Library/local audio file, or synthetic beat),
/// import into `Library` as `library:{job_id}`, and emit `RenderCompleted` duplex events.
pub fn visual_render_clip_to_library(
    cfg: &Config,
    project_id: &str,
    req: &VisualRenderRequest,
    library: &Library,
    jobs: &JobStore,
) -> Result<VisualRenderLibraryResult> {
    let store = open_visual_store(cfg)?;
    let proj = store
        .load_project(project_id)
        .map_err(|e| Error::other(e.to_string()))?;

    let fps = req.fps.unwrap_or(proj.target_fps).clamp(12, 120);
    let bpm_hint = req.bpm.unwrap_or(128.0);
    let audio_pid = req
        .audio_project_id
        .as_deref()
        .or(proj.linked_audio_project.as_deref());
    let audio_src = req
        .audio_source
        .as_deref()
        .or(proj.linked_audio_source.as_deref());

    let mut temp_files = TempFileCleanupGuard::new();
    let (frames, mux_audio_path, audio_source_used) = if let Some(apid) = audio_pid {
        let astore = open_forge_store(cfg)?;
        let aproj = astore
            .load_project(apid)
            .map_err(|e| Error::other(e.to_string()))?;
        let adir = astore
            .project_dir(apid)
            .map_err(|e| Error::other(e.to_string()))?;
        let start_b = req
            .start_beat
            .filter(|b| b.is_finite())
            .unwrap_or(0.0)
            .max(0.0);
        let bpm_at_start = aproj.bpm_at(start_b).clamp(40.0, 300.0);
        let max_beats = (MAX_VISUAL_CLIP_DURATION_S * bpm_at_start) / 60.0;
        let default_end = audio_project_end_beat(&aproj).max(start_b + 8.0);
        let end_b = req
            .end_beat
            .filter(|b| b.is_finite())
            .unwrap_or(default_end)
            .max(start_b + 1.0)
            .min(start_b + max_beats);
        let (out, frames) =
            render_project_telemetry_track(&aproj, start_b, end_b, &adir.join("samples"), fps)
                .map_err(|e| Error::other(format!("render audio project telemetry: {e}")))?;
        let tmp_wav =
            std::env::temp_dir().join(format!("imaginarium_vf_af_{}.wav", ulid::Ulid::new()));
        std::fs::write(&tmp_wav, &out.master_wav)?;
        temp_files.track(tmp_wav.clone());
        (frames, Some(tmp_wav), Some(format!("audio_project:{apid}")))
    } else if let Some(src_str) = audio_src {
        let resolved = resolve_audio_path(src_str, library)?;
        let dur_s = req
            .duration_s
            .filter(|d| d.is_finite())
            .unwrap_or(MAX_VISUAL_CLIP_DURATION_S)
            .clamp(0.5, MAX_VISUAL_CLIP_DURATION_S);
        let start_s = if req.start_s.is_finite() {
            req.start_s.max(0.0)
        } else {
            0.0
        };
        let tmp_wav = decode_audio_to_temp_wav(&resolved, start_s, Some(dur_s))?;
        temp_files.track(tmp_wav.clone());
        let frames = extract_telemetry_from_wav(&tmp_wav, fps, bpm_hint)
            .map_err(|e| Error::other(format!("extract wav telemetry: {e}")))?;
        (frames, Some(tmp_wav), Some(src_str.to_string()))
    } else {
        let dur = req
            .duration_s
            .filter(|d| d.is_finite())
            .unwrap_or(8.0)
            .clamp(0.5, MAX_VISUAL_CLIP_DURATION_S);
        let frames = build_synthetic_telemetry(project_id, fps, dur, bpm_hint);
        (frames, None, None)
    };

    // Build deduplicated ordered list of passes (primary pass first!)
    let mut passes_ordered: Vec<RenderPassKind> = vec![req.pass];
    for &ep in &req.extra_passes {
        if !passes_ordered.contains(&ep) {
            passes_ordered.push(ep);
        }
    }
    let mut pass_outputs: Vec<(RenderPassKind, PathBuf)> = Vec::with_capacity(passes_ordered.len());
    for &p in &passes_ordered {
        let tmp_p = std::env::temp_dir().join(format!(
            "imaginarium_vf_{}_{}.{}",
            p.as_str(),
            ulid::Ulid::new(),
            p.extension()
        ));
        temp_files.track(tmp_p.clone());
        pass_outputs.push((p, tmp_p));
    }

    let alpha_thresh = req.alpha_luma_threshold.unwrap_or(0.06);
    let stats = HeadlessVisualRenderer::with_shared(|renderer| {
        renderer.render_clip_multipass(
            &proj,
            &frames,
            &pass_outputs,
            mux_audio_path.as_deref(),
            0.0, // Already sliced cleanly into tmp_wav!
            req.width,
            req.height,
            Some(fps),
            alpha_thresh,
        )
    })
    .map_err(|e| Error::other(format!("visual render_clip_multipass: {e}")))?;

    let mut primary_export: Option<VisualPassExport> = None;
    let mut extra_pass_exports: BTreeMap<String, VisualPassExport> = BTreeMap::new();
    for (pass, path) in &pass_outputs {
        let bytes = std::fs::read(path)?;
        let filename = format!(
            "visual_{}_{}_{}x{}_{}fps.{}",
            proj.id,
            pass.as_str(),
            stats.width,
            stats.height,
            stats.fps,
            pass.extension()
        );
        let base_note = req.note.clone().unwrap_or_else(|| {
            format!(
                "Visual Forge Mk2 '{}' [{}] ({}x{} @ {}fps, {:.2}s on {} {})",
                proj.name,
                pass.as_str(),
                stats.width,
                stats.height,
                stats.fps,
                stats.duration_s,
                stats.adapter_name,
                stats.backend
            )
        });
        let note = if *pass == req.pass {
            base_note
        } else {
            format!("{base_note} [{} pass]", pass.as_str())
        };
        let provenance = serde_json::json!({
            "engine": "visual-forge-mk2",
            "project_id": proj.id,
            "pass": pass.as_str(),
            "audio_source": audio_source_used,
            "stats": stats,
        });
        let job = library.import_bytes(
            jobs,
            &bytes,
            &filename,
            Some(&note),
            None,
            Some(&provenance),
        )?;
        let jid = job.job_id.to_string();
        let local_path = resolve_job_asset(&library.root, &jid, 0).map(|p| p.display().to_string());
        let exp = VisualPassExport {
            pass: pass.as_str().to_string(),
            job_id: jid.clone(),
            library_ref: format!("library:{jid}"),
            content_url: format!("/v1/library/{jid}/content"),
            local_path,
        };
        if *pass == req.pass {
            primary_export = Some(exp);
        } else {
            extra_pass_exports.insert(pass.as_str().to_string(), exp);
        }
    }
    drop(temp_files);

    let primary = primary_export
        .ok_or_else(|| Error::other("primary visual render pass missing after export"))?;

    let mut events = vec![VisualDuplexEvent::RenderCompleted {
        at: Utc::now().to_rfc3339(),
        library_job_id: primary.job_id.clone(),
        frames: stats.frames_rendered,
        pass: format!(
            "{}:{}x{}@{}fps",
            req.pass.as_str(),
            stats.width,
            stats.height,
            stats.fps
        ),
    }];
    if stats.safety_clamps_triggered > 0 {
        events.push(VisualDuplexEvent::EngineDiagnostic {
            at: Utc::now().to_rfc3339(),
            message: format!(
                "PhotosensitivityGovernor clamped {} frames during render",
                stats.safety_clamps_triggered
            ),
        });
    }
    let _ = store.append_events(project_id, &events);

    Ok(VisualRenderLibraryResult {
        project_id: proj.id,
        pass: primary.pass,
        job_id: primary.job_id,
        library_ref: primary.library_ref,
        content_url: primary.content_url,
        local_path: primary.local_path,
        audio_source_used,
        extra_pass_exports,
        stats,
    })
}

/// Phase V4 Evolutionary Look Discovery (`imaginarium_visual_evolve`):
/// breeds `@param(...)` uniform genomes directly on the GPU against luminance, contrast,
/// motion energy, palette harmony, and photosafety targets, imports top-k 640×360 preview
/// cards into `library:{job_id}`, and optionally hot-mounts the #1 winner onto the project!
pub fn visual_evolve_look_to_library(
    cfg: &Config,
    project_id: &str,
    req: &VisualEvolveRequest,
    library: &Library,
    jobs: &JobStore,
) -> Result<VisualEvolveLibraryResult> {
    let store = open_visual_store(cfg)?;
    let proj = store
        .load_project(project_id)
        .map_err(|e| Error::other(e.to_string()))?;

    let evo =
        HeadlessVisualRenderer::with_shared(|renderer| evolve_visual_look(renderer, &proj, req))
            .map_err(|e| Error::other(format!("visual evolve failed: {e}")))?;

    let mut exported = Vec::with_capacity(evo.candidates.len());
    for cand in &evo.candidates {
        let filename = format!(
            "visual_evolve_{}_{}_fit{:.0}.png",
            proj.id,
            cand.name,
            cand.fitness * 100.0
        );
        let note = format!(
            "Visual Forge evolved '{}' {} (fitness={:.3}, contrast={:.1}, motion={:.3}, div={:.2})",
            proj.name,
            cand.name,
            cand.fitness,
            cand.metrics.contrast_ratio,
            cand.metrics.motion_energy,
            cand.metrics.color_diversity
        );
        let provenance = serde_json::json!({
            "engine": "visual-forge-evolve",
            "project_id": proj.id,
            "layer_id": evo.layer_id,
            "rank": cand.rank,
            "fitness": cand.fitness,
            "uniforms": cand.uniforms,
            "metrics": cand.metrics,
        });
        let job = library.import_bytes(
            jobs,
            &cand.preview_png,
            &filename,
            Some(&note),
            None,
            Some(&provenance),
        )?;
        let jid = job.job_id.to_string();
        let local_path = resolve_job_asset(&library.root, &jid, 0).map(|p| p.display().to_string());
        exported.push(VisualEvolveCandidateExport {
            rank: cand.rank,
            name: cand.name.clone(),
            fitness: cand.fitness,
            uniforms: cand.uniforms.clone(),
            metrics: cand.metrics.clone(),
            preview_library_ref: format!("library:{jid}"),
            preview_content_url: format!("/v1/library/{jid}/content"),
            preview_local_path: local_path,
        });
    }

    let mut mounted_winner = false;
    if req.mount_winner {
        if let Some(winner) = exported.first() {
            let _ = store.create_checkpoint(&proj, "pre-evolve auto-backup");
            let cmds: Vec<VisualCommand> = winner
                .uniforms
                .iter()
                .map(|(k, &v)| VisualCommand::SetParam {
                    path: format!("scene.layer.{}.uniform.{k}", evo.layer_id),
                    value: visual_core::VisualValue::Float(v),
                })
                .collect();
            if !cmds.is_empty() {
                let _ = visual_apply_commands(cfg, project_id, Actor::Agent, &cmds)?;
                mounted_winner = true;
            }
        }
    }

    Ok(VisualEvolveLibraryResult {
        project_id: proj.id,
        layer_id: evo.layer_id,
        adapter_name: evo.adapter_name,
        backend: evo.backend,
        generations: evo.generations,
        population: evo.population,
        total_evaluated: evo.total_evaluated,
        elapsed_ms: evo.elapsed_ms,
        target_profile: evo.target_profile,
        mounted_winner,
        candidates: exported,
    })
}

/// Result of syncing a Visual Forge project's live GPU dominant color to LAN DMX/WLED lights.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisualSyncLightsResult {
    pub project_id: String,
    pub color_hex: String,
    pub brightness: f32,
    pub packets: Vec<visual_io::LightingSendResult>,
}

/// Capture the project's live GPU dominant color (unless `color_hex_override` is given)
/// and blast synchronized Art-Net / sACN / WLED DDP room lighting frames across the LAN!
pub fn visual_sync_project_lights(
    cfg: &Config,
    project_id: &str,
    protocol: visual_io::LightingProtocol,
    target: &str,
    color_hex_override: Option<&str>,
    brightness: f32,
) -> Result<VisualSyncLightsResult> {
    let proj = visual_get_project(cfg, project_id)?;
    let color_hex = if let Some(c) = color_hex_override {
        c.to_string()
    } else {
        let syn = build_synthetic_telemetry(project_id, 24, 1.0, 128.0);
        let cap = HeadlessVisualRenderer::with_shared(|renderer| {
            renderer.capture_frame(&proj, 2.0, &syn[0], Some(160), Some(90))
        })
        .map_err(|e| Error::other(format!("capture color for light sync: {e}")))?;
        // Pick the most vibrant non-near-black color from the dominant palette!
        cap.telemetry
            .dominant_palette_hex
            .iter()
            .find(|h| {
                let [r, g, b] = visual_io::parse_hex_rgb(h);
                r.max(g).max(b) > 48
            })
            .cloned()
            .unwrap_or_else(|| "#EEBA58".to_string())
    };
    let packets =
        visual_io::sync_project_dmx_fixtures(&proj, protocol, target, &color_hex, brightness)
            .map_err(|e| Error::other(format!("sync project DMX/WLED lights: {e}")))?;
    Ok(VisualSyncLightsResult {
        project_id: proj.id,
        color_hex,
        brightness: brightness.clamp(0.0, 1.0),
        packets,
    })
}
