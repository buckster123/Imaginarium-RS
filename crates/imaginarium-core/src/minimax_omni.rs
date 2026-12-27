//! Self-hosted MiniMax H3 (`vLLM-Omni` `/v1/videos` multipart HTTP API) client.
//!
//! Works identically against:
//! - An `ApexRouter-RS` Vast.ai SSH tunnel (`http://127.0.0.1:8813` via `apexrouter studio up --recipe studio-h3-96gb`)
//! - A LAN GPU node or local workstation running `vllm serve MiniMaxAI/MiniMax-H3 --omni`
//!
//! Zero ComfyUI: streams `library:{job_id}` images, videos, and audio directly as
//! binary `multipart/form-data` `input_references` parts, auto-selecting `t2va`,
//! `fl2va`, or `ref2va` in `extra_params`.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use base64::Engine as _;
use chrono::Utc;
use reqwest::header::{HeaderMap, HeaderValue, AUTHORIZATION, USER_AGENT};
use reqwest::multipart::{Form, Part};
use reqwest::Client;
use serde_json::{json, Value};
use tokio::sync::RwLock;
use tracing::{debug, info, warn};

use crate::client::{
    ImageEditRequest, ImageGenerateRequest, VideoEditRequest, VideoExtendRequest,
    VideoGenerateRequest,
};
use crate::config::Config;
use crate::error::{Error, Result};
use crate::jobs::{self, JobStore};
use crate::library::Library;
use crate::models::{
    h3_dimensions_for, normalize_h3_prompt_tags, open_video_dimensions_for, snap_frame_count,
    validate_h3_prompt_tags, validate_video, ModelId, ProviderId, VideoValidation,
};
use crate::provider::MediaProvider;
use crate::types::{
    Asset, AssetId, AssetKind, AudioReference, ControlConditioning, H3AudioMode, H3LatentSeamEdit,
    H3OmniOptions, H3SamplerKind, JobId, JobMode, JobResult, JobStatus, MediaRef, TimelineGuide,
    UsageInfo, VideoLoraSpec, MAX_H3_REQUEST_LORAS, MAX_H3_TIMELINE_GUIDES,
};
use crate::video_forge::{
    build_h3_seam_noise_masks, floor_h3_frames, resolve_remote_vllm_lora_path, H3SeamMaskSpec,
};
use crate::visual_bridge;

const USER_AGENT_VALUE: &str = concat!("Imaginarium-RS/", env!("CARGO_PKG_VERSION"));
/// `vLLM-Omni` MiniMax H3 enforces `[2.0, 15.0]` seconds on every attached reference audio clip.
const VLLM_OMNI_MIN_AUDIO_S: f64 = 2.0;
const VLLM_OMNI_MAX_AUDIO_S: f64 = 15.05;
const VLLM_OMNI_PAD_TARGET_S: f64 = 2.5;

/// Short TTL for `/v1/models` auto-discovery so hot-swapping models on a single multi-model
/// GPU rig (`scripts/vast_open_video.sh switch <recipe>`) takes effect immediately without
/// restarting `imaginarium serve`.
const DISCOVERY_CACHE_TTL: Duration = Duration::from_secs(2);

#[derive(Clone)]
pub struct MinimaxOmniClient {
    provider_id: ProviderId,
    http: Client,
    base_url: String,
    api_key: Option<String>,
    model_name: String,
    discovered_model: Arc<RwLock<Option<(Instant, String)>>>,
    default_steps: u32,
    default_flow_shift: f32,
    default_audio_flow_shift: f32,
    omni_cfg: crate::config::MinimaxOmniConfig,
    loras_dir: std::path::PathBuf,
    auto_download: bool,
    poll_interval: Duration,
    poll_timeout: Duration,
}

