//! Google Gemini Interactions API client (Nano Banana image models + Omni 1.2 Flash video).

use std::path::Path;
use std::time::Duration;

use async_trait::async_trait;
use base64::Engine as _;
use chrono::Utc;
use reqwest::header::{HeaderMap, HeaderValue, CONTENT_TYPE, USER_AGENT};
use reqwest::Client;
use serde_json::{json, Value};
use tracing::{debug, info};

use crate::client::{
    ImageDecomposeRequest, ImageEditRequest, ImageGenerateRequest, ImageUpscaleRequest,
    VideoEditRequest, VideoExtendRequest, VideoGenerateRequest,
};
use crate::config::Config;
use crate::error::{Error, Result};
use crate::estimate;
use crate::jobs::{self, JobStore};
use crate::library::{self, Library};
use crate::models::{
    self, validate_image, validate_image_extras, validate_image_power_options, validate_video,
    ImageBackground, ImageOutputFormat, ModelId, ProviderId, ThinkingLevel, VideoValidation,
};
use crate::provider::MediaProvider;
use crate::rate_limit::RateLimiter;
use crate::types::{
    Asset, AssetId, AssetKind, JobId, JobMode, JobResult, JobStatus, MediaRef, UsageInfo,
};

const USER_AGENT_VALUE: &str = concat!("Imaginarium-RS/", env!("CARGO_PKG_VERSION"));

#[derive(Clone)]
pub struct GoogleClient {
    http: Client,
    base_url: String,
    api_key: String,
    api_revision: String,
    poll_interval: Duration,
    poll_timeout: Duration,
    limits: crate::config::LimitsConfig,
    local_rate: Option<RateLimiter>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ExtractedMedia {
    pub data_b64: Option<String>,
    pub uri: Option<String>,
    pub mime_type: Option<String>,
}

impl GoogleClient {
    pub fn from_config(cfg: &Config) -> Result<Self> {
        let api_key = cfg.resolve_google_api_key()?;
        let http_timeout_s = cfg.poll.timeout_s.max(420);
        let http = Client::builder()
            .user_agent(USER_AGENT_VALUE)
            .connect_timeout(Duration::from_secs(30))
            .timeout(Duration::from_secs(http_timeout_s))
            .build()?;
        Ok(Self {
            http,
            base_url: cfg.google_base_url().to_string(),
            api_key,
            api_revision: cfg.google.api_revision.clone(),
            poll_interval: Duration::from_millis(cfg.poll.interval_ms.max(500)),
            poll_timeout: Duration::from_secs(cfg.poll.timeout_s.max(30)),
            limits: cfg.limits.clone(),
            local_rate: RateLimiter::from_limits(&cfg.limits),
        })
    }

    pub fn without_local_rate(mut self) -> Self {
        self.local_rate = None;
        self
    }

    fn check_rate(&self) -> Result<()> {
        if let Some(lim) = &self.local_rate {
            lim.check("local")?;
        }
        Ok(())
    }

    fn reserve_spend_job(
        &self,
        store: Option<&JobStore>,
        job: &mut JobResult,
        this_job_usd: f64,
    ) -> Result<()> {
        jobs::check_or_reserve_spend(store, &self.limits, job, this_job_usd)
    }

    pub(crate) fn auth_headers(&self) -> Result<HeaderMap> {
        let mut h = HeaderMap::new();
        let key = HeaderValue::from_str(&self.api_key).map_err(|_| {
            Error::config("Google API key contains characters that are illegal in an HTTP header")
        })?;
        let rev = HeaderValue::from_str(&self.api_revision).map_err(|_| {
            Error::config(
                "Google api_revision contains characters that are illegal in an HTTP header",
            )
        })?;
        h.insert("x-goog-api-key", key);
        h.insert("Api-Revision", rev);
        h.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        h.insert(USER_AGENT, HeaderValue::from_static(USER_AGENT_VALUE));
        Ok(h)
    }

    fn media_ref_to_part(&self, media: &MediaRef, part_type: &str) -> Result<Value> {
        match media {
            MediaRef::Path { path } => {
                let p = Path::new(path);
                let raw = std::fs::read(p).map_err(|e| {
                    Error::other(format!("failed to read {part_type} {}: {e}", p.display()))
                })?;
                let ext = p
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or(match part_type {
                        "video" => "mp4",
                        "audio" => "wav",
                        _ => "png",
                    })
                    .to_ascii_lowercase();
                let mime = library::mime_for_ext(&ext);
                let b64 = base64::engine::general_purpose::STANDARD.encode(raw);
                Ok(json!({
                    "type": part_type,
                    "mime_type": mime,
                    "data": b64,
                }))
            }
            MediaRef::Url { url } => {
                if let Some(rest) = url.trim().strip_prefix("data:") {
                    let (meta, b64) = rest
                        .split_once(',')
                        .ok_or_else(|| Error::other("malformed data URL"))?;
                    let mime = meta.split(';').next().unwrap_or(match part_type {
                        "video" => "video/mp4",
                        "audio" => "audio/wav",
                        _ => "image/png",
                    });
                    Ok(json!({
                        "type": part_type,
                        "mime_type": mime,
                        "data": b64.trim(),
                    }))
                } else {
                    Ok(json!({
                        "type": part_type,
                        "uri": url,
                    }))
                }
            }
            MediaRef::FileId { file_id } => {
                let uri = if file_id.starts_with("files/") || file_id.starts_with("http") {
                    file_id.clone()
                } else {
                    format!("files/{file_id}")
                };
                Ok(json!({
                    "type": part_type,
                    "uri": uri,
                }))
            }
        }
    }

