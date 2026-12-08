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
    ImageEditRequest, ImageGenerateRequest, VideoEditRequest, VideoExtendRequest,
    VideoGenerateRequest,
};
use crate::config::Config;
use crate::error::{Error, Result};
use crate::estimate;
use crate::jobs::{self, JobStore};
use crate::library::{self, Library};
use crate::models::{
    self, validate_image, validate_image_extras, validate_video, ImageBackground, ModelId,
    ProviderId, ThinkingLevel, VideoValidation,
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
        let http = Client::builder()
            .user_agent(USER_AGENT_VALUE)
            .connect_timeout(Duration::from_secs(30))
            .timeout(Duration::from_secs(420))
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

    fn check_spend(&self, store: Option<&JobStore>, this_job_usd: f64) -> Result<()> {
        let spent_today = if self.limits.max_usd_per_day.is_some() {
            if let Some(s) = store {
                let start = Utc::now()
                    .date_naive()
                    .and_hms_opt(0, 0, 0)
                    .map(|t| t.and_utc())
                    .unwrap_or_else(Utc::now);
                s.estimated_spend_since(start)?
            } else {
                0.0
            }
        } else {
            0.0
        };
        self.limits.check(this_job_usd, spent_today)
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
                    .unwrap_or(if part_type == "video" { "mp4" } else { "png" })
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
                    let mime = meta.split(';').next().unwrap_or(if part_type == "video" {
                        "video/mp4"
                    } else {
                        "image/png"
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
    ) {
        if let Some(bg) = background {
            rf["background"] = json!(bg.as_str());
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
        );
        payload["response_format"] = rf;
        payload
    }

    pub(crate) fn build_image_edit_payload(
        &self,
        req: &ImageEditRequest,
        resolved_prev_id: Option<&str>,
    ) -> Result<Value> {
        let mut input_parts = Vec::with_capacity(req.images.len() + 1);
        for img in &req.images {
            input_parts.push(self.media_ref_to_part(img, "image")?);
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
        );
        payload["response_format"] = rf;
        Ok(payload)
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
            base64::engine::general_purpose::STANDARD
                .decode(b64)
                .map_err(|e| Error::other(format!("google video base64 decode: {e}")))?
        } else if let Some(uri) = &first.uri {
            self.download_uri_bytes(uri).await?
        } else {
            return self.fail_job_err(
                job,
                store,
                Error::other("Google video output had neither data nor uri"),
            );
        };

        let job_dir = library.ensure_job_dir(&job.job_id)?;
        if let Some(p) = &job.prompt {
            let _ = library.write_prompt(&job_dir, p);
        }
        let dest = job_dir.join("00.mp4");
        std::fs::write(&dest, &bytes)?;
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

    async fn poll_interaction_until_done(
        &self,
        mut job: JobResult,
        interaction_id: &str,
        library: &Library,
        store: Option<&JobStore>,
        estimated_usd: Option<f64>,
    ) -> Result<JobResult> {
        let deadline = std::time::Instant::now() + self.poll_timeout;
        loop {
            let body = self.get_interaction(interaction_id).await?;
            let status = body
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("in_progress")
                .to_ascii_lowercase();
            match status.as_str() {
                "completed" | "done" => {
                    return self
                        .materialize_video_from_interaction(
                            job,
                            &body,
                            library,
                            store,
                            estimated_usd,
                        )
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
        if part.get("type").and_then(Value::as_str) == Some(expected_type) {
            out.push(ExtractedMedia {
                data_b64: part.get("data").and_then(Value::as_str).map(str::to_string),
                uri: part.get("uri").and_then(Value::as_str).map(str::to_string),
                mime_type: part
                    .get("mime_type")
                    .and_then(Value::as_str)
                    .map(str::to_string),
            });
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
        let key = if expected_type == "video" {
            "output_video"
        } else {
            "output_image"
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
        let cost =
            estimate::estimate_image_with_resolution(req.model, req.n, req.resolution.as_deref());
        self.check_rate()?;
        self.check_spend(store, cost.estimated_usd)?;

        let mut job = jobs::pending_job(
            JobMode::ImageGenerate,
            req.model.as_str(),
            Some(req.prompt.clone()),
        );
        job.status = JobStatus::Running;
        if let Some(s) = store {
            s.upsert_result(&job)?;
        }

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

        let job_dir = library.ensure_job_dir(&job.job_id)?;
        let _ = library.write_prompt(&job_dir, &req.prompt);
        let mut assets = Vec::with_capacity(extracted.len());
        for (i, item) in extracted.into_iter().enumerate() {
            let bytes = if let Some(b64) = &item.data_b64 {
                base64::engine::general_purpose::STANDARD
                    .decode(b64)
                    .map_err(|e| Error::other(format!("google image base64 decode: {e}")))?
            } else if let Some(uri) = &item.uri {
                self.download_uri_bytes(uri).await?
            } else {
                continue;
            };
            let ext = match item.mime_type.as_deref() {
                Some("image/jpeg") | Some("image/jpg") => "jpg",
                Some("image/webp") => "webp",
                _ => "png",
            };
            let dest = job_dir.join(format!("{i:02}.{ext}"));
            std::fs::write(&dest, &bytes)?;
            if i == 0 {
                let _ = crate::craft_video::generate_thumb(&dest, &job_dir.join("thumb.jpg"));
            }
            assets.push(Asset {
                id: AssetId::new(),
                kind: AssetKind::Image,
                local_path: Some(dest.display().to_string()),
                content_url: Some(Library::content_url(&job.job_id, i)),
                upstream_url: item.uri,
                file_id: None,
                public_url: None,
                mime_type: Some(item.mime_type.unwrap_or_else(|| "image/png".into())),
            });
        }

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
        let cost =
            estimate::estimate_image_with_resolution(req.model, req.n, req.resolution.as_deref());
        self.check_rate()?;
        self.check_spend(store, cost.estimated_usd)?;

        let mut job = jobs::pending_job(
            JobMode::ImageEdit,
            req.model.as_str(),
            Some(req.prompt.clone()),
        );
        job.status = JobStatus::Running;
        if let Some(s) = store {
            s.upsert_result(&job)?;
        }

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

        let job_dir = library.ensure_job_dir(&job.job_id)?;
        let _ = library.write_prompt(&job_dir, &req.prompt);
        let mut assets = Vec::with_capacity(extracted.len());
        for (i, item) in extracted.into_iter().enumerate() {
            let bytes = if let Some(b64) = &item.data_b64 {
                base64::engine::general_purpose::STANDARD
                    .decode(b64)
                    .map_err(|e| Error::other(format!("google image base64 decode: {e}")))?
            } else if let Some(uri) = &item.uri {
                self.download_uri_bytes(uri).await?
            } else {
                continue;
            };
            let ext = match item.mime_type.as_deref() {
                Some("image/jpeg") | Some("image/jpg") => "jpg",
                Some("image/webp") => "webp",
                _ => "png",
            };
            let dest = job_dir.join(format!("{i:02}.{ext}"));
            std::fs::write(&dest, &bytes)?;
            if i == 0 {
                let _ = crate::craft_video::generate_thumb(&dest, &job_dir.join("thumb.jpg"));
            }
            assets.push(Asset {
                id: AssetId::new(),
                kind: AssetKind::Image,
                local_path: Some(dest.display().to_string()),
                content_url: Some(Library::content_url(&job.job_id, i)),
                upstream_url: item.uri,
                file_id: None,
                public_url: None,
                mime_type: Some(item.mime_type.unwrap_or_else(|| "image/png".into())),
            });
        }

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
        validate_video(&VideoValidation {
            model,
            has_image: req.image.is_some(),
            has_last_frame: req.last_frame.is_some(),
            keyframe_timestamps: &keyframe_timestamps,
            reference_count: req.reference_images.len(),
            audio_count: req.reference_audios.len(),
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
        self.check_spend(store, cost.estimated_usd)?;

        let mut job = jobs::pending_job(JobMode::VideoGenerate, model.as_str(), req.prompt.clone());
        job.status = JobStatus::Running;
        if let Some(s) = store {
            s.upsert_result(&job)?;
        }

        let payload = match self.build_video_generate_payload(&req, model, duration, !wait) {
            Ok(p) => p,
            Err(e) => return self.fail_job_err(job, store, e),
        };
        let body = match self.post_interaction(&payload).await {
            Ok(v) => v,
            Err(e) => return self.fail_job_err(job, store, e),
        };
        let interaction_id = body.get("id").and_then(Value::as_str).map(str::to_string);
        job.upstream_request_id = interaction_id.clone();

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
        self.check_spend(store, cost.estimated_usd)?;

        let mut job =
            jobs::pending_job(JobMode::VideoEdit, model.as_str(), Some(req.prompt.clone()));
        job.status = JobStatus::Running;
        if let Some(s) = store {
            s.upsert_result(&job)?;
        }

        let vid_part = match self.media_ref_to_part(&req.video, "video") {
            Ok(v) => v,
            Err(e) => return self.fail_job_err(job, store, e),
        };
        let mut payload = json!({
            "model": model.as_str(),
            "input": [
                vid_part,
                { "type": "text", "text": req.prompt }
            ],
            "response_format": { "type": "video" }
        });
        if !wait {
            payload["background"] = json!(true);
        }

        let body = match self.post_interaction(&payload).await {
            Ok(v) => v,
            Err(e) => return self.fail_job_err(job, store, e),
        };
        let interaction_id = body.get("id").and_then(Value::as_str).map(str::to_string);
        job.upstream_request_id = interaction_id.clone();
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
        self.check_spend(store, cost.estimated_usd)?;

        let mut job = jobs::pending_job(
            JobMode::VideoExtend,
            model.as_str(),
            Some(req.prompt.clone()),
        );
        job.status = JobStatus::Running;
        if let Some(s) = store {
            s.upsert_result(&job)?;
        }

        let vid_part = match self.media_ref_to_part(&req.video, "video") {
            Ok(v) => v,
            Err(e) => return self.fail_job_err(job, store, e),
        };
        let prompt = format!("Continue and extend this video smoothly: {}", req.prompt);
        let mut payload = json!({
            "model": model.as_str(),
            "input": [
                vid_part,
                { "type": "text", "text": prompt }
            ],
            "response_format": {
                "type": "video",
                "duration": format!("{duration}s")
            }
        });
        if !wait {
            payload["background"] = json!(true);
        }

        let body = match self.post_interaction(&payload).await {
            Ok(v) => v,
            Err(e) => return self.fail_job_err(job, store, e),
        };
        let interaction_id = body.get("id").and_then(Value::as_str).map(str::to_string);
        job.upstream_request_id = interaction_id.clone();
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
                self.materialize_video_from_interaction(job, &body, library, Some(store), est)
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
            reference_audios: vec![],
            duration: Some(8),
            aspect_ratio: Some("16:9".into()),
            resolution: Some("1080p".into()),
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
}