impl MinimaxOmniClient {
    pub fn from_config(cfg: &Config) -> Result<Self> {
        let timeout_s = cfg.minimax_omni.timeout_s.max(60);
        let http = Client::builder()
            .user_agent(USER_AGENT_VALUE)
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(timeout_s))
            .build()?;
        Ok(Self {
            provider_id: ProviderId::MinimaxOmni,
            http,
            base_url: cfg.resolve_minimax_omni_url(),
            api_key: cfg.resolve_minimax_omni_token(),
            model_name: cfg.minimax_omni.model.clone(),
            discovered_model: Arc::new(RwLock::new(None)),
            default_steps: cfg.minimax_omni.default_steps.max(1),
            default_flow_shift: cfg.minimax_omni.default_flow_shift,
            default_audio_flow_shift: cfg.minimax_omni.default_audio_flow_shift,
            omni_cfg: cfg.minimax_omni.clone(),
            loras_dir: cfg.loras_dir(),
            auto_download: cfg.storage.auto_download,
            poll_interval: Duration::from_millis(cfg.poll.interval_ms.max(500)),
            poll_timeout: Duration::from_secs(timeout_s),
        })
    }

    /// Build a unified `vLLM-Omni` client for open video models (`wan22-*`, `wan-vace-14b`, `ltx-2.5`).
    pub fn from_vllm_omni_config(cfg: &Config) -> Result<Self> {
        let timeout_s = cfg.vllm_omni.timeout_s.max(60);
        let http = Client::builder()
            .user_agent(USER_AGENT_VALUE)
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(timeout_s))
            .build()?;
        Ok(Self {
            provider_id: ProviderId::VllmOmni,
            http,
            base_url: cfg.resolve_vllm_omni_url(),
            api_key: cfg.resolve_vllm_omni_token(),
            model_name: cfg.vllm_omni.model.clone().unwrap_or_default(),
            discovered_model: Arc::new(RwLock::new(None)),
            default_steps: 30,
            default_flow_shift: 5.0,
            default_audio_flow_shift: 3.0,
            omni_cfg: cfg.minimax_omni.clone(),
            loras_dir: cfg.loras_dir(),
            auto_download: cfg.storage.auto_download,
            poll_interval: Duration::from_millis(cfg.poll.interval_ms.max(500)),
            poll_timeout: Duration::from_secs(timeout_s),
        })
    }

    /// Resolve upstream model name for a specific `ModelId` (falls back to canonical HF repo ID).
    pub async fn resolve_model_name_for(&self, model: ModelId) -> Result<String> {
        if model == ModelId::MinimaxH3Omni {
            let resolved = self.resolve_model_name().await?;
            if !discovered_matches_requested_family(model, &resolved) {
                return Err(Error::invalid_mode(format!(
                    "vLLM-Omni server at {} currently has '{}' loaded, which is not a MiniMax-H3 model (requested '{}')",
                    self.base_url,
                    resolved,
                    model.as_str()
                )));
            }
            return Ok(resolved);
        }
        let trimmed = self.model_name.trim();
        if !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("auto") {
            return Ok(trimmed.to_string());
        }
        if let Ok(discovered) = self.resolve_model_name().await {
            if !discovered_matches_requested_family(model, &discovered) {
                return Err(Error::invalid_mode(format!(
                    "vLLM-Omni server at {} currently has '{}' loaded, which does not match requested model '{}' (refusing cross-family / cross-license substitution; switch the GPU server or select the loaded model)",
                    self.base_url,
                    discovered,
                    model.as_str()
                )));
            }
            return Ok(discovered);
        }
        Ok(model
            .default_upstream_repo()
            .unwrap_or_else(|| model.as_str())
            .to_string())
    }

    /// Resolve the active upstream model identifier. When `[minimax_omni] model`
    /// is `"auto"` or empty, queries `GET {base_url}/v1/models` with a short TTL cache
    /// so hot-swapping models on a single multi-model Vast.ai rig (`vast_open_video.sh switch`)
    /// never triggers a stale model-name mismatch.
    pub async fn resolve_model_name(&self) -> Result<String> {
        let trimmed = self.model_name.trim();
        if !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("auto") {
            return Ok(trimmed.to_string());
        }
        {
            let guard = self.discovered_model.read().await;
            if let Some((at, ref id)) = *guard {
                if at.elapsed() < DISCOVERY_CACHE_TTL {
                    return Ok(id.clone());
                }
            }
        }
        let url = format!("{}/v1/models", self.base_url.trim_end_matches('/'));
        let headers = self.auth_headers()?;
        let resp = self
            .http
            .get(&url)
            .headers(headers)
            .timeout(Duration::from_secs(10))
            .send()
            .await?;
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(Error::Upstream {
                status: status.as_u16(),
                body: format!(
                    "auto-discover vLLM-Omni model via GET {url} failed: {}",
                    body.trim()
                ),
            });
        }
        let doc: Value = serde_json::from_str(&body)
            .map_err(|e| Error::other(format!("parse /v1/models JSON from {url}: {e}")))?;
        let model_id = parse_first_model_id(&doc).ok_or_else(|| {
            Error::other(format!(
                "GET {url} returned no model entries in `data[0].id` (set [minimax_omni] model explicitly)"
            ))
        })?;
        info!(
            base_url = %self.base_url,
            model = %model_id,
            "auto-discovered self-hosted vLLM-Omni model from /v1/models"
        );
        let mut guard = self.discovered_model.write().await;
        *guard = Some((Instant::now(), model_id.clone()));
        Ok(model_id)
    }

    /// Validate and normalize `timeline_guides` for `vLLM-Omni 0.34+` MiniMax H3 beat-pinned or
    /// two-sided clip seam anchors (max 8 entries, `upload_index < 16`, sorted ascending by `frame_index`).
    pub fn validate_timeline_guides(guides: &[TimelineGuide]) -> Result<Vec<TimelineGuide>> {
        if guides.len() > MAX_H3_TIMELINE_GUIDES {
            return Err(Error::invalid_mode(format!(
                "vLLM-Omni H3 supports at most {MAX_H3_TIMELINE_GUIDES} timeline_guides entries (got {})",
                guides.len()
            )));
        }
        let mut normalized = Vec::with_capacity(guides.len());
        for g in guides {
            normalized.push(g.normalized()?);
        }
        normalized.sort_by_key(|g| {
            (
                g.frame_index,
                g.image.map(|s| s.upload_index),
                g.video.map(|s| s.upload_index),
                g.audio.map(|s| s.upload_index),
            )
        });
        Ok(normalized)
    }

    fn build_lora_wire_json(&self, loras: &[VideoLoraSpec]) -> Result<Option<String>> {
        if loras.is_empty() {
            return Ok(None);
        }
        if loras.len() > MAX_H3_REQUEST_LORAS {
            return Err(Error::invalid_mode(format!(
                "vLLM-Omni supports at most {MAX_H3_REQUEST_LORAS} request-time LoRAs (got {})",
                loras.len()
            )));
        }
        let mut arr = Vec::with_capacity(loras.len());
        for spec in loras {
            let name = spec.name.trim();
            if name.is_empty() {
                return Err(Error::invalid_mode("LoRA adapter name cannot be empty"));
            }
            if !spec.scale.is_finite() {
                return Err(Error::invalid_mode(format!(
                    "LoRA '{}' scale must be finite",
                    name
                )));
            }
            let local_path =
                resolve_remote_vllm_lora_path(&self.omni_cfg, &self.loras_dir, &spec.filename)?;
            arr.push(json!({
                "name": name,
                "local_path": local_path,
                "scale": spec.scale,
            }));
        }
        serde_json::to_string(&arr)
            .map(Some)
            .map_err(|e| Error::other(format!("serialize vLLM-Omni lora payload: {e}")))
    }

    fn resolve_continue_from_id(raw: &str, store: Option<&JobStore>) -> Result<String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(Error::invalid_mode("continue_from cannot be empty"));
        }
        let candidate = crate::library::parse_library_ref(trimmed)
            .map(|(id, _)| id)
            .unwrap_or_else(|| trimmed.to_string());
        if let Some(s) = store {
            if let Some(prior) = s.get(&JobId(candidate.clone()))? {
                if let Ok(m) = ModelId::parse(&prior.model) {
                    if !matches!(m.provider(), ProviderId::MinimaxOmni | ProviderId::VllmOmni) {
                        return Err(Error::invalid_mode(format!(
                            "continue_from job '{candidate}' was generated by provider '{}' ({}), not vLLM-Omni",
                            m.provider(),
                            prior.model
                        )));
                    }
                }
                return prior.upstream_request_id.ok_or_else(|| {
                    Error::invalid_mode(format!(
                        "continue_from job '{candidate}' has no recorded vLLM-Omni upstream_request_id"
                    ))
                });
            }
        }
        if crate::library::parse_library_ref(trimmed).is_some() {
            return Err(Error::invalid_mode(format!(
                "continue_from '{trimmed}' was not found in the local job store"
            )));
        }
        Ok(candidate)
    }

    async fn attach_seam_edit_parts(
        &self,
        mut form: Form,
        seam: &H3LatentSeamEdit,
        duration_s: u32,
        lock_all_audio: bool,
    ) -> Result<Form> {
        let src_vid = self
            .read_media_part(&seam.source_video, "source_video.mp4", "video/mp4")
            .await?;
        form = form.part("source_video", src_vid);

        if let Some(src_aud) = &seam.source_audio {
            let aud_part = self
                .read_audio_part_with_duration_guard(src_aud, "source_audio.wav")
                .await?;
            form = form.part("source_audio", aud_part);
        }

        let default_window = floor_h3_frames((duration_s as usize) * 24);
        let generated_masks = match (&seam.custom_video_noise_mask, &seam.custom_audio_noise_mask) {
            (Some(_), Some(_)) => None,
            _ => {
                let mut spec = seam.seam_mask_spec.clone().unwrap_or(H3SeamMaskSpec {
                    window_frames: default_window,
                    locked_prefix_frames: 5,
                    ramp_prefix_frames: 17,
                    locked_suffix_frames: 5,
                    ramp_suffix_frames: 17,
                    lock_all_audio,
                });
                if lock_all_audio {
                    spec.lock_all_audio = true;
                }
                Some(build_h3_seam_noise_masks(&spec)?)
            }
        };

        let vmask_json = match &seam.custom_video_noise_mask {
            Some(custom) => serde_json::to_vec(custom),
            None => serde_json::to_vec(
                &generated_masks
                    .as_ref()
                    .expect("generated seam masks")
                    .video_noise_mask,
            ),
        }
        .map_err(|e| Error::other(format!("serialize video_noise_mask.json: {e}")))?;

        let amask_json = match &seam.custom_audio_noise_mask {
            Some(custom) => serde_json::to_vec(custom),
            None => serde_json::to_vec(
                &generated_masks
                    .as_ref()
                    .expect("generated seam masks")
                    .audio_noise_mask,
            ),
        }
        .map_err(|e| Error::other(format!("serialize audio_noise_mask.json: {e}")))?;

        let v_part = Part::bytes(vmask_json)
            .file_name("video_noise_mask.json")
            .mime_str("application/json")
            .map_err(|e| Error::other(format!("video_noise_mask mime: {e}")))?;
        let a_part = Part::bytes(amask_json)
            .file_name("audio_noise_mask.json")
            .mime_str("application/json")
            .map_err(|e| Error::other(format!("audio_noise_mask mime: {e}")))?;

        form = form
            .part("video_noise_mask", v_part)
            .part("audio_noise_mask", a_part);
        Ok(form)
    }

    fn auth_headers(&self) -> Result<HeaderMap> {
        let mut h = HeaderMap::new();
        h.insert(USER_AGENT, HeaderValue::from_static(USER_AGENT_VALUE));
        if let Some(tok) = &self.api_key {
            let val = HeaderValue::from_str(&format!("Bearer {tok}")).map_err(|_| {
                Error::config(
                    "MINIMAX_OMNI_TOKEN contains characters that are illegal in an HTTP header",
                )
            })?;
            h.insert(AUTHORIZATION, val);
        }
        Ok(h)
    }

    /// Auto-select the `MiniMaxAI/MiniMax-H3` `extra_params.task` mode from attached inputs.
    ///
    /// Note (`vLLM-Omni 0.34+` `encoder_processing.py:611-616`): `extra_params.task = "fl2va"`
    /// asserts `"fl2va requires image conditions only"` and rejects video-only `seam_edit`
    /// (`source_video` + noise masks) or video-only `timeline_guides` with HTTP 400 when zero
    /// image conditions are present. Both `"t2va"` and `"fl2va"` execute on the `--task-type fl2va`
    /// DiT server partition, so return `"fl2va"` strictly when at least one image anchor/guide is attached.
    pub fn select_task(req: &VideoGenerateRequest) -> &'static str {
        if !req.reference_images.is_empty()
            || !req.reference_videos.is_empty()
            || !req.reference_audios.is_empty()
        {
            "ref2va"
        } else if req.image.is_some()
            || req.last_frame.is_some()
            || req.timeline_guides.iter().any(|g| g.image.is_some())
        {
            "fl2va"
        } else {
            "t2va"
        }
    }

    /// Returns `true` when an open-weight `Ref2VA` call attaches `<Audio N>` without a
    /// `<d>[Language] exact spoken line</d>` block.
    ///
    /// In self-hosted MiniMax H3 (`vLLM-Omni`), `<Audio N>` waveforms enter `H3-AudioVAE` directly
    /// and **never enter the `Qwen3-VL-32B` text encoder** — Qwen only sees `<Audio N>: ` plus the
    /// prompt text. Without `<d>[English] ...</d>` (and `retention_analysis:` specifying
    /// `fully_copy` vs `reference`), H3 improvises garbled pseudo-speech while lip-syncing to its
    /// own gibberish.
    pub fn ref2va_audio_missing_dialogue_tag(
        task: &str,
        audio_count: usize,
        normalized_prompt: &str,
    ) -> bool {
        task == "ref2va"
            && audio_count > 0
            && !normalized_prompt.to_ascii_lowercase().contains("<d>")
    }

    /// Format the official MiniMax H3 `base-en.txt` keyframe-alignment header line for
    /// `I2VA` (`has_first` only), `FL2VA` (`has_first && has_last`), or `L2VA` (`has_last` only).
    /// Returns `None` for pure `T2VA` (no pinned keyframes).
    pub fn format_h3_fl2va_header(
        has_first: bool,
        has_last: bool,
        duration_s: f64,
        final_shot: u32,
    ) -> Option<String> {
        let shot = final_shot.max(1);
        match (has_first, has_last) {
            (true, false) => Some(
                "For the target video, at 0.00 seconds into the target video, <Picture 1> (from [Shot 1]) is fully referenced."
                    .to_string(),
            ),
            (true, true) => Some(format!(
                "How the reference pictures align with the target video — Picture 1 (from Shot 1) aligns with the 0.00-second mark of the target video; Picture 2 (from Shot {shot}) aligns with the {duration_s:.2}-second mark of the target video."
            )),
            (false, true) => Some(format!(
                "How the reference pictures align with the target video — <Picture 1> (from [Shot {shot}]) aligns with the {duration_s:.2}-second mark of the target video."
            )),
            (false, false) => None,
        }
    }

    /// Inspect a normalized MiniMax H3 prompt against the official `MiniMax-AI/MiniMax-H3`
    /// `H3-Context-IR` specification (`base-en.txt` + `ref-en.txt`) and live Blackwell 96 GB
    /// production invariants, returning actionable, non-blocking diagnostic warnings.
    pub fn lint_h3_prompt(input: &H3PromptLintInput<'_>) -> Vec<&'static str> {
        let mut warnings = Vec::new();
        let lower = input.normalized_prompt.to_ascii_lowercase();

        if Self::ref2va_audio_missing_dialogue_tag(
            input.task,
            input.audio_count,
            input.normalized_prompt,
        ) {
            warnings.push(
                "Ref2VA prompt attaches <Audio N> without `<d>[English] exact spoken line</d>`: \
                 Qwen3-VL never hears <Audio N> waveforms, so omitting `<d>[Language] ...</d>` \
                 causes improvised gibberish speech",
            );
        } else if lower.contains("<d>")
            && !has_language_bracket_in_dialogue_tags(input.normalized_prompt)
        {
            warnings.push(
                "H3 `<d>` dialogue tag is missing its official language bracket prefix \
                 (use `<d>[English] exact words</d>` without extra quotes)",
            );
        }

        if input.task == "ref2va" && input.audio_count > 0 && !lower.contains("retention_analysis:")
        {
            warnings.push(
                "Ref2VA prompt with <Audio N> is missing `retention_analysis:` — declare \
                 `<Audio 1>: fully_copy` (1:1 verbatim reuse) or `<Audio 1>: reference` \
                 (voice timbre clone only) so H3 knows whether to copy or re-synthesize audio",
            );
        }

        if input.task == "ref2va" && input.video_count > 0 {
            if let Some(ret) = extract_h3_section(&lower, "retention_analysis:") {
                let video_lines: Vec<&str> =
                    ret.lines().filter(|l| l.contains("<video 1>")).collect();
                if video_lines.is_empty() {
                    warnings.push(
                        "Ref2VA prompt attaches <Video 1> without declaring \
                         `<Video 1>: attribute_transfer` in `retention_analysis:` — bind every \
                         attached motion/camera guide explicitly",
                    );
                } else if video_lines.iter().any(|l| l.contains("fully_preserved")) {
                    warnings.push(
                        "Ref2VA `retention_analysis:` marks `<Video 1>` as `fully_preserved`, \
                         which copies raw Blender/guide textures — use `<Video 1>: attribute_transfer` \
                         for camera and choreography guides",
                    );
                }
            } else {
                warnings.push(
                    "Ref2VA prompt with <Video N> is missing `retention_analysis:` — declare \
                     `<Video 1>: attribute_transfer` so Blender/motion guides transfer camera & \
                     motion without copying clay shading",
                );
            }
        }

        let summary_text = extract_h3_section(&lower, "summary:").unwrap_or(&lower);
        if summary_text.contains("keyframe completion")
            && !prompt_declares_picture_first_frame(&lower)
        {
            warnings.push(
                "H3 `summary:` declares `keyframe completion` without anchoring any `<Picture N>` \
                 as `first frame` — use `[reference generation + ...]` for studio-gray identity \
                 kits, or explicitly bind a scene-lit `<Picture N>` as `[Shot 1] first frame`",
            );
        }

        if input.duration_s >= 12.0 && input.image_count > 4 {
            warnings.push(
                "H3 Blackwell 96 GB VRAM pressure: duration >= 12s with > 4 reference images \
                 approaches the 93.5 GB peak attention ceiling — trim to the minimal effective \
                 kit (2–4 plates) or downscale any ref_video to half-res (768x336 / 672x384)",
            );
        }

        if !lower.contains("non_diegetic_music:") {
            warnings.push(
                "H3 prompt omits `non_diegetic_music:` — add `non_diegetic_music: N/A` to prevent \
                 H3 from inventing unwanted background music over dialogue or external scores",
            );
        }

        if input.task == "fl2va"
            && (input.has_image || input.has_last_frame)
            && !lower.contains("0.00 seconds")
            && !lower.contains("aligns with")
        {
            warnings.push(
                "FL2VA/I2VA prompt omits the official alignment header line (e.g. \
                 `For the target video, at 0.00 seconds into the target video, <Picture 1> (from [Shot 1]) is fully referenced.`)",
            );
        }

        if prompt_has_waist_up_footwear_conflict(&lower) {
            warnings.push(
                "Waist-up / booth framing prompt mentions footwear (boots/shoes) — split into \
                 WARDROBE_UPPER (mask, jacket, gloves, hair only) so H3 does not hallucinate \
                 boots onto the DJ booth or desk",
            );
        }

        warnings
    }

    /// Resolve effective denoising steps: distilled `FastH3` checkpoints (e.g.
    /// `FastVideo/FastH3-Omni-NVFP4-QAD`) are calibrated for 8 steps, so auto-tune when the
    /// caller left the default 40-step BF16 setting untouched.
    pub fn effective_steps(model_name: &str, configured_steps: u32) -> u32 {
        let clamped = configured_steps.max(1);
        if model_name.to_ascii_lowercase().contains("fasth3") && clamped == 40 {
            8
        } else {
            clamped
        }
    }

    /// Attach a reference audio file while guarding against vLLM-Omni's strict `[2.0, 15.0]s`
    /// duration check (`HTTP 400` otherwise):
    /// - `> 15.05s`: fail fast with an actionable slice hint before hitting the GPU.
    /// - `< 2.0s`: pad with trailing silence to `2.5s` (pure-Rust for PCM WAV, `ffmpeg` for other
    ///   containers) so short exclamations work seamlessly instead of crashing a batch.
    async fn read_audio_part_with_duration_guard(
        &self,
        media: &MediaRef,
        fallback_name: &str,
    ) -> Result<Part> {
        if let MediaRef::Path { path } = media {
            let p = Path::new(path);
            if let Some(duration_s) = probe_audio_duration_s(p) {
                if duration_s > VLLM_OMNI_MAX_AUDIO_S {
                    return Err(Error::invalid_mode(format!(
                        "reference audio '{}' is {:.2}s, exceeding vLLM-Omni's 15.0s maximum \
                         (slice into <= 14.5s segments with `imaginarium_slice_audio` first)",
                        p.display(),
                        duration_s
                    )));
                }
                if duration_s > 0.0 && duration_s < VLLM_OMNI_MIN_AUDIO_S {
                    let padded = pad_short_audio_to_wav(p, VLLM_OMNI_PAD_TARGET_S)?;
                    info!(
                        path = %p.display(),
                        orig_s = format_args!("{:.2}", duration_s),
                        padded_s = VLLM_OMNI_PAD_TARGET_S,
                        "auto-padded short reference audio with trailing silence for vLLM-Omni [2.0, 15.0]s requirement"
                    );
                    let stem = p
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("audio_padded");
                    return Part::bytes(padded)
                        .file_name(format!("{stem}_padded.wav"))
                        .mime_str("audio/wav")
                        .map_err(|e| Error::other(format!("invalid MIME audio/wav: {e}")));
                }
            }
        }
        self.read_media_part(media, fallback_name, "audio/wav")
            .await
    }

    async fn read_media_part(
        &self,
        media: &MediaRef,
        fallback_name: &str,
        fallback_mime: &str,
    ) -> Result<Part> {
        let (bytes, file_name, mime) = match media {
            MediaRef::Path { path } => {
                let p = Path::new(path);
                let data = std::fs::read(p)
                    .map_err(|e| Error::other(format!("read reference {}: {e}", p.display())))?;
                let name = p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(fallback_name)
                    .to_string();
                let mime = guess_mime(p, fallback_mime).to_string();
                (data, name, mime)
            }
            MediaRef::Url { url } if url.starts_with("data:") => {
                let (header, b64) = url
                    .split_once(',')
                    .ok_or_else(|| Error::invalid_mode("malformed data: URL"))?;
                let mime = header
                    .strip_prefix("data:")
                    .and_then(|s| s.split(';').next())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(fallback_mime)
                    .to_string();
                let data = base64::engine::general_purpose::STANDARD
                    .decode(b64)
                    .map_err(|e| Error::invalid_mode(format!("invalid base64 data URL: {e}")))?;
                (data, fallback_name.to_string(), mime)
            }
            MediaRef::Url { url } => {
                let (data, mime) = crate::library::fetch_safe_external_media_url(
                    url,
                    fallback_mime,
                    crate::library::IMPORT_MAX_BYTES,
                )
                .await?;
                (data, fallback_name.to_string(), mime)
            }
            MediaRef::FileId { file_id } => {
                return Err(Error::invalid_mode(format!(
                    "xAI file id ({file_id}) cannot be sent to vLLM-Omni; pass library:{{job_id}}, URL, or file path"
                )));
            }
        };
        Part::bytes(bytes)
            .file_name(file_name)
            .mime_str(&mime)
            .map_err(|e| Error::other(format!("invalid MIME {mime}: {e}")))
    }

    /// Prepare a `ControlConditioning` video via `visual_bridge` and return a multipart `Part`.
    async fn prepare_control_video_part(
        &self,
        ctrl: &ControlConditioning,
        target_w: u32,
        target_h: u32,
        max_dur_s: Option<f64>,
    ) -> Result<Part> {
        match &ctrl.control_reference {
            MediaRef::Path { path } => {
                let p = Path::new(path);
                let prep = visual_bridge::prepare_control_video(
                    p,
                    ctrl.control_type,
                    target_w,
                    target_h,
                    visual_bridge::OPEN_VIDEO_CONTROL_FPS,
                    max_dur_s,
                )?;
                let bytes = tokio::fs::read(&prep.path).await.map_err(|e| {
                    Error::other(format!(
                        "read prepared control pass {}: {e}",
                        prep.path.display()
                    ))
                })?;
                if prep.is_temp {
                    let _ = std::fs::remove_file(&prep.path);
                }
                Part::bytes(bytes)
                    .file_name(prep.filename)
                    .mime_str(&prep.mime_type)
                    .map_err(|e| Error::other(format!("control part mime: {e}")))
            }
            other => {
                self.read_media_part(
                    other,
                    &format!("control_{}.mp4", ctrl.control_type.as_str()),
                    "video/mp4",
                )
                .await
            }
        }
    }

    /// Attach Visual Forge Mk2 5-pass `ControlConditioning` multipart fields (`control_reference`,
    /// optional `source_reference`, optional `mask_reference`) for `vLLM-Omni` H3 ControlNet Union.
    async fn attach_control_parts(
        &self,
        mut form: Form,
        ctrl: &ControlConditioning,
        target_w: u32,
        target_h: u32,
        max_dur_s: Option<f64>,
    ) -> Result<Form> {
        // 1. Control pass (nearest-neighbor safe 60->24 fps prep for local files)
        let ctrl_part = self
            .prepare_control_video_part(ctrl, target_w, target_h, max_dur_s)
            .await?;
        form = form.part("control_reference", ctrl_part);

        // 2. Optional source video (e.g., beauty.mp4 for V2V restyle/inpaint)
        if let Some(src) = &ctrl.source_reference {
            let src_part = self
                .read_media_part(src, "source_reference.mp4", "video/mp4")
                .await?;
            form = form.part("source_reference", src_part);
        }

        // 3. Optional mask (auto-converts beauty_alpha.webm -> opaque binary luma mask MP4!)
        if let Some(mask) = &ctrl.mask_reference {
            let mask_part = match mask {
                MediaRef::Path { path } => {
                    let prep = visual_bridge::prepare_mask_reference(
                        Path::new(path),
                        target_w,
                        target_h,
                        visual_bridge::OPEN_VIDEO_CONTROL_FPS,
                        max_dur_s,
                    )?;
                    let bytes = tokio::fs::read(&prep.path).await.map_err(|e| {
                        Error::other(format!("read prepared mask {}: {e}", prep.path.display()))
                    })?;
                    if prep.is_temp {
                        let _ = std::fs::remove_file(&prep.path);
                    }
                    Part::bytes(bytes)
                        .file_name(prep.filename)
                        .mime_str(&prep.mime_type)
                        .map_err(|e| Error::other(format!("mask part mime: {e}")))?
                }
                other => {
                    self.read_media_part(other, "mask_reference.png", "image/png")
                        .await?
                }
            };
            form = form.part("mask_reference", mask_part);
        }
        Ok(form)
    }

    async fn build_open_video_multipart_form(
        &self,
        model: ModelId,
        req: &VideoGenerateRequest,
        prompt: &str,
    ) -> Result<Form> {
        let model_name = self.resolve_model_name_for(model).await?;
        let (width, height) = open_video_dimensions_for(
            model,
            req.resolution.as_deref(),
            req.aspect_ratio.as_deref(),
        );
        let mut extra = serde_json::Map::new();

        let mut form = Form::new()
            .text("model", model_name)
            .text("prompt", prompt.to_string())
            .text("width", width.to_string())
            .text("height", height.to_string())
            .text("fps", "24");

        match model {
            ModelId::Ltx25 => {
                let is_two_stage = req
                    .resolution
                    .as_deref()
                    .map(|r| r.eq_ignore_ascii_case("1080p"))
                    .unwrap_or(false);
                // Omit num_frames when duration is None so LTX-2.5 duration_head sizes dynamically;
                // snap to 8k+1 when explicitly requested.
                if let Some(d) = req.duration {
                    let nf = snap_frame_count(ModelId::Ltx25, d.clamp(2, 15) * 24 + 1);
                    form = form.text("num_frames", nf.to_string());
                }
                form = form
                    .text("num_inference_steps", "8")
                    .text("guidance_scale", "1.0");
                if is_two_stage {
                    extra.insert("two_stage".into(), json!(true));
                    extra.insert("stage2_steps".into(), json!(3));
                }
                if let Some(img) = &req.image {
                    let p = self
                        .read_media_part(img, "input_reference.png", "image/png")
                        .await?;
                    form = form.part("input_reference", p);
                }
            }
            ModelId::Wan22Ti2v5b
            | ModelId::Wan22T2vA14b
            | ModelId::Wan22I2vA14b
            | ModelId::WanVace14b => {
                let dur = req.duration.unwrap_or(5).clamp(2, 10);
                let nf = snap_frame_count(model, dur * 24 + 1);
                let is_480p = req
                    .resolution
                    .as_deref()
                    .map(|r| r.eq_ignore_ascii_case("480p"))
                    .unwrap_or(false);
                let flow_shift = if is_480p { 12.0 } else { 5.0 };
                form = form
                    .text("num_frames", nf.to_string())
                    .text("guidance_scale", "4.5")
                    .text("flow_shift", format!("{flow_shift:.1}"));
                if matches!(model, ModelId::Wan22T2vA14b | ModelId::Wan22I2vA14b) {
                    form = form.text("boundary_ratio", "0.875");
                }
                if let Some(ctrl) = &req.control {
                    // vLLM-Omni 0.34+ routes WanVACEPipeline V2V conditioning via `input_reference`
                    // (video/mp4) + `extra_params.vace_context_scale`.
                    extra.insert(
                        "vace_context_scale".into(),
                        json!(ctrl.control_context_scale.unwrap_or(1.0)),
                    );
                    let vace_part = self
                        .prepare_control_video_part(ctrl, width, height, Some(f64::from(dur)))
                        .await?;
                    form = form.part("input_reference", vace_part);
                } else {
                    if let Some(img) = &req.image {
                        let p = self
                            .read_media_part(img, "input_reference.png", "image/png")
                            .await?;
                        form = form.part("input_reference", p);
                    }
                    if let Some(last) = &req.last_frame {
                        let p = self
                            .read_media_part(last, "last_frame.png", "image/png")
                            .await?;
                        form = form.part("last_frame", p);
                    }
                    for (i, r) in req.reference_images.iter().enumerate() {
                        let p = self
                            .read_media_part(r, &format!("reference_{}.png", i + 1), "image/png")
                            .await?;
                        form = form.part("input_references", p);
                    }
                }
            }
            _ => {}
        }

        if let Some(h3_opts) = &req.h3_omni {
            if let Some(lora_json) = self.build_lora_wire_json(&h3_opts.loras)? {
                form = form.text("lora", lora_json);
            }
        }
        if let Some(seed) = req.seed {
            form = form.text("seed", seed.to_string());
        }
        if !extra.is_empty() {
            form = form.text("extra_params", Value::Object(extra).to_string());
        }
        Ok(form)
    }

    async fn build_multipart_form(
        &self,
        req: &VideoGenerateRequest,
        normalized_prompt: &str,
        task: &str,
        store: Option<&JobStore>,
    ) -> Result<Form> {
        let model_name = self.resolve_model_name().await?;
        let duration = req.duration.unwrap_or(8).clamp(4, 15);
        let (width, height) =
            h3_dimensions_for(req.resolution.as_deref(), req.aspect_ratio.as_deref());
        let default_h3_opts = H3OmniOptions::default();
        let h3_opts = req.h3_omni.as_ref().unwrap_or(&default_h3_opts);

        let preset_shifts = h3_opts.sigma_preset.map(|p| p.shifts());
        let flow_shift = h3_opts
            .flow_shift
            .or_else(|| preset_shifts.map(|(sv, _)| sv))
            .unwrap_or(self.default_flow_shift);
        let audio_flow_shift = h3_opts
            .audio_flow_shift
            .or_else(|| preset_shifts.map(|(_, sa)| sa))
            .unwrap_or(self.default_audio_flow_shift);

        let mut extra_params = json!({
            "task": task,
            "duration": f64::from(duration),
            "audio_flow_shift": audio_flow_shift,
        });

        if let Some(cont_raw) = &h3_opts.continue_from {
            let resolved_id = Self::resolve_continue_from_id(cont_raw, store)?;
            let overlap = floor_h3_frames(h3_opts.continue_overlap_frames.unwrap_or(22) as usize);
            extra_params["continue_from"] = json!(resolved_id);
            extra_params["continue_overlap_frames"] = json!(overlap);
        }
        if let Some(audio_mode) = h3_opts.audio_mode {
            if audio_mode != H3AudioMode::Auto {
                extra_params["audio_mode"] = json!(audio_mode.as_str());
            }
        }
        let mut require_lossless_quality = false;
        if let Some(sampler) = h3_opts.sampler {
            extra_params["sampler"] = json!(sampler.as_str());
            if sampler == H3SamplerKind::Heun {
                require_lossless_quality = true;
            }
        }

        let h3_ctrl_type: Option<&'static str> = req.control.as_ref().map(|ctrl| {
            // vLLM-Omni 0.34 H3 ControlNet modes: canny | depth | hed | mlsd | pose | inpaint
            match ctrl.control_type {
                crate::types::ControlType::Edges => "hed",
                crate::types::ControlType::Canny => "canny",
                crate::types::ControlType::Depth => "depth",
                crate::types::ControlType::Pose => "pose",
                crate::types::ControlType::Inpaint => "inpaint",
                crate::types::ControlType::Flow => "hed",
            }
        });
        if let (Some(ctrl), Some(wire_type)) = (&req.control, h3_ctrl_type) {
            extra_params[wire_type] = json!({
                "control_context_scale": ctrl.control_context_scale.unwrap_or(1.0),
            });
        }

        let lora_wire_json = self.build_lora_wire_json(&h3_opts.loras)?;

        let validated_guides = if !req.timeline_guides.is_empty() {
            if model_name.to_ascii_lowercase().contains("fasth3") {
                return Err(Error::invalid_mode(
                    "vLLM-Omni H3 timeline_guides require Base MiniMax-H3 (quality=lossless) and are rejected by FastH3 distilled checkpoints",
                ));
            }
            if lora_wire_json.is_some() {
                return Err(Error::invalid_mode(
                    "vLLM-Omni H3 timeline_guides cannot be combined with request-time LoRAs in vLLM-Omni 0.34",
                ));
            }
            require_lossless_quality = true;
            Some(Self::validate_timeline_guides(&req.timeline_guides)?)
        } else {
            None
        };

        let steps = match h3_opts.num_inference_steps {
            Some(explicit_steps) => explicit_steps.clamp(1, 100),
            None => Self::effective_steps(&model_name, self.default_steps),
        };
        if h3_opts.num_inference_steps.is_none() && steps != self.default_steps {
            debug!(
                model = %model_name,
                configured_steps = self.default_steps,
                effective_steps = steps,
                "auto-tuned FastH3 denoising steps from BF16 default"
            );
        }

        let mut form = Form::new()
            .text("model", model_name)
            .text("prompt", normalized_prompt.to_string())
            .text("width", width.to_string())
            .text("height", height.to_string())
            .text("fps", "24")
            .text("num_inference_steps", steps.to_string())
            .text("flow_shift", format!("{flow_shift:.2}"))
            .text("extra_params", extra_params.to_string());

        if let Some(lora_json) = lora_wire_json {
            form = form.text("lora", lora_json);
        }

        if let Some(guides) = validated_guides {
            let wire_guides: Vec<Value> = guides
                .iter()
                .map(TimelineGuide::to_vllm_omni_wire_json)
                .collect::<Result<Vec<_>>>()?;

            // Determine guide_files upload source: explicit `h3_omni.guide_files`, or legacy fallback to `reference_images` when all guides are image-only.
            let guide_sources: &[MediaRef] = if !h3_opts.guide_files.is_empty() {
                &h3_opts.guide_files
            } else if guides.iter().all(TimelineGuide::is_image_only)
                && !req.reference_images.is_empty()
            {
                &req.reference_images
            } else {
                return Err(Error::invalid_mode(
                    "timeline_guides require attached h3_omni.guide_files uploads (or reference_images for image-only guides)",
                ));
            };

            let max_idx = guides
                .iter()
                .filter_map(TimelineGuide::max_upload_index)
                .max()
                .unwrap_or(0) as usize;
            if max_idx >= guide_sources.len() {
                return Err(Error::invalid_mode(format!(
                    "timeline_guides reference upload_index {max_idx}, but only {} guide_files were attached",
                    guide_sources.len()
                )));
            }

            form = form.text("timeline_guides", serde_json::to_string(&wire_guides)?);
            for (g_i, g_ref) in guide_sources.iter().enumerate() {
                let part = self
                    .read_media_part(
                        g_ref,
                        &format!("guide_file_{g_i}.bin"),
                        "application/octet-stream",
                    )
                    .await?;
                form = form.part("guide_files", part);
            }
        }

        if require_lossless_quality {
            form = form.text("quality", "lossless");
        }

        if let Some(seed) = req.seed {
            form = form.text("seed", seed.to_string());
        }

        if let Some(seam) = &h3_opts.seam_edit {
            let lock_audio = h3_opts.audio_mode == Some(H3AudioMode::LockSource);
            form = self
                .attach_seam_edit_parts(form, seam, duration, lock_audio)
                .await?;
        }

        if let (Some(ctrl), Some(wire_type)) = (&req.control, h3_ctrl_type) {
            form = form.text("control_type", wire_type);
            form = self
                .attach_control_parts(form, ctrl, width, height, Some(f64::from(duration)))
                .await?;
        }

        // Attach binary references in canonical <Picture N>, <Video N>, <Audio N> order.
        let mut idx = 1usize;
        if let Some(img) = &req.image {
            let part = self
                .read_media_part(img, &format!("picture_{idx}.png"), "image/png")
                .await?;
            form = form.part("input_references", part);
            idx += 1;
        }
        if task == "fl2va" {
            if let Some(last) = &req.last_frame {
                let part = self
                    .read_media_part(last, &format!("picture_{idx}.png"), "image/png")
                    .await?;
                form = form.part("input_references", part);
            }
        } else {
            for r in &req.reference_images {
                let part = self
                    .read_media_part(r, &format!("picture_{idx}.png"), "image/png")
                    .await?;
                form = form.part("input_references", part);
                idx += 1;
            }
            if let Some(last) = &req.last_frame {
                let part = self
                    .read_media_part(last, &format!("picture_{idx}.png"), "image/png")
                    .await?;
                form = form.part("input_references", part);
            }
            for (v_i, v) in req.reference_videos.iter().enumerate() {
                let part = self
                    .read_media_part(v, &format!("video_{}.mp4", v_i + 1), "video/mp4")
                    .await?;
                form = form.part("input_references", part);
            }
            for (a_i, a) in req.reference_audios.iter().enumerate() {
                let m = a.as_media().ok_or_else(|| {
                    Error::invalid_mode(
                        "MiniMax H3 vLLM-Omni requires audio clip refs, not xAI preset voice IDs",
                    )
                })?;
                let part = self
                    .read_audio_part_with_duration_guard(m, &format!("audio_{}.wav", a_i + 1))
                    .await?;
                form = form.part("input_references", part);
            }
        }
        Ok(form)
    }

    fn fail_job_err(
        &self,
        mut job: JobResult,
        store: Option<&JobStore>,
        err: Error,
    ) -> Result<JobResult> {
        job.ok = false;
        job.status = JobStatus::Failed;
        job.error = Some(err.to_string());
        job.error_type = Some("minimax_omni_error".into());
        job.completed_at = Some(Utc::now());
        if let Some(s) = store {
            let _ = s.upsert_result(&job);
        }
        Err(err)
    }

    async fn poll_once_inner(
        &self,
        mut job: JobResult,
        library: &Library,
        store: Option<&JobStore>,
    ) -> Result<JobResult> {
        let video_id = job
            .upstream_request_id
            .clone()
            .ok_or_else(|| Error::other("minimax_omni job missing upstream_request_id"))?;
        let headers = self.auth_headers()?;
        let status_url = format!("{}/v1/videos/{}", self.base_url, video_id);
        let resp = self
            .http
            .get(&status_url)
            .headers(headers.clone())
            .send()
            .await?;
        let code = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !code.is_success() {
            return Err(Error::Upstream {
                status: code.as_u16(),
                body: format!("vLLM-Omni status poll failed: {text}"),
            });
        }
        let body: Value = serde_json::from_str(&text)
            .map_err(|e| Error::other(format!("vLLM-Omni status JSON: {e}")))?;
        let state = body
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("processing")
            .to_ascii_lowercase();

        match state.as_str() {
            "queued" | "pending" => {
                job.status = JobStatus::Pending;
                if let Some(s) = store {
                    s.upsert_result(&job)?;
                }
                Ok(job)
            }
            "processing" | "in_progress" | "running" => {
                job.status = JobStatus::Running;
                if let Some(s) = store {
                    s.upsert_result(&job)?;
                }
                Ok(job)
            }
            "failed" | "error" | "cancelled" => {
                let msg = body
                    .get("error")
                    .and_then(|e| {
                        e.as_str().map(str::to_string).or_else(|| {
                            e.get("message").and_then(Value::as_str).map(str::to_string)
                        })
                    })
                    .unwrap_or_else(|| "vLLM-Omni video generation failed".into());
                job.ok = false;
                job.status = JobStatus::Failed;
                job.error = Some(msg);
                job.error_type = Some("upstream_error".into());
                job.completed_at = Some(Utc::now());
                if let Some(s) = store {
                    s.upsert_result(&job)?;
                }
                Ok(job)
            }
            "completed" | "succeeded" | "done" => {
                let content_endpoint = format!("{}/v1/videos/{}/content", self.base_url, video_id);
                let mut local_path: Option<String> = None;
                let mut content_url: Option<String> = None;
                let mut dl_err: Option<String> = None;
                if self.auto_download {
                    let dl_res: Result<(std::path::PathBuf, String)> = async {
                        let dl = self
                            .http
                            .get(&content_endpoint)
                            .headers(headers)
                            .send()
                            .await?;
                        if !dl.status().is_success() {
                            return Err(Error::Upstream {
                                status: dl.status().as_u16(),
                                body: "failed to download vLLM-Omni video content".into(),
                            });
                        }
                        let bytes = dl.bytes().await?;
                        if bytes.is_empty() {
                            return Err(Error::other(
                                "vLLM-Omni /content returned an empty 0-byte video",
                            ));
                        }
                        let dir = library.ensure_job_dir(&job.job_id)?;
                        let out_path = dir.join("00.mp4");
                        std::fs::write(&out_path, &bytes)?;
                        let _ =
                            crate::craft_video::generate_thumb(&out_path, &dir.join("thumb.jpg"));
                        if let Some(p) = &job.prompt {
                            let _ = library.write_prompt(&dir, p);
                        }
                        let _ = library.write_meta(
                            &dir,
                            &json!({
                                "provider": "minimax_omni",
                                "model": job.model,
                                "endpoint": self.base_url,
                                "upstream_video_id": video_id,
                                "status_payload": body,
                            }),
                        );
                        Ok((out_path, Library::content_url(&job.job_id, 0)))
                    }
                    .await;
                    match dl_res {
                        Ok((out_path, cu)) => {
                            local_path = Some(out_path.display().to_string());
                            content_url = Some(cu);
                        }
                        Err(e) => {
                            warn!(
                                job_id = %job.job_id,
                                video_id = %video_id,
                                error = %e,
                                "vLLM-Omni auto_download failed; preserving content endpoint"
                            );
                            dl_err = Some(format!(
                                "auto_download failed; asset kept as upstream url only: {e}"
                            ));
                        }
                    }
                }

                if let Some(err_msg) = dl_err {
                    job.ok = false;
                    job.error = Some(err_msg);
                    job.error_type = Some("download".into());
                } else {
                    job.ok = true;
                    job.error = None;
                    job.error_type = None;
                }
                job.status = JobStatus::Done;
                job.completed_at = Some(Utc::now());
                job.assets = vec![Asset {
                    id: AssetId::new(),
                    kind: AssetKind::Video,
                    local_path,
                    content_url,
                    upstream_url: Some(content_endpoint),
                    file_id: None,
                    public_url: None,
                    mime_type: Some("video/mp4".into()),
                }];
                if let Some(s) = store {
                    s.upsert_result(&job)?;
                }
                info!(job_id = %job.job_id, video_id = %video_id, "vLLM-Omni MiniMax H3 video completed");
                Ok(job)
            }
            other => {
                debug!(
                    state = other,
                    "unknown vLLM-Omni status; treating as running"
                );
                job.status = JobStatus::Running;
                if let Some(s) = store {
                    s.upsert_result(&job)?;
                }
                Ok(job)
            }
        }
    }

    async fn wait_inner(
        &self,
        mut job: JobResult,
        library: &Library,
        store: Option<&JobStore>,
    ) -> Result<JobResult> {
        let deadline = tokio::time::Instant::now() + self.poll_timeout;
        let mut transient_failures = 0u32;
        loop {
            match self.poll_once_inner(job.clone(), library, store).await {
                Ok(next) => {
                    transient_failures = 0;
                    job = next;
                }
                Err(e) if e.is_transient_poll() && transient_failures < 3 => {
                    transient_failures += 1;
                    warn!(
                        job_id = %job.job_id,
                        attempt = transient_failures,
                        error = %e,
                        "transient vLLM-Omni status poll error; retrying"
                    );
                    tokio::time::sleep(self.poll_interval).await;
                    continue;
                }
                Err(e) => return Err(e),
            }
            if matches!(
                job.status,
                JobStatus::Done | JobStatus::Failed | JobStatus::Expired | JobStatus::Cancelled
            ) {
                return Ok(job);
            }
            if tokio::time::Instant::now() >= deadline {
                job.ok = false;
                job.status = JobStatus::Running;
                job.error = Some(format!(
                    "poll timeout after {}s; job may still be running — re-poll with job_wait / job_status",
                    self.poll_timeout.as_secs()
                ));
                job.error_type = Some("timeout".into());
                job.completed_at = None;
                if let Some(s) = store {
                    s.upsert_result(&job)?;
                }
                return Ok(job);
            }
            tokio::time::sleep(self.poll_interval).await;
        }
    }
}

