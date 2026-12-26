//! Local vs remote (HTTP proxy) backends for MCP tools.

use anyhow::{anyhow, Context, Result};
use async_trait::async_trait;
use imaginarium_core::client::{
    ImageDecomposeRequest, ImageEditRequest, ImageGenerateRequest, ImageUpscaleRequest,
    ResponseFormat, VideoEditRequest, VideoExtendRequest, VideoGenerateRequest, VideoKeyframe,
};
use imaginarium_core::config::Config;
use imaginarium_core::estimate;
use imaginarium_core::jobs::JobStore;
use imaginarium_core::library::{audio_from_node_input, media_from_node_input, Library};
use imaginarium_core::models::{
    parse_model_selector, parse_optional_image_background, parse_optional_image_output_format,
    parse_optional_image_quality, parse_optional_thinking_level, ModelId,
};
use imaginarium_core::provider::ProviderRouter;
use imaginarium_core::types::{JobId, JobResult, MediaRef};
use reqwest::Client;
use serde_json::{json, Value};

#[async_trait]
pub trait Backend: Send + Sync {
    async fn models(&self, license_tier: Option<&str>) -> Result<Value>;
    async fn estimate(
        &self,
        kind: &str,
        model: Option<&str>,
        n: u32,
        duration: u32,
        chars: Option<usize>,
        resolution: Option<&str>,
    ) -> Result<Value>;
    async fn image_generate(&self, args: &Value) -> Result<Value>;
    async fn image_edit(&self, args: &Value) -> Result<Value>;
    async fn image_decompose(&self, args: &Value) -> Result<Value>;
    async fn image_upscale(&self, args: &Value) -> Result<Value>;
    async fn video_generate(&self, args: &Value) -> Result<Value>;
    async fn video_edit(&self, args: &Value) -> Result<Value>;
    async fn video_extend(&self, args: &Value) -> Result<Value>;
    async fn job_status(&self, job_id: &str) -> Result<Value>;
    async fn job_wait(&self, job_id: &str) -> Result<Value>;
    async fn jobs_list(&self, limit: usize) -> Result<Value>;
    /// Render a craft timeline (contract v1) into a library job.
    async fn craft_video(&self, args: &Value) -> Result<Value>;
    /// Render a local 3D / procedural Blender preset into a library job.
    async fn craft_blender(&self, args: &Value) -> Result<Value>;
    async fn craft_svg(&self, args: &Value) -> Result<Value>;
    /// Import a local file or base64/data-URL into the media library.
    async fn import_media(&self, args: &Value) -> Result<Value>;
    /// Synthesize speech/narration audio into the media library.
    async fn speech_generate(&self, args: &Value) -> Result<Value>;
    /// Generate open-weight vocal/instrumental music into the media library.
    async fn music_generate(&self, args: &Value) -> Result<Value>;
    /// Generate open-weight SFX/foley/risers into the media library.
    async fn sfx_generate(&self, args: &Value) -> Result<Value>;
    /// Analyze audio BPM, downbeats, energy curve, sections, and beat-locked shots.
    async fn analyze_audio(&self, args: &Value) -> Result<Value>;
    /// Slice an exact audio window into the media library (for H3 Lip-Sync / Ref2VA).
    async fn slice_audio(&self, args: &Value) -> Result<Value>;
    /// Extract a lossless PNG frame (first/last/timestamp) into the media library.
    async fn extract_frame(&self, args: &Value) -> Result<Value>;
    /// Run the 3-tier Video Quality & Motion Gate (`imaginarium_video_qa`).
    async fn video_qa(&self, args: &Value) -> Result<Value>;
    /// Publish a local LAN Screening Room batch.
    async fn review_create(&self, args: &Value) -> Result<Value>;
    /// Check or wait for a Screening Room verdict.
    async fn review_wait(&self, args: &Value) -> Result<Value>;
    /// Audio Forge Phase 1: create/get/list project.
    async fn forge_project(&self, args: &Value) -> Result<Value>;
    /// Audio Forge Phase 1: dispatch one or more AudioCommands.
    async fn forge_command(&self, args: &Value) -> Result<Value>;
    /// Audio Forge Phase 1: create/list/rollback checkpoints.
    async fn forge_checkpoint(&self, args: &Value) -> Result<Value>;
    /// Audio Forge Phase 1: deterministic 48 kHz WAV + stems render into library:{job_id}.
    async fn forge_render(&self, args: &Value) -> Result<Value>;
    /// Audio Forge Phase 2: pure-Rust MIR perception (LUFS/True Peak/7-band FFT/clash/spectrogram).
    async fn forge_analyze(&self, args: &Value) -> Result<Value>;
    /// Audio Forge Phase 2: sub-50ms single-track patch audition with temporary param overrides.
    async fn forge_audition(&self, args: &Value) -> Result<Value>;
    /// Audio Forge Phase 3: Sample Forge & Mic Capture (ingest/inspect/recipe/auto_slice/pitch_to_midi/bounce).
    async fn forge_sample(&self, args: &Value) -> Result<Value>;
    /// Audio Forge Phase 4+5: Classic Synth Fleet, Manifests, Preset Morphing & Sandboxed Live DSP.
    async fn forge_synth(&self, args: &Value) -> Result<Value>;
    /// Audio Forge Phase 5: CLAP plugin scanner and JSON parameter introspection.
    async fn forge_clap(&self, args: &Value) -> Result<Value>;
    /// Audio Forge Milestone 5: Unified crash-isolated CLAP + MIT VST3 plugin scanner.
    async fn forge_plugin_scan(&self, args: &Value) -> Result<Value>;
    /// Audio Forge Milestone 5: Load a CLAP or VST3 plugin onto an Audio Forge track.
    async fn forge_plugin_load(&self, args: &Value) -> Result<Value>;
    /// Audio Forge Milestone 5: Paginated & search-filtered CLAP/VST3 parameter inspector.
    async fn forge_plugin_inspect(&self, args: &Value) -> Result<Value>;
    /// Audio Forge Milestone 5: Set parameters and/or state_b64 on a mounted CLAP/VST3 track.
    async fn forge_plugin_set(&self, args: &Value) -> Result<Value>;
    /// Audio Forge Phase 7: Post-Human Hyper-Matrix rayon evolutionary sound discovery.
    async fn forge_evolve(&self, args: &Value) -> Result<Value>;
    /// Audio Forge Phase 9: Post-Human Chimera-Splice 4-gene sub-acoustic DNA cross-breeding.
    async fn forge_chimera(&self, args: &Value) -> Result<Value>;
    /// Audio Forge Mk1.2: Seed-vs-Reference Acoustic X-Ray & calibration history.
    async fn forge_compare(&self, args: &Value) -> Result<Value>;
    /// Audio Forge Phase 1: read/drain DuplexEvent inbox.
    async fn forge_events(&self, args: &Value) -> Result<Value>;
    /// Visual Forge Mk2: create/get/list visual projects and list built-in WGSL presets.
    async fn visual_project(&self, args: &Value) -> Result<Value>;
    /// Visual Forge Mk2: apply one or more VisualCommands.
    async fn visual_command(&self, args: &Value) -> Result<Value>;
    /// Visual Forge Mk2: create/list/rollback atomic visual checkpoints.
    async fn visual_checkpoint(&self, args: &Value) -> Result<Value>;
    /// Visual Forge Mk2: off-thread naga WGSL validation + live hot-swap.
    async fn visual_eval_wgsl(&self, args: &Value) -> Result<Value>;
    /// Visual Forge Mk2: single-frame headless GPU PNG capture + VisionTelemetry.
    async fn visual_capture(&self, args: &Value) -> Result<Value>;
    /// Visual Forge Mk2: deterministic audio-reactive GPU MP4 render into library:{job_id}.
    async fn visual_render(&self, args: &Value) -> Result<Value>;
    /// Visual Forge Mk2: read/drain VisualDuplexEvent inbox.
    async fn visual_events(&self, args: &Value) -> Result<Value>;
    /// Visual Forge Mk2 Phase V3: pure-Rust ISF v2.0 list/transpile/load via naga 30.
    async fn visual_isf(&self, args: &Value) -> Result<Value>;
    /// Visual Forge Mk2 Phase V4: GPU evolutionary uniform & look discovery.
    async fn visual_evolve(&self, args: &Value) -> Result<Value>;
    /// Visual Forge Mk2 Phase V5: Pro VJ I/O (OSC, Art-Net/sACN/WLED DMX, MIDI, stage caps).
    async fn visual_io(&self, args: &Value) -> Result<Value>;
    /// Pure-Rust Video-Forge: H3 LoRA surgeon/composer, 5+17k timeline, audio envelope, EDT mask profiler, Gemini autoprompt & multi-clip chain projects.
    async fn video_forge(&self, args: &Value) -> Result<Value>;
}

pub struct LocalBackend {
    router: ProviderRouter,
    library: Library,
    cfg: Config,
}

impl LocalBackend {
    pub fn new(cfg: Config) -> Result<Self> {
        let library = Library::new(cfg.library_dir());
        let router = ProviderRouter::from_config(cfg.clone());
        Ok(Self {
            router,
            library,
            cfg,
        })
    }

    fn jobs(&self) -> Result<JobStore> {
        JobStore::open(&self.cfg.db_path()).map_err(|e| anyhow!(e))
    }
}

fn parse_model(s: Option<&str>, default: &str) -> Result<ModelId> {
    match parse_model_selector(s).map_err(|e| anyhow!(e))? {
        Some(m) => Ok(m),
        None => ModelId::parse(default).map_err(|e| anyhow!(e)),
    }
}

fn optional_model(s: Option<&str>) -> Result<Option<ModelId>> {
    parse_model_selector(s).map_err(|e| anyhow!(e))
}