    fn map_google_image_size(res: Option<&str>) -> Option<&'static str> {
        match res.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
            Some("1k") => Some("1K"),
            Some("1.5k") | Some("2k") => Some("2K"),
            Some("4k") => Some("4K"),
            Some("8k") => Some("8K"),
            _ => None,
        }
    }

    fn resolve_previous_interaction(
        raw: Option<&str>,
        store: Option<&JobStore>,
    ) -> Result<Option<String>> {
        let Some(raw) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
            return Ok(None);
        };
        let candidate = library::parse_library_ref(raw)
            .map(|(id, _)| id)
            .unwrap_or_else(|| raw.to_string());
        if let Some(s) = store {
            if let Some(prior) = s.get(&JobId(candidate.clone()))? {
                if let Ok(m) = ModelId::parse(&prior.model) {
                    if m.provider() != ProviderId::Google {
                        return Err(Error::invalid_mode(format!(
                            "continue_job {candidate} is a {} job ({}); multi-turn continuation requires a Google Interactions job",
                            m.provider(),
                            prior.model
                        )));
                    }
                }
                let upstream = prior.upstream_request_id.ok_or_else(|| {
                    Error::invalid_mode(format!(
                        "continue_job {candidate} has no upstream Google interaction id"
                    ))
                })?;
                return Ok(Some(upstream));
            }
        }
        Ok(Some(raw.to_string()))
    }

    fn apply_image_extras_to_payload(
        payload: &mut Value,
        rf: &mut Value,
        background: Option<ImageBackground>,
        thinking_level: Option<ThinkingLevel>,
        google_search: bool,
        previous_interaction_id: Option<&str>,
        output_format: ImageOutputFormat,
    ) {
        if let Some(bg) = background {
            rf["background"] = json!(bg.as_str());
        }
        if output_format == ImageOutputFormat::Svg {
            // Google Interactions API requires response_format.mime_type to remain image/png|image/jpeg;
            // setting generation_config.image_config.task = "svg_layering" triggers editable SVG output.
            if !payload
                .get("generation_config")
                .is_some_and(Value::is_object)
            {
                payload["generation_config"] = json!({});
            }
            payload["generation_config"]["image_config"] = json!({ "task": "svg_layering" });
            payload["response_modalities"] = json!(["text", "image"]);
        }
        if let Some(tl) = thinking_level {
            if !payload
                .get("generation_config")
                .is_some_and(Value::is_object)
            {
                payload["generation_config"] = json!({});
            }
            payload["generation_config"]["thinking_level"] = json!(tl.as_str());
        }
        if google_search {
            payload["tools"] = json!([{ "type": "google_search" }]);
        }
        if let Some(prev) = previous_interaction_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            payload["previous_interaction_id"] = json!(prev);
        }
    }

    fn read_inline_bytes(media: &MediaRef) -> Result<Option<Vec<u8>>> {
        match media {
            MediaRef::Path { path } => {
                let raw = std::fs::read(path)
                    .map_err(|e| Error::other(format!("failed to read media {path}: {e}")))?;
                Ok(Some(raw))
            }
            MediaRef::Url { url } => {
                if let Some(rest) = url.trim().strip_prefix("data:") {
                    let (_, b64) = rest
                        .split_once(',')
                        .ok_or_else(|| Error::other("malformed data URL"))?;
                    let raw = base64::engine::general_purpose::STANDARD
                        .decode(b64.trim())
                        .map_err(|e| Error::other(format!("malformed data URL base64: {e}")))?;
                    Ok(Some(raw))
                } else {
                    Ok(None)
                }
            }
            MediaRef::FileId { .. } => Ok(None),
        }
    }

    fn validate_hard_mask(base: &MediaRef, mask: &MediaRef) -> Result<()> {
        if let Some(mask_bytes) = Self::read_inline_bytes(mask)? {
            let Some((mw, mh)) = library::png_dimensions(&mask_bytes) else {
                return Err(Error::invalid_mode(
                    "hard mask must be a lossless PNG image (white >127 = edit, black <=127 = keep)",
                ));
            };
            if let Some(base_bytes) = Self::read_inline_bytes(base)? {
                if let Some((bw, bh)) = library::png_dimensions(&base_bytes) {
                    if (mw, mh) != (bw, bh) {
                        return Err(Error::invalid_mode(format!(
                            "mask dimensions ({mw}x{mh}) must match base image dimensions ({bw}x{bh})"
                        )));
                    }
                }
            }
        }
        Ok(())
    }

    pub(crate) fn build_image_generate_payload(
        &self,
        req: &ImageGenerateRequest,
        resolved_prev_id: Option<&str>,
    ) -> Value {
        let mut rf = json!({
            "type": "image",
            "mime_type": "image/png",
        });
        if let Some(ar) = req
            .aspect_ratio
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("auto"))
        {
            rf["aspect_ratio"] = json!(ar);
        }
        if let Some(sz) = Self::map_google_image_size(req.resolution.as_deref()) {
            rf["image_size"] = json!(sz);
        }
        let mut payload = json!({
            "model": req.model.as_str(),
            "input": req.prompt,
        });
        Self::apply_image_extras_to_payload(
            &mut payload,
            &mut rf,
            req.background,
            req.thinking_level,
            req.google_search,
            resolved_prev_id,
            req.output_format,
        );
        payload["response_format"] = rf;
        payload
    }

    pub(crate) fn build_image_edit_payload(
        &self,
        req: &ImageEditRequest,
        resolved_prev_id: Option<&str>,
    ) -> Result<Value> {
        let mut input_parts = Vec::with_capacity(req.images.len() + 2);
        if let Some(mask_ref) = &req.mask {
            let base = req
                .images
                .first()
                .ok_or_else(|| Error::invalid_mode("image edit with mask requires a base image"))?;
            Self::validate_hard_mask(base, mask_ref)?;
            let mut base_part = self.media_ref_to_part(base, "image")?;
            base_part["annotations"] =
                json!([{ "type": "image_metadata", "reference_type": "base_image" }]);
            input_parts.push(base_part);

            let mut mask_part = self.media_ref_to_part(mask_ref, "image")?;
            mask_part["mime_type"] = json!("image/png");
            mask_part["annotations"] =
                json!([{ "type": "image_metadata", "reference_type": "mask" }]);
            input_parts.push(mask_part);

            for extra in req.images.iter().skip(1) {
                input_parts.push(self.media_ref_to_part(extra, "image")?);
            }
        } else {
            for img in &req.images {
                input_parts.push(self.media_ref_to_part(img, "image")?);
            }
        }
        input_parts.push(json!({ "type": "text", "text": req.prompt }));

        let mut rf = json!({
            "type": "image",
            "mime_type": "image/png",
        });
        if let Some(ar) = req
            .aspect_ratio
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("auto"))
        {
            rf["aspect_ratio"] = json!(ar);
        }
        if let Some(sz) = Self::map_google_image_size(req.resolution.as_deref()) {
            rf["image_size"] = json!(sz);
        }
        let mut payload = json!({
            "model": req.model.as_str(),
            "input": input_parts,
        });
        Self::apply_image_extras_to_payload(
            &mut payload,
            &mut rf,
            req.background,
            req.thinking_level,
            req.google_search,
            resolved_prev_id,
            req.output_format,
        );
        payload["response_format"] = rf;
        Ok(payload)
    }

    pub(crate) fn build_image_decompose_payload(
        &self,
        req: &ImageDecomposeRequest,
    ) -> Result<Value> {
        let prompt_text = req
            .prompt
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(
                "Decompose this flat image into separate full-canvas pixel-registered layers without cropping or re-centering: layer 0 is the clean background with foreground objects removed and inpainted, and each subsequent layer is an isolated foreground subject, object, or text element on a transparent background.",
            );
        let img_part = self.media_ref_to_part(&req.image, "image")?;
        // Layer decomposition on Nano Banana 3 is prompt-driven; omit `background: "transparent"`
        // so Layer 0 remains an opaque inpainted background while Layers 1..N are transparent RGBA PNGs.
        let mut rf = json!({
            "type": "image",
            "mime_type": "image/png",
        });
        if let Some(sz) = Self::map_google_image_size(req.resolution.as_deref()) {
            rf["image_size"] = json!(sz);
        }
        let tl = req.thinking_level.unwrap_or(ThinkingLevel::High);
        Ok(json!({
            "model": req.model.as_str(),
            "input": [
                img_part,
                { "type": "text", "text": prompt_text }
            ],
            "generation_config": {
                "thinking_level": tl.as_str(),
            },
            "response_format": rf,
        }))
    }

    pub(crate) fn build_image_upscale_payload(&self, req: &ImageUpscaleRequest) -> Result<Value> {
        let img_part = self.media_ref_to_part(&req.image, "image")?;
        let sz = Self::map_google_image_size(Some(&req.resolution)).ok_or_else(|| {
            Error::invalid_mode(format!(
                "upscale resolution must be 2k, 4k, or 8k (got {})",
                req.resolution
            ))
        })?;
        if sz == "1K" {
            return Err(Error::invalid_mode(
                "upscale target resolution must be 2k, 4k, or 8k",
            ));
        }
        let mut rf = json!({
            "type": "image",
            "mime_type": "image/png",
            "image_size": sz,
        });
        if let Some(gcs) = req
            .gcs_uri
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            rf["delivery"] = json!("uri");
            rf["gcs_uri"] = json!(gcs);
        }
        Ok(json!({
            "model": req.model.as_str(),
            "input": [img_part],
            "generation_config": {
                "image_config": { "task": "upscale" }
            },
            "response_format": rf,
        }))
    }

    async fn persist_extracted_images(
        &self,
        job_id: &JobId,
        job_dir: &Path,
        extracted: Vec<ExtractedMedia>,
    ) -> Result<Vec<Asset>> {
        let mut assets = Vec::with_capacity(extracted.len());
        let mut wrote_thumb = false;
        for (i, item) in extracted.into_iter().enumerate() {
            let bytes = if let Some(b64) = &item.data_b64 {
                base64::engine::general_purpose::STANDARD
                    .decode(b64)
                    .map_err(|e| Error::other(format!("google image base64 decode: {e}")))?
            } else if let Some(uri) = &item.uri {
                if uri.starts_with("gs://") {
                    assets.push(Asset {
                        id: AssetId::new(),
                        kind: AssetKind::Image,
                        local_path: None,
                        content_url: None,
                        upstream_url: Some(uri.clone()),
                        file_id: None,
                        public_url: None,
                        mime_type: Some(item.mime_type.unwrap_or_else(|| "image/png".into())),
                    });
                    continue;
                }
                self.download_uri_bytes(uri).await?
            } else {
                continue;
            };
            if bytes.is_empty() {
                return Err(Error::other(format!(
                    "google image output part {i} contained 0 bytes"
                )));
            }
            let ext = match item.mime_type.as_deref() {
                Some("image/svg+xml") => "svg",
                Some("image/jpeg") | Some("image/jpg") => "jpg",
                Some("image/webp") => "webp",
                _ => library::sniff_ext(&bytes).unwrap_or("png"),
            };
            let dest = job_dir.join(format!("{i:02}.{ext}"));
            std::fs::write(&dest, &bytes)?;
            if !wrote_thumb && ext != "svg" {
                let _ = crate::craft_video::generate_thumb(&dest, &job_dir.join("thumb.jpg"));
                wrote_thumb = true;
            }
            let mime = item
                .mime_type
                .unwrap_or_else(|| library::mime_for_ext(ext).to_string());
            assets.push(Asset {
                id: AssetId::new(),
                kind: AssetKind::Image,
                local_path: Some(dest.display().to_string()),
                content_url: Some(Library::content_url(job_id, i)),
                upstream_url: item.uri,
                file_id: None,
                public_url: None,
                mime_type: Some(mime),
            });
        }
        if assets.is_empty() {
            return Err(Error::other(
                "google image interaction returned no materializable image assets",
            ));
        }
        Ok(assets)
    }

    pub async fn image_decompose(
        &self,
        req: ImageDecomposeRequest,
        library: &Library,
        store: Option<&JobStore>,
    ) -> Result<JobResult> {
        if !models::get(req.model).capabilities.layer_decomposition {
            return Err(Error::invalid_mode(format!(
                "layer decomposition is only supported on gemini-nano-banana-3 (got {})",
                req.model.as_str()
            )));
        }
        validate_image(req.model, true, None, req.resolution.as_deref(), None, 1, 1)?;
        let pre_cost =
            estimate::estimate_image_with_resolution(req.model, 4, req.resolution.as_deref());
        self.check_rate()?;

        let prompt_label = req
            .prompt
            .clone()
            .unwrap_or_else(|| "layer decomposition".into());
        let mut job = jobs::pending_job(
            JobMode::ImageEdit,
            req.model.as_str(),
            Some(prompt_label.clone()),
        );
        job.status = JobStatus::Running;
        self.reserve_spend_job(store, &mut job, pre_cost.estimated_usd)?;

        let payload = match self.build_image_decompose_payload(&req) {
            Ok(p) => p,
            Err(e) => return self.fail_job_err(job, store, e),
        };
        let body = match self.post_interaction(&payload).await {
            Ok(v) => v,
            Err(e) => return self.fail_job_err(job, store, e),
        };
        job.upstream_request_id = body.get("id").and_then(Value::as_str).map(str::to_string);
        let extracted = extract_interaction_media(&body, "image");
        if extracted.is_empty() {
            return self.fail_job_err(
                job,
                store,
                Error::other("Google layer decomposition succeeded but returned no layer images"),
            );
        }

        let job_dir = match library.ensure_job_dir(&job.job_id) {
            Ok(d) => d,
            Err(e) => return self.fail_job_err(job, store, e),
        };
        let _ = library.write_prompt(&job_dir, &prompt_label);
        let assets = match self
            .persist_extracted_images(&job.job_id, &job_dir, extracted)
            .await
        {
            Ok(a) => a,
            Err(e) => return self.fail_job_err(job, store, e),
        };
        let actual_cost = estimate::estimate_image_with_resolution(
            req.model,
            assets.len().max(1) as u32,
            req.resolution.as_deref(),
        );

        job.ok = true;
        job.status = JobStatus::Done;
        job.assets = assets;
        job.usage = Some(UsageInfo {
            estimated_usd: Some(actual_cost.estimated_usd),
            upstream_ticks: None,
        });
        job.completed_at = Some(Utc::now());
        let _ = library.write_meta(&job_dir, &job);
        if let Some(s) = store {
            s.upsert_result(&job)?;
        }
        info!(job_id = %job.job_id, layers = job.assets.len(), "Google image decompose done");
        Ok(job)
    }

    pub async fn image_upscale(
        &self,
        req: ImageUpscaleRequest,
        library: &Library,
        store: Option<&JobStore>,
    ) -> Result<JobResult> {
        if !models::get(req.model).capabilities.upscale {
            return Err(Error::invalid_mode(format!(
                "direct upscale is only supported on gemini-nano-banana-3 (got {})",
                req.model.as_str()
            )));
        }
        validate_image(req.model, true, None, Some(&req.resolution), None, 1, 1)?;
        let cost = estimate::estimate_image_with_resolution(req.model, 1, Some(&req.resolution));
        self.check_rate()?;

        let prompt_label = format!("upscale to {}", req.resolution);
        let mut job = jobs::pending_job(
            JobMode::ImageEdit,
            req.model.as_str(),
            Some(prompt_label.clone()),
        );
        job.status = JobStatus::Running;
        self.reserve_spend_job(store, &mut job, cost.estimated_usd)?;

        let payload = match self.build_image_upscale_payload(&req) {
            Ok(p) => p,
            Err(e) => return self.fail_job_err(job, store, e),
        };
        let body = match self.post_interaction(&payload).await {
            Ok(v) => v,
            Err(e) => return self.fail_job_err(job, store, e),
        };
        job.upstream_request_id = body.get("id").and_then(Value::as_str).map(str::to_string);
        let extracted = extract_interaction_media(&body, "image");
        if extracted.is_empty() {
            return self.fail_job_err(
                job,
                store,
                Error::other("Google image upscale succeeded but returned no image data"),
            );
        }

        let job_dir = match library.ensure_job_dir(&job.job_id) {
            Ok(d) => d,
            Err(e) => return self.fail_job_err(job, store, e),
        };
        let _ = library.write_prompt(&job_dir, &prompt_label);
        let assets = match self
            .persist_extracted_images(&job.job_id, &job_dir, extracted)
            .await
        {
            Ok(a) => a,
            Err(e) => return self.fail_job_err(job, store, e),
        };

        job.ok = true;
        job.status = JobStatus::Done;
        job.assets = assets;
        job.usage = Some(UsageInfo {
            estimated_usd: Some(cost.estimated_usd),
            upstream_ticks: None,
        });
        job.completed_at = Some(Utc::now());
        let _ = library.write_meta(&job_dir, &job);
        if let Some(s) = store {
            s.upsert_result(&job)?;
        }
        info!(job_id = %job.job_id, res = %req.resolution, "Google image upscale done");
        Ok(job)
    }

    pub(crate) fn build_music_generate_payload(
        &self,
        req: &crate::audio_gen::MusicGenerateRequest,
        resolved_prev_id: Option<&str>,
    ) -> Result<Value> {
        let mut prompt = req.style.trim().to_string();
        let mut hints = Vec::new();
        if req.instrumental {
            hints.push("Instrumental only (no vocals)".to_string());
        }
        if let Some(dur) = req.duration_s {
            let clamped = dur.clamp(45.0, 300.0).round() as u32;
            hints.push(format!("Target duration: ~{clamped} seconds"));
        }
        if let Some(bpm) = req.bpm {
            hints.push(format!("Tempo: {bpm} BPM"));
        }
        if let Some(key) = req
            .key_scale
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            hints.push(format!("Key: {key}"));
        }
        if let Some(ts) = req
            .time_signature
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            hints.push(format!("Time signature: {ts}"));
        }
        if let Some(lang) = req
            .vocal_language
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            hints.push(format!("Vocal language: {lang}"));
        }
        if !hints.is_empty() {
            prompt.push_str("\n\nMusical constraints: ");
            prompt.push_str(&hints.join(" · "));
            prompt.push('.');
        }
        if let Some(lyrics) = req
            .lyrics
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            prompt.push_str("\n\nLyrics / Structure:\n");
            prompt.push_str(lyrics);
        }

        let input = if let Some(ref_audio) = &req.reference_audio {
            let audio_part = self.media_ref_to_part(ref_audio, "audio")?;
            json!([
                { "type": "text", "text": prompt },
                audio_part
            ])
        } else {
            json!(prompt)
        };

        let mut payload = json!({
            "model": req.model.as_str(),
            "input": input,
            "background": true,
        });
        if let Some(prev) = resolved_prev_id.map(str::trim).filter(|s| !s.is_empty()) {
            payload["previous_interaction_id"] = json!(prev);
        }
        Ok(payload)
    }

    /// Generate or iteratively edit a 48 kHz stereo song via Google Lyria 4 (`/v1beta/interactions`).
    pub async fn music_generate(
        &self,
        req: &crate::audio_gen::MusicGenerateRequest,
        library: &Library,
        store: Option<&JobStore>,
    ) -> Result<JobResult> {
        let style = req.style.trim();
        if style.is_empty() {
            return Err(Error::invalid_mode("music style / prompt cannot be empty"));
        }
        let n = req.n.clamp(1, crate::audio_gen::MAX_AUDIO_TAKES);
        let resolved_prev = Self::resolve_previous_interaction(req.continue_job.as_deref(), store)?;
        let cost = estimate::estimate_open_audio(req.model, req.duration_s.unwrap_or(150.0), n);
        self.check_rate()?;

        let mut job = jobs::pending_job(
            JobMode::MusicGenerate,
            req.model.as_str(),
            Some(style.to_string()),
        );
        job.status = JobStatus::Running;
        self.reserve_spend_job(store, &mut job, cost.estimated_usd)?;

        let payload = match self.build_music_generate_payload(req, resolved_prev.as_deref()) {
            Ok(p) => p,
            Err(e) => return self.fail_job_err(job, store, e),
        };

        let mut extracted = Vec::new();
        let mut song_plans = Vec::new();
        for _ in 0..n {
            let mut body = match self.post_interaction(&payload).await {
                Ok(v) => v,
                Err(e) => return self.fail_job_err(job, store, e),
            };
            let iid = body.get("id").and_then(Value::as_str).map(str::to_string);
            if job.upstream_request_id.is_none() && iid.is_some() {
                job.upstream_request_id = iid.clone();
                if let Some(s) = store {
                    let _ = s.upsert_result(&job);
                }
            }
            let status = body
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("completed")
                .to_ascii_lowercase();
            if matches!(
                status.as_str(),
                "in_progress" | "running" | "pending" | "queued"
            ) {
                if let Some(ref poll_id) = iid {
                    let deadline = tokio::time::Instant::now() + self.poll_timeout;
                    let mut transient_failures = 0u32;
                    loop {
                        tokio::time::sleep(self.poll_interval).await;
                        body = match self.get_interaction(poll_id).await {
                            Ok(v) => {
                                transient_failures = 0;
                                v
                            }
                            Err(e) if e.is_transient_poll() && transient_failures < 3 => {
                                transient_failures += 1;
                                tracing::warn!(
                                    poll_id = %poll_id,
                                    attempt = transient_failures,
                                    error = %e,
                                    "transient Google Lyria 4 poll failure; retrying"
                                );
                                continue;
                            }
                            Err(e) => return self.fail_job_err(job, store, e),
                        };
                        let st = body
                            .get("status")
                            .and_then(Value::as_str)
                            .unwrap_or("in_progress")
                            .to_ascii_lowercase();
                        match st.as_str() {
                            "completed" | "done" => break,
                            "failed" | "error" | "cancelled" | "expired" => {
                                return self.fail_job_err(
                                    job,
                                    store,
                                    Error::other(format!(
                                        "Google Lyria 4 interaction {poll_id} ended with status '{st}': {}",
                                        body.to_string().chars().take(1200).collect::<String>()
                                    )),
                                );
                            }
                            _ => {
                                if tokio::time::Instant::now() >= deadline {
                                    job.ok = false;
                                    job.status = JobStatus::Running;
                                    job.error = Some(format!(
                                        "Google Lyria 4 interaction {poll_id} timed out after {}s; re-poll with job_wait / job_status",
                                        self.poll_timeout.as_secs()
                                    ));
                                    job.error_type = Some("timeout".into());
                                    job.completed_at = None;
                                    if let Some(s) = store {
                                        s.upsert_result(&job)?;
                                    }
                                    return Ok(job);
                                }
                            }
                        }
                    }
                }
            }
            let txt = extract_interaction_text(&body);
            if !txt.is_empty() {
                song_plans.push(txt);
            }
            extracted.extend(extract_interaction_media(&body, "audio"));
        }

        if extracted.is_empty() {
            return self.fail_job_err(
                job,
                store,
                Error::other("Google Lyria 4 completed but returned no audio data"),
            );
        }

        let job_dir = match library.ensure_job_dir(&job.job_id) {
            Ok(d) => d,
            Err(e) => return self.fail_job_err(job, store, e),
        };
        let _ = library.write_prompt(&job_dir, style);
        if !song_plans.is_empty() {
            let _ = std::fs::write(
                job_dir.join("song_plan.txt"),
                song_plans.join("\n\n---\n\n"),
            );
        }

        let mut assets = Vec::with_capacity(extracted.len());
        for (i, item) in extracted.into_iter().enumerate() {
            let bytes = if let Some(b64) = &item.data_b64 {
                match base64::engine::general_purpose::STANDARD.decode(b64) {
                    Ok(b) => b,
                    Err(e) => {
                        return self.fail_job_err(
                            job,
                            store,
                            Error::other(format!("google audio base64 decode: {e}")),
                        )
                    }
                }
            } else if let Some(uri) = &item.uri {
                match self.download_uri_bytes(uri).await {
                    Ok(b) => b,
                    Err(e) => return self.fail_job_err(job, store, e),
                }
            } else {
                continue;
            };
            if bytes.is_empty() {
                continue;
            }
            let ext = if bytes.starts_with(b"RIFF") {
                "wav"
            } else if bytes.starts_with(b"fLaC") {
                "flac"
            } else if bytes.starts_with(b"ID3")
                || (bytes.len() >= 2 && bytes[0] == 0xFF && (bytes[1] & 0xE0) == 0xE0)
            {
                "mp3"
            } else {
                match item.mime_type.as_deref() {
                    Some(m) if m.contains("wav") => "wav",
                    Some(m) if m.contains("flac") => "flac",
                    Some(m) if m.contains("ogg") => "ogg",
                    _ => "mp3",
                }
            };
            let dest = job_dir.join(format!("{i:02}.{ext}"));
            if let Err(e) = std::fs::write(&dest, &bytes) {
                return self.fail_job_err(job, store, Error::from(e));
            }
            let mime = item
                .mime_type
                .unwrap_or_else(|| library::mime_for_ext(ext).to_string());
            assets.push(Asset {
                id: AssetId::new(),
                kind: AssetKind::Audio,
                local_path: Some(dest.display().to_string()),
                content_url: Some(Library::content_url(&job.job_id, i)),
                upstream_url: item.uri,
                file_id: None,
                public_url: None,
                mime_type: Some(mime),
            });
        }

        if assets.is_empty() {
            return self.fail_job_err(
                job,
                store,
                Error::other("Google Lyria 4 returned audio descriptors with no readable bytes"),
            );
        }

        job.ok = true;
        job.status = JobStatus::Done;
        job.assets = assets;
        job.usage = Some(UsageInfo {
            estimated_usd: Some(cost.estimated_usd),
            upstream_ticks: None,
        });
        job.completed_at = Some(Utc::now());
        let meta = json!({
            "job_id": job.job_id.as_str(),
            "mode": job.mode.as_str(),
            "model": job.model,
            "upstream_request_id": job.upstream_request_id,
            "continue_job": req.continue_job,
            "style": style,
            "instrumental": req.instrumental,
            "song_plan": if song_plans.is_empty() { Value::Null } else { json!(song_plans.join("\n\n---\n\n")) },
            "created_at": job.created_at.to_rfc3339(),
        });
        let _ = library.write_meta(&job_dir, &meta);
        if let Some(s) = store {
            s.upsert_result(&job)?;
        }
        info!(
            job_id = %job.job_id,
            model = %job.model,
            takes = job.assets.len(),
            interaction_id = ?job.upstream_request_id,
            "Google Lyria 4 music generation done"
        );
        Ok(job)
    }

    pub(crate) fn build_video_generate_payload(
        &self,
        req: &VideoGenerateRequest,
        model: ModelId,
        duration: u32,
        background: bool,
    ) -> Result<Value> {
        let mut parts = Vec::new();
        if let Some(img) = &req.image {
            parts.push(self.media_ref_to_part(img, "image")?);
        }
        if let Some(lf) = &req.last_frame {
            parts.push(self.media_ref_to_part(lf, "image")?);
        }
        for r in &req.reference_images {
            parts.push(self.media_ref_to_part(r, "image")?);
        }

        let prompt_text = req
            .prompt
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| {
                if req.image.is_some() && req.last_frame.is_some() {
                    "Smoothly animate from the first image to the last image with coherent motion and cinematic lighting.".into()
                } else {
                    "Animate this image naturally with subtle cinematic motion and ambient sound."
                        .into()
                }
            });

        let input = if parts.is_empty() {
            json!(prompt_text)
        } else {
            parts.push(json!({ "type": "text", "text": prompt_text }));
            Value::Array(parts)
        };

        let mut rf = json!({
            "type": "video",
            "duration": format!("{duration}s"),
        });
        if let Some(ar) = req
            .aspect_ratio
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            rf["aspect_ratio"] = json!(ar);
        }
        if let Some(res) = req
            .resolution
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            rf["resolution"] = json!(res.to_ascii_lowercase());
        }

        let mut payload = json!({
            "model": model.as_str(),
            "input": input,
            "response_format": rf,
        });
        if background {
            payload["background"] = json!(true);
        }
        Ok(payload)
    }

    async fn post_interaction(&self, payload: &Value) -> Result<Value> {
        let url = format!("{}/interactions", self.base_url);
        debug!(%url, "POST Google interaction");
        let resp = self
            .http
            .post(&url)
            .headers(self.auth_headers()?)
            .json(payload)
            .send()
            .await?;
        let status = resp.status();
        let text = resp.text().await?;
        if !status.is_success() {
            return Err(Error::Upstream {
                status: status.as_u16(),
                body: text.chars().take(2000).collect(),
            });
        }
        Ok(serde_json::from_str(&text)?)
    }

    async fn get_interaction(&self, interaction_id: &str) -> Result<Value> {
        let url = format!("{}/interactions/{interaction_id}", self.base_url);
        let resp = self
            .http
            .get(&url)
            .headers(self.auth_headers()?)
            .send()
            .await?;
        let status = resp.status();
        let text = resp.text().await?;
        if !status.is_success() {
            return Err(Error::Upstream {
                status: status.as_u16(),
                body: text.chars().take(2000).collect(),
            });
        }
        Ok(serde_json::from_str(&text)?)
    }

    async fn download_uri_bytes(&self, uri: &str) -> Result<Vec<u8>> {
        let download_url = if uri.starts_with("files/") {
            format!("{}/{uri}:download?alt=media", self.base_url)
        } else if uri.contains("generativelanguage.googleapis.com") && !uri.contains("alt=media") {
            if uri.contains('?') {
                format!("{uri}&alt=media")
            } else {
                format!("{uri}?alt=media")
            }
        } else {
            uri.to_string()
        };
        let mut req = self.http.get(&download_url);
        if download_url.contains("generativelanguage.googleapis.com") {
            let key = HeaderValue::from_str(&self.api_key).map_err(|_| {
                Error::config("Google API key contains characters illegal in HTTP header")
            })?;
            req = req.header("x-goog-api-key", key);
        }
        let resp = req.send().await?.error_for_status()?;
        Ok(resp.bytes().await?.to_vec())
    }

    async fn materialize_video_from_interaction(
        &self,
        mut job: JobResult,
        body: &Value,
        library: &Library,
        store: Option<&JobStore>,
        estimated_usd: Option<f64>,
    ) -> Result<JobResult> {
        let media = extract_interaction_media(body, "video");
        let Some(first) = media.into_iter().next() else {
            let snippet: String = body.to_string().chars().take(400).collect();
            return self.fail_job_err(
                job,
                store,
                Error::other(format!(
                    "Google interaction completed but returned no video output: {snippet}"
                )),
            );
        };

        let bytes = if let Some(b64) = &first.data_b64 {
            match base64::engine::general_purpose::STANDARD.decode(b64) {
                Ok(b) => b,
                Err(e) => {
                    return self.fail_job_err(
                        job,
                        store,
                        Error::other(format!("google video base64 decode: {e}")),
                    )
                }
            }
        } else if let Some(uri) = &first.uri {
            match self.download_uri_bytes(uri).await {
                Ok(b) => b,
                Err(e) => return self.fail_job_err(job, store, e),
            }
        } else {
            return self.fail_job_err(
                job,
                store,
                Error::other("Google video output had neither data nor uri"),
            );
        };
        if bytes.is_empty() {
            return self.fail_job_err(
                job,
                store,
                Error::other("Google video output contained 0 bytes"),
            );
        }

        let job_dir = match library.ensure_job_dir(&job.job_id) {
            Ok(d) => d,
            Err(e) => return self.fail_job_err(job, store, e),
        };
        if let Some(p) = &job.prompt {
            let _ = library.write_prompt(&job_dir, p);
        }
        let dest = job_dir.join("00.mp4");
        if let Err(e) = std::fs::write(&dest, &bytes) {
            return self.fail_job_err(job, store, Error::from(e));
        }
        let _ = crate::craft_video::generate_thumb(&dest, &job_dir.join("thumb.jpg"));

        let asset = Asset {
            id: AssetId::new(),
            kind: AssetKind::Video,
            local_path: Some(dest.display().to_string()),
            content_url: Some(Library::content_url(&job.job_id, 0)),
            upstream_url: first.uri,
            file_id: None,
            public_url: None,
            mime_type: Some(first.mime_type.unwrap_or_else(|| "video/mp4".into())),
        };

        job.ok = true;
        job.status = JobStatus::Done;
        job.assets = vec![asset];
        job.usage = Some(UsageInfo {
            estimated_usd,
            upstream_ticks: None,
        });
        job.completed_at = Some(Utc::now());
        let _ = library.write_meta(&job_dir, &job);
        if let Some(s) = store {
            s.upsert_result(&job)?;
        }
        info!(job_id = %job.job_id, model = %job.model, "Google video job done");
        Ok(job)
    }

    async fn materialize_interaction_output(
        &self,
        mut job: JobResult,
        body: &Value,
        library: &Library,
        store: Option<&JobStore>,
        estimated_usd: Option<f64>,
    ) -> Result<JobResult> {
        if job.mode == JobMode::MusicGenerate {
            let media = extract_interaction_media(body, "audio");
            if media.is_empty() {
                return self.fail_job_err(
                    job,
                    store,
                    Error::other("Google Lyria 4 interaction completed with no audio data"),
                );
            }
            let job_dir = match library.ensure_job_dir(&job.job_id) {
                Ok(d) => d,
                Err(e) => return self.fail_job_err(job, store, e),
            };
            if let Some(p) = &job.prompt {
                let _ = library.write_prompt(&job_dir, p);
            }
            let txt = extract_interaction_text(body);
            if !txt.is_empty() {
                let _ = std::fs::write(job_dir.join("song_plan.txt"), &txt);
            }
            let mut assets = Vec::with_capacity(media.len());
            for (i, item) in media.into_iter().enumerate() {
                let bytes = if let Some(b64) = &item.data_b64 {
                    match base64::engine::general_purpose::STANDARD.decode(b64) {
                        Ok(b) => b,
                        Err(e) => {
                            return self.fail_job_err(
                                job,
                                store,
                                Error::other(format!("google audio base64 decode: {e}")),
                            )
                        }
                    }
                } else if let Some(uri) = &item.uri {
                    match self.download_uri_bytes(uri).await {
                        Ok(b) => b,
                        Err(e) => return self.fail_job_err(job, store, e),
                    }
                } else {
                    continue;
                };
                if bytes.is_empty() {
                    continue;
                }
                let ext = if bytes.starts_with(b"RIFF") {
                    "wav"
                } else if bytes.starts_with(b"fLaC") {
                    "flac"
                } else {
                    "mp3"
                };
                let dest = job_dir.join(format!("{i:02}.{ext}"));
                if let Err(e) = std::fs::write(&dest, &bytes) {
                    return self.fail_job_err(job, store, Error::from(e));
                }
                let mime = item
                    .mime_type
                    .unwrap_or_else(|| library::mime_for_ext(ext).to_string());
                assets.push(Asset {
                    id: AssetId::new(),
                    kind: AssetKind::Audio,
                    local_path: Some(dest.display().to_string()),
                    content_url: Some(Library::content_url(&job.job_id, i)),
                    upstream_url: item.uri,
                    file_id: None,
                    public_url: None,
                    mime_type: Some(mime),
                });
            }
            if assets.is_empty() {
                return self.fail_job_err(
                    job,
                    store,
                    Error::other("Google Lyria 4 audio assets contained 0 bytes"),
                );
            }
            job.ok = true;
            job.error = None;
            job.error_type = None;
            job.status = JobStatus::Done;
            job.assets = assets;
            job.usage = Some(UsageInfo {
                estimated_usd,
                upstream_ticks: None,
            });
            job.completed_at = Some(Utc::now());
            let _ = library.write_meta(&job_dir, &job);
            if let Some(s) = store {
                s.upsert_result(&job)?;
            }
            return Ok(job);
        }
        self.materialize_video_from_interaction(job, body, library, store, estimated_usd)
            .await
    }

    async fn poll_interaction_until_done(
        &self,
        mut job: JobResult,
        interaction_id: &str,
        library: &Library,
        store: Option<&JobStore>,
        estimated_usd: Option<f64>,
    ) -> Result<JobResult> {
        let deadline = std::time::Instant::now() + self.poll_timeout;
        let mut transient_failures = 0u32;
        loop {
            let body = match self.get_interaction(interaction_id).await {
                Ok(b) => {
                    transient_failures = 0;
                    b
                }
                Err(e) if e.is_transient_poll() && transient_failures < 3 => {
                    transient_failures += 1;
                    tracing::warn!(
                        interaction_id = %interaction_id,
                        attempt = transient_failures,
                        error = %e,
                        "transient Google interaction poll failure; retrying"
                    );
                    tokio::time::sleep(self.poll_interval).await;
                    continue;
                }
                Err(e) => return Err(e),
            };
            let status = body
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("in_progress")
                .to_ascii_lowercase();
            match status.as_str() {
                "completed" | "done" => {
                    return self
                        .materialize_interaction_output(job, &body, library, store, estimated_usd)
                        .await;
                }
                "failed" | "error" => {
                    return self.fail_job_err(
                        job,
                        store,
                        Error::Upstream {
                            status: 500,
                            body: body.to_string().chars().take(2000).collect(),
                        },
                    );
                }
                "cancelled" | "expired" => {
                    job.ok = false;
                    job.status = if status == "expired" {
                        JobStatus::Expired
                    } else {
                        JobStatus::Cancelled
                    };
                    job.error = Some(format!("upstream Google status: {status}"));
                    job.completed_at = Some(Utc::now());
                    if let Some(s) = store {
                        s.upsert_result(&job)?;
                    }
                    return Ok(job);
                }
                _ => {}
            }
            if std::time::Instant::now() >= deadline {
                job.ok = false;
                job.status = JobStatus::Running;
                job.error = Some(format!(
                    "poll timeout after {}s (last Google status: {status}); re-poll with job_wait / job_status",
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

    fn fail_job_err(
        &self,
        mut job: JobResult,
        store: Option<&JobStore>,
        err: Error,
    ) -> Result<JobResult> {
        job.ok = false;
        job.status = JobStatus::Failed;
        job.error = Some(err.to_string());
        job.error_type = Some(match &err {
            Error::UpstreamTransport(_) => "transport".into(),
            Error::SpendLimit(_) => "spend_limit".into(),
            Error::RateLimit { .. } => "rate_limit".into(),
            Error::InvalidMode(_) => "invalid_mode".into(),
            Error::Serde(_) | Error::Other(_) => "parse".into(),
            _ => "upstream".into(),
        });
        job.completed_at = Some(Utc::now());
        if let Some(s) = store {
            let _ = s.upsert_result(&job);
        }
        Err(err)
    }
}

/// Extract image or video output blocks from a Google Interactions API response.
pub(crate) fn extract_interaction_media(body: &Value, expected_type: &str) -> Vec<ExtractedMedia> {
    let mut out = Vec::new();
    let push_part = |out: &mut Vec<ExtractedMedia>, part: &Value| {
        let ptype = part.get("type").and_then(Value::as_str);
        if ptype == Some(expected_type) {
            out.push(ExtractedMedia {
                data_b64: part.get("data").and_then(Value::as_str).map(str::to_string),
                uri: part.get("uri").and_then(Value::as_str).map(str::to_string),
                mime_type: part
                    .get("mime_type")
                    .and_then(Value::as_str)
                    .map(str::to_string),
            });
        } else if expected_type == "image" && ptype == Some("text") {
            // Nano Banana 3 `svg_layering` can emit raw `<svg ...>...</svg>` in a text part
            // alongside the raster preview PNG. Capture it cleanly as an `image/svg+xml` asset.
            if let Some(txt) = part.get("text").and_then(Value::as_str) {
                if let Some(start) = txt.find("<svg") {
                    if let Some(rel_end) = txt[start..].rfind("</svg>") {
                        let svg_slice = &txt[start..start + rel_end + "</svg>".len()];
                        out.push(ExtractedMedia {
                            data_b64: Some(
                                base64::engine::general_purpose::STANDARD
                                    .encode(svg_slice.as_bytes()),
                            ),
                            uri: None,
                            mime_type: Some("image/svg+xml".into()),
                        });
                    }
                }
            }
        }
    };

    if let Some(steps) = body.get("steps").and_then(Value::as_array) {
        for step in steps {
            if step.get("type").and_then(Value::as_str) == Some("model_output") {
                if let Some(content) = step.get("content").and_then(Value::as_array) {
                    for part in content {
                        push_part(&mut out, part);
                    }
                }
            }
        }
    }
    if out.is_empty() {
        if let Some(outputs) = body.get("outputs").and_then(Value::as_array) {
            for part in outputs {
                push_part(&mut out, part);
            }
        }
    }
    if out.is_empty() {
        let arr_key = match expected_type {
            "audio" => "output_audios",
            "video" => "output_videos",
            _ => "output_images",
        };
        if let Some(items) = body.get(arr_key).and_then(Value::as_array) {
            for part in items {
                out.push(ExtractedMedia {
                    data_b64: part.get("data").and_then(Value::as_str).map(str::to_string),
                    uri: part.get("uri").and_then(Value::as_str).map(str::to_string),
                    mime_type: part
                        .get("mime_type")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                });
            }
        }
    }
    if out.is_empty() {
        let key = match expected_type {
            "video" => "output_video",
            "audio" => "output_audio",
            _ => "output_image",
        };
        if let Some(obj) = body.get(key).and_then(Value::as_object) {
            out.push(ExtractedMedia {
                data_b64: obj.get("data").and_then(Value::as_str).map(str::to_string),
                uri: obj.get("uri").and_then(Value::as_str).map(str::to_string),
                mime_type: obj
                    .get("mime_type")
                    .and_then(Value::as_str)
                    .map(str::to_string),
            });
        }
    }
    out
}

/// Extract concatenated model text blocks (e.g. Lyria 4 Song Plan & lyrics) from an Interactions API response.
pub(crate) fn extract_interaction_text(body: &Value) -> String {
    let mut parts = Vec::new();
    let push_txt = |parts: &mut Vec<String>, part: &Value| {
        if part.get("type").and_then(Value::as_str) == Some("text") {
            if let Some(t) = part
                .get("text")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                parts.push(t.to_string());
            }
        }
    };
    if let Some(steps) = body.get("steps").and_then(Value::as_array) {
        for step in steps {
            if step.get("type").and_then(Value::as_str) == Some("model_output") {
                if let Some(content) = step.get("content").and_then(Value::as_array) {
                    for part in content {
                        push_txt(&mut parts, part);
                    }
                }
            }
        }
    }
    if parts.is_empty() {
        if let Some(outputs) = body.get("outputs").and_then(Value::as_array) {
            for part in outputs {
                push_txt(&mut parts, part);
            }
        }
    }
    if parts.is_empty() {
        if let Some(t) = body
            .get("output_text")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            parts.push(t.to_string());
        }
    }
    parts.join("\n")
}

#[async_trait]
impl MediaProvider for GoogleClient {
    fn id(&self) -> ProviderId {
        ProviderId::Google
    }

    async fn image_generate(
        &self,
        req: ImageGenerateRequest,
        library: &Library,
        store: Option<&JobStore>,
    ) -> Result<JobResult> {
        validate_image(
            req.model,
            false,
            req.aspect_ratio.as_deref(),
            req.resolution.as_deref(),
            req.quality,
            req.n,
            0,
        )?;
        let resolved_prev =
            Self::resolve_previous_interaction(req.previous_interaction_id.as_deref(), store)?;
        validate_image_extras(
            req.model,
            req.background,
            req.thinking_level,
            req.google_search,
            resolved_prev.is_some(),
        )?;
        validate_image_power_options(
            req.model,
            req.output_format,
            false,
            req.google_search,
            resolved_prev.is_some(),
        )?;
        let cost =
            estimate::estimate_image_with_resolution(req.model, req.n, req.resolution.as_deref());
        self.check_rate()?;

        let mut job = jobs::pending_job(
            JobMode::ImageGenerate,
            req.model.as_str(),
            Some(req.prompt.clone()),
        );
        job.status = JobStatus::Running;
        self.reserve_spend_job(store, &mut job, cost.estimated_usd)?;

        let payload = self.build_image_generate_payload(&req, resolved_prev.as_deref());
        let n = req.n.max(1) as usize;
        let mut extracted = Vec::new();
        for _ in 0..n {
            let body = match self.post_interaction(&payload).await {
                Ok(v) => v,
                Err(e) => return self.fail_job_err(job, store, e),
            };
            if job.upstream_request_id.is_none() {
                job.upstream_request_id =
                    body.get("id").and_then(Value::as_str).map(str::to_string);
            }
            extracted.extend(extract_interaction_media(&body, "image"));
        }
        if extracted.is_empty() {
            return self.fail_job_err(
                job,
                store,
                Error::other("Google interaction succeeded but returned no image data"),
            );
        }

        let job_dir = match library.ensure_job_dir(&job.job_id) {
            Ok(d) => d,
            Err(e) => return self.fail_job_err(job, store, e),
        };
        let _ = library.write_prompt(&job_dir, &req.prompt);
        let assets = match self
            .persist_extracted_images(&job.job_id, &job_dir, extracted)
            .await
        {
            Ok(a) => a,
            Err(e) => return self.fail_job_err(job, store, e),
        };

        job.ok = true;
        job.status = JobStatus::Done;
        job.assets = assets;
        job.usage = Some(UsageInfo {
            estimated_usd: Some(cost.estimated_usd),
            upstream_ticks: None,
        });
        job.completed_at = Some(Utc::now());
        let _ = library.write_meta(&job_dir, &job);
        if let Some(s) = store {
            s.upsert_result(&job)?;
        }
        info!(job_id = %job.job_id, model = %job.model, n = job.assets.len(), "Google image generate done");
        Ok(job)
    }

    async fn image_edit(
        &self,
        req: ImageEditRequest,
        library: &Library,
        store: Option<&JobStore>,
    ) -> Result<JobResult> {
        validate_image(
            req.model,
            true,
            req.aspect_ratio.as_deref(),
            req.resolution.as_deref(),
            req.quality,
            req.n,
            req.images.len(),
        )?;
        let resolved_prev =
            Self::resolve_previous_interaction(req.previous_interaction_id.as_deref(), store)?;
        validate_image_extras(
            req.model,
            req.background,
            req.thinking_level,
            req.google_search,
            resolved_prev.is_some(),
        )?;
        validate_image_power_options(
            req.model,
            req.output_format,
            req.mask.is_some(),
            req.google_search,
            resolved_prev.is_some(),
        )?;
        let cost =
            estimate::estimate_image_with_resolution(req.model, req.n, req.resolution.as_deref());
        self.check_rate()?;

        let mut job = jobs::pending_job(
            JobMode::ImageEdit,
            req.model.as_str(),
            Some(req.prompt.clone()),
        );
        job.status = JobStatus::Running;
        self.reserve_spend_job(store, &mut job, cost.estimated_usd)?;

        let payload = match self.build_image_edit_payload(&req, resolved_prev.as_deref()) {
            Ok(p) => p,
            Err(e) => return self.fail_job_err(job, store, e),
        };
        let n = req.n.max(1) as usize;
        let mut extracted = Vec::new();
        for _ in 0..n {
            let body = match self.post_interaction(&payload).await {
                Ok(v) => v,
                Err(e) => return self.fail_job_err(job, store, e),
            };
            if job.upstream_request_id.is_none() {
                job.upstream_request_id =
                    body.get("id").and_then(Value::as_str).map(str::to_string);
            }
            extracted.extend(extract_interaction_media(&body, "image"));
        }
        if extracted.is_empty() {
            return self.fail_job_err(
                job,
                store,
                Error::other("Google image edit succeeded but returned no image data"),
            );
        }

        let job_dir = match library.ensure_job_dir(&job.job_id) {
            Ok(d) => d,
            Err(e) => return self.fail_job_err(job, store, e),
        };
        let _ = library.write_prompt(&job_dir, &req.prompt);
        let assets = match self
            .persist_extracted_images(&job.job_id, &job_dir, extracted)
            .await
        {
            Ok(a) => a,
            Err(e) => return self.fail_job_err(job, store, e),
        };

        job.ok = true;
        job.status = JobStatus::Done;
        job.assets = assets;
        job.usage = Some(UsageInfo {
            estimated_usd: Some(cost.estimated_usd),
            upstream_ticks: None,
        });
        job.completed_at = Some(Utc::now());
        let _ = library.write_meta(&job_dir, &job);
        if let Some(s) = store {
            s.upsert_result(&job)?;
        }
        Ok(job)
    }

    async fn video_generate(
        &self,
        req: VideoGenerateRequest,
        library: &Library,
        store: Option<&JobStore>,
        wait: bool,
    ) -> Result<JobResult> {
        let model = req.model.unwrap_or(ModelId::GeminiOmni12Flash);
        let keyframe_timestamps: Vec<f64> = req.keyframes.iter().map(|k| k.timestamp_s).collect();
        let has_voice_id_audio = req
            .reference_audios
            .iter()
            .any(|a| matches!(a, crate::types::AudioReference::VoiceId(_)));
        let has_media_audio = req
            .reference_audios
            .iter()
            .any(|a| matches!(a, crate::types::AudioReference::Media(_)));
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
        let has_any_pin = req.image.is_some() || req.last_frame.is_some();
        if !has_any_pin
            && req
                .prompt
                .as_deref()
                .map(|s| s.trim().is_empty())
                .unwrap_or(true)
        {
            return Err(Error::invalid_mode(
                "text-to-video requires a non-empty prompt",
            ));
        }

        let duration = req.duration.unwrap_or(8).clamp(3, 15);
        let cost = estimate::estimate_video(model, duration, req.resolution.as_deref());
        self.check_rate()?;

        let mut job = jobs::pending_job(JobMode::VideoGenerate, model.as_str(), req.prompt.clone());
        job.status = JobStatus::Running;
        self.reserve_spend_job(store, &mut job, cost.estimated_usd)?;

        let payload = match self.build_video_generate_payload(&req, model, duration, true) {
            Ok(p) => p,
            Err(e) => return self.fail_job_err(job, store, e),
        };
        let body = match self.post_interaction(&payload).await {
            Ok(v) => v,
            Err(e) => return self.fail_job_err(job, store, e),
        };
        let interaction_id = body.get("id").and_then(Value::as_str).map(str::to_string);
        job.upstream_request_id = interaction_id.clone();
        if let Some(s) = store {
            s.upsert_result(&job)?;
        }

        let status = body
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("completed")
            .to_ascii_lowercase();

        if status == "completed" || status == "done" {
            return self
                .materialize_video_from_interaction(
                    job,
                    &body,
                    library,
                    store,
                    Some(cost.estimated_usd),
                )
                .await;
        }

        if !wait {
            job.status = JobStatus::Pending;
            job.usage = Some(UsageInfo {
                estimated_usd: Some(cost.estimated_usd),
                upstream_ticks: None,
            });
            if let Some(s) = store {
                s.upsert_result(&job)?;
            }
            return Ok(job);
        }

        let Some(iid) = interaction_id else {
            return self.fail_job_err(
                job,
                store,
                Error::other("Google interaction did not complete and returned no id to poll"),
            );
        };
        self.poll_interaction_until_done(job, &iid, library, store, Some(cost.estimated_usd))
            .await
    }

    async fn video_edit(
        &self,
        req: VideoEditRequest,
        library: &Library,
        store: Option<&JobStore>,
        wait: bool,
    ) -> Result<JobResult> {
        let model = req.model.unwrap_or(ModelId::GeminiOmni12Flash);
        if !models::get(model).capabilities.video_edit {
            return Err(Error::invalid_mode(format!(
                "{} does not support video edit",
                model.as_str()
            )));
        }
        let cost = estimate::estimate_video(model, 8, Some("720p"));
        self.check_rate()?;

        let mut job =
            jobs::pending_job(JobMode::VideoEdit, model.as_str(), Some(req.prompt.clone()));
        job.status = JobStatus::Running;
        self.reserve_spend_job(store, &mut job, cost.estimated_usd)?;

        let vid_part = match self.media_ref_to_part(&req.video, "video") {
            Ok(v) => v,
            Err(e) => return self.fail_job_err(job, store, e),
        };
        let payload = json!({
            "model": model.as_str(),
            "input": [
                vid_part,
                { "type": "text", "text": req.prompt }
            ],
            "response_format": { "type": "video" },
            "background": true
        });

        let body = match self.post_interaction(&payload).await {
            Ok(v) => v,
            Err(e) => return self.fail_job_err(job, store, e),
        };
        let interaction_id = body.get("id").and_then(Value::as_str).map(str::to_string);
        job.upstream_request_id = interaction_id.clone();
        if let Some(s) = store {
            s.upsert_result(&job)?;
        }
        let status = body
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("completed")
            .to_ascii_lowercase();
        if status == "completed" || status == "done" {
            return self
                .materialize_video_from_interaction(
                    job,
                    &body,
                    library,
                    store,
                    Some(cost.estimated_usd),
                )
                .await;
        }
        if !wait {
            job.status = JobStatus::Pending;
            job.usage = Some(UsageInfo {
                estimated_usd: Some(cost.estimated_usd),
                upstream_ticks: None,
            });
            if let Some(s) = store {
                s.upsert_result(&job)?;
            }
            return Ok(job);
        }
        let Some(iid) = interaction_id else {
            return self.fail_job_err(
                job,
                store,
                Error::other("Google video edit did not return an interaction id"),
            );
        };
        self.poll_interaction_until_done(job, &iid, library, store, Some(cost.estimated_usd))
            .await
    }

    async fn video_extend(
        &self,
        req: VideoExtendRequest,
        library: &Library,
        store: Option<&JobStore>,
        wait: bool,
    ) -> Result<JobResult> {
        let model = req.model.unwrap_or(ModelId::GeminiOmni12Flash);
        if !models::get(model).capabilities.video_extend {
            return Err(Error::invalid_mode(format!(
                "{} does not support video extend",
                model.as_str()
            )));
        }
        let duration = req.duration.unwrap_or(6);
        if !(3..=10).contains(&duration) {
            return Err(Error::invalid_mode(format!(
                "gemini-omni-1.2-flash video extend duration must be 3–10s (got {duration})"
            )));
        }
        let cost = estimate::estimate_video(model, duration, Some("720p"));
        self.check_rate()?;

        let mut job = jobs::pending_job(
            JobMode::VideoExtend,
            model.as_str(),
            Some(req.prompt.clone()),
        );
        job.status = JobStatus::Running;
        self.reserve_spend_job(store, &mut job, cost.estimated_usd)?;

        let vid_part = match self.media_ref_to_part(&req.video, "video") {
            Ok(v) => v,
            Err(e) => return self.fail_job_err(job, store, e),
        };
        let prompt = format!("Continue and extend this video smoothly: {}", req.prompt);
        let payload = json!({
            "model": model.as_str(),
            "input": [
                vid_part,
                { "type": "text", "text": prompt }
            ],
            "response_format": {
                "type": "video",
                "duration": format!("{duration}s")
            },
            "background": true
        });

        let body = match self.post_interaction(&payload).await {
            Ok(v) => v,
            Err(e) => return self.fail_job_err(job, store, e),
        };
        let interaction_id = body.get("id").and_then(Value::as_str).map(str::to_string);
        job.upstream_request_id = interaction_id.clone();
        if let Some(s) = store {
            s.upsert_result(&job)?;
        }
        let status = body
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("completed")
            .to_ascii_lowercase();
        if status == "completed" || status == "done" {
            return self
                .materialize_video_from_interaction(
                    job,
                    &body,
                    library,
                    store,
                    Some(cost.estimated_usd),
                )
                .await;
        }
        if !wait {
            job.status = JobStatus::Pending;
            job.usage = Some(UsageInfo {
                estimated_usd: Some(cost.estimated_usd),
                upstream_ticks: None,
            });
            if let Some(s) = store {
                s.upsert_result(&job)?;
            }
            return Ok(job);
        }
        let Some(iid) = interaction_id else {
            return self.fail_job_err(
                job,
                store,
                Error::other("Google video extend did not return an interaction id"),
            );
        };
        self.poll_interaction_until_done(job, &iid, library, store, Some(cost.estimated_usd))
            .await
    }

    async fn video_status_once(
        &self,
        job_id: &JobId,
        library: &Library,
        store: &JobStore,
    ) -> Result<JobResult> {
        let mut job = store
            .get(job_id)?
            .ok_or_else(|| Error::JobNotFound(job_id.to_string()))?;
        let Some(interaction_id) = job.upstream_request_id.clone() else {
            return Ok(job);
        };
        if matches!(
            job.status,
            JobStatus::Done | JobStatus::Failed | JobStatus::Expired | JobStatus::Cancelled
        ) {
            return Ok(job);
        }
        let body = self.get_interaction(&interaction_id).await?;
        let status = body
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("in_progress")
            .to_ascii_lowercase();
        match status.as_str() {
            "completed" | "done" => {
                let est = job.usage.as_ref().and_then(|u| u.estimated_usd);
                self.materialize_interaction_output(job, &body, library, Some(store), est)
                    .await
            }
            "failed" | "error" => {
                job.ok = false;
                job.status = JobStatus::Failed;
                job.error = Some(body.to_string().chars().take(2000).collect());
                job.error_type = Some("upstream".into());
                job.completed_at = Some(Utc::now());
                store.upsert_result(&job)?;
                Ok(job)
            }
            "cancelled" | "expired" => {
                job.ok = false;
                job.status = if status == "expired" {
                    JobStatus::Expired
                } else {
                    JobStatus::Cancelled
                };
                job.error = Some(format!("upstream Google status: {status}"));
                job.completed_at = Some(Utc::now());
                store.upsert_result(&job)?;
                Ok(job)
            }
            _ => {
                job.status = JobStatus::Pending;
                store.upsert_result(&job)?;
                Ok(job)
            }
        }
    }

    async fn video_wait(
        &self,
        job_id: &JobId,
        library: &Library,
        store: &JobStore,
    ) -> Result<JobResult> {
        let mut job = store
            .get(job_id)?
            .ok_or_else(|| Error::JobNotFound(job_id.to_string()))?;
        let interaction_id = job
            .upstream_request_id
            .clone()
            .ok_or_else(|| Error::other("job has no upstream interaction id to poll"))?;
        if matches!(
            job.status,
            JobStatus::Done | JobStatus::Failed | JobStatus::Expired | JobStatus::Cancelled
        ) {
            return Ok(job);
        }
        job.status = JobStatus::Running;
        store.upsert_result(&job)?;
        let est = job.usage.as_ref().and_then(|u| u.estimated_usd);
        self.poll_interaction_until_done(job, &interaction_id, library, Some(store), est)
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dummy_google() -> GoogleClient {
        GoogleClient {
            http: Client::new(),
            base_url: "https://generativelanguage.googleapis.com/v1beta".into(),
            api_key: "AIza-test".into(),
            api_revision: "2026-05-20".into(),
            poll_interval: Duration::from_secs(1),
            poll_timeout: Duration::from_secs(30),
            limits: crate::config::LimitsConfig::default(),
            local_rate: None,
        }
    }

    #[test]
    fn builds_interactions_payload_for_nano_banana_and_omni() {
        let g = dummy_google();
        let img_req = ImageGenerateRequest {
            prompt: "a neon owl".into(),
            model: ModelId::GeminiNanoBanana3,
            n: 1,
            aspect_ratio: Some("8:1".into()),
            resolution: Some("8k".into()),
            quality: None,
            response_format: crate::client::ResponseFormat::Url,
            background: Some(ImageBackground::Transparent),
            thinking_level: Some(ThinkingLevel::High),
            google_search: true,
            previous_interaction_id: Some("v1_prev_turn".into()),
            output_format: ImageOutputFormat::Png,
        };
        let p = g.build_image_generate_payload(&img_req, Some("v1_prev_turn"));
        assert_eq!(p["model"], "gemini-nano-banana-3");
        assert_eq!(p["response_format"]["type"], "image");
        assert_eq!(p["response_format"]["aspect_ratio"], "8:1");
        assert_eq!(p["response_format"]["image_size"], "8K");
        assert_eq!(p["response_format"]["background"], "transparent");
        assert_eq!(p["generation_config"]["thinking_level"], "high");
        assert_eq!(p["tools"][0]["type"], "google_search");
        assert_eq!(p["previous_interaction_id"], "v1_prev_turn");

        let svg_req = ImageGenerateRequest {
            prompt: "editorial poster".into(),
            model: ModelId::GeminiNanoBanana3,
            n: 1,
            aspect_ratio: Some("3:4".into()),
            resolution: Some("2k".into()),
            quality: None,
            response_format: crate::client::ResponseFormat::Url,
            background: None,
            thinking_level: Some(ThinkingLevel::Medium),
            google_search: false,
            previous_interaction_id: None,
            output_format: ImageOutputFormat::Svg,
        };
        let sp = g.build_image_generate_payload(&svg_req, None);
        assert_eq!(sp["response_format"]["mime_type"], "image/png");
        assert_eq!(
            sp["generation_config"]["image_config"]["task"],
            "svg_layering"
        );
        assert_eq!(sp["response_modalities"], json!(["text", "image"]));

        let make_png = |w: u32, h: u32| -> String {
            let mut buf = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
            buf.extend_from_slice(&13u32.to_be_bytes());
            buf.extend_from_slice(b"IHDR");
            buf.extend_from_slice(&w.to_be_bytes());
            buf.extend_from_slice(&h.to_be_bytes());
            buf.extend_from_slice(&[8, 6, 0, 0, 0]);
            format!(
                "data:image/png;base64,{}",
                base64::engine::general_purpose::STANDARD.encode(buf)
            )
        };
        let mask_ok = ImageEditRequest {
            prompt: "replace masked area with brass compass".into(),
            model: ModelId::GeminiNanoBanana3,
            images: vec![MediaRef::Url {
                url: make_png(64, 64),
            }],
            mask: Some(MediaRef::Url {
                url: make_png(64, 64),
            }),
            n: 1,
            aspect_ratio: None,
            resolution: Some("2k".into()),
            quality: None,
            response_format: crate::client::ResponseFormat::Url,
            background: None,
            thinking_level: None,
            google_search: false,
            previous_interaction_id: None,
            output_format: ImageOutputFormat::Png,
        };
        let mp = g.build_image_edit_payload(&mask_ok, None).unwrap();
        assert_eq!(
            mp["input"][0]["annotations"][0]["reference_type"],
            "base_image"
        );
        assert_eq!(mp["input"][1]["annotations"][0]["reference_type"], "mask");

        let mut mask_bad = mask_ok.clone();
        mask_bad.mask = Some(MediaRef::Url {
            url: make_png(32, 32),
        });
        assert!(g.build_image_edit_payload(&mask_bad, None).is_err());

        let decomp = g
            .build_image_decompose_payload(&ImageDecomposeRequest {
                image: MediaRef::Url {
                    url: make_png(64, 64),
                },
                prompt: None,
                model: ModelId::GeminiNanoBanana3,
                resolution: Some("2k".into()),
                thinking_level: None,
            })
            .unwrap();
        assert_eq!(decomp["response_format"]["mime_type"], "image/png");
        assert!(decomp["response_format"].get("background").is_none());
        assert!(decomp["response_format"].get("task").is_none());
        assert_eq!(decomp["generation_config"]["thinking_level"], "high");

        let up = g
            .build_image_upscale_payload(&ImageUpscaleRequest {
                image: MediaRef::Url {
                    url: make_png(64, 64),
                },
                model: ModelId::GeminiNanoBanana3,
                resolution: "8k".into(),
                gcs_uri: Some("gs://my-bucket/out".into()),
            })
            .unwrap();
        assert_eq!(up["generation_config"]["image_config"]["task"], "upscale");
        assert_eq!(up["response_format"]["image_size"], "8K");
        assert_eq!(up["response_format"]["delivery"], "uri");
        assert_eq!(up["response_format"]["gcs_uri"], "gs://my-bucket/out");

        let layers_body = json!({
            "id": "v1_layers",
            "output_images": [
                { "mime_type": "image/png", "data": "LAYER0" },
                { "mime_type": "image/png", "data": "LAYER1" },
                { "mime_type": "image/png", "data": "LAYER2" }
            ]
        });
        let layers = extract_interaction_media(&layers_body, "image");
        assert_eq!(layers.len(), 3);
        assert_eq!(layers[0].data_b64.as_deref(), Some("LAYER0"));
        assert_eq!(layers[2].data_b64.as_deref(), Some("LAYER2"));

        let vid_req = VideoGenerateRequest {
            prompt: Some("dolly zoom".into()),
            model: Some(ModelId::GeminiOmni12Flash),
            explicit_model: true,
            image: Some(MediaRef::Url {
                url: "data:image/png;base64,AAAA".into(),
            }),
            last_frame: Some(MediaRef::Url {
                url: "data:image/png;base64,BBBB".into(),
            }),
            keyframes: vec![],
            reference_images: vec![],
            reference_videos: vec![],
            reference_audios: vec![],
            duration: Some(8),
            aspect_ratio: Some("16:9".into()),
            resolution: Some("1080p".into()),
            seed: None,
            enable_transcription: None,
            control: None,
            timeline_guides: vec![],
            h3_omni: None,
        };
        let vp = g
            .build_video_generate_payload(&vid_req, ModelId::GeminiOmni12Flash, 8, true)
            .unwrap();
        assert_eq!(vp["model"], "gemini-omni-1.2-flash");
        assert_eq!(vp["background"], true);
        assert_eq!(vp["response_format"]["duration"], "8s");
        assert_eq!(vp["response_format"]["resolution"], "1080p");
        assert_eq!(vp["input"].as_array().unwrap().len(), 3);
        assert_eq!(vp["input"][0]["data"], "AAAA");
        assert_eq!(vp["input"][1]["data"], "BBBB");
    }

    #[test]
    fn extracts_media_from_steps_and_outputs() {
        let body = json!({
            "id": "v1_abc",
            "status": "completed",
            "steps": [
                { "type": "user_input", "content": [{"type": "text", "text": "hi"}] },
                { "type": "model_output", "content": [
                    { "type": "video", "mime_type": "video/mp4", "data": "AAAA" }
                ]}
            ]
        });
        let media = extract_interaction_media(&body, "video");
        assert_eq!(media.len(), 1);
        assert_eq!(media[0].data_b64.as_deref(), Some("AAAA"));
        assert_eq!(media[0].mime_type.as_deref(), Some("video/mp4"));
    }

    #[test]
    fn builds_lyria4_payload_with_audio_ref_and_multi_turn_and_extracts_song_plan() {
        let g = dummy_google();
        let req = crate::audio_gen::MusicGenerateRequest {
            model: ModelId::GoogleLyria4,
            style: "Dark Nordic acid techno with 303 bassline".into(),
            lyrics: Some("[Intro]\n[Drop]".into()),
            instrumental: true,
            duration_s: Some(150.0),
            bpm: Some(138),
            key_scale: Some("F# Phrygian".into()),
            time_signature: Some("4/4".into()),
            vocal_language: None,
            n: 1,
            seed: None,
            steps: None,
            thinking: None,
            reference_audio: Some(MediaRef::Url {
                url: "data:audio/wav;base64,UklGRg==".into(),
            }),
            continue_job: Some("v1_prev_lyria".into()),
            init_noise_level: None,
            repaint_start_s: None,
            repaint_end_s: None,
            output_format: None,
        };
        let payload = g
            .build_music_generate_payload(&req, Some("v1_prev_lyria"))
            .unwrap();
        assert_eq!(payload["model"], "lyria-4");
        assert_eq!(payload["previous_interaction_id"], "v1_prev_lyria");
        let arr = payload["input"].as_array().unwrap();
        assert_eq!(arr.len(), 2);
        assert_eq!(arr[0]["type"], "text");
        assert!(arr[0]["text"].as_str().unwrap().contains("138 BPM"));
        assert_eq!(arr[1]["type"], "audio");
        assert_eq!(arr[1]["mime_type"], "audio/wav");

        let resp = json!({
            "id": "v1_lyria_99",
            "status": "completed",
            "outputs": [
                { "type": "text", "text": "Song Plan: 138 BPM F# Phrygian\n[Intro] 0:00-0:25" },
                { "type": "audio", "mime_type": "audio/mpeg", "data": "SUQzBAAA" }
            ]
        });
        let audio = extract_interaction_media(&resp, "audio");
        assert_eq!(audio.len(), 1);
        assert_eq!(audio[0].mime_type.as_deref(), Some("audio/mpeg"));
        assert!(extract_interaction_text(&resp).contains("Song Plan: 138 BPM"));
    }

    #[test]
    fn inverted_svg_tags_in_text_do_not_panic() {
        let hostile = json!({
            "id": "v1_svg_bad",
            "status": "completed",
            "outputs": [
                { "type": "text", "text": "closing tag first </svg> then unclosed <svg width='10'>" }
            ]
        });
        let extracted = extract_interaction_media(&hostile, "image");
        assert!(
            extracted.is_empty(),
            "inverted </svg>...<svg must not panic or extract garbage"
        );

        let valid = json!({
            "id": "v1_svg_ok",
            "status": "completed",
            "outputs": [
                { "type": "text", "text": "note </svg> prefix <svg viewBox='0 0 10 10'><circle r='4'/></svg>" }
            ]
        });
        let extracted_ok = extract_interaction_media(&valid, "image");
        assert_eq!(extracted_ok.len(), 1);
        assert_eq!(extracted_ok[0].mime_type.as_deref(), Some("image/svg+xml"));
    }
}