#[async_trait]
impl MediaProvider for MinimaxOmniClient {
    fn id(&self) -> ProviderId {
        self.provider_id
    }

    async fn image_generate(
        &self,
        _req: ImageGenerateRequest,
        _library: &Library,
        _store: Option<&JobStore>,
    ) -> Result<JobResult> {
        Err(Error::invalid_mode(
            "minimax_omni provider supports MiniMax H3 video models only",
        ))
    }

    async fn image_edit(
        &self,
        _req: ImageEditRequest,
        _library: &Library,
        _store: Option<&JobStore>,
    ) -> Result<JobResult> {
        Err(Error::invalid_mode(
            "minimax_omni provider supports MiniMax H3 video models only",
        ))
    }

    async fn video_generate(
        &self,
        req: VideoGenerateRequest,
        library: &Library,
        store: Option<&JobStore>,
        wait: bool,
    ) -> Result<JobResult> {
        let model = req.model.unwrap_or(ModelId::MinimaxH3Omni);
        let keyframe_timestamps: Vec<f64> = req.keyframes.iter().map(|k| k.timestamp_s).collect();
        let has_voice_id_audio = req
            .reference_audios
            .iter()
            .any(|a| matches!(a, AudioReference::VoiceId(_)));
        let has_media_audio = req
            .reference_audios
            .iter()
            .any(|a| matches!(a, AudioReference::Media(_)));
        validate_video(&VideoValidation {
            model,
            has_image: req.image.is_some(),
            has_last_frame: req.last_frame.is_some(),
            keyframe_timestamps: &keyframe_timestamps,
            reference_count: req.reference_images.len(),
            reference_video_count: req.reference_videos.len(),
            audio_count: req.reference_audios.len(),
            has_voice_id_audio,
            has_media_audio,
            aspect_ratio: req.aspect_ratio.as_deref(),
            resolution: req.resolution.as_deref(),
            duration: req.duration,
        })?;

        let raw_prompt = req.prompt.as_deref().unwrap_or("").trim();
        let is_h3 = model == ModelId::MinimaxH3Omni;
        if let Some(ctrl) = &req.control {
            if !model.supports_control_bridge() {
                return Err(Error::invalid_mode(format!(
                    "{} does not support ControlConditioning ({}); use wan-vace-14b (Apache 2.0) or minimax-h3-omni (ControlNet Union)",
                    model.as_str(),
                    ctrl.control_type.as_str()
                )));
            }
        }
        let has_seam_or_guides = req
            .h3_omni
            .as_ref()
            .is_some_and(|o| o.seam_edit.is_some() || !o.guide_files.is_empty());
        if raw_prompt.is_empty()
            && req.image.is_none()
            && req.last_frame.is_none()
            && req.control.is_none()
            && !has_seam_or_guides
        {
            return Err(Error::invalid_mode(format!(
                "{} requires a non-empty prompt unless first/last frames, control_reference, guide_files, or seam_edit are provided",
                model.as_str()
            )));
        }

        let (normalized_prompt, task) = if is_h3 {
            let norm = normalize_h3_prompt_tags(raw_prompt);
            let img_count = req.reference_images.len()
                + usize::from(req.image.is_some())
                + usize::from(req.last_frame.is_some());
            validate_h3_prompt_tags(
                &norm,
                img_count,
                req.reference_videos.len(),
                req.reference_audios.len(),
            )?;
            let task = Self::select_task(&req);
            let duration_s = f64::from(req.duration.unwrap_or(8).clamp(4, 15));
            for hint in Self::lint_h3_prompt(&H3PromptLintInput {
                task,
                has_image: req.image.is_some(),
                has_last_frame: req.last_frame.is_some(),
                image_count: img_count,
                video_count: req.reference_videos.len(),
                audio_count: req.reference_audios.len(),
                duration_s,
                normalized_prompt: &norm,
            }) {
                warn!(
                    model = %self.model_name,
                    task = task,
                    image_refs = img_count,
                    video_refs = req.reference_videos.len(),
                    audio_refs = req.reference_audios.len(),
                    duration_s = duration_s,
                    "{hint}"
                );
            }
            (norm, task)
        } else {
            (raw_prompt.to_string(), "open_video")
        };

        let mut job = jobs::pending_job(
            JobMode::VideoGenerate,
            model.as_str(),
            Some(normalized_prompt.clone()),
        );
        job.usage = Some(UsageInfo {
            estimated_usd: Some(0.0),
            upstream_ticks: None,
        });
        job.status = JobStatus::Running;
        if let Some(s) = store {
            s.upsert_result(&job)?;
        }

        let form = match if is_h3 {
            self.build_multipart_form(&req, &normalized_prompt, task, store)
                .await
        } else {
            self.build_open_video_multipart_form(model, &req, &normalized_prompt)
                .await
        } {
            Ok(f) => f,
            Err(e) => return self.fail_job_err(job, store, e),
        };
        let headers = match self.auth_headers() {
            Ok(h) => h,
            Err(e) => return self.fail_job_err(job, store, e),
        };
        let submit_url = format!("{}/v1/videos", self.base_url);
        let resp = match self
            .http
            .post(&submit_url)
            .headers(headers)
            .multipart(form)
            .send()
            .await
        {
            Ok(r) => r,
            Err(e) => {
                return self.fail_job_err(
                    job,
                    store,
                    Error::other(format!(
                        "could not reach MiniMax H3 vLLM-Omni at {} ({e}) — start it via `apexrouter studio up --recipe studio-h3-96gb` or set IMAGINARIUM_MINIMAX_OMNI_URL",
                        self.base_url
                    )),
                )
            }
        };
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return self.fail_job_err(
                job,
                store,
                Error::Upstream {
                    status: status.as_u16(),
                    body: format!("vLLM-Omni /v1/videos submit failed: {text}"),
                },
            );
        }
        let body: Value = match serde_json::from_str(&text) {
            Ok(v) => v,
            Err(e) => {
                return self.fail_job_err(
                    job,
                    store,
                    Error::other(format!("vLLM-Omni submit JSON parse: {e}")),
                )
            }
        };
        let Some(video_id) = body.get("id").and_then(Value::as_str) else {
            return self.fail_job_err(
                job,
                store,
                Error::other(format!("vLLM-Omni submit response missing id: {text}")),
            );
        };
        job.upstream_request_id = Some(video_id.to_string());
        if let Some(s) = store {
            s.upsert_result(&job)?;
        }