fn parse_mcp_control(
    args: &Value,
    lib_root: &std::path::Path,
    default_source: Option<&MediaRef>,
) -> Result<Option<imaginarium_core::ControlConditioning>> {
    let ct = args["control_type"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let cr = args["control_reference"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    match (ct, cr) {
        (Some(ct_s), Some(cr_s)) => {
            let control_type =
                imaginarium_core::ControlType::parse(ct_s).map_err(|e| anyhow!(e))?;
            let control_reference =
                media_from_node_input(cr_s, lib_root).map_err(|e| anyhow!(e))?;
            let source_reference = match args["source_reference"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                Some(s) => Some(media_from_node_input(s, lib_root).map_err(|e| anyhow!(e))?),
                None => default_source.cloned(),
            };
            let mask_reference = args["mask_reference"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| media_from_node_input(s, lib_root))
                .transpose()
                .map_err(|e| anyhow!(e))?;
            let control_context_scale = args["control_context_scale"].as_f64().map(|v| v as f32);
            Ok(Some(imaginarium_core::ControlConditioning {
                control_type,
                control_reference,
                source_reference,
                mask_reference,
                control_context_scale,
            }))
        }
        (Some(ct_s), None) if default_source.is_some() => {
            let control_type =
                imaginarium_core::ControlType::parse(ct_s).map_err(|e| anyhow!(e))?;
            let src = default_source.unwrap().clone();
            let mask_reference = args["mask_reference"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| media_from_node_input(s, lib_root))
                .transpose()
                .map_err(|e| anyhow!(e))?;
            let control_context_scale = args["control_context_scale"].as_f64().map(|v| v as f32);
            Ok(Some(imaginarium_core::ControlConditioning {
                control_type,
                control_reference: src.clone(),
                source_reference: Some(src),
                mask_reference,
                control_context_scale,
            }))
        }
        (None, None) => Ok(None),
        _ => Err(anyhow!(
            "control_type and control_reference must be provided together"
        )),
    }
}

fn parse_mcp_keyframes(args: &Value, lib_root: &std::path::Path) -> Result<Vec<VideoKeyframe>> {
    let Some(raw) = args.get("keyframes") else {
        return Ok(Vec::new());
    };
    if raw.is_null() {
        return Ok(Vec::new());
    }
    let arr = raw
        .as_array()
        .ok_or_else(|| anyhow!("keyframes must be an array of {{image, timestamp_s}}"))?;
    let mut out = Vec::with_capacity(arr.len());
    for (idx, item) in arr.iter().enumerate() {
        let img_str = item
            .get("image")
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow!("keyframes[{idx}].image must be a string"))?;
        let timestamp_s = item
            .get("timestamp_s")
            .and_then(Value::as_f64)
            .ok_or_else(|| anyhow!("keyframes[{idx}].timestamp_s must be a number"))?;
        let image = media_from_node_input(img_str, lib_root).map_err(|e| anyhow!(e))?;
        out.push(VideoKeyframe { image, timestamp_s });
    }
    Ok(out)
}

fn resolve_local_or_library_path(
    raw: &str,
    lib_root: &std::path::Path,
) -> Result<(std::path::PathBuf, Option<String>)> {
    if let Some((job_id, idx)) = imaginarium_core::library::parse_library_ref(raw) {
        let p = imaginarium_core::library::resolve_job_asset(lib_root, &job_id, idx)
            .ok_or_else(|| anyhow!("library asset not found: {job_id}#{idx}"))?;
        return Ok((p, Some(job_id)));
    }
    let trimmed = raw.trim();
    if imaginarium_core::library::is_safe_asset_id(trimmed) {
        if let Some(p) = imaginarium_core::library::resolve_job_asset(lib_root, trimmed, 0) {
            return Ok((p, Some(trimmed.to_string())));
        }
    }
    let p = std::path::PathBuf::from(trimmed);
    if p.is_file() {
        return Ok((p, None));
    }
    Err(anyhow!(
        "source not found as library job_id or local file: {trimmed}"
    ))
}

fn resolve_confined_mcp_library_ref(
    raw: &str,
    lib_root: &std::path::Path,
) -> Result<(std::path::PathBuf, String, String)> {
    let trimmed = raw.trim();
    if let Some((job_id, idx)) = imaginarium_core::library::parse_library_ref(trimmed) {
        let p = imaginarium_core::library::resolve_job_asset(lib_root, &job_id, idx).ok_or_else(
            || {
                anyhow!(imaginarium_core::Error::AssetNotFound(format!(
                    "library asset not found: {job_id}#{idx}"
                )))
            },
        )?;
        let canon = if idx > 0 {
            format!("library:{job_id}#{idx}")
        } else {
            format!("library:{job_id}")
        };
        return Ok((p, job_id, canon));
    }
    if imaginarium_core::library::is_safe_asset_id(trimmed) {
        let p = imaginarium_core::library::resolve_job_asset(lib_root, trimmed, 0).ok_or_else(
            || {
                anyhow!(imaginarium_core::Error::AssetNotFound(format!(
                    "library asset not found: {trimmed}"
                )))
            },
        )?;
        return Ok((p, trimmed.to_string(), format!("library:{trimmed}")));
    }
    Err(anyhow!(imaginarium_core::Error::forbidden(
        "Video-Forge requires library:{job_id} media references (bare host paths are not accepted)"
    )))
}

fn parse_mcp_h3_omni(
    args: &Value,
    lib_root: &std::path::Path,
) -> Result<Option<imaginarium_core::H3OmniOptions>> {
    let loras: Vec<imaginarium_core::VideoLoraSpec> = match args.get("loras") {
        Some(v) if !v.is_null() => {
            serde_json::from_value(v.clone()).map_err(|e| anyhow!("invalid loras: {e}"))?
        }
        _ => Vec::new(),
    };
    for l in &loras {
        imaginarium_core::validate_safe_lora_filename(&l.filename).map_err(|e| anyhow!(e))?;
    }
    let guide_files = match args["guide_files"].as_array() {
        Some(arr) => arr
            .iter()
            .filter_map(Value::as_str)
            .map(|s| media_from_node_input(s, lib_root))
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| anyhow!(e))?,
        None => Vec::new(),
    };
    let continue_from = args["continue_from"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let continue_overlap_frames = crate::args::optional_u32(args, "continue_overlap_frames")?;
    let audio_mode = args["audio_mode"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(imaginarium_core::H3AudioMode::parse)
        .transpose()
        .map_err(|e| anyhow!(e))?;
    let sigma_preset = args["sigma_preset"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(imaginarium_core::H3SigmaPreset::parse)
        .transpose()
        .map_err(|e| anyhow!(e))?;
    let flow_shift = crate::args::optional_f64(args, "flow_shift")?.map(|v| v as f32);
    let audio_flow_shift = crate::args::optional_f64(args, "audio_flow_shift")?.map(|v| v as f32);
    let num_inference_steps = crate::args::optional_u32(args, "num_inference_steps")?;
    let sampler = args["sampler"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(imaginarium_core::H3SamplerKind::parse)
        .transpose()
        .map_err(|e| anyhow!(e))?;

    if !loras.is_empty()
        || !guide_files.is_empty()
        || continue_from.is_some()
        || continue_overlap_frames.is_some()
        || audio_mode.is_some()
        || sigma_preset.is_some()
        || flow_shift.is_some()
        || audio_flow_shift.is_some()
        || num_inference_steps.is_some()
        || sampler.is_some()
    {
        Ok(Some(imaginarium_core::H3OmniOptions {
            loras,
            guide_files,
            continue_from,
            continue_overlap_frames,
            audio_mode,
            flow_shift,
            audio_flow_shift,
            sigma_preset,
            num_inference_steps,
            sampler,
            seam_edit: None,
        }))
    } else {
        Ok(None)
    }
}

fn parse_frame_position(args: &Value) -> Result<imaginarium_core::craft_video::FramePosition> {
    let pos = args["position"].as_str().map(str::trim);
    let ts = crate::args::optional_f64(args, "timestamp_s")?;
    match (pos, ts) {
        (Some("first"), _) => Ok(imaginarium_core::craft_video::FramePosition::First),
        (Some("last"), None) | (None, None) => {
            Ok(imaginarium_core::craft_video::FramePosition::Last)
        }
        (Some("timestamp") | None, Some(t)) => {
            Ok(imaginarium_core::craft_video::FramePosition::Timestamp(t))
        }
        (Some("timestamp"), None) => Err(anyhow!("timestamp_s required when position=timestamp")),
        (Some(other), _) => Err(anyhow!(
            "invalid position {other:?} (use first, last, or timestamp)"
        )),
    }
}

fn job_json(r: JobResult) -> Value {
    serde_json::to_value(r).unwrap_or(json!({ "ok": false, "error": "serialize" }))
}

#[async_trait]
impl Backend for LocalBackend {
    async fn models(&self, license_tier: Option<&str>) -> Result<Value> {
        let tier = match license_tier
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"))
        {
            Some(s) => Some(imaginarium_core::LicenseTier::parse(s).map_err(|e| anyhow!(e))?),
            None => None,
        };
        let mut doc = imaginarium_core::client::models_table_json_filtered(tier);
        if let Some(obj) = doc.as_object_mut() {
            obj.insert("providers".into(), json!(self.router.provider_statuses()));
            obj.insert(
                "blender".into(),
                json!(imaginarium_core::blender::probe_status(&self.cfg)),
            );
            obj.insert(
                "svg".into(),
                json!(imaginarium_core::detect_svg_renderer(&self.cfg)),
            );
            obj.insert(
                "video_qa".into(),
                json!(imaginarium_core::detect_video_qa_capability(&self.cfg)),
            );
        }
        Ok(doc)
    }

    async fn estimate(
        &self,
        kind: &str,
        model: Option<&str>,
        n: u32,
        duration: u32,
        chars: Option<usize>,
        resolution: Option<&str>,
    ) -> Result<Value> {
        let mid = match parse_model_selector(model).map_err(|e| anyhow!(e))? {
            Some(m) => m,
            None if kind == "video" => ModelId::Video15,
            None if kind == "music" => ModelId::MinimaxMusic3,
            None if kind == "sfx" => ModelId::StableAudio3SmallSfx,
            None if kind == "audio" || kind == "speech" => ModelId::Gemini38FlashTts,
            None => ModelId::Image,
        };
        let e = match kind {
            "video" => estimate::estimate_video(mid, duration, resolution),
            "music" => estimate::estimate_open_audio(mid, f64::from(duration), n),
            "sfx" => estimate::estimate_open_audio(mid, f64::from(duration), n),
            "audio" | "speech" => {
                estimate::estimate_speech(mid, chars.unwrap_or(500.max(n as usize)))
            }
            _ => estimate::estimate_image_with_resolution(mid, n, resolution),
        };
        Ok(serde_json::to_value(e)?)
    }

    async fn image_generate(&self, args: &Value) -> Result<Value> {
        let prompt = args["prompt"]
            .as_str()
            .ok_or_else(|| anyhow!("prompt required"))?
            .to_string();
        let model = parse_model(args["model"].as_str(), "image")?;
        let quality = parse_optional_image_quality(args["quality"].as_str())?;
        let background = parse_optional_image_background(args["background"].as_str())?;
        let thinking_level = parse_optional_thinking_level(args["thinking_level"].as_str())?;
        let google_search = crate::args::bool_or(args, "google_search", false)?;
        let previous_interaction_id = args["continue_job"]
            .as_str()
            .or_else(|| args["previous_interaction_id"].as_str())
            .map(str::to_string);
        let output_format = parse_optional_image_output_format(args["output_format"].as_str())?;
        let jobs = self.jobs()?;
        let r = self
            .router
            .image_generate(
                ImageGenerateRequest {
                    prompt,
                    model,
                    n: crate::args::u32_or(args, "n", 1)?,
                    aspect_ratio: args["aspect_ratio"].as_str().map(str::to_string),
                    resolution: args["resolution"].as_str().map(str::to_string),
                    quality,
                    response_format: ResponseFormat::Url,
                    background,
                    thinking_level,
                    google_search,
                    previous_interaction_id,
                    output_format,
                },
                &self.library,
                Some(&jobs),
            )
            .await
            .map_err(|e| anyhow!(e))?;
        Ok(job_json(r))
    }

    async fn image_edit(&self, args: &Value) -> Result<Value> {
        let prompt = args["prompt"]
            .as_str()
            .ok_or_else(|| anyhow!("prompt required"))?
            .to_string();
        let images = args["images"]
            .as_array()
            .ok_or_else(|| anyhow!("images required"))?
            .iter()
            .filter_map(|v| v.as_str())
            .map(|s| media_from_node_input(s, &self.library.root))
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| anyhow!(e))?;
        let mask = args["mask"]
            .as_str()
            .map(|s| media_from_node_input(s, &self.library.root))
            .transpose()
            .map_err(|e| anyhow!(e))?;
        let model = parse_model(args["model"].as_str(), "image")?;
        let quality = parse_optional_image_quality(args["quality"].as_str())?;
        let background = parse_optional_image_background(args["background"].as_str())?;
        let thinking_level = parse_optional_thinking_level(args["thinking_level"].as_str())?;
        let google_search = crate::args::bool_or(args, "google_search", false)?;
        let previous_interaction_id = args["continue_job"]
            .as_str()
            .or_else(|| args["previous_interaction_id"].as_str())
            .map(str::to_string);
        let output_format = parse_optional_image_output_format(args["output_format"].as_str())?;
        let jobs = self.jobs()?;
        let r = self
            .router
            .image_edit(
                ImageEditRequest {
                    prompt,
                    model,
                    images,
                    mask,
                    n: crate::args::u32_or(args, "n", 1)?,
                    aspect_ratio: args["aspect_ratio"].as_str().map(str::to_string),
                    resolution: args["resolution"].as_str().map(str::to_string),
                    quality,
                    response_format: ResponseFormat::Url,
                    background,
                    thinking_level,
                    google_search,
                    previous_interaction_id,
                    output_format,
                },
                &self.library,
                Some(&jobs),
            )
            .await
            .map_err(|e| anyhow!(e))?;
        Ok(job_json(r))
    }

    async fn image_decompose(&self, args: &Value) -> Result<Value> {
        let image_raw = args["image"]
            .as_str()
            .ok_or_else(|| anyhow!("image required (library:{{job_id}}, data: URL, or URL)"))?;
        let image = media_from_node_input(image_raw, &self.library.root).map_err(|e| anyhow!(e))?;
        let model = parse_model(args["model"].as_str(), "nb3")?;
        let thinking_level = parse_optional_thinking_level(args["thinking_level"].as_str())?;
        let jobs = self.jobs()?;
        let r = self
            .router
            .image_decompose(
                ImageDecomposeRequest {
                    image,
                    prompt: args["prompt"].as_str().map(str::to_string),
                    model,
                    resolution: args["resolution"].as_str().map(str::to_string),
                    thinking_level,
                },
                &self.library,
                Some(&jobs),
            )
            .await
            .map_err(|e| anyhow!(e))?;
        Ok(job_json(r))
    }

    async fn image_upscale(&self, args: &Value) -> Result<Value> {
        let image_raw = args["image"]
            .as_str()
            .ok_or_else(|| anyhow!("image required (library:{{job_id}}, data: URL, or URL)"))?;
        let image = media_from_node_input(image_raw, &self.library.root).map_err(|e| anyhow!(e))?;
        let model = parse_model(args["model"].as_str(), "nb3")?;
        let resolution = args["resolution"].as_str().unwrap_or("4k").to_string();
        let jobs = self.jobs()?;
        let r = self
            .router
            .image_upscale(
                ImageUpscaleRequest {
                    image,
                    model,
                    resolution,
                    gcs_uri: args["gcs_uri"].as_str().map(str::to_string),
                },
                &self.library,
                Some(&jobs),
            )
            .await
            .map_err(|e| anyhow!(e))?;
        Ok(job_json(r))
    }

    async fn video_generate(&self, args: &Value) -> Result<Value> {
        let model = optional_model(args["model"].as_str())?;
        let explicit = model.is_some();
        let refs = match args["reference_images"].as_array() {
            Some(a) => a
                .iter()
                .filter_map(|v| v.as_str())
                .map(|s| media_from_node_input(s, &self.library.root))
                .collect::<std::result::Result<Vec<_>, _>>()
                .map_err(|e| anyhow!(e))?,
            None => Vec::new(),
        };
        let image = args["image"]
            .as_str()
            .map(|s| media_from_node_input(s, &self.library.root))
            .transpose()
            .map_err(|e| anyhow!(e))?;
        let last_frame = args["last_frame"]
            .as_str()
            .map(|s| media_from_node_input(s, &self.library.root))
            .transpose()
            .map_err(|e| anyhow!(e))?;
        let keyframes = parse_mcp_keyframes(args, &self.library.root)?;
        let ref_videos = match args["reference_videos"].as_array() {
            Some(a) => a
                .iter()
                .filter_map(|v| v.as_str())
                .map(|s| media_from_node_input(s, &self.library.root))
                .collect::<std::result::Result<Vec<_>, _>>()
                .map_err(|e| anyhow!(e))?,
            None => Vec::new(),
        };
        let raw_audios: Vec<&str> = match args["reference_audios"].as_array() {
            Some(a) => a.iter().filter_map(|v| v.as_str()).collect(),
            None => {
                if let Some(one) = args["voice_id"].as_str().or_else(|| args["voice"].as_str()) {
                    vec![one]
                } else {
                    Vec::new()
                }
            }
        };
        let reference_audios = raw_audios
            .into_iter()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| audio_from_node_input(s, &self.library.root))
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| anyhow!(e))?;
        let seed = args["seed"].as_u64();
        let enable_transcription = crate::args::optional_bool(args, "enable_transcription")?;
        let control = parse_mcp_control(args, &self.library.root, None)?;
        let timeline_guides: Vec<imaginarium_core::TimelineGuide> =
            match args.get("timeline_guides") {
                Some(v) if !v.is_null() => serde_json::from_value(v.clone())
                    .map_err(|e| anyhow!("invalid timeline_guides: {e}"))?,
                _ => Vec::new(),
            };
        let h3_omni = parse_mcp_h3_omni(args, &self.library.root)?;
        let no_wait = crate::args::bool_or(args, "no_wait", false)?;
        let jobs = self.jobs()?;
        let r = self
            .router
            .video_generate(
                VideoGenerateRequest {
                    prompt: args["prompt"].as_str().map(str::to_string),
                    model,
                    explicit_model: explicit,
                    image,
                    last_frame,
                    keyframes,
                    reference_images: refs,
                    reference_videos: ref_videos,
                    reference_audios,
                    duration: crate::args::optional_u32(args, "duration")?,
                    aspect_ratio: args["aspect_ratio"].as_str().map(str::to_string),
                    resolution: args["resolution"].as_str().map(str::to_string),
                    seed,
                    enable_transcription,
                    control,
                    timeline_guides,
                    h3_omni,
                },
                &self.library,
                Some(&jobs),
                !no_wait,
            )
            .await
            .map_err(|e| anyhow!(e))?;
        Ok(job_json(r))
    }

    async fn video_edit(&self, args: &Value) -> Result<Value> {
        let prompt = args["prompt"]
            .as_str()
            .ok_or_else(|| anyhow!("prompt required"))?
            .to_string();
        let video = args["video"]
            .as_str()
            .ok_or_else(|| anyhow!("video required"))?;
        let model = optional_model(args["model"].as_str())?;
        let no_wait = crate::args::bool_or(args, "no_wait", false)?;
        let jobs = self.jobs()?;
        let video_ref = media_from_node_input(video, &self.library.root).map_err(|e| anyhow!(e))?;
        let control = parse_mcp_control(args, &self.library.root, Some(&video_ref))?;
        let r = self
            .router
            .video_edit(
                VideoEditRequest {
                    prompt,
                    video: video_ref,
                    model,
                    control,
                },
                &self.library,
                Some(&jobs),
                !no_wait,
            )
            .await
            .map_err(|e| anyhow!(e))?;
        Ok(job_json(r))
    }

    async fn video_extend(&self, args: &Value) -> Result<Value> {
        let prompt = args["prompt"]
            .as_str()
            .ok_or_else(|| anyhow!("prompt required"))?
            .to_string();
        let video = args["video"]
            .as_str()
            .ok_or_else(|| anyhow!("video required"))?;
        let model = optional_model(args["model"].as_str())?;
        let no_wait = crate::args::bool_or(args, "no_wait", false)?;
        let jobs = self.jobs()?;
        let r = self
            .router
            .video_extend(
                VideoExtendRequest {
                    prompt,
                    video: media_from_node_input(video, &self.library.root)
                        .map_err(|e| anyhow!(e))?,
                    duration: crate::args::optional_u32(args, "duration")?,
                    model,
                },
                &self.library,
                Some(&jobs),
                !no_wait,
            )
            .await
            .map_err(|e| anyhow!(e))?;
        Ok(job_json(r))
    }

    async fn job_status(&self, job_id: &str) -> Result<Value> {
        let jobs = self.jobs()?;
        let r = self
            .router
            .video_status_once(&JobId(job_id.to_string()), &self.library, &jobs)
            .await
            .map_err(|e| anyhow!(e))?;
        Ok(job_json(r))
    }

    async fn job_wait(&self, job_id: &str) -> Result<Value> {
        let jobs = self.jobs()?;
        let r = self
            .router
            .video_wait(&JobId(job_id.to_string()), &self.library, &jobs)
            .await
            .map_err(|e| anyhow!(e))?;
        Ok(job_json(r))
    }

    async fn jobs_list(&self, limit: usize) -> Result<Value> {
        let jobs = self.jobs()?;
        let list = jobs.list_recent(limit).map_err(|e| anyhow!(e))?;
        Ok(serde_json::to_value(list)?)
    }

    async fn craft_video(&self, args: &Value) -> Result<Value> {
        let timeline: imaginarium_core::craft_video::VideoTimeline = serde_json::from_value(
            args.get("timeline")
                .cloned()
                .ok_or_else(|| anyhow!("timeline required (VideoTimeline v1 object)"))?,
        )
        .map_err(|e| anyhow!("timeline parse: {e}"))?;
        let wait = crate::args::bool_or(args, "wait", false)?;
        let jobs = self.jobs()?;
        let library = self.library.clone();
        let root = self.cfg.library_dir();
        if wait {
            // Blocking render on this tool call (the MCP loop is serial —
            // callers wanting concurrency use wait=false + job_status).
            let r = tokio::task::spawn_blocking(move || {
                imaginarium_core::craft_video::render_timeline(
                    &library, &jobs, &root, &timeline, None,
                )
            })
            .await
            .map_err(|e| anyhow!("render task: {e}"))?
            .map_err(|e| anyhow!(e))?;
            return Ok(job_json(r));
        }
        // Async: pending row now, render in the background, finalize under the
        // same id; every failure path flips the row to failed (never stuck).
        let job_id = JobId::new();
        let pending = JobResult::pending(
            job_id.clone(),
            imaginarium_core::types::JobMode::CraftExport,
            "local-craft",
            timeline.note.clone(),
        );
        jobs.upsert_result(&pending).map_err(|e| anyhow!(e))?;
        let db_path = self.cfg.db_path();
        let jid = job_id.clone();
        std::thread::spawn(move || {
            let rendered = imaginarium_core::craft_video::render_timeline(
                &library,
                &jobs,
                &root,
                &timeline,
                Some(jid.clone()),
            );
            if let Err(e) = rendered {
                if let Ok(store) = JobStore::open(&db_path) {
                    let failed = JobResult::failure(
                        jid,
                        imaginarium_core::types::JobMode::CraftExport,
                        "local-craft",
                        "craft",
                        e.to_string(),
                    );
                    let _ = store.upsert_result(&failed);
                }
            }
        });
        Ok(job_json(pending))
    }

    async fn craft_blender(&self, args: &Value) -> Result<Value> {
        let req: imaginarium_core::blender::BlenderRenderRequest =
            serde_json::from_value(args.clone())
                .map_err(|e| anyhow!("blender request parse: {e}"))?;
        let wait = crate::args::bool_or(args, "wait", false)?;
        let jobs = self.jobs()?;
        let library = self.library.clone();
        let cfg = self.cfg.clone();
        if wait {
            let r = tokio::task::spawn_blocking(move || {
                imaginarium_core::blender::render_to_library(&cfg, &library, &jobs, &req, None)
            })
            .await
            .map_err(|e| anyhow!("blender task: {e}"))?
            .map_err(|e| anyhow!(e))?;
            return Ok(job_json(r));
        }
        let job_id = JobId::new();
        let pending = JobResult::pending(
            job_id.clone(),
            imaginarium_core::types::JobMode::CraftExport,
            "local-blender",
            req.note
                .clone()
                .or_else(|| Some(format!("blender {}", req.preset.as_str()))),
        );
        jobs.upsert_result(&pending).map_err(|e| anyhow!(e))?;
        let db_path = self.cfg.db_path();
        let jid = job_id.clone();
        std::thread::spawn(move || {
            let rendered = imaginarium_core::blender::render_to_library(
                &cfg,
                &library,
                &jobs,
                &req,
                Some(jid.clone()),
            );
            if let Err(e) = rendered {
                if let Ok(store) = JobStore::open(&db_path) {
                    let failed = JobResult::failure(
                        jid,
                        imaginarium_core::types::JobMode::CraftExport,
                        "local-blender",
                        "blender",
                        e.to_string(),
                    );
                    let _ = store.upsert_result(&failed);
                }
            }
        });
        Ok(job_json(pending))
    }

    async fn craft_svg(&self, args: &Value) -> Result<Value> {
        let req: imaginarium_core::SvgRenderRequest = serde_json::from_value(args.clone())
            .map_err(|e| anyhow!("svg render request parse: {e}"))?;
        let jobs = self.jobs()?;
        let res = imaginarium_core::render_svg_to_library(&self.cfg, req, &self.library, &jobs)
            .await
            .map_err(|e| anyhow!(e))?;
        Ok(job_json(res))
    }

    async fn import_media(&self, args: &Value) -> Result<Value> {
        let note = args["note"].as_str().map(str::to_string);
        let filename_arg = args["filename"].as_str().map(str::to_string);
        let (bytes, filename) = if let Some(path_str) = args["path"].as_str() {
            let p = std::path::Path::new(path_str);
            let meta =
                std::fs::metadata(p).with_context(|| format!("failed to stat {}", p.display()))?;
            if meta.len() as usize > imaginarium_core::library::IMPORT_MAX_BYTES {
                return Err(anyhow!(
                    "file exceeds max 40MB import limit ({} bytes)",
                    meta.len()
                ));
            }
            let bytes =
                std::fs::read(p).with_context(|| format!("failed to read {}", p.display()))?;
            let fname = filename_arg.unwrap_or_else(|| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("import.bin")
                    .to_string()
            });
            (bytes, fname)
        } else if let Some(data_str) = args["data"].as_str() {
            let (bytes, ext) = imaginarium_core::library::decode_data_url_or_b64(data_str)
                .map_err(|e| anyhow!(e))?;
            if bytes.len() > imaginarium_core::library::IMPORT_MAX_BYTES {
                return Err(anyhow!("import exceeds max 40MB limit"));
            }
            let fname = filename_arg.unwrap_or_else(|| format!("import.{ext}"));
            (bytes, fname)
        } else {
            return Err(anyhow!("either path or data is required"));
        };

        let jobs = self.jobs()?;
        let r = self
            .library
            .import_bytes(&jobs, &bytes, &filename, note.as_deref(), None, None)
            .map_err(|e| anyhow!(e))?;
        Ok(job_json(r))
    }

    async fn speech_generate(&self, args: &Value) -> Result<Value> {
        let text = args["text"]
            .as_str()
            .or_else(|| args["input"].as_str())
            .ok_or_else(|| anyhow!("text required"))?
            .to_string();
        let model = parse_model(args["model"].as_str(), "gemini-3.8-flash-tts")?;
        let voice = args["voice"]
            .as_str()
            .or_else(|| args["voice_id"].as_str())
            .map(str::to_string);
        let style = args["style"].as_str().map(str::to_string);
        let language = args["language"].as_str().map(str::to_string);
        let output_format = args["output_format"]
            .as_str()
            .or_else(|| args["format"].as_str())
            .map(str::to_string);
        let jobs = self.jobs()?;
        let res = self
            .router
            .speech_generate(
                imaginarium_core::SpeechGenerateRequest {
                    text,
                    model,
                    voice,
                    style,
                    language,
                    output_format,
                },
                &self.library,
                Some(&jobs),
            )
            .await
            .map_err(|e| anyhow!(e))?;
        Ok(serde_json::to_value(res)?)
    }

    async fn music_generate(&self, args: &Value) -> Result<Value> {
        let style = args["style"]
            .as_str()
            .or_else(|| args["prompt"].as_str())
            .or_else(|| args["caption"].as_str())
            .ok_or_else(|| anyhow!("style required"))?
            .to_string();
        let model = parse_model(args["model"].as_str(), "minimax-music-3")?;
        let reference_audio = match args["reference_audio"].as_str() {
            Some(s) if !s.trim().is_empty() => {
                let (p, _) = resolve_local_or_library_path(s, &self.library.root)?;
                Some(imaginarium_core::MediaRef::Path {
                    path: p.display().to_string(),
                })
            }
            _ => None,
        };
        let jobs = self.jobs()?;
        let res = self
            .router
            .music_generate(
                imaginarium_core::MusicGenerateRequest {
                    model,
                    style,
                    lyrics: args["lyrics"].as_str().map(str::to_string),
                    instrumental: args["instrumental"].as_bool().unwrap_or(false),
                    duration_s: args["duration_s"]
                        .as_f64()
                        .or_else(|| args["duration"].as_f64()),
                    bpm: args["bpm"].as_u64().map(|v| v as u32),
                    key_scale: args["key_scale"]
                        .as_str()
                        .or_else(|| args["key"].as_str())
                        .map(str::to_string),
                    time_signature: args["time_signature"].as_str().map(str::to_string),
                    vocal_language: args["vocal_language"]
                        .as_str()
                        .or_else(|| args["language"].as_str())
                        .map(str::to_string),
                    n: args["n"].as_u64().map(|v| v as u32).unwrap_or(1),
                    seed: args["seed"].as_u64(),
                    steps: args["steps"].as_u64().map(|v| v as u32),
                    thinking: args["thinking"].as_bool(),
                    reference_audio,
                    continue_job: args["continue_job"]
                        .as_str()
                        .or_else(|| args["previous_interaction_id"].as_str())
                        .map(str::to_string),
                    init_noise_level: args["init_noise_level"].as_f64().map(|v| v as f32),
                    repaint_start_s: args["repaint_start_s"].as_f64(),
                    repaint_end_s: args["repaint_end_s"].as_f64(),
                    output_format: args["output_format"]
                        .as_str()
                        .or_else(|| args["format"].as_str())
                        .map(str::to_string),
                },
                &self.library,
                Some(&jobs),
            )
            .await
            .map_err(|e| anyhow!(e))?;
        Ok(serde_json::to_value(res)?)
    }

    async fn sfx_generate(&self, args: &Value) -> Result<Value> {
        let prompt = args["prompt"]
            .as_str()
            .ok_or_else(|| anyhow!("prompt required"))?
            .to_string();
        let model = parse_model(args["model"].as_str(), "stable-audio-3-small-sfx")?;
        let init_audio = match args["init_audio"].as_str() {
            Some(s) if !s.trim().is_empty() => {
                let (p, _) = resolve_local_or_library_path(s, &self.library.root)?;
                Some(imaginarium_core::MediaRef::Path {
                    path: p.display().to_string(),
                })
            }
            _ => None,
        };
        let jobs = self.jobs()?;
        let res = self
            .router
            .sfx_generate(
                imaginarium_core::SfxGenerateRequest {
                    model,
                    prompt,
                    negative_prompt: args["negative_prompt"].as_str().map(str::to_string),
                    duration_s: args["duration_s"]
                        .as_f64()
                        .or_else(|| args["duration"].as_f64())
                        .unwrap_or(5.0),
                    steps: args["steps"].as_u64().map(|v| v as u32),
                    cfg_scale: args["cfg_scale"].as_f64().map(|v| v as f32),
                    n: args["n"].as_u64().map(|v| v as u32).unwrap_or(1),
                    seed: args["seed"].as_u64(),
                    init_audio,
                    init_noise_level: args["init_noise_level"].as_f64().map(|v| v as f32),
                    inpaint_start_s: args["inpaint_start_s"].as_f64(),
                    inpaint_end_s: args["inpaint_end_s"].as_f64(),
                },
                &self.library,
                Some(&jobs),
            )
            .await
            .map_err(|e| anyhow!(e))?;
        Ok(serde_json::to_value(res)?)
    }

    async fn analyze_audio(&self, args: &Value) -> Result<Value> {
        let source = args["source"]
            .as_str()
            .or_else(|| args["job_id"].as_str())
            .ok_or_else(|| {
                anyhow!("source required (library:{{job_id}}, job_id, or local path)")
            })?;
        let (path, _job_id) = resolve_local_or_library_path(source, &self.library.root)?;
        let mut opts = imaginarium_core::audio_analysis::AudioAnalysisOptions::default();
        if let Some(v) = crate::args::optional_f64(args, "min_shot_s")? {
            opts.min_shot_s = v;
        }
        if let Some(v) = crate::args::optional_f64(args, "max_shot_s")? {
            opts.max_shot_s = v;
        }
        if let Some(v) = crate::args::optional_bool(args, "include_beats")? {
            opts.include_beats = v;
        }
        let semantic_flag = crate::args::optional_bool(args, "semantic")?.unwrap_or(false);
        let lyrics = args["lyrics"].as_str().map(str::to_string);
        let model = args["model"].as_str().map(str::to_string);
        let style_context = args["style_context"].as_str().map(str::to_string);
        let lipsync_max_shot_s = crate::args::optional_f64(args, "lipsync_max_shot_s")?;
        let want_semantic = semantic_flag
            || lyrics.as_deref().is_some_and(|s| !s.trim().is_empty())
            || model.as_deref().is_some_and(|s| !s.trim().is_empty());
        let sem_opts = want_semantic.then_some(imaginarium_core::SemanticAudioOptions {
            model,
            lyrics,
            style_context,
            lipsync_max_shot_s,
        });
        let store = imaginarium_core::jobs::JobStore::open(&self.cfg.db_path()).ok();
        let analysis = imaginarium_core::analyze_audio_hybrid(
            &self.cfg,
            &path,
            &opts,
            sem_opts.as_ref(),
            store.as_ref(),
        )
        .await
        .map_err(|e| anyhow!(e))?;
        Ok(serde_json::to_value(analysis)?)
    }

    async fn slice_audio(&self, args: &Value) -> Result<Value> {
        let source = args["source"]
            .as_str()
            .or_else(|| args["job_id"].as_str())
            .ok_or_else(|| {
                anyhow!("source required (library:{{job_id}}, job_id, or local path)")
            })?;
        let start_s = crate::args::optional_f64(args, "start_s")?
            .ok_or_else(|| anyhow!("start_s required"))?;
        let duration_s = crate::args::optional_f64(args, "duration_s")?
            .ok_or_else(|| anyhow!("duration_s required"))?;
        let format = match args["format"].as_str() {
            Some(f) => imaginarium_core::audio_analysis::AudioSliceFormat::parse(f)
                .map_err(|e| anyhow!(e))?,
            None => imaginarium_core::audio_analysis::AudioSliceFormat::Wav,
        };
        let note = args["note"].as_str().map(str::to_string);
        let (path, source_job_id) = resolve_local_or_library_path(source, &self.library.root)?;
        let jobs = self.jobs()?;
        let library = self.library.clone();
        let req = imaginarium_core::audio_analysis::AudioSliceRequest {
            start_s,
            duration_s,
            format,
            note,
            source_job_id,
        };
        let r = tokio::task::spawn_blocking(move || {
            imaginarium_core::audio_analysis::slice_audio_to_library(&path, &req, &library, &jobs)
        })
        .await
        .map_err(|e| anyhow!("audio slice task: {e}"))?
        .map_err(|e| anyhow!(e))?;
        Ok(job_json(r))
    }

    async fn extract_frame(&self, args: &Value) -> Result<Value> {
        let video = args["video"]
            .as_str()
            .ok_or_else(|| anyhow!("video required (library:{{job_id}}, job_id, or local path)"))?;
        let (path, source_job_id) = resolve_local_or_library_path(video, &self.library.root)?;
        let position = parse_frame_position(args)?;
        let note = args["note"].as_str().map(str::to_string);
        let jobs = self.jobs()?;
        let library = self.library.clone();
        let r = tokio::task::spawn_blocking(move || {
            imaginarium_core::craft_video::extract_frame(
                &library,
                &jobs,
                &path,
                position,
                note.as_deref(),
                source_job_id.as_deref(),
            )
        })
        .await
        .map_err(|e| anyhow!("extract frame task: {e}"))?
        .map_err(|e| anyhow!(e))?;
        Ok(job_json(r))
    }

    async fn video_qa(&self, args: &Value) -> Result<Value> {
        let req: imaginarium_core::VideoQaRequest =
            serde_json::from_value(args.clone()).context("invalid imaginarium_video_qa payload")?;
        let vid_path =
            imaginarium_core::resolve_local_or_library_video(&req.video, &self.library.root)
                .map_err(|e| anyhow!(e))?;
        let ref_path = match req.reference_video.as_deref() {
            Some(r) if !r.trim().is_empty() => Some(
                imaginarium_core::resolve_local_or_library_video(r, &self.library.root)
                    .map_err(|e| anyhow!(e))?,
            ),
            _ => None,
        };
        let jobs = self.jobs()?;
        let report = imaginarium_core::run_video_qa(
            &self.cfg,
            &vid_path,
            ref_path.as_deref(),
            &req,
            Some(&jobs),
        )
        .await
        .map_err(|e| anyhow!(e))?;
        Ok(json!({ "ok": true, "report": report }))
    }

    async fn review_create(&self, args: &Value) -> Result<Value> {
        let req: imaginarium_core::reviews::CreateReviewRequest =
            serde_json::from_value(args.clone())
                .context("invalid imaginarium_review_create payload")?;
        let store = imaginarium_core::reviews::ReviewStore::open(&self.cfg.db_path())
            .map_err(|e| anyhow!(e))?;
        let rec = store
            .create(req, &self.library.root)
            .map_err(|e| anyhow!(e))?;
        let review_id = rec.review_id.clone();
        Ok(json!({
            "ok": true,
            "review_id": review_id,
            "screening_path": format!("/#/screening/{review_id}"),
            "review": imaginarium_core::reviews::redact_for_client(rec),
        }))
    }

    async fn review_wait(&self, args: &Value) -> Result<Value> {
        let review_id = args["review_id"]
            .as_str()
            .or_else(|| args["id"].as_str())
            .ok_or_else(|| anyhow!("review_id required"))?;
        let no_wait = args["no_wait"].as_bool().unwrap_or(false);
        let timeout_s = crate::args::u32_or(args, "timeout_s", 300)?.clamp(1, 7200) as u64;
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(timeout_s);
        loop {
            let store = imaginarium_core::reviews::ReviewStore::open(&self.cfg.db_path())
                .map_err(|e| anyhow!(e))?;
            let rec = store
                .get(review_id)
                .map_err(|e| anyhow!(e))?
                .ok_or_else(|| anyhow!("review not found: {review_id}"))?;
            if no_wait || rec.status.is_decided() || tokio::time::Instant::now() >= deadline {
                return Ok(json!({
                    "ok": true,
                    "decided": rec.status.is_decided(),
                    "review": imaginarium_core::reviews::redact_for_client(rec),
                }));
            }
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        }
    }

    async fn forge_project(&self, args: &Value) -> Result<Value> {
        let store = imaginarium_core::open_forge_store(&self.cfg).map_err(|e| anyhow!(e))?;
        let action = args["action"].as_str().unwrap_or("list");
        match action {
            "list" => Ok(json!({ "ok": true, "projects": store.list_projects()? })),
            "get" => {
                let id = args["project_id"]
                    .as_str()
                    .ok_or_else(|| anyhow!("project_id required for action=get"))?;
                Ok(json!({ "ok": true, "project": store.load_project(id)? }))
            }
            "create" => {
                let name = args["name"]
                    .as_str()
                    .ok_or_else(|| anyhow!("name required for action=create"))?;
                let bpm = args["bpm"].as_f64().unwrap_or(128.0);
                let key_hint = args["key_hint"].as_str().map(str::to_string);
                let seed = args["seed"].as_u64();
                let project = store.create_project(name, bpm, key_hint, seed)?;
                Ok(json!({ "ok": true, "project": project }))
            }
            other => Err(anyhow!("unknown forge_project action: {other}")),
        }
    }

    async fn forge_command(&self, args: &Value) -> Result<Value> {
        let store = imaginarium_core::open_forge_store(&self.cfg).map_err(|e| anyhow!(e))?;
        let project_id = args["project_id"]
            .as_str()
            .ok_or_else(|| anyhow!("project_id required"))?;
        let actor: imaginarium_core::audio_core::Actor = args
            .get("actor")
            .cloned()
            .map(serde_json::from_value)
            .transpose()
            .context("invalid actor")?
            .unwrap_or(imaginarium_core::audio_core::Actor::Agent);
        let commands: Vec<imaginarium_core::audio_core::AudioCommand> =
            serde_json::from_value(args["commands"].clone()).context("invalid commands array")?;
        let (project, outcomes) = store.apply_commands(project_id, actor, commands)?;
        Ok(json!({ "ok": true, "outcomes": outcomes, "project": project }))
    }

    async fn forge_checkpoint(&self, args: &Value) -> Result<Value> {
        let store = imaginarium_core::open_forge_store(&self.cfg).map_err(|e| anyhow!(e))?;
        let project_id = args["project_id"]
            .as_str()
            .ok_or_else(|| anyhow!("project_id required"))?;
        let action = args["action"]
            .as_str()
            .ok_or_else(|| anyhow!("action required (create|list|rollback)"))?;
        match action {
            "list" => Ok(json!({ "ok": true, "checkpoints": store.list_checkpoints(project_id)? })),
            "create" => {
                let label = args["label"].as_str().unwrap_or("checkpoint");
                let meta = store.create_checkpoint(project_id, label)?;
                Ok(json!({ "ok": true, "checkpoint": meta }))
            }
            "rollback" => {
                let chk_id = args["checkpoint_id"]
                    .as_str()
                    .ok_or_else(|| anyhow!("checkpoint_id required for action=rollback"))?;
                let project = store.rollback_checkpoint(project_id, chk_id)?;
                Ok(json!({ "ok": true, "project": project }))
            }
            other => Err(anyhow!("unknown forge_checkpoint action: {other}")),
        }
    }

    async fn forge_render(&self, args: &Value) -> Result<Value> {
        let project_id = args["project_id"]
            .as_str()
            .ok_or_else(|| anyhow!("project_id required"))?
            .to_string();
        let opts = imaginarium_core::audio_core::RenderOptions {
            start_beat: args["start_beat"].as_f64().unwrap_or(0.0),
            end_beat: args["end_beat"].as_f64().unwrap_or(16.0),
            render_stems: args["render_stems"].as_bool().unwrap_or(false),
        };
        let include_analysis = args["analyze"].as_bool().unwrap_or(false);
        let include_spectrogram = args["spectrogram"].as_bool().unwrap_or(false);
        let note = args["note"].as_str().map(str::to_string);
        let cfg = self.cfg.clone();
        let library = self.library.clone();
        let jobs = self.jobs()?;
        let report = tokio::task::spawn_blocking(move || {
            imaginarium_core::render_project_to_library_with_analysis(
                &cfg,
                &project_id,
                &opts,
                note.as_deref(),
                include_analysis,
                include_spectrogram,
                &library,
                &jobs,
            )
        })
        .await
        .map_err(|e| anyhow!("forge render task failed: {e}"))?
        .map_err(|e| anyhow!(e))?;
        Ok(json!({ "ok": true, "render": report }))
    }

    async fn forge_analyze(&self, args: &Value) -> Result<Value> {
        let project_id = args["project_id"].as_str().map(str::to_string);
        let source = args["source"].as_str().map(str::to_string);
        if project_id.is_none() && source.is_none() {
            return Err(anyhow!("either project_id or source is required"));
        }
        let start_beat = args["start_beat"].as_f64().unwrap_or(0.0);
        let end_beat = args["end_beat"].as_f64().unwrap_or(16.0);
        let include_spectrogram = args["spectrogram"].as_bool().unwrap_or(false);
        let cfg = self.cfg.clone();
        let library = self.library.clone();
        let jobs = self.jobs()?;
        let report = tokio::task::spawn_blocking(move || {
            if let Some(pid) = project_id {
                imaginarium_core::analyze_project_to_library(
                    &cfg,
                    &pid,
                    start_beat,
                    end_beat,
                    include_spectrogram,
                    &library,
                    &jobs,
                )
            } else {
                imaginarium_core::analyze_audio_source_to_library(
                    &cfg,
                    source.as_deref().unwrap_or_default(),
                    include_spectrogram,
                    &library,
                    &jobs,
                )
            }
        })
        .await
        .map_err(|e| anyhow!("forge analyze task failed: {e}"))?
        .map_err(|e| anyhow!(e))?;
        Ok(json!({ "ok": true, "analysis": report }))
    }

    async fn forge_audition(&self, args: &Value) -> Result<Value> {
        let project_id = args["project_id"]
            .as_str()
            .ok_or_else(|| anyhow!("project_id required"))?
            .to_string();
        let track_id = args["track_id"]
            .as_str()
            .ok_or_else(|| anyhow!("track_id required"))?
            .to_string();
        let phrase = imaginarium_core::parse_audition_phrase_value(&args["phrase"])
            .map_err(|e| anyhow!(e))?;
        let param_overrides: std::collections::BTreeMap<String, f64> =
            if let Some(obj) = args["param_overrides"].as_object() {
                obj.iter()
                    .filter_map(|(k, v)| v.as_f64().map(|fv| (k.clone(), fv)))
                    .collect()
            } else {
                Default::default()
            };
        let save_to_library = args["save_to_library"].as_bool().unwrap_or(false);
        let req = imaginarium_core::audio_analyze::AuditionRequest {
            phrase,
            param_overrides,
            seed: args["seed"].as_u64(),
            include_wav: save_to_library,
            include_spectrogram: args["spectrogram"].as_bool().unwrap_or(false),
        };
        let cfg = self.cfg.clone();
        let library = self.library.clone();
        let jobs = self.jobs()?;
        let res = tokio::task::spawn_blocking(move || {
            imaginarium_core::audition_track_to_library(
                &cfg,
                &project_id,
                &track_id,
                &req,
                save_to_library,
                &library,
                &jobs,
            )
        })
        .await
        .map_err(|e| anyhow!("forge audition task failed: {e}"))?
        .map_err(|e| anyhow!(e))?;
        Ok(json!({ "ok": true, "audition": res }))
    }

    async fn forge_sample(&self, args: &Value) -> Result<Value> {
        let action = args["action"]
            .as_str()
            .ok_or_else(|| anyhow!("action required"))?
            .to_string();
        let project_id = args["project_id"]
            .as_str()
            .ok_or_else(|| anyhow!("project_id required"))?
            .to_string();
        let sample_id = args["sample_id"]
            .as_str()
            .ok_or_else(|| anyhow!("sample_id required"))?
            .to_string();
        let cfg = self.cfg.clone();
        let args_cloned = args.clone();
        tokio::task::spawn_blocking(move || -> Result<Value> {
            match action.as_str() {
                "ingest" => {
                    let source = args_cloned["source"]
                        .as_str()
                        .ok_or_else(|| anyhow!("source required for action=ingest"))?;
                    let note = args_cloned["note"].as_str();
                    let auto_trim = args_cloned["auto_trim_mic"].as_bool().unwrap_or(false);
                    let rep = imaginarium_core::ingest_sample_to_project(
                        &cfg,
                        &project_id,
                        &sample_id,
                        source,
                        note,
                        auto_trim,
                    )
                    .map_err(|e| anyhow!(e))?;
                    Ok(json!({ "ok": true, "sample": rep }))
                }
                "inspect" => {
                    let rep =
                        imaginarium_core::inspect_sample_in_project(&cfg, &project_id, &sample_id)
                            .map_err(|e| anyhow!(e))?;
                    Ok(json!({ "ok": true, "sample": rep }))
                }
                "recipe" => {
                    let ops: Vec<imaginarium_core::audio_sample_forge::SampleOp> =
                        serde_json::from_value(args_cloned["ops"].clone())
                            .map_err(|e| anyhow!("invalid ops array: {e}"))?;
                    let replace = args_cloned["replace"].as_bool().unwrap_or(false);
                    let rep = imaginarium_core::apply_sample_recipe_in_project(
                        &cfg,
                        &project_id,
                        &sample_id,
                        ops,
                        replace,
                    )
                    .map_err(|e| anyhow!(e))?;
                    Ok(json!({ "ok": true, "sample": rep }))
                }
                "auto_slice" => {
                    let sens = args_cloned["sensitivity"].as_f64().unwrap_or(0.5) as f32;
                    let min_ms = args_cloned["min_slice_ms"].as_f64().unwrap_or(60.0) as f32;
                    let choke = args_cloned["choke_group"].as_u64().map(|v| v as u8);
                    let target_bpm = args_cloned["target_bpm"].as_f64();
                    let kit_track = args_cloned["create_kit_track_id"].as_str();
                    let res = imaginarium_core::auto_slice_sample_in_project(
                        &cfg,
                        &project_id,
                        &sample_id,
                        sens,
                        min_ms,
                        choke,
                        target_bpm,
                        kit_track,
                    )
                    .map_err(|e| anyhow!(e))?;
                    Ok(json!({ "ok": true, "slice": res }))
                }
                "pitch_to_midi" => {
                    let pattern_id = args_cloned["pattern_id"].as_str().unwrap_or("hum_melody");
                    let opts = imaginarium_core::audio_sample_forge::HumToMidiOptions {
                        bpm: args_cloned["bpm"].as_f64().unwrap_or(0.0),
                        quantize_subdivision: args_cloned["quantize_subdivision"]
                            .as_u64()
                            .unwrap_or(4) as u8,
                        min_note_ms: args_cloned["min_note_ms"].as_f64().unwrap_or(70.0) as f32,
                        min_confidence: args_cloned["min_confidence"].as_f64().unwrap_or(0.25)
                            as f32,
                        preserve_microtiming: args_cloned["preserve_microtiming"]
                            .as_bool()
                            .unwrap_or(false),
                        scale_root_midi: args_cloned["scale_root_midi"].as_u64().map(|v| v as u8),
                        scale_kind: args_cloned["scale_kind"]
                            .as_str()
                            .and_then(|s| serde_json::from_value(json!(s)).ok()),
                    };
                    let res = imaginarium_core::pitch_to_midi_in_project(
                        &cfg,
                        &project_id,
                        &sample_id,
                        pattern_id,
                        &opts,
                    )
                    .map_err(|e| anyhow!(e))?;
                    Ok(json!({ "ok": true, "midi": res }))
                }
                "bounce" => {
                    let source_tracks: Vec<String> = args_cloned["source_tracks"]
                        .as_array()
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|v| v.as_str().map(str::to_string))
                                .collect()
                        })
                        .unwrap_or_default();
                    let start_beat = args_cloned["start_beat"].as_f64().unwrap_or(0.0);
                    let end_beat = args_cloned["end_beat"].as_f64().unwrap_or(4.0);
                    let sampler_track = args_cloned["create_sampler_track_id"].as_str();
                    let res = imaginarium_core::bounce_tracks_to_sample_in_project(
                        &cfg,
                        &project_id,
                        &sample_id,
                        source_tracks,
                        start_beat,
                        end_beat,
                        sampler_track,
                    )
                    .map_err(|e| anyhow!(e))?;
                    Ok(json!({ "ok": true, "bounce": res }))
                }
                other => Err(anyhow!("unknown forge_sample action: {other}")),
            }
        })
        .await
        .map_err(|e| anyhow!("forge sample task failed: {e}"))?
    }

    async fn forge_synth(&self, args: &Value) -> Result<Value> {
        let action = args["action"]
            .as_str()
            .ok_or_else(|| anyhow!("action required"))?
            .to_string();
        match action.as_str() {
            "list_models" => {
                let models = imaginarium_core::audio_synths::list_synth_models();
                Ok(json!({ "ok": true, "models": models }))
            }
            "manifest" => {
                let model_id = args["model_id"].as_str().unwrap_or("forge37");
                let m = imaginarium_core::audio_synths::inspect_synth_manifest(model_id)
                    .ok_or_else(|| anyhow!("unknown synth model '{model_id}'"))?;
                Ok(json!({ "ok": true, "manifest": m }))
            }
            "list_presets" => {
                let model_id = args["model_id"].as_str().unwrap_or("forge37");
                if model_id.eq_ignore_ascii_case("macro24") {
                    Ok(json!({
                        "ok": true,
                        "model_id": "macro24",
                        "engines": imaginarium_core::audio_synths::MACRO_ENGINE_NAMES
                    }))
                } else if model_id.eq_ignore_ascii_case("fm_6op") {
                    Ok(json!({
                        "ok": true,
                        "model_id": "fm_6op",
                        "presets": imaginarium_core::audio_synths::FM6OP_PRESET_NAMES
                    }))
                } else if model_id.eq_ignore_ascii_case("hyper_matrix") {
                    Ok(json!({
                        "ok": true,
                        "model_id": "hyper_matrix",
                        "presets": imaginarium_core::audio_synths::HYPER_MATRIX_PRESETS
                    }))
                } else if model_id.eq_ignore_ascii_case("chimera_splice") {
                    Ok(json!({
                        "ok": true,
                        "model_id": "chimera_splice",
                        "presets": imaginarium_core::audio_synths::CHIMERA_PRESETS
                    }))
                } else {
                    Ok(json!({
                        "ok": true,
                        "model_id": "forge37",
                        "presets": imaginarium_core::audio_synths::list_forge37_presets()
                    }))
                }
            }
            "morph_presets" => {
                let pid = args["project_id"]
                    .as_str()
                    .ok_or_else(|| anyhow!("project_id required for morph_presets"))?;
                let tid = args["track_id"]
                    .as_str()
                    .ok_or_else(|| anyhow!("track_id required for morph_presets"))?;
                let pa = args["preset_a"]
                    .as_str()
                    .ok_or_else(|| anyhow!("preset_a required"))?;
                let pb = args["preset_b"]
                    .as_str()
                    .ok_or_else(|| anyhow!("preset_b required"))?;
                let alpha = args["alpha"].as_f64().unwrap_or(0.5);
                let morphed =
                    imaginarium_core::morph_forge37_into_track(&self.cfg, pid, tid, pa, pb, alpha)
                        .map_err(|e| anyhow!(e))?;
                Ok(json!({ "ok": true, "track_id": tid, "params": morphed }))
            }
            "eval_dsp" => {
                let pid = args["project_id"]
                    .as_str()
                    .ok_or_else(|| anyhow!("project_id required for eval_dsp"))?
                    .to_string();
                let tid = args["track_id"]
                    .as_str()
                    .ok_or_else(|| anyhow!("track_id required for eval_dsp"))?
                    .to_string();
                let script = args["script"]
                    .as_str()
                    .ok_or_else(|| anyhow!("script required for eval_dsp"))?
                    .to_string();
                let params: std::collections::BTreeMap<String, f64> =
                    if let Some(obj) = args["params"].as_object() {
                        obj.iter()
                            .filter_map(|(k, v)| v.as_f64().map(|fv| (k.clone(), fv)))
                            .collect()
                    } else {
                        Default::default()
                    };
                let run_aud = args["audition"].as_bool().unwrap_or(false);
                let cfg = self.cfg.clone();
                let library = self.library.clone();
                let jobs = self.jobs()?;
                let res = tokio::task::spawn_blocking(move || {
                    imaginarium_core::eval_live_dsp_on_track(
                        &cfg, &pid, &tid, &script, params, run_aud, &library, &jobs,
                    )
                })
                .await
                .map_err(|e| anyhow!("forge synth eval_dsp failed: {e}"))?
                .map_err(|e| anyhow!(e))?;
                Ok(json!({ "ok": true, "live_dsp": res }))
            }
            other => Err(anyhow!("unknown forge_synth action: {other}")),
        }
    }

    async fn forge_clap(&self, args: &Value) -> Result<Value> {
        let action = args["action"]
            .as_str()
            .ok_or_else(|| anyhow!("action required"))?;
        match action {
            "scan" => {
                let extra: Vec<std::path::PathBuf> = args["dirs"]
                    .as_array()
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|v| v.as_str().map(std::path::PathBuf::from))
                            .collect()
                    })
                    .unwrap_or_default();
                let report = tokio::task::spawn_blocking(move || {
                    imaginarium_core::clap_scan_plugins(&extra)
                })
                .await
                .map_err(|e| anyhow!("clap scan failed: {e}"))?;
                Ok(json!({ "ok": true, "scan": report }))
            }
            "inspect_params" => {
                let path = std::path::PathBuf::from(
                    args["plugin_path"]
                        .as_str()
                        .ok_or_else(|| anyhow!("plugin_path required for inspect_params"))?,
                );
                let pid = args["plugin_id"]
                    .as_str()
                    .ok_or_else(|| anyhow!("plugin_id required for inspect_params"))?
                    .to_string();
                let info = tokio::task::spawn_blocking(move || {
                    imaginarium_core::clap_inspect_plugin_params(&path, &pid)
                })
                .await
                .map_err(|e| anyhow!("clap inspect failed: {e}"))?
                .map_err(|e| anyhow!(e))?;
                Ok(json!({ "ok": true, "plugin": info }))
            }
            other => Err(anyhow!("unknown forge_clap action: {other}")),
        }
    }

    async fn forge_plugin_scan(&self, args: &Value) -> Result<Value> {
        let extra: Vec<std::path::PathBuf> = args["dirs"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(std::path::PathBuf::from))
                    .collect()
            })
            .unwrap_or_default();
        let fmt_filter = match args["format"]
            .as_str()
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("clap") => Some(imaginarium_core::audio_clap::PluginFormat::Clap),
            Some("vst3") => Some(imaginarium_core::audio_clap::PluginFormat::Vst3),
            _ => None,
        };
        let report = tokio::task::spawn_blocking(move || {
            imaginarium_core::plugin_scan_external(&extra, fmt_filter)
        })
        .await
        .map_err(|e| anyhow!("plugin scan failed: {e}"))?;
        Ok(json!({ "ok": true, "scan": report }))
    }

    async fn forge_plugin_load(&self, args: &Value) -> Result<Value> {
        let project_id = args["project_id"]
            .as_str()
            .ok_or_else(|| anyhow!("project_id required"))?
            .to_string();
        let track_id = args["track_id"]
            .as_str()
            .ok_or_else(|| anyhow!("track_id required"))?
            .to_string();
        let name = args["name"].as_str().map(str::to_string);
        let plugin_path = args["plugin_path"]
            .as_str()
            .ok_or_else(|| anyhow!("plugin_path required"))?
            .to_string();
        let plugin_id = args["plugin_id"]
            .as_str()
            .ok_or_else(|| anyhow!("plugin_id required"))?
            .to_string();
        let state_b64 = args["state_b64"].as_str().map(str::to_string);
        let bus_id = args["bus_id"].as_str().map(str::to_string);
        let params: std::collections::BTreeMap<String, f64> = args["params"]
            .as_object()
            .map(|m| {
                m.iter()
                    .filter_map(|(k, v)| v.as_f64().map(|f| (k.clone(), f)))
                    .collect()
            })
            .unwrap_or_default();
        let cfg = self.cfg.clone();
        let project = tokio::task::spawn_blocking(move || {
            imaginarium_core::plugin_load_track(
                &cfg,
                &project_id,
                &track_id,
                name.as_deref(),
                &plugin_path,
                &plugin_id,
                state_b64,
                params,
                bus_id,
            )
        })
        .await
        .map_err(|e| anyhow!("plugin load failed: {e}"))?
        .map_err(|e| anyhow!(e))?;
        Ok(json!({
            "ok": true,
            "project_id": project.id,
            "asset_provenance": project.collect_asset_provenance(),
        }))
    }

    async fn forge_plugin_inspect(&self, args: &Value) -> Result<Value> {
        let path = std::path::PathBuf::from(
            args["plugin_path"]
                .as_str()
                .ok_or_else(|| anyhow!("plugin_path required"))?,
        );
        let pid = args["plugin_id"]
            .as_str()
            .ok_or_else(|| anyhow!("plugin_id required"))?
            .to_string();
        let search = args["search"].as_str().map(str::to_string);
        let offset = args["offset"].as_u64().unwrap_or(0) as usize;
        let limit = args["limit"].as_u64().unwrap_or(40) as usize;
        let info = tokio::task::spawn_blocking(move || {
            imaginarium_core::plugin_inspect_external(&path, &pid, search.as_deref(), offset, limit)
        })
        .await
        .map_err(|e| anyhow!("plugin inspect failed: {e}"))?
        .map_err(|e| anyhow!(e))?;
        Ok(json!({ "ok": true, "plugin": info }))
    }

    async fn forge_plugin_set(&self, args: &Value) -> Result<Value> {
        let project_id = args["project_id"]
            .as_str()
            .ok_or_else(|| anyhow!("project_id required"))?
            .to_string();
        let track_id = args["track_id"]
            .as_str()
            .ok_or_else(|| anyhow!("track_id required"))?
            .to_string();
        let state_b64 = args["state_b64"].as_str().map(str::to_string);
        let params: std::collections::BTreeMap<String, f64> = args["params"]
            .as_object()
            .map(|m| {
                m.iter()
                    .filter_map(|(k, v)| v.as_f64().map(|f| (k.clone(), f)))
                    .collect()
            })
            .unwrap_or_default();
        let cfg = self.cfg.clone();
        let project = tokio::task::spawn_blocking(move || {
            imaginarium_core::plugin_set_params(
                &cfg,
                &project_id,
                &track_id,
                &params,
                state_b64.as_deref(),
            )
        })
        .await
        .map_err(|e| anyhow!("plugin set failed: {e}"))?
        .map_err(|e| anyhow!(e))?;
        Ok(json!({ "ok": true, "project_id": project.id }))
    }

    async fn forge_evolve(&self, args: &Value) -> Result<Value> {
        let req: imaginarium_core::audio_synths::EvolveRequest =
            serde_json::from_value(args.clone()).unwrap_or_default();
        let pid = args["project_id"].as_str().map(str::to_string);
        let tid = args["mount_track_id"].as_str().map(str::to_string);
        let cfg = self.cfg.clone();
        let library = self.library.clone();
        let jobs = self.jobs()?;
        let res = tokio::task::spawn_blocking(move || {
            imaginarium_core::evolve_instrument_to_library(
                &cfg,
                &req,
                pid.as_deref(),
                tid.as_deref(),
                &library,
                &jobs,
            )
        })
        .await
        .map_err(|e| anyhow!("forge_evolve failed: {e}"))?
        .map_err(|e| anyhow!(e))?;
        Ok(json!({ "ok": true, "evolve": res }))
    }

    async fn forge_chimera(&self, args: &Value) -> Result<Value> {
        let req: imaginarium_core::ForgeChimeraBreedRequest = serde_json::from_value(args.clone())
            .map_err(|e| anyhow!("invalid chimera_breed request: {e}"))?;
        let pid = args["project_id"].as_str().map(str::to_string);
        let tid = args["mount_track_id"].as_str().map(str::to_string);
        let cfg = self.cfg.clone();
        let library = self.library.clone();
        let jobs = self.jobs()?;
        let res = tokio::task::spawn_blocking(move || {
            imaginarium_core::chimera_breed_to_library(
                &cfg,
                &req,
                pid.as_deref(),
                tid.as_deref(),
                &library,
                &jobs,
            )
        })
        .await
        .map_err(|e| anyhow!("forge_chimera failed: {e}"))?
        .map_err(|e| anyhow!(e))?;
        Ok(json!({ "ok": true, "chimera": res }))
    }

    async fn forge_compare(&self, args: &Value) -> Result<Value> {
        let action = args["action"].as_str().unwrap_or("compare");
        if action == "history" {
            let limit = args["limit"].as_u64().unwrap_or(20) as usize;
            let hist = imaginarium_core::read_calibration_history(&self.cfg, limit)
                .map_err(|e| anyhow!(e))?;
            return Ok(json!({ "ok": true, "calibration": hist }));
        }
        let seed_source = args["seed_source"]
            .as_str()
            .ok_or_else(|| anyhow!("seed_source required for action=compare"))?
            .to_string();
        let reference_source = args["reference_source"]
            .as_str()
            .ok_or_else(|| anyhow!("reference_source required for action=compare"))?
            .to_string();
        let req = imaginarium_core::ForgeCompareReferenceRequest {
            seed_source,
            reference_source,
            metadata: imaginarium_core::audio_analyze::CalibrationMetadata {
                seed_project_id: args["seed_project_id"].as_str().map(str::to_string),
                seed_label: args["seed_label"].as_str().map(str::to_string),
                reference_label: args["reference_label"].as_str().map(str::to_string),
                target_model: args["target_model"].as_str().map(str::to_string),
                audio_weight: args["audio_weight"].as_f64().map(|v| v as f32),
                style_prompt: args["style_prompt"].as_str().map(str::to_string),
                notes: args["notes"].as_str().map(str::to_string),
            },
            log_datapoint: args["log_datapoint"].as_bool().unwrap_or(true),
        };
        let cfg = self.cfg.clone();
        let library = self.library.clone();
        let jobs = self.jobs()?;
        let rep = tokio::task::spawn_blocking(move || {
            imaginarium_core::compare_audio_reference_and_log(&cfg, &req, &library, &jobs)
        })
        .await
        .map_err(|e| anyhow!("forge_compare failed: {e}"))?
        .map_err(|e| anyhow!(e))?;
        Ok(json!({ "ok": true, "comparison": rep }))
    }

    async fn forge_events(&self, args: &Value) -> Result<Value> {
        let store = imaginarium_core::open_forge_store(&self.cfg).map_err(|e| anyhow!(e))?;
        let project_id = args["project_id"]
            .as_str()
            .ok_or_else(|| anyhow!("project_id required"))?;
        let unread_only = args["unread_only"].as_bool().unwrap_or(true);
        let mark_read = args["mark_read"].as_bool().unwrap_or(true);
        let events = store.read_events(project_id, unread_only, mark_read)?;
        Ok(json!({ "ok": true, "events": events }))
    }

    async fn visual_project(&self, args: &Value) -> Result<Value> {
        match args["action"].as_str().unwrap_or("list") {
            "presets" => {
                let presets = imaginarium_core::visual_list_presets();
                let anatomy = imaginarium_core::visual_list_anatomy_presets();
                let isf = imaginarium_core::visual_list_isf_shaders();
                Ok(json!({ "ok": true, "presets": presets, "anatomy": anatomy, "isf": isf }))
            }
            "list" => {
                let projects =
                    imaginarium_core::visual_list_projects(&self.cfg).map_err(|e| anyhow!(e))?;
                Ok(json!({ "ok": true, "projects": projects }))
            }
            "get" => {
                let id = args["project_id"]
                    .as_str()
                    .ok_or_else(|| anyhow!("project_id required"))?;
                let proj =
                    imaginarium_core::visual_get_project(&self.cfg, id).map_err(|e| anyhow!(e))?;
                Ok(json!({ "ok": true, "project": proj }))
            }
            "create" => {
                let req: imaginarium_core::VisualCreateProjectRequest =
                    serde_json::from_value(args.clone())
                        .map_err(|e| anyhow!("invalid visual_project create request: {e}"))?;
                let proj = imaginarium_core::visual_create_project(&self.cfg, &req)
                    .map_err(|e| anyhow!(e))?;
                Ok(json!({ "ok": true, "project": proj }))
            }
            other => Err(anyhow!("unknown visual_project action: {other}")),
        }
    }

    async fn visual_command(&self, args: &Value) -> Result<Value> {
        let project_id = args["project_id"]
            .as_str()
            .ok_or_else(|| anyhow!("project_id required"))?;
        let actor = match args["actor"].as_str().unwrap_or("agent") {
            "human" => imaginarium_core::audio_core::Actor::Human,
            _ => imaginarium_core::audio_core::Actor::Agent,
        };
        let cmds: Vec<imaginarium_core::visual_core::VisualCommand> =
            if let Some(arr) = args.get("commands") {
                serde_json::from_value(arr.clone())
                    .map_err(|e| anyhow!("invalid visual commands array: {e}"))?
            } else if let Some(one) = args.get("command") {
                vec![serde_json::from_value(one.clone())
                    .map_err(|e| anyhow!("invalid visual command: {e}"))?]
            } else {
                return Err(anyhow!("command or commands required"));
            };
        let res = imaginarium_core::visual_apply_commands(&self.cfg, project_id, actor, &cmds)
            .map_err(|e| anyhow!(e))?;
        Ok(json!({ "ok": true, "result": res }))
    }

    async fn visual_checkpoint(&self, args: &Value) -> Result<Value> {
        let project_id = args["project_id"]
            .as_str()
            .ok_or_else(|| anyhow!("project_id required"))?;
        match args["action"].as_str().unwrap_or("list") {
            "list" => {
                let list = imaginarium_core::visual_checkpoint_list(&self.cfg, project_id)
                    .map_err(|e| anyhow!(e))?;
                Ok(json!({ "ok": true, "checkpoints": list }))
            }
            "create" => {
                let label = args["label"].as_str().unwrap_or("checkpoint");
                let meta = imaginarium_core::visual_checkpoint_create(&self.cfg, project_id, label)
                    .map_err(|e| anyhow!(e))?;
                Ok(json!({ "ok": true, "checkpoint": meta }))
            }
            "rollback" => {
                let chk = args["checkpoint_id"]
                    .as_str()
                    .ok_or_else(|| anyhow!("checkpoint_id required"))?;
                let proj = imaginarium_core::visual_checkpoint_rollback(&self.cfg, project_id, chk)
                    .map_err(|e| anyhow!(e))?;
                Ok(json!({ "ok": true, "project": proj }))
            }
            other => Err(anyhow!("unknown visual_checkpoint action: {other}")),
        }
    }

    async fn visual_eval_wgsl(&self, args: &Value) -> Result<Value> {
        let project_id = args["project_id"]
            .as_str()
            .ok_or_else(|| anyhow!("project_id required"))?
            .to_string();
        let layer_id = args["layer_id"].as_str().unwrap_or("bg").to_string();
        let code = args["code"]
            .as_str()
            .ok_or_else(|| anyhow!("code required"))?
            .to_string();
        let entry_point = args["entry_point"]
            .as_str()
            .unwrap_or("fs_main")
            .to_string();
        let feedback_taps = args["feedback_taps"].as_u64().unwrap_or(1) as u8;
        let actor = match args["actor"].as_str().unwrap_or("agent") {
            "human" => imaginarium_core::audio_core::Actor::Human,
            _ => imaginarium_core::audio_core::Actor::Agent,
        };
        let cfg = self.cfg.clone();
        let res = tokio::task::spawn_blocking(move || {
            imaginarium_core::visual_eval_wgsl_on_layer(
                &cfg,
                &project_id,
                &layer_id,
                &code,
                &entry_point,
                feedback_taps,
                actor,
            )
        })
        .await
        .map_err(|e| anyhow!("visual_eval_wgsl task failed: {e}"))?
        .map_err(|e| anyhow!(e))?;
        Ok(json!({ "ok": res.compiled, "eval": res }))
    }

    async fn visual_capture(&self, args: &Value) -> Result<Value> {
        let project_id = args["project_id"]
            .as_str()
            .ok_or_else(|| anyhow!("project_id required"))?
            .to_string();
        let req: imaginarium_core::VisualCaptureRequest =
            serde_json::from_value(args.clone()).unwrap_or_default();
        let cfg = self.cfg.clone();
        let library = self.library.clone();
        let jobs = self.jobs()?;
        let res = tokio::task::spawn_blocking(move || {
            imaginarium_core::visual_capture_frame_to_library(
                &cfg,
                &project_id,
                &req,
                &library,
                &jobs,
            )
        })
        .await
        .map_err(|e| anyhow!("visual_capture task failed: {e}"))?
        .map_err(|e| anyhow!(e))?;
        Ok(json!({ "ok": true, "capture": res }))
    }

    async fn visual_render(&self, args: &Value) -> Result<Value> {
        let project_id = args["project_id"]
            .as_str()
            .ok_or_else(|| anyhow!("project_id required"))?
            .to_string();
        let req: imaginarium_core::VisualRenderRequest =
            serde_json::from_value(args.clone()).unwrap_or_default();
        let cfg = self.cfg.clone();
        let library = self.library.clone();
        let jobs = self.jobs()?;
        let res = tokio::task::spawn_blocking(move || {
            imaginarium_core::visual_render_clip_to_library(
                &cfg,
                &project_id,
                &req,
                &library,
                &jobs,
            )
        })
        .await
        .map_err(|e| anyhow!("visual_render task failed: {e}"))?
        .map_err(|e| anyhow!(e))?;
        Ok(json!({ "ok": true, "render": res }))
    }

    async fn visual_events(&self, args: &Value) -> Result<Value> {
        let project_id = args["project_id"]
            .as_str()
            .ok_or_else(|| anyhow!("project_id required"))?;
        let unread_only = args["unread_only"].as_bool().unwrap_or(true);
        let mark_read = args["mark_read"].as_bool().unwrap_or(true);
        let events =
            imaginarium_core::visual_read_events(&self.cfg, project_id, unread_only, mark_read)
                .map_err(|e| anyhow!(e))?;
        Ok(json!({ "ok": true, "events": events }))
    }

    async fn visual_isf(&self, args: &Value) -> Result<Value> {
        match args["action"].as_str().unwrap_or("list_builtin") {
            "list_builtin" => {
                let shaders = imaginarium_core::visual_list_isf_shaders();
                Ok(json!({ "ok": true, "isf": shaders }))
            }
            "transpile" => {
                let src = args["source"]
                    .as_str()
                    .ok_or_else(|| anyhow!("source required for action=transpile"))?;
                let tr = imaginarium_core::visual_transpile_isf(src).map_err(|e| anyhow!(e))?;
                Ok(json!({ "ok": true, "transpile": tr }))
            }
            "load" => {
                let project_id = args["project_id"]
                    .as_str()
                    .ok_or_else(|| anyhow!("project_id required for action=load"))?
                    .to_string();
                let layer_id = args["layer_id"].as_str().unwrap_or("bg").to_string();
                let src = args["source"]
                    .as_str()
                    .ok_or_else(|| anyhow!("source required for action=load"))?
                    .to_string();
                let actor = match args["actor"].as_str().unwrap_or("agent") {
                    "human" => imaginarium_core::audio_core::Actor::Human,
                    _ => imaginarium_core::audio_core::Actor::Agent,
                };
                let cfg = self.cfg.clone();
                let res = tokio::task::spawn_blocking(move || {
                    imaginarium_core::visual_load_isf_on_layer(
                        &cfg,
                        &project_id,
                        &layer_id,
                        &src,
                        actor,
                    )
                })
                .await
                .map_err(|e| anyhow!("visual_isf load failed: {e}"))?
                .map_err(|e| anyhow!(e))?;
                Ok(json!({ "ok": true, "isf": res }))
            }
            other => Err(anyhow!("unknown visual_isf action: {other}")),
        }
    }

    async fn visual_evolve(&self, args: &Value) -> Result<Value> {
        let project_id = args["project_id"]
            .as_str()
            .ok_or_else(|| anyhow!("project_id required"))?
            .to_string();
        let req: imaginarium_core::visual_engine::VisualEvolveRequest =
            serde_json::from_value(args.clone()).unwrap_or_default();
        let cfg = self.cfg.clone();
        let library = self.library.clone();
        let jobs = self.jobs()?;
        let res = tokio::task::spawn_blocking(move || {
            imaginarium_core::visual_evolve_look_to_library(
                &cfg,
                &project_id,
                &req,
                &library,
                &jobs,
            )
        })
        .await
        .map_err(|e| anyhow!("visual_evolve task failed: {e}"))?
        .map_err(|e| anyhow!(e))?;
        Ok(json!({ "ok": true, "evolve": res }))
    }

    async fn visual_io(&self, args: &Value) -> Result<Value> {
        match args["action"].as_str().unwrap_or("status") {
            "status" => Ok(json!({
                "ok": true,
                "capabilities": imaginarium_core::visual_io::io_capabilities(),
            })),
            "midi_devices" => Ok(json!({
                "ok": true,
                "midi": imaginarium_core::visual_io::list_midi_devices(),
            })),
            "osc_send" => {
                let req: imaginarium_core::visual_io::OscSendRequest =
                    serde_json::from_value(args.clone())
                        .map_err(|e| anyhow!("invalid osc_send request: {e}"))?;
                let res = imaginarium_core::visual_io::send_osc_message(&req)?;
                Ok(json!({ "ok": true, "osc": res }))
            }
            "dmx_send" => {
                let req: imaginarium_core::visual_io::LightingSendRequest =
                    serde_json::from_value(args.clone())
                        .map_err(|e| anyhow!("invalid dmx_send request: {e}"))?;
                let res = imaginarium_core::visual_io::send_lighting_frame(&req)?;
                Ok(json!({ "ok": true, "lighting": res }))
            }
            "sync_lights" => {
                let project_id = args["project_id"]
                    .as_str()
                    .ok_or_else(|| anyhow!("project_id required for action=sync_lights"))?
                    .to_string();
                let target = args["target"]
                    .as_str()
                    .ok_or_else(|| anyhow!("target host:port required for action=sync_lights"))?
                    .to_string();
                let proto = args["protocol"]
                    .as_str()
                    .and_then(imaginarium_core::visual_io::LightingProtocol::parse)
                    .unwrap_or(imaginarium_core::visual_io::LightingProtocol::WledDdp);
                let color_hex = args["color_hex"].as_str().map(str::to_string);
                let brightness = args["brightness"].as_f64().unwrap_or(1.0) as f32;
                let cfg = self.cfg.clone();
                let res = tokio::task::spawn_blocking(move || {
                    imaginarium_core::visual_sync_project_lights(
                        &cfg,
                        &project_id,
                        proto,
                        &target,
                        color_hex.as_deref(),
                        brightness,
                    )
                })
                .await
                .map_err(|e| anyhow!("sync_lights task failed: {e}"))?
                .map_err(|e| anyhow!(e))?;
                Ok(json!({ "ok": true, "sync": res }))
            }
            other => Err(anyhow!("unknown visual_io action: {other}")),
        }
    }

    async fn video_forge(&self, args: &Value) -> Result<Value> {
        use imaginarium_core::reviews::{ReviewStore, TimelineNote};
        use imaginarium_core::video_forge::{
            autoprompt_video_forge_project, build_h3_preset_sigmas, compose_h3_loras,
            compute_planned_slot_spans, export_selective_lora, extract_h3_audio_envelope_from_file,
            ingest_screening_verdict_for_project, inspect_h3_lora, list_confined_loras,
            plan_h3_continuation_chain, plan_selective_reroll, profile_png_mask_file,
            publish_project_to_screening_room, render_video_forge_project,
            resolve_confined_lora_path, run_h3_gemini_autoprompt_batch, H3AudioEnvelopeSpec,
            H3BlockSelection, H3ChainScheduleSpec, H3GeminiBatchRequest, H3LoraComposeInput,
            H3LoraComposeRequest, H3LoraExportRequest, H3LoraPreset, H3LoraRecipe,
            H3MaskProfileSpec, H3SigmaPreset, SafetensorsDtype, VideoForgeCreateRequest,
            VideoForgeStore,
        };

        let action = args["action"]
            .as_str()
            .ok_or_else(|| anyhow!("action required for imaginarium_video_forge"))?;

        match action {
            "lora_list" => {
                let loras = list_confined_loras(&self.cfg.loras_dir()).map_err(|e| anyhow!(e))?;
                Ok(json!({
                    "ok": true,
                    "loras_dir_configured": true,
                    "remote_lora_dir": self.cfg.minimax_omni.remote_lora_dir,
                    "loras": loras,
                }))
            }
            "lora_inspect" => {
                let filename = args["filename"]
                    .as_str()
                    .ok_or_else(|| anyhow!("filename required for action=lora_inspect"))?;
                let path = resolve_confined_lora_path(&self.cfg.loras_dir(), filename)
                    .map_err(|e| anyhow!(e))?;
                let inspection = tokio::task::spawn_blocking(move || inspect_h3_lora(&path))
                    .await
                    .map_err(|e| anyhow!("lora_inspect task failed: {e}"))?
                    .map_err(|e| anyhow!(e))?;
                Ok(json!({ "ok": true, "inspection": inspection }))
            }
            "lora_export" => {
                let source = args["source"]
                    .as_str()
                    .ok_or_else(|| anyhow!("source required for action=lora_export"))?;
                let output = args["output"]
                    .as_str()
                    .ok_or_else(|| anyhow!("output required for action=lora_export"))?;
                let loras_dir = self.cfg.loras_dir();
                let source_path =
                    resolve_confined_lora_path(&loras_dir, source).map_err(|e| anyhow!(e))?;
                let output_path =
                    resolve_confined_lora_path(&loras_dir, output).map_err(|e| anyhow!(e))?;
                let preset = args["preset"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(H3LoraPreset::parse)
                    .transpose()
                    .map_err(|e| anyhow!(e))?;
                let selection: Option<H3BlockSelection> = match args.get("selection") {
                    Some(v) if !v.is_null() => Some(serde_json::from_value(v.clone())?),
                    _ => None,
                };
                let recipe: Option<H3LoraRecipe> = match args.get("recipe") {
                    Some(v) if !v.is_null() => Some(serde_json::from_value(v.clone())?),
                    _ => None,
                };
                let req = H3LoraExportRequest {
                    source_path,
                    output_path,
                    strength: args["strength"].as_f64().unwrap_or(1.0),
                    preset,
                    selection,
                    recipe,
                    base_schedule: args["base_schedule"].as_str().map(str::to_string),
                    overwrite: args["overwrite"].as_bool().unwrap_or(false),
                };
                let report = tokio::task::spawn_blocking(move || export_selective_lora(&req))
                    .await
                    .map_err(|e| anyhow!("lora_export task failed: {e}"))?
                    .map_err(|e| anyhow!(e))?;
                Ok(json!({ "ok": true, "export": report }))
            }
            "lora_compose" => {
                let output = args["output"]
                    .as_str()
                    .ok_or_else(|| anyhow!("output required for action=lora_compose"))?;
                let raw_inputs = args["inputs"]
                    .as_array()
                    .ok_or_else(|| anyhow!("inputs array required for action=lora_compose"))?;
                let loras_dir = self.cfg.loras_dir();
                let output_path =
                    resolve_confined_lora_path(&loras_dir, output).map_err(|e| anyhow!(e))?;
                let output_dtype = args["output_dtype"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(SafetensorsDtype::parse)
                    .transpose()
                    .map_err(|e| anyhow!(e))?;
                let mut inputs = Vec::with_capacity(raw_inputs.len());
                for item in raw_inputs {
                    let src = item["source"]
                        .as_str()
                        .ok_or_else(|| anyhow!("inputs[].source required"))?;
                    let source_path =
                        resolve_confined_lora_path(&loras_dir, src).map_err(|e| anyhow!(e))?;
                    let preset = item["preset"]
                        .as_str()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(H3LoraPreset::parse)
                        .transpose()
                        .map_err(|e| anyhow!(e))?;
                    let selection: Option<H3BlockSelection> = match item.get("selection") {
                        Some(v) if !v.is_null() => Some(serde_json::from_value(v.clone())?),
                        _ => None,
                    };
                    let recipe: Option<H3LoraRecipe> = match item.get("recipe") {
                        Some(v) if !v.is_null() => Some(serde_json::from_value(v.clone())?),
                        _ => None,
                    };
                    inputs.push(H3LoraComposeInput {
                        source_path,
                        strength: item["strength"].as_f64().unwrap_or(1.0),
                        preset,
                        selection,
                        recipe,
                    });
                }
                let req = H3LoraComposeRequest {
                    inputs,
                    output_path,
                    output_dtype,
                    overwrite: args["overwrite"].as_bool().unwrap_or(false),
                };
                let report = tokio::task::spawn_blocking(move || compose_h3_loras(&req))
                    .await
                    .map_err(|e| anyhow!("lora_compose task failed: {e}"))?
                    .map_err(|e| anyhow!(e))?;
                Ok(json!({ "ok": true, "compose": report }))
            }
            "timeline_plan" => {
                let schedule: H3ChainScheduleSpec =
                    serde_json::from_value(args.clone()).unwrap_or_default();
                let plan = plan_h3_continuation_chain(&schedule).map_err(|e| anyhow!(e))?;
                let sigma_schedule = match args["sigma_preset"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    Some(raw_p) => {
                        let p = H3SigmaPreset::parse(raw_p).map_err(|e| anyhow!(e))?;
                        let steps = args["steps"].as_u64().unwrap_or(20) as usize;
                        Some(build_h3_preset_sigmas(p, steps).map_err(|e| anyhow!(e))?)
                    }
                    None => None,
                };
                Ok(json!({
                    "ok": true,
                    "plan": plan,
                    "sigma_schedule": sigma_schedule,
                }))
            }
            "audio_envelope" => {
                let audio_source = args["audio_source"]
                    .as_str()
                    .ok_or_else(|| anyhow!("audio_source required for action=audio_envelope"))?;
                let (audio_path, src_job_id, _) =
                    resolve_confined_mcp_library_ref(audio_source, &self.library.root)?;
                let spec: H3AudioEnvelopeSpec = match args.get("spec") {
                    Some(v) if !v.is_null() => serde_json::from_value(v.clone())?,
                    _ => H3AudioEnvelopeSpec::default(),
                };
                let import_chart = args["import_chart"].as_bool().unwrap_or(true);
                let (report, chart_bytes) = tokio::task::spawn_blocking(move || {
                    extract_h3_audio_envelope_from_file(&audio_path, &spec, import_chart)
                })
                .await
                .map_err(|e| anyhow!("audio_envelope task failed: {e}"))?
                .map_err(|e| anyhow!(e))?;

                let mut chart_job_id = None;
                if let Some(png_bytes) = chart_bytes {
                    let jobs = self.jobs()?;
                    if let Ok(imported) = self.library.import_bytes(
                        &jobs,
                        &png_bytes,
                        "h3_audio_envelope_chart.png",
                        Some("H3 audio-reactive envelope diagnostic chart"),
                        Some(&src_job_id),
                        Some(&json!({
                            "source": "video_forge_audio_envelope",
                            "mode": report.mode,
                        })),
                    ) {
                        chart_job_id = Some(imported.job_id.0);
                    }
                }
                Ok(json!({
                    "ok": true,
                    "envelope": report,
                    "chart_job_id": chart_job_id,
                }))
            }
            "mask_profile" => {
                let mask_source = args["mask_source"]
                    .as_str()
                    .ok_or_else(|| anyhow!("mask_source required for action=mask_profile"))?;
                let (mask_path, src_job_id, _) =
                    resolve_confined_mcp_library_ref(mask_source, &self.library.root)?;
                let spec: H3MaskProfileSpec = match args.get("spec") {
                    Some(v) if !v.is_null() => serde_json::from_value(v.clone())?,
                    _ => H3MaskProfileSpec::default(),
                };
                let want_preview = args["import_preview"].as_bool().unwrap_or(true);
                let work_dir = std::env::temp_dir()
                    .join(format!("imaginarium-mcp-vf-mask-{}", std::process::id()));
                std::fs::create_dir_all(&work_dir)?;
                let out_a = work_dir.join("mask_a.png");
                let out_prev = work_dir.join("mask_preview.png");
                let out_a_c = out_a.clone();
                let out_prev_c = out_prev.clone();
                let res = tokio::task::spawn_blocking(move || {
                    profile_png_mask_file(
                        &mask_path,
                        &spec,
                        &out_a_c,
                        if want_preview {
                            Some(out_prev_c.as_path())
                        } else {
                            None
                        },
                    )
                })
                .await;
                let (w, h) = match res {
                    Ok(Ok(dims)) => dims,
                    Ok(Err(e)) => {
                        let _ = std::fs::remove_dir_all(&work_dir);
                        return Err(anyhow!(e));
                    }
                    Err(e) => {
                        let _ = std::fs::remove_dir_all(&work_dir);
                        return Err(anyhow!("mask_profile task failed: {e}"));
                    }
                };
                let jobs = self.jobs()?;
                let mask_bytes = std::fs::read(&out_a)?;
                let mask_job = self
                    .library
                    .import_bytes(
                        &jobs,
                        &mask_bytes,
                        "mask_a.png",
                        Some("H3 spatial profiled mask A"),
                        Some(&src_job_id),
                        Some(&json!({
                            "source": "video_forge_mask_profile",
                            "width": w,
                            "height": h,
                        })),
                    )
                    .map_err(|e| anyhow!(e))?;
                let mut preview_job_id = None;
                if want_preview {
                    if let Ok(prev_bytes) = std::fs::read(&out_prev) {
                        if let Ok(pj) = self.library.import_bytes(
                            &jobs,
                            &prev_bytes,
                            "mask_profile_preview.png",
                            Some("H3 3-panel spatial mask profile preview"),
                            Some(&src_job_id),
                            None,
                        ) {
                            preview_job_id = Some(pj.job_id.0);
                        }
                    }
                }
                let _ = std::fs::remove_dir_all(&work_dir);
                Ok(json!({
                    "ok": true,
                    "width": w,
                    "height": h,
                    "mask_job_id": mask_job.job_id.0,
                    "preview_job_id": preview_job_id,
                }))
            }
            "autoprompt" => {
                let raw_anchors = args["anchors"]
                    .as_array()
                    .ok_or_else(|| anyhow!("anchors array required for action=autoprompt"))?;
                let mut anchors = Vec::with_capacity(raw_anchors.len());
                for raw in raw_anchors {
                    let s = raw
                        .as_str()
                        .ok_or_else(|| anyhow!("anchors[] entries must be strings"))?;
                    let (_, _, canon) = resolve_confined_mcp_library_ref(s, &self.library.root)?;
                    anchors.push(MediaRef::Path { path: canon });
                }
                let preset = args["preset"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(imaginarium_core::H3SystemPromptPreset::parse)
                    .transpose()
                    .map_err(|e| anyhow!(e))?;
                let pair_guidances = args["pair_guidances"]
                    .as_array()
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_string)
                            .collect()
                    })
                    .unwrap_or_default();
                let req = H3GeminiBatchRequest {
                    anchors,
                    loop_all: args["loop_all"].as_bool().unwrap_or(false),
                    preset,
                    use_shared_guidance: args["use_shared_guidance"].as_bool().unwrap_or(false),
                    shared_guidance: args["shared_guidance"].as_str().map(str::to_string),
                    pair_guidances,
                    loop_guidance: args["loop_guidance"].as_str().map(str::to_string),
                    lora_trigger: args["lora_trigger"].as_str().map(str::to_string),
                    shared_audio_prompt: args["shared_audio_prompt"].as_str().map(str::to_string),
                    wrap_h3_fl2va_duration_s: args["wrap_h3_fl2va_duration_s"].as_f64(),
                    model: args["model"].as_str().map(str::to_string),
                    thinking_level: args["thinking_level"].as_str().map(str::to_string),
                    seed: args["seed"].as_u64(),
                    force_refresh: args["force_refresh"].as_bool().unwrap_or(false),
                };
                let jobs = self.jobs()?;
                let report = run_h3_gemini_autoprompt_batch(&self.cfg, &jobs, &self.library, &req)
                    .await
                    .map_err(|e| anyhow!(e))?;
                Ok(json!({ "ok": true, "autoprompt": report }))
            }
            "project_list" => {
                let store =
                    VideoForgeStore::open(self.cfg.video_forge_dir()).map_err(|e| anyhow!(e))?;
                let projects = store.list_projects().map_err(|e| anyhow!(e))?;
                Ok(json!({ "ok": true, "projects": projects }))
            }
            "project_get" => {
                let id = args["project_id"]
                    .as_str()
                    .ok_or_else(|| anyhow!("project_id required for action=project_get"))?;
                let store =
                    VideoForgeStore::open(self.cfg.video_forge_dir()).map_err(|e| anyhow!(e))?;
                let project = store.get_project(id).map_err(|e| anyhow!(e))?;
                let spans = compute_planned_slot_spans(&project);
                Ok(json!({ "ok": true, "project": project, "planned_spans": spans }))
            }
            "project_create" => {
                let mut req: VideoForgeCreateRequest = serde_json::from_value(args.clone())
                    .map_err(|e| anyhow!("invalid project_create payload: {e}"))?;
                for lora in &req.loras {
                    imaginarium_core::validate_safe_lora_filename(&lora.filename)
                        .map_err(|e| anyhow!(e))?;
                }
                if let Some(ref master_aud) = req.master_audio_job_id {
                    let (_, _, canon) =
                        resolve_confined_mcp_library_ref(master_aud, &self.library.root)?;
                    req.master_audio_job_id = Some(canon);
                }
                for src in &mut req.sources {
                    if let Some(ref raw) = src.anchor_media {
                        let (_, _, canon) =
                            resolve_confined_mcp_library_ref(raw, &self.library.root)?;
                        src.anchor_media = Some(canon);
                    }
                    if let Some(ref raw) = src.last_frame_media {
                        let (_, _, canon) =
                            resolve_confined_mcp_library_ref(raw, &self.library.root)?;
                        src.last_frame_media = Some(canon);
                    }
                    if let Some(ref raw) = src.existing_video_job_id {
                        let (_, _, canon) =
                            resolve_confined_mcp_library_ref(raw, &self.library.root)?;
                        src.existing_video_job_id = Some(canon);
                    }
                    for list in [
                        &mut src.reference_images,
                        &mut src.reference_videos,
                        &mut src.reference_audios,
                    ] {
                        for item in list.iter_mut() {
                            let (_, _, canon) =
                                resolve_confined_mcp_library_ref(item, &self.library.root)?;
                            *item = canon;
                        }
                    }
                }
                let store =
                    VideoForgeStore::open(self.cfg.video_forge_dir()).map_err(|e| anyhow!(e))?;
                let project = store.create_project(req).map_err(|e| anyhow!(e))?;
                let spans = compute_planned_slot_spans(&project);
                Ok(json!({ "ok": true, "project": project, "planned_spans": spans }))
            }
            "project_autoprompt" => {
                let id = args["project_id"]
                    .as_str()
                    .ok_or_else(|| anyhow!("project_id required for action=project_autoprompt"))?;
                let store =
                    VideoForgeStore::open(self.cfg.video_forge_dir()).map_err(|e| anyhow!(e))?;
                let mut project = store.get_project(id).map_err(|e| anyhow!(e))?;
                let jobs = self.jobs()?;
                let report = autoprompt_video_forge_project(
                    &self.cfg,
                    &jobs,
                    &self.library,
                    &mut project,
                    args["model"].as_str().map(str::to_string),
                    args["thinking_level"].as_str().map(str::to_string),
                    args["force_refresh"].as_bool().unwrap_or(false),
                )
                .await
                .map_err(|e| anyhow!(e))?;
                store.save_project(&project).map_err(|e| anyhow!(e))?;
                Ok(json!({ "ok": true, "project": project, "autoprompt": report }))
            }
            "project_reroll" => {
                let id = args["project_id"]
                    .as_str()
                    .ok_or_else(|| anyhow!("project_id required for action=project_reroll"))?;
                let store =
                    VideoForgeStore::open(self.cfg.video_forge_dir()).map_err(|e| anyhow!(e))?;
                let mut project = store.get_project(id).map_err(|e| anyhow!(e))?;
                let review_id = args["review_id"].as_str();
                let ingest_active = args["ingest_active_review"].as_bool().unwrap_or(false);
                let plan = if review_id.is_some() || ingest_active {
                    let rev_store =
                        ReviewStore::open(&self.cfg.db_path()).map_err(|e| anyhow!(e))?;
                    ingest_screening_verdict_for_project(&mut project, &rev_store, review_id)
                        .map_err(|e| anyhow!(e))?
                } else {
                    let slot_ids: Vec<String> = args["slot_ids"]
                        .as_array()
                        .map(|arr| {
                            arr.iter()
                                .filter_map(Value::as_str)
                                .map(str::to_string)
                                .collect()
                        })
                        .unwrap_or_default();
                    let timeline_notes: Vec<TimelineNote> = match args.get("timeline_notes") {
                        Some(v) if !v.is_null() => serde_json::from_value(v.clone())?,
                        _ => Vec::new(),
                    };
                    let salt = format!(
                        "mcp:{id}:{}",
                        std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .unwrap_or_default()
                            .as_nanos()
                    );
                    plan_selective_reroll(&mut project, &slot_ids, &timeline_notes, &salt)
                        .map_err(|e| anyhow!(e))?
                };
                store.save_project(&project).map_err(|e| anyhow!(e))?;
                Ok(json!({ "ok": true, "project": project, "reroll_plan": plan }))
            }
            "project_render" => {
                let id = args["project_id"]
                    .as_str()
                    .ok_or_else(|| anyhow!("project_id required for action=project_render"))?;
                let assemble = args["assemble_master"].as_bool().unwrap_or(true);
                let store =
                    VideoForgeStore::open(self.cfg.video_forge_dir()).map_err(|e| anyhow!(e))?;
                let jobs = self.jobs()?;
                let report = render_video_forge_project(
                    &self.cfg,
                    &self.router,
                    &jobs,
                    &self.library,
                    &store,
                    id,
                    assemble,
                )
                .await
                .map_err(|e| anyhow!(e))?;
                let project = store.get_project(id).ok();
                Ok(json!({ "ok": true, "render": report, "project": project }))
            }
            "project_publish_review" => {
                let id = args["project_id"].as_str().ok_or_else(|| {
                    anyhow!("project_id required for action=project_publish_review")
                })?;
                let store =
                    VideoForgeStore::open(self.cfg.video_forge_dir()).map_err(|e| anyhow!(e))?;
                let mut project = store.get_project(id).map_err(|e| anyhow!(e))?;
                let rev_store = ReviewStore::open(&self.cfg.db_path()).map_err(|e| anyhow!(e))?;
                let review = publish_project_to_screening_room(
                    &mut project,
                    &rev_store,
                    &self.library,
                    args["question"].as_str().map(str::to_string),
                )
                .map_err(|e| anyhow!(e))?;
                store.save_project(&project).map_err(|e| anyhow!(e))?;
                Ok(json!({ "ok": true, "review": review, "project": project }))
            }
            "checkpoint_list" => {
                let id = args["project_id"]
                    .as_str()
                    .ok_or_else(|| anyhow!("project_id required for action=checkpoint_list"))?;
                let store =
                    VideoForgeStore::open(self.cfg.video_forge_dir()).map_err(|e| anyhow!(e))?;
                let checkpoints = store.list_checkpoints(id).map_err(|e| anyhow!(e))?;
                Ok(json!({ "ok": true, "checkpoints": checkpoints }))
            }
            "checkpoint_create" => {
                let id = args["project_id"]
                    .as_str()
                    .ok_or_else(|| anyhow!("project_id required for action=checkpoint_create"))?;
                let label = args["label"].as_str().unwrap_or("");
                let store =
                    VideoForgeStore::open(self.cfg.video_forge_dir()).map_err(|e| anyhow!(e))?;
                let checkpoint = store.create_checkpoint(id, label).map_err(|e| anyhow!(e))?;
                Ok(json!({ "ok": true, "checkpoint": checkpoint }))
            }
            "checkpoint_rollback" => {
                let id = args["project_id"]
                    .as_str()
                    .ok_or_else(|| anyhow!("project_id required for action=checkpoint_rollback"))?;
                let chk_id = args["checkpoint_id"].as_str().ok_or_else(|| {
                    anyhow!("checkpoint_id required for action=checkpoint_rollback")
                })?;
                let store =
                    VideoForgeStore::open(self.cfg.video_forge_dir()).map_err(|e| anyhow!(e))?;
                let project = store
                    .rollback_checkpoint(id, chk_id)
                    .map_err(|e| anyhow!(e))?;
                Ok(json!({ "ok": true, "project": project }))
            }
            other => Err(anyhow!("unknown video_forge action: {other}")),
        }
    }
}