        if wait {
            self.wait_inner(job, library, store).await
        } else {
            Ok(job)
        }
    }

    async fn video_edit(
        &self,
        req: VideoEditRequest,
        library: &Library,
        store: Option<&JobStore>,
        wait: bool,
    ) -> Result<JobResult> {
        let model = req.model.unwrap_or(ModelId::WanVace14b);
        if model != ModelId::WanVace14b {
            return Err(Error::invalid_mode(format!(
                "video_edit is supported on wan-vace-14b (Apache 2.0 VACE) on vLLM-Omni, not {} (pass reference_videos / control on video_generate)",
                model.as_str()
            )));
        }
        let ctrl = match req.control {
            Some(mut c) => {
                if c.source_reference.is_none() {
                    c.source_reference = Some(req.video.clone());
                }
                c
            }
            None => ControlConditioning {
                control_type: crate::types::ControlType::Edges,
                control_reference: req.video.clone(),
                source_reference: Some(req.video.clone()),
                mask_reference: None,
                control_context_scale: Some(1.0),
            },
        };
        let gen_req = VideoGenerateRequest {
            prompt: Some(req.prompt),
            model: Some(ModelId::WanVace14b),
            explicit_model: true,
            image: None,
            last_frame: None,
            keyframes: Vec::new(),
            reference_images: Vec::new(),
            reference_videos: Vec::new(),
            reference_audios: Vec::new(),
            duration: Some(5),
            aspect_ratio: Some("16:9".into()),
            resolution: Some("720p".into()),
            seed: None,
            enable_transcription: None,
            control: Some(ctrl),
            timeline_guides: Vec::new(),
            h3_omni: None,
        };
        self.video_generate(gen_req, library, store, wait).await
    }

    async fn video_extend(
        &self,
        _req: VideoExtendRequest,
        _library: &Library,
        _store: Option<&JobStore>,
        _wait: bool,
    ) -> Result<JobResult> {
        Err(Error::invalid_mode(
            "video_extend is not supported on minimax-h3-omni (extract tail frame and chain via image=)",
        ))
    }

    async fn video_status_once(
        &self,
        job_id: &JobId,
        library: &Library,
        store: &JobStore,
    ) -> Result<JobResult> {
        let job = store
            .get(job_id)?
            .ok_or_else(|| Error::JobNotFound(job_id.to_string()))?;
        if matches!(
            job.status,
            JobStatus::Done | JobStatus::Failed | JobStatus::Expired | JobStatus::Cancelled
        ) {
            return Ok(job);
        }
        self.poll_once_inner(job, library, Some(store)).await
    }

    async fn video_wait(
        &self,
        job_id: &JobId,
        library: &Library,
        store: &JobStore,
    ) -> Result<JobResult> {
        let job = store
            .get(job_id)?
            .ok_or_else(|| Error::JobNotFound(job_id.to_string()))?;
        if matches!(
            job.status,
            JobStatus::Done | JobStatus::Failed | JobStatus::Expired | JobStatus::Cancelled
        ) {
            return Ok(job);
        }
        self.wait_inner(job, library, Some(store)).await
    }
}

/// True if an auto-discovered `/v1/models` identifier belongs to the requested open-video model family.
pub(crate) fn discovered_matches_requested_family(model: ModelId, discovered: &str) -> bool {
    let d = discovered.to_ascii_lowercase();
    match model {
        ModelId::MinimaxH3Omni => d.contains("minimax") || d.contains("h3"),
        ModelId::Ltx25 => d.contains("ltx"),
        ModelId::WanVace14b => d.contains("vace"),
        ModelId::Wan22Ti2v5b => d.contains("wan") && (d.contains("ti2v") || d.contains("5b")),
        ModelId::Wan22T2vA14b => d.contains("wan") && d.contains("t2v"),
        ModelId::Wan22I2vA14b => d.contains("wan") && d.contains("i2v"),
        _ => true,
    }
}

/// Fast pure-Rust RIFF/WAVE metadata (PCM format, byte rate, block align, and `data` chunk span).
struct WavHeaderInfo {
    audio_format: u16,
    byte_rate: u32,
    block_align: u16,
    data_offset: usize,
    data_len: usize,
}

fn parse_wav_header(bytes: &[u8]) -> Option<WavHeaderInfo> {
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return None;
    }
    let mut pos = 12usize;
    let mut audio_format = 0u16;
    let mut byte_rate = 0u32;
    let mut block_align = 0u16;
    let mut got_fmt = false;

    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let size = u32::from_le_bytes(bytes[pos + 4..pos + 8].try_into().ok()?) as usize;
        let payload_start = pos + 8;
        let payload_end = payload_start.saturating_add(size).min(bytes.len());
        if id == b"fmt " && payload_end - payload_start >= 16 {
            audio_format =
                u16::from_le_bytes(bytes[payload_start..payload_start + 2].try_into().ok()?);
            byte_rate = u32::from_le_bytes(
                bytes[payload_start + 8..payload_start + 12]
                    .try_into()
                    .ok()?,
            );
            block_align = u16::from_le_bytes(
                bytes[payload_start + 12..payload_start + 14]
                    .try_into()
                    .ok()?,
            );
            got_fmt = byte_rate > 0;
        } else if id == b"data" && got_fmt {
            return Some(WavHeaderInfo {
                audio_format,
                byte_rate,
                block_align,
                data_offset: payload_start,
                data_len: payload_end - payload_start,
            });
        }
        // Chunks in RIFF are word-aligned (padded by 1 byte when odd size).
        pos = payload_start.saturating_add(size + (size & 1));
    }
    None
}

fn probe_audio_duration_s(path: &Path) -> Option<f64> {
    if let Ok(bytes) = std::fs::read(path) {
        if let Some(info) = parse_wav_header(&bytes) {
            return Some(info.data_len as f64 / f64::from(info.byte_rate));
        }
    }
    crate::craft_video::probe_media(path)
        .ok()
        .map(|p| p.duration_s)
        .filter(|&d| d > 0.0)
}

/// Pure-Rust trailing-silence padder for uncompressed PCM WAV (`audio_format == 1`).
fn try_pad_pcm_wav_in_memory(bytes: &[u8], target_s: f64) -> Option<Vec<u8>> {
    let info = parse_wav_header(bytes)?;
    if info.audio_format != 1 || info.block_align == 0 {
        return None;
    }
    let align = usize::from(info.block_align);
    let raw_target = (target_s * f64::from(info.byte_rate)).ceil() as usize;
    let target_data_len = raw_target.div_ceil(align) * align;
    if target_data_len <= info.data_len {
        return Some(bytes.to_vec());
    }
    let extra_zeros = target_data_len - info.data_len;
    let data_end = info.data_offset + info.data_len;
    // Rewrite only up to data_end (dropping trailing non-audio metadata chunks cleanly) and pad zeros.
    let mut out = Vec::with_capacity(data_end + extra_zeros);
    out.extend_from_slice(&bytes[..data_end]);
    out.resize(data_end + extra_zeros, 0u8);
    let new_data_u32 = u32::try_from(target_data_len).ok()?;
    let new_riff_u32 = u32::try_from(out.len().checked_sub(8)?).ok()?;
    out[4..8].copy_from_slice(&new_riff_u32.to_le_bytes());
    out[info.data_offset - 4..info.data_offset].copy_from_slice(&new_data_u32.to_le_bytes());
    Some(out)
}

fn pad_short_audio_to_wav(src: &Path, target_s: f64) -> Result<Vec<u8>> {
    if let Ok(raw) = std::fs::read(src) {
        if let Some(padded) = try_pad_pcm_wav_in_memory(&raw, target_s) {
            return Ok(padded);
        }
    }
    let unique = format!(
        "imaginarium_h3_pad_{}_{}.wav",
        std::process::id(),
        AssetId::new()
    );
    let tmp_out = std::env::temp_dir().join(unique);
    let filter = format!("apad=whole_dur={target_s:.3}");
    let args = vec![
        std::ffi::OsString::from("-nostdin"),
        std::ffi::OsString::from("-v"),
        std::ffi::OsString::from("error"),
        std::ffi::OsString::from("-y"),
        std::ffi::OsString::from("-i"),
        src.as_os_str().to_os_string(),
        std::ffi::OsString::from("-af"),
        std::ffi::OsString::from(&filter),
        std::ffi::OsString::from("-ar"),
        std::ffi::OsString::from("24000"),
        std::ffi::OsString::from("-ac"),
        std::ffi::OsString::from("1"),
        std::ffi::OsString::from("-c:a"),
        std::ffi::OsString::from("pcm_s16le"),
        tmp_out.as_os_str().to_os_string(),
    ];
    let output = crate::subprocess::run_ffmpeg_bounded(
        args,
        Duration::from_secs(60),
        crate::subprocess::DEFAULT_MAX_STDOUT_BYTES,
    )
    .map_err(|e| {
        Error::invalid_mode(format!(
            "reference audio '{}' is shorter than {VLLM_OMNI_MIN_AUDIO_S:.1}s (vLLM-Omni minimum) \
             and failed to run ffmpeg for auto-padding: {e}",
            src.display()
        ))
    })?;
    if !output.status.success() {
        let _ = std::fs::remove_file(&tmp_out);
        let err = String::from_utf8_lossy(&output.stderr);
        return Err(Error::invalid_mode(format!(
            "reference audio '{}' is shorter than {VLLM_OMNI_MIN_AUDIO_S:.1}s (vLLM-Omni minimum) \
             and ffmpeg auto-padding failed: {}",
            src.display(),
            err.chars().take(240).collect::<String>()
        )));
    }
    let bytes = std::fs::read(&tmp_out).map_err(|e| {
        let _ = std::fs::remove_file(&tmp_out);
        Error::other(format!("read auto-padded audio {}: {e}", tmp_out.display()))
    })?;
    let _ = std::fs::remove_file(&tmp_out);
    Ok(bytes)
}