/// RFC 3986 unreserved percent-encoding for URL path segments and query parameter values
/// so `ProxyBackend` never suffers path traversal or query splitting (`MCP-08`).
fn encode_url_component(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for &b in raw.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Thin HTTP client to a fat Imaginarium node (Phase 3 API).
pub struct ProxyBackend {
    http: Client,
    base: String,
    token: String,
}

impl ProxyBackend {
    pub fn new(base_url: &str, token: &str) -> Self {
        let http = Client::builder()
            .connect_timeout(std::time::Duration::from_secs(10))
            .timeout(std::time::Duration::from_secs(900))
            .build()
            .unwrap_or_else(|_| Client::new());
        Self {
            http,
            base: base_url.trim_end_matches('/').to_string(),
            token: token.to_string(),
        }
    }

    async fn get(&self, path: &str) -> Result<Value> {
        let url = format!("{}{}", self.base, path);
        let resp = self
            .http
            .get(&url)
            .header("Authorization", format!("Bearer {}", self.token))
            .send()
            .await
            .context("proxy GET")?;
        let status = resp.status();
        let body = resp.text().await?;
        if !status.is_success() {
            return Err(anyhow!("proxy HTTP {status}: {body}"));
        }
        Ok(serde_json::from_str(&body)?)
    }

    async fn post(&self, path: &str, body: Value) -> Result<Value> {
        let url = format!("{}{}", self.base, path);
        let resp = self
            .http
            .post(&url)
            .header("Authorization", format!("Bearer {}", self.token))
            .json(&body)
            .send()
            .await
            .context("proxy POST")?;
        let status = resp.status();
        let text = resp.text().await?;
        if !status.is_success() {
            return Err(anyhow!("proxy HTTP {status}: {text}"));
        }
        Ok(serde_json::from_str(&text)?)
    }
}

#[async_trait]
impl Backend for ProxyBackend {
    async fn models(&self, license_tier: Option<&str>) -> Result<Value> {
        match license_tier
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"))
        {
            Some(t) => {
                let enc = encode_url_component(t);
                self.get(&format!("/v1/models?license_tier={enc}")).await
            }
            None => self.get("/v1/models").await,
        }
    }

    async fn estimate(
        &self,
        kind: &str,
        model: Option<&str>,
        n: u32,
        duration: u32,
        chars: Option<usize>,
        resolution: Option<&str>,
    ) -> Result<Value> {
        self.post(
            "/v1/estimate",
            json!({
                "kind": kind,
                "model": model,
                "n": n,
                "duration": duration,
                "chars": chars,
                "resolution": resolution,
            }),
        )
        .await
    }

    async fn image_generate(&self, args: &Value) -> Result<Value> {
        self.post("/v1/images/generations", args.clone()).await
    }

    async fn image_edit(&self, args: &Value) -> Result<Value> {
        self.post("/v1/images/edits", args.clone()).await
    }

    async fn image_decompose(&self, args: &Value) -> Result<Value> {
        self.post("/v1/images/decompose", args.clone()).await
    }

    async fn image_upscale(&self, args: &Value) -> Result<Value> {
        self.post("/v1/images/upscale", args.clone()).await
    }

    async fn video_generate(&self, args: &Value) -> Result<Value> {
        self.post("/v1/videos/generations", args.clone()).await
    }

    async fn video_edit(&self, args: &Value) -> Result<Value> {
        self.post("/v1/videos/edits", args.clone()).await
    }

    async fn video_extend(&self, args: &Value) -> Result<Value> {
        self.post("/v1/videos/extensions", args.clone()).await
    }

    async fn job_status(&self, job_id: &str) -> Result<Value> {
        let id = encode_url_component(job_id);
        self.get(&format!("/v1/jobs/{id}")).await
    }

    async fn job_wait(&self, job_id: &str) -> Result<Value> {
        let id = encode_url_component(job_id);
        self.post(&format!("/v1/jobs/{id}/wait"), json!({})).await
    }

    async fn jobs_list(&self, limit: usize) -> Result<Value> {
        self.get(&format!("/v1/jobs?limit={limit}")).await
    }

    async fn craft_video(&self, args: &Value) -> Result<Value> {
        let timeline = args
            .get("timeline")
            .cloned()
            .ok_or_else(|| anyhow!("timeline required (VideoTimeline v1 object)"))?;
        let wait = crate::args::bool_or(args, "wait", false)?;
        let path = if wait {
            "/v1/craft/video/render".to_string()
        } else {
            "/v1/craft/video/render?no_wait=true".to_string()
        };
        self.post(&path, timeline).await
    }

    async fn craft_blender(&self, args: &Value) -> Result<Value> {
        let wait = crate::args::bool_or(args, "wait", false)?;
        let path = if wait {
            "/v1/craft/blender/render".to_string()
        } else {
            "/v1/craft/blender/render?no_wait=true".to_string()
        };
        self.post(&path, args.clone()).await
    }

    async fn craft_svg(&self, args: &Value) -> Result<Value> {
        self.post("/v1/craft/svg/render", args.clone()).await
    }

    async fn import_media(&self, args: &Value) -> Result<Value> {
        let filename_arg = args["filename"].as_str().map(str::to_string);
        let note = args["note"].as_str().map(str::to_string);
        let (data, filename) = if let Some(path_str) = args["path"].as_str() {
            let p = std::path::Path::new(path_str);
            let meta =
                std::fs::metadata(p).with_context(|| format!("failed to stat {}", p.display()))?;
            if meta.len() as usize > imaginarium_core::library::IMPORT_MAX_BYTES {
                return Err(anyhow!("file exceeds max 40MB import limit"));
            }
            let bytes =
                std::fs::read(p).with_context(|| format!("failed to read {}", p.display()))?;
            let fname = filename_arg.unwrap_or_else(|| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("import.bin")
                    .to_string()
            });
            let data_url = imaginarium_core::library::encode_bytes_to_data_url(&bytes, &fname);
            (data_url, Some(fname))
        } else if let Some(data_str) = args["data"].as_str() {
            (data_str.to_string(), filename_arg)
        } else {
            return Err(anyhow!("either path or data is required"));
        };
        self.post(
            "/v1/library/import",
            json!({
                "data": data,
                "filename": filename,
                "note": note,
            }),
        )
        .await
    }

    async fn speech_generate(&self, args: &Value) -> Result<Value> {
        self.post("/v1/audio/speech", args.clone()).await
    }

    async fn music_generate(&self, args: &Value) -> Result<Value> {
        self.post("/v1/audio/music", args.clone()).await
    }

    async fn sfx_generate(&self, args: &Value) -> Result<Value> {
        self.post("/v1/audio/sfx", args.clone()).await
    }

    async fn analyze_audio(&self, args: &Value) -> Result<Value> {
        self.post("/v1/audio/analyze", args.clone()).await
    }

    async fn slice_audio(&self, args: &Value) -> Result<Value> {
        self.post("/v1/audio/slice", args.clone()).await
    }

    async fn extract_frame(&self, args: &Value) -> Result<Value> {
        self.post("/v1/videos/extract-frame", args.clone()).await
    }

    async fn video_qa(&self, args: &Value) -> Result<Value> {
        self.post("/v1/videos/qa", args.clone()).await
    }

    async fn review_create(&self, args: &Value) -> Result<Value> {
        let mut doc = self.post("/v1/reviews", args.clone()).await?;
        let rid_opt = doc
            .get("review_id")
            .and_then(Value::as_str)
            .or_else(|| doc.pointer("/review/review_id").and_then(Value::as_str))
            .map(str::to_string);
        if let (Some(rid), Some(obj)) = (rid_opt, doc.as_object_mut()) {
            obj.entry("review_id").or_insert_with(|| json!(rid));
            obj.entry("screening_path")
                .or_insert_with(|| json!(format!("/#/screening/{rid}")));
        }
        Ok(doc)
    }

    async fn review_wait(&self, args: &Value) -> Result<Value> {
        let raw_id = args["review_id"]
            .as_str()
            .or_else(|| args["id"].as_str())
            .ok_or_else(|| anyhow!("review_id required"))?;
        let review_id = encode_url_component(raw_id);
        let no_wait = args["no_wait"].as_bool().unwrap_or(false);
        let timeout_s = crate::args::u32_or(args, "timeout_s", 300)?.clamp(1, 7200) as u64;
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(timeout_s);
        let path = format!("/v1/reviews/{review_id}");
        loop {
            let doc = self.get(&path).await?;
            let status = doc
                .pointer("/review/status")
                .and_then(Value::as_str)
                .unwrap_or("pending");
            let decided = status != "pending";
            if no_wait || decided || tokio::time::Instant::now() >= deadline {
                return Ok(json!({
                    "ok": true,
                    "decided": decided,
                    "review": doc.get("review").cloned().unwrap_or(Value::Null),
                }));
            }
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        }
    }

    async fn forge_project(&self, args: &Value) -> Result<Value> {
        match args["action"].as_str().unwrap_or("list") {
            "list" => self.get("/v1/audio-forge/projects").await,
            "get" => {
                let id = encode_url_component(
                    args["project_id"]
                        .as_str()
                        .ok_or_else(|| anyhow!("project_id required"))?,
                );
                self.get(&format!("/v1/audio-forge/projects/{id}")).await
            }
            "create" => self.post("/v1/audio-forge/projects", args.clone()).await,
            other => Err(anyhow!("unknown forge_project action: {other}")),
        }
    }

    async fn forge_command(&self, args: &Value) -> Result<Value> {
        let id = encode_url_component(
            args["project_id"]
                .as_str()
                .ok_or_else(|| anyhow!("project_id required"))?,
        );
        self.post(
            &format!("/v1/audio-forge/projects/{id}/commands"),
            args.clone(),
        )
        .await
    }

    async fn forge_checkpoint(&self, args: &Value) -> Result<Value> {
        let id = encode_url_component(
            args["project_id"]
                .as_str()
                .ok_or_else(|| anyhow!("project_id required"))?,
        );
        match args["action"].as_str().unwrap_or("list") {
            "list" => {
                self.get(&format!("/v1/audio-forge/projects/{id}/checkpoints"))
                    .await
            }
            "create" => {
                self.post(
                    &format!("/v1/audio-forge/projects/{id}/checkpoints"),
                    args.clone(),
                )
                .await
            }
            "rollback" => {
                let chk = encode_url_component(
                    args["checkpoint_id"]
                        .as_str()
                        .ok_or_else(|| anyhow!("checkpoint_id required"))?,
                );
                self.post(
                    &format!("/v1/audio-forge/projects/{id}/checkpoints/{chk}/rollback"),
                    json!({}),
                )
                .await
            }
            other => Err(anyhow!("unknown forge_checkpoint action: {other}")),
        }
    }

    async fn forge_render(&self, args: &Value) -> Result<Value> {
        let id = encode_url_component(
            args["project_id"]
                .as_str()
                .ok_or_else(|| anyhow!("project_id required"))?,
        );
        self.post(
            &format!("/v1/audio-forge/projects/{id}/render"),
            args.clone(),
        )
        .await
    }

    async fn forge_analyze(&self, args: &Value) -> Result<Value> {
        if let Some(raw_id) = args["project_id"].as_str() {
            let id = encode_url_component(raw_id);
            self.post(
                &format!("/v1/audio-forge/projects/{id}/analyze"),
                args.clone(),
            )
            .await
        } else if args["source"].as_str().is_some() {
            self.post("/v1/audio-forge/analyze-source", args.clone())
                .await
        } else {
            Err(anyhow!("either project_id or source is required"))
        }
    }

    async fn forge_audition(&self, args: &Value) -> Result<Value> {
        let id = encode_url_component(
            args["project_id"]
                .as_str()
                .ok_or_else(|| anyhow!("project_id required"))?,
        );
        self.post(
            &format!("/v1/audio-forge/projects/{id}/audition"),
            args.clone(),
        )
        .await
    }

    async fn forge_sample(&self, args: &Value) -> Result<Value> {
        let id = encode_url_component(
            args["project_id"]
                .as_str()
                .ok_or_else(|| anyhow!("project_id required"))?,
        );
        match args["action"].as_str().unwrap_or("") {
            "ingest" => {
                self.post(
                    &format!("/v1/audio-forge/projects/{id}/samples/ingest"),
                    args.clone(),
                )
                .await
            }
            "inspect" => {
                let sid = encode_url_component(
                    args["sample_id"]
                        .as_str()
                        .ok_or_else(|| anyhow!("sample_id required"))?,
                );
                self.get(&format!(
                    "/v1/audio-forge/projects/{id}/samples/{sid}/inspect"
                ))
                .await
            }
            "recipe" => {
                let sid = encode_url_component(
                    args["sample_id"]
                        .as_str()
                        .ok_or_else(|| anyhow!("sample_id required"))?,
                );
                self.post(
                    &format!("/v1/audio-forge/projects/{id}/samples/{sid}/recipe"),
                    args.clone(),
                )
                .await
            }
            "auto_slice" => {
                let sid = encode_url_component(
                    args["sample_id"]
                        .as_str()
                        .ok_or_else(|| anyhow!("sample_id required"))?,
                );
                self.post(
                    &format!("/v1/audio-forge/projects/{id}/samples/{sid}/slice"),
                    args.clone(),
                )
                .await
            }
            "pitch_to_midi" => {
                let sid = encode_url_component(
                    args["sample_id"]
                        .as_str()
                        .ok_or_else(|| anyhow!("sample_id required"))?,
                );
                self.post(
                    &format!("/v1/audio-forge/projects/{id}/samples/{sid}/pitch-to-midi"),
                    args.clone(),
                )
                .await
            }
            "bounce" => {
                self.post(
                    &format!("/v1/audio-forge/projects/{id}/samples/bounce"),
                    args.clone(),
                )
                .await
            }
            other => Err(anyhow!("unknown forge_sample action: {other}")),
        }
    }

    async fn forge_synth(&self, args: &Value) -> Result<Value> {
        match args["action"].as_str().unwrap_or("") {
            "list_models" => self.get("/v1/audio-forge/synths").await,
            "manifest" => {
                let m = encode_url_component(args["model_id"].as_str().unwrap_or("forge37"));
                self.get(&format!("/v1/audio-forge/synths/{m}/manifest"))
                    .await
            }
            "list_presets" => {
                let m = encode_url_component(args["model_id"].as_str().unwrap_or("forge37"));
                self.get(&format!("/v1/audio-forge/synths/{m}/presets"))
                    .await
            }
            "morph_presets" => {
                let id = encode_url_component(
                    args["project_id"]
                        .as_str()
                        .ok_or_else(|| anyhow!("project_id required"))?,
                );
                self.post(
                    &format!("/v1/audio-forge/projects/{id}/synths/morph"),
                    args.clone(),
                )
                .await
            }
            "eval_dsp" => {
                let id = encode_url_component(
                    args["project_id"]
                        .as_str()
                        .ok_or_else(|| anyhow!("project_id required"))?,
                );
                self.post(
                    &format!("/v1/audio-forge/projects/{id}/synths/eval-dsp"),
                    args.clone(),
                )
                .await
            }
            other => Err(anyhow!("unknown forge_synth action: {other}")),
        }
    }

    async fn forge_clap(&self, args: &Value) -> Result<Value> {
        match args["action"].as_str().unwrap_or("") {
            "scan" => {
                let qs = args["dirs"]
                    .as_array()
                    .map(|arr| {
                        encode_url_component(
                            &arr.iter()
                                .filter_map(|v| v.as_str())
                                .collect::<Vec<_>>()
                                .join(","),
                        )
                    })
                    .unwrap_or_default();
                if qs.is_empty() {
                    self.get("/v1/audio-forge/clap/scan").await
                } else {
                    self.get(&format!("/v1/audio-forge/clap/scan?dirs={qs}"))
                        .await
                }
            }
            "inspect_params" => {
                self.post("/v1/audio-forge/clap/inspect", args.clone())
                    .await
            }
            other => Err(anyhow!("unknown forge_clap action: {other}")),
        }
    }

    async fn forge_plugin_scan(&self, args: &Value) -> Result<Value> {
        let mut params = Vec::new();
        if let Some(arr) = args["dirs"].as_array() {
            let joined = arr
                .iter()
                .filter_map(|v| v.as_str())
                .collect::<Vec<_>>()
                .join(",");
            if !joined.is_empty() {
                params.push(format!("dirs={}", encode_url_component(&joined)));
            }
        }
        if let Some(fmt) = args["format"].as_str() {
            params.push(format!("format={}", encode_url_component(fmt)));
        }
        if params.is_empty() {
            self.get("/v1/audio-forge/plugins/scan").await
        } else {
            self.get(&format!(
                "/v1/audio-forge/plugins/scan?{}",
                params.join("&")
            ))
            .await
        }
    }

    async fn forge_plugin_load(&self, args: &Value) -> Result<Value> {
        self.post("/v1/audio-forge/plugins/load", args.clone())
            .await
    }

    async fn forge_plugin_inspect(&self, args: &Value) -> Result<Value> {
        self.post("/v1/audio-forge/plugins/inspect", args.clone())
            .await
    }

    async fn forge_plugin_set(&self, args: &Value) -> Result<Value> {
        self.post("/v1/audio-forge/plugins/set", args.clone()).await
    }

    async fn forge_evolve(&self, args: &Value) -> Result<Value> {
        self.post("/v1/audio-forge/evolve", args.clone()).await
    }

    async fn forge_chimera(&self, args: &Value) -> Result<Value> {
        self.post("/v1/audio-forge/chimera", args.clone()).await
    }

    async fn forge_compare(&self, args: &Value) -> Result<Value> {
        if args["action"].as_str() == Some("history") {
            let limit = args["limit"].as_u64().unwrap_or(20);
            self.get(&format!("/v1/audio-forge/calibration?limit={limit}"))
                .await
        } else {
            self.post("/v1/audio-forge/compare-reference", args.clone())
                .await
        }
    }

    async fn forge_events(&self, args: &Value) -> Result<Value> {
        let id = encode_url_component(
            args["project_id"]
                .as_str()
                .ok_or_else(|| anyhow!("project_id required"))?,
        );
        let u = args["unread_only"].as_bool().unwrap_or(true);
        let m = args["mark_read"].as_bool().unwrap_or(true);
        self.get(&format!(
            "/v1/audio-forge/projects/{id}/events?unread_only={u}&mark_read={m}"
        ))
        .await
    }

    async fn visual_project(&self, args: &Value) -> Result<Value> {
        match args["action"].as_str().unwrap_or("list") {
            "presets" => self.get("/v1/visual-forge/presets").await,
            "list" => self.get("/v1/visual-forge/projects").await,
            "get" => {
                let id = encode_url_component(
                    args["project_id"]
                        .as_str()
                        .ok_or_else(|| anyhow!("project_id required"))?,
                );
                self.get(&format!("/v1/visual-forge/projects/{id}")).await
            }
            "create" => self.post("/v1/visual-forge/projects", args.clone()).await,
            other => Err(anyhow!("unknown visual_project action: {other}")),
        }
    }

    async fn visual_command(&self, args: &Value) -> Result<Value> {
        let id = encode_url_component(
            args["project_id"]
                .as_str()
                .ok_or_else(|| anyhow!("project_id required"))?,
        );
        self.post(
            &format!("/v1/visual-forge/projects/{id}/commands"),
            args.clone(),
        )
        .await
    }

    async fn visual_checkpoint(&self, args: &Value) -> Result<Value> {
        let id = encode_url_component(
            args["project_id"]
                .as_str()
                .ok_or_else(|| anyhow!("project_id required"))?,
        );
        match args["action"].as_str().unwrap_or("list") {
            "list" => {
                self.get(&format!("/v1/visual-forge/projects/{id}/checkpoints"))
                    .await
            }
            "create" => {
                self.post(
                    &format!("/v1/visual-forge/projects/{id}/checkpoints"),
                    args.clone(),
                )
                .await
            }
            "rollback" => {
                let chk = encode_url_component(
                    args["checkpoint_id"]
                        .as_str()
                        .ok_or_else(|| anyhow!("checkpoint_id required"))?,
                );
                self.post(
                    &format!("/v1/visual-forge/projects/{id}/checkpoints/{chk}/rollback"),
                    json!({}),
                )
                .await
            }
            other => Err(anyhow!("unknown visual_checkpoint action: {other}")),
        }
    }

    async fn visual_eval_wgsl(&self, args: &Value) -> Result<Value> {
        let id = encode_url_component(
            args["project_id"]
                .as_str()
                .ok_or_else(|| anyhow!("project_id required"))?,
        );
        self.post(
            &format!("/v1/visual-forge/projects/{id}/eval-wgsl"),
            args.clone(),
        )
        .await
    }

    async fn visual_capture(&self, args: &Value) -> Result<Value> {
        let id = encode_url_component(
            args["project_id"]
                .as_str()
                .ok_or_else(|| anyhow!("project_id required"))?,
        );
        self.post(
            &format!("/v1/visual-forge/projects/{id}/capture"),
            args.clone(),
        )
        .await
    }

    async fn visual_render(&self, args: &Value) -> Result<Value> {
        let id = encode_url_component(
            args["project_id"]
                .as_str()
                .ok_or_else(|| anyhow!("project_id required"))?,
        );
        self.post(
            &format!("/v1/visual-forge/projects/{id}/render"),
            args.clone(),
        )
        .await
    }

    async fn visual_events(&self, args: &Value) -> Result<Value> {
        let id = encode_url_component(
            args["project_id"]
                .as_str()
                .ok_or_else(|| anyhow!("project_id required"))?,
        );
        let u = args["unread_only"].as_bool().unwrap_or(true);
        let m = args["mark_read"].as_bool().unwrap_or(true);
        self.get(&format!(
            "/v1/visual-forge/projects/{id}/events?unread_only={u}&mark_read={m}"
        ))
        .await
    }

    async fn visual_isf(&self, args: &Value) -> Result<Value> {
        match args["action"].as_str().unwrap_or("list_builtin") {
            "list_builtin" => self.get("/v1/visual-forge/isf").await,
            "transpile" => {
                self.post("/v1/visual-forge/isf/transpile", args.clone())
                    .await
            }
            "load" => {
                let id = encode_url_component(
                    args["project_id"]
                        .as_str()
                        .ok_or_else(|| anyhow!("project_id required"))?,
                );
                self.post(&format!("/v1/visual-forge/projects/{id}/isf"), args.clone())
                    .await
            }
            other => Err(anyhow!("unknown visual_isf action: {other}")),
        }
    }

    async fn visual_evolve(&self, args: &Value) -> Result<Value> {
        let id = encode_url_component(
            args["project_id"]
                .as_str()
                .ok_or_else(|| anyhow!("project_id required"))?,
        );
        self.post(
            &format!("/v1/visual-forge/projects/{id}/evolve"),
            args.clone(),
        )
        .await
    }

    async fn visual_io(&self, args: &Value) -> Result<Value> {
        match args["action"].as_str().unwrap_or("status") {
            "status" => self.get("/v1/visual-forge/io/status").await,
            "midi_devices" => self.get("/v1/visual-forge/io/midi").await,
            "osc_send" => self.post("/v1/visual-forge/io/osc", args.clone()).await,
            "dmx_send" => self.post("/v1/visual-forge/io/dmx", args.clone()).await,
            "sync_lights" => {
                let id = encode_url_component(
                    args["project_id"]
                        .as_str()
                        .ok_or_else(|| anyhow!("project_id required"))?,
                );
                self.post(
                    &format!("/v1/visual-forge/projects/{id}/sync-lights"),
                    args.clone(),
                )
                .await
            }
            other => Err(anyhow!("unknown visual_io action: {other}")),
        }
    }

    async fn video_forge(&self, args: &Value) -> Result<Value> {
        let action = args["action"]
            .as_str()
            .ok_or_else(|| anyhow!("action required for imaginarium_video_forge"))?;
        match action {
            "lora_list" => self.get("/v1/video-forge/loras").await,
            "lora_inspect" => {
                self.post("/v1/video-forge/loras/inspect", args.clone())
                    .await
            }
            "lora_export" => {
                self.post("/v1/video-forge/loras/export", args.clone())
                    .await
            }
            "lora_compose" => {
                self.post("/v1/video-forge/loras/compose", args.clone())
                    .await
            }
            "timeline_plan" => {
                self.post("/v1/video-forge/timeline/plan", args.clone())
                    .await
            }
            "audio_envelope" => {
                self.post("/v1/video-forge/audio-envelope", args.clone())
                    .await
            }
            "mask_profile" => {
                self.post("/v1/video-forge/mask-profile", args.clone())
                    .await
            }
            "autoprompt" => self.post("/v1/video-forge/autoprompt", args.clone()).await,
            "project_list" => self.get("/v1/video-forge/projects").await,
            "project_create" => self.post("/v1/video-forge/projects", args.clone()).await,
            "project_get" => {
                let id = encode_url_component(
                    args["project_id"]
                        .as_str()
                        .ok_or_else(|| anyhow!("project_id required"))?,
                );
                self.get(&format!("/v1/video-forge/projects/{id}")).await
            }
            "project_autoprompt" => {
                let id = encode_url_component(
                    args["project_id"]
                        .as_str()
                        .ok_or_else(|| anyhow!("project_id required"))?,
                );
                self.post(
                    &format!("/v1/video-forge/projects/{id}/autoprompt"),
                    args.clone(),
                )
                .await
            }
            "project_reroll" => {
                let id = encode_url_component(
                    args["project_id"]
                        .as_str()
                        .ok_or_else(|| anyhow!("project_id required"))?,
                );
                self.post(
                    &format!("/v1/video-forge/projects/{id}/reroll"),
                    args.clone(),
                )
                .await
            }
            "project_render" => {
                let id = encode_url_component(
                    args["project_id"]
                        .as_str()
                        .ok_or_else(|| anyhow!("project_id required"))?,
                );
                self.post(
                    &format!("/v1/video-forge/projects/{id}/render"),
                    args.clone(),
                )
                .await
            }
            "project_publish_review" => {
                let id = encode_url_component(
                    args["project_id"]
                        .as_str()
                        .ok_or_else(|| anyhow!("project_id required"))?,
                );
                self.post(
                    &format!("/v1/video-forge/projects/{id}/publish-review"),
                    args.clone(),
                )
                .await
            }
            "checkpoint_list" => {
                let id = encode_url_component(
                    args["project_id"]
                        .as_str()
                        .ok_or_else(|| anyhow!("project_id required"))?,
                );
                self.get(&format!("/v1/video-forge/projects/{id}/checkpoints"))
                    .await
            }
            "checkpoint_create" => {
                let id = encode_url_component(
                    args["project_id"]
                        .as_str()
                        .ok_or_else(|| anyhow!("project_id required"))?,
                );
                self.post(
                    &format!("/v1/video-forge/projects/{id}/checkpoints"),
                    args.clone(),
                )
                .await
            }
            "checkpoint_rollback" => {
                let id = encode_url_component(
                    args["project_id"]
                        .as_str()
                        .ok_or_else(|| anyhow!("project_id required"))?,
                );
                let chk = encode_url_component(
                    args["checkpoint_id"]
                        .as_str()
                        .ok_or_else(|| anyhow!("checkpoint_id required"))?,
                );
                self.post(
                    &format!("/v1/video-forge/projects/{id}/checkpoints/{chk}/rollback"),
                    json!({}),
                )
                .await
            }
            other => Err(anyhow!("unknown video_forge action: {other}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_model_is_not_a_parse_error() {
        assert!(optional_model(Some("auto")).unwrap().is_none());
        assert!(optional_model(Some("")).unwrap().is_none());
        assert!(optional_model(None).unwrap().is_none());
        assert_eq!(parse_model(Some("auto"), "video").unwrap(), ModelId::Video);
        assert_eq!(optional_model(Some("1.5")).unwrap(), Some(ModelId::Video15));
        assert_eq!(
            optional_model(Some("1.5-lite")).unwrap(),
            Some(ModelId::Video15Lite)
        );
        assert!(optional_model(Some("nope")).is_err());
    }

    #[test]
    fn mcp_keyframes_parse_and_reject_bad_shapes() {
        let dir = std::env::temp_dir();
        let ok = json!({
            "keyframes": [
                { "image": "https://example.test/a.png", "timestamp_s": 2.0 },
                { "image": "file_abc", "timestamp_s": 5.5 }
            ]
        });
        let kfs = parse_mcp_keyframes(&ok, &dir).unwrap();
        assert_eq!(kfs.len(), 2);
        assert!((kfs[0].timestamp_s - 2.0).abs() < 1e-9);
        assert!((kfs[1].timestamp_s - 5.5).abs() < 1e-9);

        assert!(parse_mcp_keyframes(&json!({}), &dir).unwrap().is_empty());
        assert!(parse_mcp_keyframes(&json!({"keyframes": "bad"}), &dir).is_err());
        assert!(
            parse_mcp_keyframes(&json!({"keyframes": [{"image": "https://x/y.png"}]}), &dir)
                .is_err()
        );
        assert!(parse_mcp_keyframes(
            &json!({"keyframes": [{"image": "/etc/passwd", "timestamp_s": 2.0}]}),
            &dir
        )
        .is_err());
    }
}