/// Structured inputs for [`MinimaxOmniClient::lint_h3_prompt`].
#[derive(Debug, Clone, Copy)]
pub struct H3PromptLintInput<'a> {
    pub task: &'a str,
    pub has_image: bool,
    pub has_last_frame: bool,
    pub image_count: usize,
    pub video_count: usize,
    pub audio_count: usize,
    pub duration_s: f64,
    pub normalized_prompt: &'a str,
}

/// Extract the body of a lowercase `H3-Context-IR` section (up to the next top-level section
/// header or end of string).
fn extract_h3_section<'a>(lower: &'a str, header: &str) -> Option<&'a str> {
    let start = lower.find(header)? + header.len();
    let tail = &lower[start..];
    const NEXT_HEADERS: &[&str] = &[
        "\nsubject_definitions:",
        "\nsummary:",
        "\nretention_analysis:",
        "\ndetailed_description:",
        "\noverall_soundscape:",
        "\nnon_diegetic_music:",
    ];
    let end = NEXT_HEADERS
        .iter()
        .filter_map(|h| tail.find(h))
        .min()
        .unwrap_or(tail.len());
    Some(&tail[..end])
}

/// Check whether a lowercase `H3-Context-IR` prompt explicitly binds any `<Picture N>` as the
/// opening `first frame` anchor.
fn prompt_declares_picture_first_frame(lower: &str) -> bool {
    lower.lines().any(|line| {
        line.contains("<picture ") && (line.contains("first frame") || line.contains("first_frame"))
    })
}

/// Check whether every `<d>...</d>` tag in a MiniMax H3 prompt starts with an official
/// `[Language]` tag (e.g. `<d>[English] Hello.</d>`).
fn has_language_bracket_in_dialogue_tags(prompt: &str) -> bool {
    let lower = prompt.to_ascii_lowercase();
    let mut rest = lower.as_str();
    let mut found_any = false;
    while let Some(pos) = rest.find("<d>") {
        found_any = true;
        let after = rest[pos + 3..].trim_start();
        if !after.starts_with('[') || !after.contains(']') {
            return false;
        }
        rest = &rest[pos + 3..];
    }
    found_any
}

fn guess_mime<'a>(path: &Path, fallback: &'a str) -> &'a str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("mp4") => "video/mp4",
        Some("webm") => "video/webm",
        Some("mov") => "video/quicktime",
        Some("wav") => "audio/wav",
        Some("mp3") => "audio/mpeg",
        Some("flac") => "audio/flac",
        Some("ogg") => "audio/ogg",
        Some("m4a") => "audio/mp4",
        Some("aac") => "audio/aac",
        _ => fallback,
    }
}

/// Extract the first served model ID from an OpenAI-compatible `GET /v1/models` payload.
fn parse_first_model_id(doc: &Value) -> Option<String> {
    doc.get("data")?
        .as_array()?
        .first()?
        .get("id")?
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
}

/// Detect prompts that frame a subject waist-up / close-up / behind a DJ booth or
/// desk while still listing footwear (`boots`/`shoes`), which causes H3 to
/// hallucinate boots onto the desk or table.
fn prompt_has_waist_up_footwear_conflict(lower: &str) -> bool {
    const UPPER_FRAMING: &[&str] = &[
        "waist-up",
        "waist up",
        "chest-up",
        "chest up",
        "shoulders-up",
        "shoulders up",
        "close-up",
        "closeup",
        "medium close",
        "behind the dj",
        "behind the booth",
        "behind the desk",
        "behind the turntable",
        "behind a dj",
    ];
    const FULL_BODY_EXEMPT: &[&str] = &[
        "full-body",
        "full body",
        "head-to-toe",
        "head to toe",
        "wide shot",
        "wide full",
    ];
    const FOOTWEAR: &[&str] = &[
        "combat boot",
        "boots",
        "sneakers",
        "footwear",
        "high heels",
        "shoes",
    ];
    let has_upper = UPPER_FRAMING.iter().any(|k| lower.contains(k));
    if !has_upper {
        return false;
    }
    if FULL_BODY_EXEMPT.iter().any(|k| lower.contains(k)) {
        return false;
    }
    FOOTWEAR.iter().any(|k| lower.contains(k))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    };
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn spawn_mock_vllm_omni() -> (String, Arc<Mutex<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let base = format!("http://{addr}");
        let captured_post = Arc::new(Mutex::new(String::new()));
        let post_clone = Arc::clone(&captured_post);
        let polls = Arc::new(AtomicUsize::new(0));

        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let captured = Arc::clone(&post_clone);
                let poll_count = Arc::clone(&polls);
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let mut tmp = [0u8; 8192];
                    let mut content_len: Option<usize> = None;
                    let mut header_end: Option<usize> = None;
                    loop {
                        let n = sock.read(&mut tmp).await.unwrap_or(0);
                        if n == 0 {
                            break;
                        }
                        buf.extend_from_slice(&tmp[..n]);
                        if header_end.is_none() {
                            if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                                header_end = Some(pos + 4);
                                let hdr_str = String::from_utf8_lossy(&buf[..pos]);
                                for line in hdr_str.lines() {
                                    if let Some((k, v)) = line.split_once(':') {
                                        if k.eq_ignore_ascii_case("content-length") {
                                            content_len = v.trim().parse().ok();
                                        }
                                    }
                                }
                            }
                        }
                        if let Some(he) = header_end {
                            let need = he + content_len.unwrap_or(0);
                            if buf.len() >= need {
                                break;
                            }
                        }
                    }

                    let raw = String::from_utf8_lossy(&buf).to_string();
                    let first_line = raw.lines().next().unwrap_or("").to_string();

                    let (status, ctype, body): (&str, &str, Vec<u8>) =
                        if first_line.starts_with("POST /v1/videos") {
                            *captured.lock().unwrap() = raw;
                            (
                                "200 OK",
                                "application/json",
                                json!({
                                    "id": "vid-h3-test-01",
                                    "object": "video.job",
                                    "status": "queued",
                                })
                                .to_string()
                                .into_bytes(),
                            )
                        } else if first_line.starts_with("GET /v1/videos/vid-h3-test-01/content") {
                            ("200 OK", "video/mp4", b"FAKE_H3_OMNI_MP4".to_vec())
                        } else if first_line.starts_with("GET /v1/videos/vid-h3-test-01") {
                            let c = poll_count.fetch_add(1, Ordering::SeqCst);
                            let st = if c == 0 { "processing" } else { "completed" };
                            (
                                "200 OK",
                                "application/json",
                                json!({ "id": "vid-h3-test-01", "status": st })
                                    .to_string()
                                    .into_bytes(),
                            )
                        } else {
                            ("404 Not Found", "text/plain", b"not found".to_vec())
                        };

                    let header = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = sock.write_all(header.as_bytes()).await;
                    let _ = sock.write_all(&body).await;
                });
            }
        });

        (base, captured_post)
    }

    #[tokio::test]
    async fn vllm_omni_ref2va_streams_multipart_and_downloads_mp4() {
        let (base, captured) = spawn_mock_vllm_omni().await;
        let tmp = tempfile::tempdir().unwrap();
        let img = tmp.path().join("castor.png");
        let vid = tmp.path().join("blender_guide.mp4");
        let aud = tmp.path().join("vocal.wav");
        std::fs::write(&img, b"PNG_DATA").unwrap();
        std::fs::write(&vid, b"MP4_GUIDE_DATA").unwrap();
        std::fs::write(&aud, b"WAV_VOCAL_DATA").unwrap();

        let mut cfg = Config::default();
        cfg.minimax_omni.base_url = base;
        cfg.poll.interval_ms = 500;
        let client = MinimaxOmniClient::from_config(&cfg).unwrap();
        let lib = Library::new(tmp.path().join("lib"));
        let store = JobStore::open(&tmp.path().join("jobs.db")).unwrap();

        let res = client
            .video_generate(
                VideoGenerateRequest {
                    prompt: Some(
                        "<IMAGE_1> sings <AUDIO_1> following camera motion from <VIDEO_1>".into(),
                    ),
                    model: Some(ModelId::MinimaxH3Omni),
                    explicit_model: true,
                    image: None,
                    last_frame: None,
                    keyframes: vec![],
                    reference_images: vec![MediaRef::Path {
                        path: img.display().to_string(),
                    }],
                    reference_videos: vec![MediaRef::Path {
                        path: vid.display().to_string(),
                    }],
                    reference_audios: vec![AudioReference::Media(MediaRef::Path {
                        path: aud.display().to_string(),
                    })],
                    duration: Some(10),
                    aspect_ratio: Some("21:9".into()),
                    resolution: Some("768p".into()),
                    seed: Some(77),
                    enable_transcription: None,
                    control: None,
                    timeline_guides: vec![],
                    h3_omni: None,
                },
                &lib,
                Some(&store),
                true,
            )
            .await
            .unwrap();

        assert_eq!(res.status, JobStatus::Done);
        assert_eq!(res.assets.len(), 1);
        let local = res.assets[0].local_path.as_ref().unwrap();
        assert_eq!(std::fs::read(local).unwrap(), b"FAKE_H3_OMNI_MP4");

        let post_body = captured.lock().unwrap().clone();
        assert!(post_body.contains("multipart/form-data"));
        assert!(post_body
            .contains("<Picture 1> sings <Audio 1> following camera motion from <Video 1>"));
        assert!(post_body.contains("\"task\":\"ref2va\""));
        assert!(post_body.contains("PNG_DATA"));
        assert!(post_body.contains("MP4_GUIDE_DATA"));
        assert!(post_body.contains("WAV_VOCAL_DATA"));
        assert!(post_body.contains("1536"));
        assert!(post_body.contains("672"));
    }

    fn write_silence_wav(path: &Path, sample_rate: u32, duration_s: f64) {
        let num_samples = (f64::from(sample_rate) * duration_s).round() as u32;
        let data_bytes = num_samples * 2; // 16-bit mono PCM
        let riff_size = 36 + data_bytes;
        let mut buf = Vec::with_capacity((44 + data_bytes) as usize);
        buf.extend_from_slice(b"RIFF");
        buf.extend_from_slice(&riff_size.to_le_bytes());
        buf.extend_from_slice(b"WAVE");
        buf.extend_from_slice(b"fmt ");
        buf.extend_from_slice(&16u32.to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes()); // PCM
        buf.extend_from_slice(&1u16.to_le_bytes()); // mono
        buf.extend_from_slice(&sample_rate.to_le_bytes());
        buf.extend_from_slice(&(sample_rate * 2).to_le_bytes()); // byte rate
        buf.extend_from_slice(&2u16.to_le_bytes()); // block align
        buf.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
        buf.extend_from_slice(b"data");
        buf.extend_from_slice(&data_bytes.to_le_bytes());
        buf.resize(44 + data_bytes as usize, 0);
        std::fs::write(path, &buf).unwrap();
    }

    #[test]
    fn ref2va_missing_dialogue_tag_detected() {
        assert!(MinimaxOmniClient::ref2va_audio_missing_dialogue_tag(
            "ref2va",
            1,
            "<Picture 1> speaks with voice of <Audio 1>"
        ));
        assert!(!MinimaxOmniClient::ref2va_audio_missing_dialogue_tag(
            "ref2va",
            1,
            "<Picture 1> speaks in <Audio 1> voice: <d> \"Do you have a license for that prompt?\" </d>"
        ));
        assert!(!MinimaxOmniClient::ref2va_audio_missing_dialogue_tag(
            "ref2va",
            1,
            "<Picture 1> says <D> \"Hello\" </D> in <Audio 1>"
        ));
        assert!(!MinimaxOmniClient::ref2va_audio_missing_dialogue_tag(
            "ref2va",
            0,
            "<Picture 1> walks down a rain-slicked street"
        ));
        assert!(!MinimaxOmniClient::ref2va_audio_missing_dialogue_tag(
            "fl2va",
            1,
            "<Picture 1> fades to <Picture 2>"
        ));
    }

    #[tokio::test]
    async fn fasth3_model_auto_tunes_default_40_steps_to_8() {
        assert_eq!(
            MinimaxOmniClient::effective_steps("FastVideo/FastH3-Omni-NVFP4-QAD", 40),
            8
        );
        assert_eq!(
            MinimaxOmniClient::effective_steps("FastVideo/FastH3-Omni-NVFP4-QAD", 12),
            12
        );
        assert_eq!(
            MinimaxOmniClient::effective_steps("MiniMaxAI/MiniMax-H3", 40),
            40
        );

        let (base, captured) = spawn_mock_vllm_omni().await;
        let tmp = tempfile::tempdir().unwrap();
        let mut cfg = Config::default();
        cfg.minimax_omni.base_url = base;
        cfg.minimax_omni.model = "FastVideo/FastH3-Omni-NVFP4-QAD".into();
        cfg.poll.interval_ms = 500;
        let client = MinimaxOmniClient::from_config(&cfg).unwrap();
        let lib = Library::new(tmp.path().join("lib"));

        let res = client
            .video_generate(
                VideoGenerateRequest {
                    prompt: Some("Claymation detective inspects a toaster".into()),
                    model: Some(ModelId::MinimaxH3Omni),
                    explicit_model: true,
                    image: None,
                    last_frame: None,
                    keyframes: vec![],
                    reference_images: vec![],
                    reference_videos: vec![],
                    reference_audios: vec![],
                    duration: Some(5),
                    aspect_ratio: Some("16:9".into()),
                    resolution: Some("768p".into()),
                    seed: Some(7),
                    enable_transcription: None,
                    control: None,
                    timeline_guides: vec![],
                    h3_omni: None,
                },
                &lib,
                None,
                true,
            )
            .await
            .unwrap();
        assert_eq!(res.status, JobStatus::Done);
        let post_body = captured.lock().unwrap().clone();
        assert!(
            post_body.contains("name=\"num_inference_steps\"\r\n\r\n8\r\n"),
            "expected FastH3 to auto-tune num_inference_steps to 8, got:\n{post_body}"
        );
    }

    #[tokio::test]
    async fn ref_audio_duration_guard_rejects_over_15s_and_pads_under_2s() {
        let (base, captured) = spawn_mock_vllm_omni().await;
        let tmp = tempfile::tempdir().unwrap();
        let img = tmp.path().join("plate.png");
        let short_wav = tmp.path().join("short.wav");
        let long_wav = tmp.path().join("long.wav");
        std::fs::write(&img, b"PNG_DATA").unwrap();
        write_silence_wav(&short_wav, 8000, 0.8);
        write_silence_wav(&long_wav, 8000, 16.0);

        let mut cfg = Config::default();
        cfg.minimax_omni.base_url = base;
        cfg.poll.interval_ms = 500;
        let client = MinimaxOmniClient::from_config(&cfg).unwrap();
        let lib = Library::new(tmp.path().join("lib"));

        // 1. > 15.0s reference audio must fail fast with actionable invalid_mode error.
        let err = client
            .video_generate(
                VideoGenerateRequest {
                    prompt: Some("<Picture 1> speaks in <Audio 1> <d> \"Long line.\" </d>".into()),
                    model: Some(ModelId::MinimaxH3Omni),
                    explicit_model: true,
                    image: None,
                    last_frame: None,
                    keyframes: vec![],
                    reference_images: vec![MediaRef::Path {
                        path: img.display().to_string(),
                    }],
                    reference_videos: vec![],
                    reference_audios: vec![AudioReference::Media(MediaRef::Path {
                        path: long_wav.display().to_string(),
                    })],
                    duration: Some(15),
                    aspect_ratio: Some("16:9".into()),
                    resolution: Some("768p".into()),
                    seed: None,
                    enable_transcription: None,
                    control: None,
                    timeline_guides: vec![],
                    h3_omni: None,
                },
                &lib,
                None,
                true,
            )
            .await
            .unwrap_err();
        assert!(
            err.to_string().contains("15.0s maximum"),
            "expected 15.0s max error, got: {err}"
        );

        // 2. < 2.0s reference audio is auto-padded with trailing silence to 2.5s and succeeds.
        let res = client
            .video_generate(
                VideoGenerateRequest {
                    prompt: Some("<Picture 1> shouts in <Audio 1> <d> \"Hold!\" </d>".into()),
                    model: Some(ModelId::MinimaxH3Omni),
                    explicit_model: true,
                    image: None,
                    last_frame: None,
                    keyframes: vec![],
                    reference_images: vec![MediaRef::Path {
                        path: img.display().to_string(),
                    }],
                    reference_videos: vec![],
                    reference_audios: vec![AudioReference::Media(MediaRef::Path {
                        path: short_wav.display().to_string(),
                    })],
                    duration: Some(4),
                    aspect_ratio: Some("16:9".into()),
                    resolution: Some("768p".into()),
                    seed: None,
                    enable_transcription: None,
                    control: None,
                    timeline_guides: vec![],
                    h3_omni: None,
                },
                &lib,
                None,
                true,
            )
            .await
            .unwrap();
        assert_eq!(res.status, JobStatus::Done);
        let post_body = captured.lock().unwrap().clone();
        assert!(
            post_body.contains("short_padded.wav"),
            "expected auto-padded WAV filename in multipart form"
        );
    }

    #[test]
    fn timeline_guides_validate_sort_and_enforce_limits() {
        let sorted = MinimaxOmniClient::validate_timeline_guides(&[
            TimelineGuide::image(96, 2),
            TimelineGuide::video_audio(-22, 1, Some(2)),
            TimelineGuide::image(0, 0),
        ])
        .unwrap();
        assert_eq!(sorted[0].frame_index, -22);
        assert_eq!(sorted[1].frame_index, 0);
        assert_eq!(sorted[2].frame_index, 96);

        // > 8 guides rejected
        let too_many: Vec<TimelineGuide> = (0..9)
            .map(|i| TimelineGuide::image(i * 12, i as u32))
            .collect();
        assert!(MinimaxOmniClient::validate_timeline_guides(&too_many).is_err());

        // upload_index >= 16 rejected
        assert!(
            MinimaxOmniClient::validate_timeline_guides(&[TimelineGuide::image(0, 16)]).is_err()
        );
    }

    #[tokio::test]
    async fn vllm_omni_superpowers_lora_continue_from_guide_files_and_seam_masks() {
        let (base, captured) = spawn_mock_vllm_omni().await;
        let tmp = tempfile::tempdir().unwrap();

        // Seed a prior completed vLLM-Omni job in JobStore to verify `library:{job_id}` -> `upstream_request_id` resolution!
        let store = JobStore::open(&tmp.path().join("jobs.db")).unwrap();
        let mut prior = jobs::pending_job(
            JobMode::VideoGenerate,
            ModelId::MinimaxH3Omni.as_str(),
            Some("prior shot".into()),
        );
        prior.status = JobStatus::Done;
        prior.ok = true;
        prior.upstream_request_id = Some("upstream-vid-prior-99".into());
        store.upsert_result(&prior).unwrap();

        let mut cfg = Config {
            data_home: tmp.path().to_path_buf(),
            ..Default::default()
        };
        cfg.minimax_omni.base_url = base;
        cfg.minimax_omni.model = "MiniMaxAI/MiniMax-H3".into();
        cfg.minimax_omni.remote_lora_dir = Some("/workspace/models/loras".into());
        cfg.poll.interval_ms = 500;
        let client = MinimaxOmniClient::from_config(&cfg).unwrap();
        let lib = Library::new(tmp.path().join("lib"));

        // 1. Test multi-LoRA stacking + continue_from + audio_mode=lock_source + H3SigmaPreset shifts
        let res1 = client
            .video_generate(
                VideoGenerateRequest {
                    prompt: Some("Camera glides past rain-lit copper arches".into()),
                    model: Some(ModelId::MinimaxH3Omni),
                    explicit_model: true,
                    duration: Some(6),
                    aspect_ratio: Some("16:9".into()),
                    resolution: Some("768p".into()),
                    h3_omni: Some(H3OmniOptions {
                        loras: vec![
                            VideoLoraSpec {
                                name: "anim".into(),
                                filename: "animatediff_v2.safetensors".into(),
                                scale: 0.85,
                            },
                            VideoLoraSpec {
                                name: "late_mlp".into(),
                                filename: "regen_2k_late_mlp.safetensors".into(),
                                scale: 0.6,
                            },
                        ],
                        continue_from: Some(format!("library:{}", prior.job_id.0)),
                        continue_overlap_frames: Some(25), // snaps to 22 (5 + 17*1)
                        audio_mode: Some(H3AudioMode::LockSource),
                        sigma_preset: Some(crate::video_forge::H3SigmaPreset::T2vBalanced7),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                &lib,
                Some(&store),
                true,
            )
            .await
            .unwrap();
        assert_eq!(res1.status, JobStatus::Done);
        let post1 = captured.lock().unwrap().clone();
        assert!(post1.contains("name=\"lora\""));
        assert!(post1.contains("/workspace/models/loras/animatediff_v2.safetensors"));
        assert!(post1.contains("/workspace/models/loras/regen_2k_late_mlp.safetensors"));
        assert!(post1.contains("\"continue_from\":\"upstream-vid-prior-99\""));
        assert!(post1.contains("\"continue_overlap_frames\":22"));
        assert!(post1.contains("\"audio_mode\":\"lock_source\""));
        assert!(post1.contains("name=\"flow_shift\"\r\n\r\n7.00\r\n"));

        // 2. Test signed two-sided clip `timeline_guides` (`0` and `-22`) + `guide_files` + `seam_edit`
        let clip_a = tmp.path().join("tail_a.mp4");
        let clip_b = tmp.path().join("head_b.mp4");
        let seam_mp4 = tmp.path().join("seam_window.mp4");
        std::fs::write(&clip_a, b"TAIL_A_22F").unwrap();
        std::fs::write(&clip_b, b"HEAD_B_22F").unwrap();
        std::fs::write(&seam_mp4, b"SEAM_WINDOW_MP4").unwrap();

        let res2 = client
            .video_generate(
                VideoGenerateRequest {
                    prompt: Some("Seamless orbital bridge across the cathedral floor".into()),
                    model: Some(ModelId::MinimaxH3Omni),
                    explicit_model: true,
                    duration: Some(4),
                    timeline_guides: vec![
                        TimelineGuide::video_audio(0, 0, None),
                        TimelineGuide::video_audio(-22, 1, None),
                    ],
                    h3_omni: Some(H3OmniOptions {
                        guide_files: vec![
                            MediaRef::Path {
                                path: clip_a.display().to_string(),
                            },
                            MediaRef::Path {
                                path: clip_b.display().to_string(),
                            },
                        ],
                        sampler: Some(H3SamplerKind::Heun),
                        seam_edit: Some(H3LatentSeamEdit {
                            source_video: MediaRef::Path {
                                path: seam_mp4.display().to_string(),
                            },
                            source_audio: None,
                            seam_mask_spec: None,
                            custom_video_noise_mask: None,
                            custom_audio_noise_mask: None,
                        }),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                &lib,
                Some(&store),
                true,
            )
            .await
            .unwrap();
        assert_eq!(res2.status, JobStatus::Done);
        let post2 = captured.lock().unwrap().clone();
        assert!(post2.contains("name=\"guide_files\""));
        assert!(post2.contains("TAIL_A_22F"));
        assert!(post2.contains("HEAD_B_22F"));
        assert!(post2.contains("\"frame_index\":-22"));
        assert!(post2.contains("\"video\":{\"upload_index\":1}"));
        assert!(post2.contains("name=\"quality\"\r\n\r\nlossless\r\n"));
        assert!(post2.contains("video_noise_mask.json"));
        assert!(post2.contains("audio_noise_mask.json"));
        assert!(post2.contains("SEAM_WINDOW_MP4"));
    }

    #[test]
    fn lint_h3_prompt_catches_missing_context_ir_clauses() {
        // 1. Minimal Ref2VA prompt with audio triggers missing <d>, retention_analysis, and non_diegetic_music
        let w = MinimaxOmniClient::lint_h3_prompt(&H3PromptLintInput {
            task: "ref2va",
            has_image: false,
            has_last_frame: false,
            image_count: 1,
            video_count: 0,
            audio_count: 1,
            duration_s: 8.0,
            normalized_prompt: "<Picture 1> speaks with <Audio 1>",
        });
        assert_eq!(w.len(), 3);
        assert!(w.iter().any(|m| m.contains("Qwen3-VL")));
        assert!(w.iter().any(|m| m.contains("retention_analysis:")));
        assert!(w.iter().any(|m| m.contains("non_diegetic_music:")));

        // 2. Old `<d> "quoted" </d>` without `[English]` language bracket triggers language-tag lint
        let w_lang = MinimaxOmniClient::lint_h3_prompt(&H3PromptLintInput {
            task: "ref2va",
            has_image: false,
            has_last_frame: false,
            image_count: 1,
            video_count: 0,
            audio_count: 1,
            duration_s: 8.0,
            normalized_prompt: "retention_analysis:\n<Audio 1>: reference\ndetailed_description:\n<Subject 1> (S1) says <d> \"Hello\" </d>\nnon_diegetic_music: N/A",
        });
        assert_eq!(w_lang.len(), 1);
        assert!(w_lang[0].contains("[English]"));

        // 3. Complete official 6-section H3-Context-IR Ref2VA prompt produces ZERO warnings
        let clean_ref2va = "\
subject_definitions:\n\
<Subject 1> is Arthur in <Picture 1>.\n\
<Audio 1> is the voice-timbre reference for <Subject 1> (S1).\n\n\
summary:\n\
[reference generation + audio reference] Arthur speaks calmly.\n\n\
retention_analysis:\n\
<Subject 1> (appears in [Shot 1]): fully_preserved - Arthur keeps his look.\n\
<Audio 1>: reference - clones Arthur's voice timbre.\n\n\
detailed_description:\n\
Claymation noir.\n\
[Shot 1] <Subject 1> (S1) says: <d>[English] It's just a toaster.</d> He closes his lips.\n\n\
overall_soundscape:\n\
Quiet rainy kitchen room tone.\n\n\
non_diegetic_music:\n\
N/A";
        assert!(MinimaxOmniClient::lint_h3_prompt(&H3PromptLintInput {
            task: "ref2va",
            has_image: false,
            has_last_frame: false,
            image_count: 1,
            video_count: 0,
            audio_count: 1,
            duration_s: 8.0,
            normalized_prompt: clean_ref2va,
        })
        .is_empty());

        // 4. FL2VA without alignment header warns; with official header + non_diegetic_music is clean
        let w_fl = MinimaxOmniClient::lint_h3_prompt(&H3PromptLintInput {
            task: "fl2va",
            has_image: true,
            has_last_frame: false,
            image_count: 1,
            video_count: 0,
            audio_count: 0,
            duration_s: 8.0,
            normalized_prompt:
                "integrated_multimodal_description: [Shot 1] Rain falls.\nnon_diegetic_music: N/A",
        });
        assert_eq!(w_fl.len(), 1);
        assert!(w_fl[0].contains("alignment header"));

        let hdr = MinimaxOmniClient::format_h3_fl2va_header(true, false, 8.0, 1).unwrap();
        let clean_fl = format!(
            "{hdr}\n\nintegrated_multimodal_description: [Shot 1] Rain falls.\nnon_diegetic_music: N/A"
        );
        assert!(MinimaxOmniClient::lint_h3_prompt(&H3PromptLintInput {
            task: "fl2va",
            has_image: true,
            has_last_frame: false,
            image_count: 1,
            video_count: 0,
            audio_count: 0,
            duration_s: 8.0,
            normalized_prompt: &clean_fl,
        })
        .is_empty());
    }

    #[test]
    fn lint_h3_prompt_guards_vram_video_attribute_transfer_and_keyframe_anchor() {
        // 1. Clean Template D (4 images, 1 video with attribute_transfer, 1 audio fully_copy, 14s) => 0 warnings
        let template_d = "\
subject_definitions:\n\
<Subject 1> is Castor across <Picture 1>, <Picture 2>, and <Picture 3>.\n\
<Picture 4> is the dark basalt cathedral stage.\n\
<Video 1> is a clay-shaded Blender orbit guide.\n\
<Audio 1> is the studio vocal track for <Subject 1> (S1).\n\n\
summary:\n\
[reference generation + audio reuse] <Subject 1> performs an orbital groove.\n\n\
retention_analysis:\n\
<Subject 1> (appears in [Shot 1]): fully_preserved - discard flat gray studio backgrounds.\n\
<Picture 4>: partially_preserved - basalt stage lighting.\n\
<Video 1>: attribute_transfer - transfers camera orbit and body motion timing.\n\
<Audio 1>: fully_copy - reused 1:1 verbatim.\n\n\
detailed_description:\n\
Anamorphic 35mm.\n\
[Shot 1] <Subject 1> (S1) sings: <d>[English] Every signal fades.</d>\n\n\
overall_soundscape:\n\
Reused studio track.\n\n\
non_diegetic_music:\n\
<Audio 1> is directly reused.";
        assert!(MinimaxOmniClient::lint_h3_prompt(&H3PromptLintInput {
            task: "ref2va",
            has_image: false,
            has_last_frame: false,
            image_count: 4,
            video_count: 1,
            audio_count: 1,
            duration_s: 14.0,
            normalized_prompt: template_d,
        })
        .is_empty());

        // 2. Blackwell 96 GB VRAM pressure warning: duration >= 12s AND > 4 reference images
        let w_vram = MinimaxOmniClient::lint_h3_prompt(&H3PromptLintInput {
            task: "ref2va",
            has_image: false,
            has_last_frame: false,
            image_count: 5,
            video_count: 1,
            audio_count: 1,
            duration_s: 12.0,
            normalized_prompt: template_d,
        });
        assert_eq!(w_vram.len(), 1);
        assert!(w_vram[0].contains("96 GB VRAM pressure"));

        // 3. <Video 1>: fully_preserved triggers attribute_transfer warning
        let bad_vid_preserved = template_d.replace(
            "<Video 1>: attribute_transfer",
            "<Video 1>: fully_preserved",
        );
        let w_vid_pres = MinimaxOmniClient::lint_h3_prompt(&H3PromptLintInput {
            task: "ref2va",
            has_image: false,
            has_last_frame: false,
            image_count: 4,
            video_count: 1,
            audio_count: 1,
            duration_s: 10.0,
            normalized_prompt: &bad_vid_preserved,
        });
        assert_eq!(w_vid_pres.len(), 1);
        assert!(w_vid_pres[0].contains("fully_preserved"));

        // 4. <Video 1> omitted from retention_analysis triggers missing-video warning
        let bad_vid_omitted = template_d.replace(
            "<Video 1>: attribute_transfer - transfers camera orbit and body motion timing.\n",
            "",
        );
        let w_vid_omit = MinimaxOmniClient::lint_h3_prompt(&H3PromptLintInput {
            task: "ref2va",
            has_image: false,
            has_last_frame: false,
            image_count: 4,
            video_count: 1,
            audio_count: 1,
            duration_s: 10.0,
            normalized_prompt: &bad_vid_omitted,
        });
        assert_eq!(w_vid_omit.len(), 1);
        assert!(w_vid_omit[0].contains("attaches <Video 1>"));

        // 5. summary declares `keyframe completion` without anchoring any `<Picture N>` as `first frame`
        let bad_kf = template_d.replace(
            "[reference generation + audio reuse]",
            "[keyframe completion + reference generation + audio reuse]",
        );
        let w_kf = MinimaxOmniClient::lint_h3_prompt(&H3PromptLintInput {
            task: "ref2va",
            has_image: false,
            has_last_frame: false,
            image_count: 4,
            video_count: 1,
            audio_count: 1,
            duration_s: 10.0,
            normalized_prompt: &bad_kf,
        });
        assert_eq!(w_kf.len(), 1);
        assert!(w_kf[0].contains("keyframe completion"));

        // 6. When `<Picture 4>` IS explicitly bound as `first frame`, `keyframe completion` is clean
        let good_kf = bad_kf.replace(
            "<Picture 4> is the dark basalt cathedral stage.",
            "<Picture 4> is the first frame of [Shot 1], showing the dark basalt cathedral stage.",
        );
        assert!(MinimaxOmniClient::lint_h3_prompt(&H3PromptLintInput {
            task: "ref2va",
            has_image: false,
            has_last_frame: false,
            image_count: 4,
            video_count: 1,
            audio_count: 1,
            duration_s: 10.0,
            normalized_prompt: &good_kf,
        })
        .is_empty());
    }

    #[test]
    fn format_h3_fl2va_header_matches_official_base_en_spec() {
        assert_eq!(
            MinimaxOmniClient::format_h3_fl2va_header(false, false, 8.0, 1),
            None
        );
        assert_eq!(
            MinimaxOmniClient::format_h3_fl2va_header(true, false, 8.0, 1).as_deref(),
            Some("For the target video, at 0.00 seconds into the target video, <Picture 1> (from [Shot 1]) is fully referenced.")
        );
        assert_eq!(
            MinimaxOmniClient::format_h3_fl2va_header(true, true, 8.0, 2).as_deref(),
            Some("How the reference pictures align with the target video — Picture 1 (from Shot 1) aligns with the 0.00-second mark of the target video; Picture 2 (from Shot 2) aligns with the 8.00-second mark of the target video.")
        );
        assert_eq!(
            MinimaxOmniClient::format_h3_fl2va_header(false, true, 6.0, 1).as_deref(),
            Some("How the reference pictures align with the target video — <Picture 1> (from [Shot 1]) aligns with the 6.00-second mark of the target video.")
        );
    }

    #[test]
    fn lint_h3_prompt_catches_footwear_in_waist_up_booth_shots() {
        let bad_booth = "\
subject_definitions:\n\
<Subject 1> wears a copper mask, black jacket, and heavy matte-black combat boots.\n\
detailed_description:\n\
Medium waist-up shot behind the DJ booth as she cues vinyl.\n\
non_diegetic_music: N/A";
        let warnings = MinimaxOmniClient::lint_h3_prompt(&H3PromptLintInput {
            task: "ref2va",
            has_image: false,
            has_last_frame: false,
            image_count: 2,
            video_count: 0,
            audio_count: 0,
            duration_s: 14.0,
            normalized_prompt: bad_booth,
        });
        assert!(
            warnings.iter().any(|w| w.contains("WARDROBE_UPPER")),
            "expected WARDROBE_UPPER warning, got {warnings:?}"
        );

        // Clean WARDROBE_UPPER (no footwear) => 0 warnings
        let clean_booth = bad_booth.replace(
            "and heavy matte-black combat boots",
            "and fingerless gloves",
        );
        assert!(MinimaxOmniClient::lint_h3_prompt(&H3PromptLintInput {
            task: "ref2va",
            has_image: false,
            has_last_frame: false,
            image_count: 2,
            video_count: 0,
            audio_count: 0,
            duration_s: 14.0,
            normalized_prompt: &clean_booth,
        })
        .is_empty());

        // Full-body shot mentioning boots => 0 warnings
        let full_body = bad_booth.replace(
            "Medium waist-up shot behind the DJ booth",
            "Full-body wide shot in the warehouse",
        );
        assert!(MinimaxOmniClient::lint_h3_prompt(&H3PromptLintInput {
            task: "ref2va",
            has_image: false,
            has_last_frame: false,
            image_count: 2,
            video_count: 0,
            audio_count: 0,
            duration_s: 14.0,
            normalized_prompt: &full_body,
        })
        .is_empty());
    }

    #[test]
    fn parse_first_model_id_extracts_served_fasth3_checkpoint() {
        let doc = json!({
            "object": "list",
            "data": [
                { "id": "FastVideo/FastH3-Omni-NVFP4-QAD", "object": "model" }
            ]
        });
        let id = parse_first_model_id(&doc).unwrap();
        assert_eq!(id, "FastVideo/FastH3-Omni-NVFP4-QAD");
        assert_eq!(MinimaxOmniClient::effective_steps(&id, 40), 8);
        assert_eq!(parse_first_model_id(&json!({"data": []})), None);
    }

    #[test]
    fn select_task_routes_video_only_seam_edit_and_video_guides_to_t2va() {
        use crate::types::{H3LatentSeamEdit, H3OmniOptions, TimelineGuide};

        // 1. Keyframe image / last_frame => fl2va
        let req_fl = VideoGenerateRequest {
            image: Some(MediaRef::Path {
                path: "/tmp/a.png".into(),
            }),
            ..Default::default()
        };
        assert_eq!(MinimaxOmniClient::select_task(&req_fl), "fl2va");

        // 2. Image-bearing timeline_guides => fl2va
        let req_img_guide = VideoGenerateRequest {
            timeline_guides: vec![TimelineGuide::image(0, 0)],
            ..Default::default()
        };
        assert_eq!(MinimaxOmniClient::select_task(&req_img_guide), "fl2va");

        // 3. Video-only timeline_guides (`TimelineGuideClips` bridge) => t2va (avoids vLLM-Omni 0.34 HTTP 400!)
        let req_vid_guide = VideoGenerateRequest {
            timeline_guides: vec![
                TimelineGuide::video_audio(0, 0, None),
                TimelineGuide::video_audio(-22, 1, None),
            ],
            h3_omni: Some(H3OmniOptions {
                guide_files: vec![
                    MediaRef::Path {
                        path: "/tmp/tail.mp4".into(),
                    },
                    MediaRef::Path {
                        path: "/tmp/head.mp4".into(),
                    },
                ],
                ..Default::default()
            }),
            ..Default::default()
        };
        assert_eq!(MinimaxOmniClient::select_task(&req_vid_guide), "t2va");

        // 4. LatentMaskSeam (`seam_edit` with `source_video` and 0 images) => t2va
        let req_seam = VideoGenerateRequest {
            h3_omni: Some(H3OmniOptions {
                seam_edit: Some(H3LatentSeamEdit {
                    source_video: MediaRef::Path {
                        path: "/tmp/seam.mp4".into(),
                    },
                    source_audio: None,
                    seam_mask_spec: None,
                    custom_video_noise_mask: None,
                    custom_audio_noise_mask: None,
                }),
                ..Default::default()
            }),
            ..Default::default()
        };
        assert_eq!(MinimaxOmniClient::select_task(&req_seam), "t2va");
    }
}
