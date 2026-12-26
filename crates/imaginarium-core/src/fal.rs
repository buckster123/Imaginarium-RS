//! `fal.ai` Queue API client for MiniMax H3 (`minimax-h3-max`, `minimax-h3-lipsync`, `minimax-h3-turbo`).
//!
//! Supports:
//! - Dedicated portrait + audio lip-sync (`minimax/h3-max/lip-sync/image-to-video`, 5s–15m)
//! - Multimodal Reference-to-Video-Audio (`minimax/h3-max/reference-to-video`: ≤9 images, ≤3 videos, ≤3 audio clips)
//! - Image-to-Video-Audio & Text-to-Video-Audio (`minimax/h3-max/*`, `minimax/h3-max-turbo/*`)
//! - Presigned `fal.storage` binary uploads for `library:{job_id}` / local audio & video refs (avoiding base64 bloat)

use std::path::Path;
use std::time::Duration;

use async_trait::async_trait;
use base64::Engine as _;
use chrono::Utc;
use reqwest::header::{HeaderMap, HeaderValue, AUTHORIZATION, CONTENT_TYPE, USER_AGENT};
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
    normalize_h3_prompt_tags, validate_h3_prompt_tags, validate_video, ModelId, ProviderId,
    VideoValidation,
};
use crate::provider::MediaProvider;
use crate::rate_limit::RateLimiter;
use crate::types::{
    Asset, AssetId, AssetKind, AudioReference, JobId, JobMode, JobResult, JobStatus, MediaRef,
    UsageInfo,
};

const USER_AGENT_VALUE: &str = concat!("Imaginarium-RS/", env!("CARGO_PKG_VERSION"));
/// Inline small images as `data:` URIs; upload larger assets & all audio/video via `fal.storage`.
const INLINE_IMAGE_MAX_BYTES: usize = 256 * 1024;

#[derive(Clone)]
pub struct FalClient {
    http: Client,
    base_url: String,
    storage_url: String,
    api_key: String,
    auto_download: bool,
    poll_interval: Duration,
    poll_timeout: Duration,
    limits: crate::config::LimitsConfig,
    local_rate: Option<RateLimiter>,
}

impl FalClient {
    pub fn from_config(cfg: &Config) -> Result<Self> {
        let api_key = cfg.resolve_fal_api_key()?;
        let http = Client::builder()
            .user_agent(USER_AGENT_VALUE)
            .connect_timeout(Duration::from_secs(30))
            .timeout(Duration::from_secs(300))
            .build()?;
        Ok(Self {
            http,
            base_url: cfg.fal_base_url().to_string(),
            storage_url: cfg.fal_storage_url().to_string(),
            api_key,
            auto_download: cfg.storage.auto_download,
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

    /// Probe actual audio stem duration in seconds (ceiling, clamped `1..=900`) so
    /// `minimax-h3-lipsync` (billed per second of audio up to 15 min) cannot underestimate spend.
    fn probe_lipsync_audio_duration_s(req: &VideoGenerateRequest) -> Option<u32> {
        let media = req
            .reference_audios
            .first()
            .and_then(AudioReference::as_media)?;
        match media {
            MediaRef::Path { path } => crate::craft_video::probe_media(Path::new(path))
                .ok()
                .map(|p| p.duration_s)
                .filter(|&d| d.is_finite() && d > 0.0)
                .map(|d| (d.ceil() as u32).clamp(1, 900)),
            MediaRef::Url { url } if url.trim_start().starts_with("data:") => {
                let (bytes, ext) = library::decode_data_url_or_b64(url).ok()?;
                let tmp = std::env::temp_dir().join(format!(
                    "imaginarium-lipsync-probe-{}.{}",
                    ulid::Ulid::new(),
                    ext
                ));
                std::fs::write(&tmp, &bytes).ok()?;
                let dur = crate::craft_video::probe_media(&tmp)
                    .ok()
                    .map(|p| p.duration_s)
                    .filter(|&d| d.is_finite() && d > 0.0)
                    .map(|d| (d.ceil() as u32).clamp(1, 900));
                let _ = std::fs::remove_file(&tmp);
                dur
            }
            _ => None,
        }
    }

    fn auth_headers(&self) -> Result<HeaderMap> {
        let mut h = HeaderMap::new();
        let auth = format!("Key {}", self.api_key);
        let auth = HeaderValue::from_str(&auth).map_err(|_| {
            Error::config("FAL API key contains characters that are illegal in an HTTP header")
        })?;
        h.insert(AUTHORIZATION, auth);
        h.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        h.insert(USER_AGENT, HeaderValue::from_static(USER_AGENT_VALUE));
        Ok(h)
    }

    /// Resolve a [`MediaRef`] into a URL usable by `fal.ai` (uploads local/library
    /// files via `fal.storage` presigned PUT to avoid base64 JSON bloat).
    async fn resolve_fal_url(&self, media: &MediaRef, default_mime: &str) -> Result<String> {
        match media {
            MediaRef::Url { url } => Ok(url.clone()),
            MediaRef::FileId { file_id } => Err(Error::invalid_mode(format!(
                "xAI file id ({file_id}) cannot be sent to fal.ai; pass library:{{job_id}}, http(s) URL, or local file"
            ))),
            MediaRef::Path { path } => {
                let p = Path::new(path);
                let bytes = std::fs::read(p)
                    .map_err(|e| Error::other(format!("read media {}: {e}", p.display())))?;
                let mime = guess_mime_from_path(p, default_mime);
                if mime.starts_with("image/") && bytes.len() <= INLINE_IMAGE_MAX_BYTES {
                    let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
                    return Ok(format!("data:{mime};base64,{b64}"));
                }
                let file_name = p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("asset.bin");
                self.upload_to_fal_storage(file_name, mime, bytes).await
            }
        }
    }

    async fn upload_to_fal_storage(
        &self,
        file_name: &str,
        content_type: &str,
        bytes: Vec<u8>,
    ) -> Result<String> {
        let headers = self.auth_headers()?;
        let init_resp = self
            .http
            .post(&self.storage_url)
            .headers(headers)
            .json(&json!({
                "file_name": file_name,
                "content_type": content_type,
            }))
            .send()
            .await?;
        let status = init_resp.status();
        let text = init_resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(Error::Upstream {
                status: status.as_u16(),
                body: format!("fal.storage initiate failed: {text}"),
            });
        }
        let body: Value = serde_json::from_str(&text)
            .map_err(|e| Error::other(format!("fal.storage initiate JSON: {e}")))?;
        let upload_url = body
            .get("upload_url")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::other("fal.storage initiate missing upload_url"))?;
        let file_url = body
            .get("file_url")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::other("fal.storage initiate missing file_url"))?
            .to_string();

        let put_resp = self
            .http
            .put(upload_url)
            .header(CONTENT_TYPE, content_type)
            .body(bytes)
            .send()
            .await?;
        if !put_resp.status().is_success() {
            let s = put_resp.status().as_u16();
            let t = put_resp.text().await.unwrap_or_default();
            return Err(Error::Upstream {
                status: s,
                body: format!("fal.storage PUT failed: {t}"),
            });
        }
        debug!(file_url = %file_url, file_name, "uploaded media to fal.storage");
        Ok(file_url)
    }

    pub(crate) fn select_endpoint(model: ModelId, req: &VideoGenerateRequest) -> &'static str {
        match model {
            ModelId::MinimaxH3Lipsync => "minimax/h3-max/lip-sync/image-to-video",
            ModelId::MinimaxH3Turbo => {
                if req.image.is_some() {
                    "minimax/h3-max-turbo/image-to-video"
                } else {
                    "minimax/h3-max-turbo/text-to-video"
                }
            }
            _ => {
                if !req.reference_images.is_empty()
                    || !req.reference_videos.is_empty()
                    || !req.reference_audios.is_empty()
                {
                    "minimax/h3-max/reference-to-video"
                } else if req.image.is_some() {
                    "minimax/h3-max/image-to-video"
                } else {
                    "minimax/h3-max/text-to-video"
                }
            }
        }
    }

    async fn build_payload(
        &self,
        model: ModelId,
        req: &VideoGenerateRequest,
        normalized_prompt: &str,
    ) -> Result<Value> {
        if model == ModelId::MinimaxH3Lipsync {
            let img = req
                .image
                .as_ref()
                .ok_or_else(|| Error::invalid_mode("minimax-h3-lipsync requires image"))?;
            let aud = req
                .reference_audios
                .first()
                .and_then(AudioReference::as_media)
                .ok_or_else(|| {
                    Error::invalid_mode(
                        "minimax-h3-lipsync requires 1 audio clip in reference_audios",
                    )
                })?;
            let image_url = self.resolve_fal_url(img, "image/png").await?;
            let audio_url = self.resolve_fal_url(aud, "audio/wav").await?;
            let res = normalize_fal_lipsync_res(req.resolution.as_deref());
            let mut obj = json!({
                "image_url": image_url,
                "audio_url": audio_url,
                "resolution": res,
                "enable_transcription": req.enable_transcription.unwrap_or(true),
            });
            if let Some(seed) = req.seed {
                obj["seed"] = json!(seed);
            }
            return Ok(obj);
        }

        let is_ref2va = !req.reference_images.is_empty()
            || !req.reference_videos.is_empty()
            || !req.reference_audios.is_empty();
        let res = normalize_fal_video_res(req.resolution.as_deref());
        let duration = req.duration.unwrap_or(8).clamp(5, 15);
        let mut obj = json!({
            "prompt": normalized_prompt,
            "duration": duration,
            "resolution": res,
        });
        if let Some(ar) = req
            .aspect_ratio
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            obj["aspect_ratio"] = json!(ar);
        }
        if let Some(seed) = req.seed {
            obj["seed"] = json!(seed);
        }

        if is_ref2va {
            // Official 6-section Ref2VA prompts should pass straight through without rewrite.
            let expansion = if normalized_prompt.contains("subject_definitions:") {
                "disabled"
            } else {
                "balanced"
            };
            obj["prompt_expansion_mode"] = json!(expansion);
            if !req.reference_images.is_empty() {
                let mut urls = Vec::with_capacity(req.reference_images.len());
                for r in &req.reference_images {
                    urls.push(Value::String(self.resolve_fal_url(r, "image/png").await?));
                }
                obj["reference_image_urls"] = Value::Array(urls);
            }
            if !req.reference_videos.is_empty() {
                let mut urls = Vec::with_capacity(req.reference_videos.len());
                for r in &req.reference_videos {
                    urls.push(Value::String(self.resolve_fal_url(r, "video/mp4").await?));
                }
                obj["reference_video_urls"] = Value::Array(urls);
            }
            if !req.reference_audios.is_empty() {
                let mut urls = Vec::with_capacity(req.reference_audios.len());
                for a in &req.reference_audios {
                    let m = a.as_media().ok_or_else(|| {
                        Error::invalid_mode(
                            "MiniMax H3 requires audio media refs, not preset voice IDs",
                        )
                    })?;
                    urls.push(Value::String(self.resolve_fal_url(m, "audio/wav").await?));
                }
                obj["reference_audio_urls"] = Value::Array(urls);
            }
            if let Some(img) = &req.image {
                obj["start_image_url"] = json!(self.resolve_fal_url(img, "image/png").await?);
            }
            if let Some(mid) = req.keyframes.first() {
                obj["middle_image_url"] =
                    json!(self.resolve_fal_url(&mid.image, "image/png").await?);
            }
            if let Some(end) = &req.last_frame {
                obj["end_image_url"] = json!(self.resolve_fal_url(end, "image/png").await?);
            }
        } else if let Some(img) = &req.image {
            obj["image_url"] = json!(self.resolve_fal_url(img, "image/png").await?);
            if let Some(end) = &req.last_frame {
                obj["end_image_url"] = json!(self.resolve_fal_url(end, "image/png").await?);
            }
        }
        Ok(obj)
    }

    fn encode_upstream_ref(
        &self,
        endpoint: &str,
        request_id: &str,
        status_url: Option<&str>,
        response_url: Option<&str>,
    ) -> String {
        let s_url = status_url.map(str::to_string).unwrap_or_else(|| {
            format!(
                "{}/{}/requests/{}/status",
                self.base_url, endpoint, request_id
            )
        });
        let r_url = response_url
            .map(str::to_string)
            .unwrap_or_else(|| format!("{}/{}/requests/{}", self.base_url, endpoint, request_id));
        format!("fal|{request_id}|{s_url}|{r_url}")
    }

    fn decode_upstream_ref(raw: &str) -> Result<(String, String, String)> {
        let mut parts = raw.splitn(4, '|');
        let tag = parts.next().unwrap_or_default();
        if tag != "fal" {
            return Err(Error::other(format!(
                "invalid fal upstream_request_id format: {raw}"
            )));
        }
        let req_id = parts
            .next()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| Error::other("missing fal request_id"))?;
        let status_url = parts
            .next()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| Error::other("missing fal status_url"))?;
        let response_url = parts
            .next()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| Error::other("missing fal response_url"))?;
        Ok((req_id.into(), status_url.into(), response_url.into()))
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
        job.error_type = Some("fal_error".into());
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
        let upstream = job
            .upstream_request_id
            .clone()
            .ok_or_else(|| Error::other("fal job missing upstream_request_id"))?;
        let (_req_id, status_url, response_url) = Self::decode_upstream_ref(&upstream)?;
        let headers = self.auth_headers()?;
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
                body: format!("fal status poll failed: {text}"),
            });
        }
        let status_json: Value = serde_json::from_str(&text)
            .map_err(|e| Error::other(format!("fal status JSON: {e}")))?;
        let state = status_json
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("IN_PROGRESS")
            .to_ascii_uppercase();

        match state.as_str() {
            "IN_QUEUE" => {
                job.status = JobStatus::Pending;
                if let Some(s) = store {
                    s.upsert_result(&job)?;
                }
                Ok(job)
            }
            "IN_PROGRESS" => {
                job.status = JobStatus::Running;
                if let Some(s) = store {
                    s.upsert_result(&job)?;
                }
                Ok(job)
            }
            "FAILED" | "ERROR" | "CANCELLED" => {
                let msg = status_json
                    .get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("fal.ai job failed")
                    .to_string();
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
            "COMPLETED" => {
                let res_resp = self.http.get(&response_url).headers(headers).send().await?;
                let res_code = res_resp.status();
                let res_text = res_resp.text().await.unwrap_or_default();
                if !res_code.is_success() {
                    return Err(Error::Upstream {
                        status: res_code.as_u16(),
                        body: format!("fal result fetch failed: {res_text}"),
                    });
                }
                let res_json: Value = match serde_json::from_str(&res_text) {
                    Ok(v) => v,
                    Err(e) => {
                        return self.fail_job_err(
                            job,
                            store,
                            Error::other(format!("fal result JSON: {e}")),
                        )
                    }
                };
                let Some(video_url) = res_json
                    .pointer("/video/url")
                    .and_then(Value::as_str)
                    .or_else(|| res_json.get("url").and_then(Value::as_str))
                    .map(str::to_string)
                else {
                    return self.fail_job_err(
                        job,
                        store,
                        Error::other(format!("fal response missing video.url: {res_text}")),
                    );
                };

                let mut local_path: Option<String> = None;
                let mut content_url: Option<String> = None;
                let mut dl_err: Option<String> = None;
                if self.auto_download {
                    let dl_res: Result<(std::path::PathBuf, String)> = async {
                        let dir = library.ensure_job_dir(&job.job_id)?;
                        let out_path = dir.join("00.mp4");
                        library::download_url(&self.http, &video_url, &out_path).await?;
                        if std::fs::metadata(&out_path).map(|m| m.len()).unwrap_or(0) == 0 {
                            let _ = std::fs::remove_file(&out_path);
                            return Err(Error::other("fal video download produced 0 bytes"));
                        }
                        let _ =
                            crate::craft_video::generate_thumb(&out_path, &dir.join("thumb.jpg"));
                        if let Some(p) = &job.prompt {
                            let _ = library.write_prompt(&dir, p);
                        }
                        let _ = library.write_meta(
                            &dir,
                            &json!({
                                "provider": "fal",
                                "model": job.model,
                                "upstream_request_id": job.upstream_request_id,
                                "seed": res_json.get("seed"),
                                "duration": res_json.get("duration"),
                                "video_url": video_url,
                            }),
                        );
                        Ok((out_path.clone(), Library::content_url(&job.job_id, 0)))
                    }
                    .await;
                    match dl_res {
                        Ok((p, cu)) => {
                            local_path = Some(p.display().to_string());
                            content_url = Some(cu);
                        }
                        Err(e) => {
                            tracing::warn!(
                                job_id = %job.job_id,
                                error = %e,
                                "fal video auto_download failed; preserving upstream_url"
                            );
                            dl_err = Some(format!(
                                "auto_download failed; asset kept as upstream url only: {e}"
                            ));
                        }
                    }
                }

                // Reconcile actual billed duration (especially important for minimax-h3-lipsync).
                let actual_dur_s = res_json
                    .get("duration")
                    .and_then(|v| v.as_f64().or_else(|| v.as_u64().map(|u| u as f64)))
                    .or_else(|| {
                        local_path
                            .as_deref()
                            .and_then(|p| crate::craft_video::probe_media(Path::new(p)).ok())
                            .map(|m| m.duration_s)
                    })
                    .filter(|&d| d.is_finite() && d > 0.0);
                if let (Some(d), Ok(mid)) = (actual_dur_s, ModelId::parse(&job.model)) {
                    let actual_usd =
                        estimate::estimate_video(mid, (d.ceil() as u32).max(1), None).estimated_usd;
                    let prev_usd = job
                        .usage
                        .as_ref()
                        .and_then(|u| u.estimated_usd)
                        .unwrap_or(0.0);
                    job.usage = Some(UsageInfo {
                        estimated_usd: Some(actual_usd.max(prev_usd)),
                        upstream_ticks: None,
                    });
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
                    upstream_url: Some(video_url),
                    file_id: None,
                    public_url: None,
                    mime_type: Some("video/mp4".into()),
                }];
                if let Some(s) = store {
                    s.upsert_result(&job)?;
                }
                info!(job_id = %job.job_id, model = %job.model, "fal MiniMax H3 video completed");
                Ok(job)
            }
            other => {
                debug!(state = other, "unknown fal status; treating as running");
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
                    tracing::warn!(
                        job_id = %job.job_id,
                        attempt = transient_failures,
                        error = %e,
                        "transient fal status poll error; retrying"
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
impl MediaProvider for FalClient {
    fn id(&self) -> ProviderId {
        ProviderId::Fal
    }

    async fn image_generate(
        &self,
        _req: ImageGenerateRequest,
        _library: &Library,
        _store: Option<&JobStore>,
    ) -> Result<JobResult> {
        Err(Error::invalid_mode(
            "fal provider currently supports MiniMax H3 video & lip-sync models only",
        ))
    }

    async fn image_edit(
        &self,
        _req: ImageEditRequest,
        _library: &Library,
        _store: Option<&JobStore>,
    ) -> Result<JobResult> {
        Err(Error::invalid_mode(
            "fal provider currently supports MiniMax H3 video & lip-sync models only",
        ))
    }

    async fn video_generate(
        &self,
        req: VideoGenerateRequest,
        library: &Library,
        store: Option<&JobStore>,
        wait: bool,
    ) -> Result<JobResult> {
        let model = req.model.unwrap_or(ModelId::MinimaxH3Max);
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
        if model != ModelId::MinimaxH3Lipsync && raw_prompt.is_empty() {
            return Err(Error::invalid_mode(format!(
                "{} requires a non-empty prompt",
                model.as_str()
            )));
        }
        let normalized_prompt = normalize_h3_prompt_tags(raw_prompt);
        let img_count = req.reference_images.len() + usize::from(req.image.is_some());
        validate_h3_prompt_tags(
            &normalized_prompt,
            img_count,
            req.reference_videos.len(),
            req.reference_audios.len(),
        )?;

        let est_dur = if model == ModelId::MinimaxH3Lipsync {
            Self::probe_lipsync_audio_duration_s(&req)
                .map(|p| p.max(req.duration.unwrap_or(1)))
                .unwrap_or_else(|| req.duration.unwrap_or(8))
        } else {
            req.duration.unwrap_or(8)
        };
        let cost = estimate::estimate_video(model, est_dur, req.resolution.as_deref());
        self.check_rate()?;

        let mut job = jobs::pending_job(
            JobMode::VideoGenerate,
            model.as_str(),
            if normalized_prompt.is_empty() {
                Some("MiniMax H3 Lip-Sync".into())
            } else {
                Some(normalized_prompt.clone())
            },
        );
        job.status = JobStatus::Running;
        self.reserve_spend_job(store, &mut job, cost.estimated_usd)?;

        let endpoint = Self::select_endpoint(model, &req);
        let payload = match self.build_payload(model, &req, &normalized_prompt).await {
            Ok(p) => p,
            Err(e) => return self.fail_job_err(job, store, e),
        };
        let url = format!("{}/{}", self.base_url, endpoint);
        let headers = match self.auth_headers() {
            Ok(h) => h,
            Err(e) => return self.fail_job_err(job, store, e),
        };
        let resp = match self
            .http
            .post(&url)
            .headers(headers)
            .json(&payload)
            .send()
            .await
        {
            Ok(r) => r,
            Err(e) => return self.fail_job_err(job, store, Error::from(e)),
        };
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return self.fail_job_err(
                job,
                store,
                Error::Upstream {
                    status: status.as_u16(),
                    body: format!("fal submit ({endpoint}) failed: {text}"),
                },
            );
        }
        let body: Value = match serde_json::from_str(&text) {
            Ok(v) => v,
            Err(e) => {
                return self.fail_job_err(
                    job,
                    store,
                    Error::other(format!("fal submit JSON parse: {e}")),
                )
            }
        };
        let Some(request_id) = body.get("request_id").and_then(Value::as_str) else {
            return self.fail_job_err(
                job,
                store,
                Error::other(format!("fal submit response missing request_id: {text}")),
            );
        };
        let status_url = body.get("status_url").and_then(Value::as_str);
        let response_url = body.get("response_url").and_then(Value::as_str);
        job.upstream_request_id =
            Some(self.encode_upstream_ref(endpoint, request_id, status_url, response_url));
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
        _req: VideoEditRequest,
        _library: &Library,
        _store: Option<&JobStore>,
        _wait: bool,
    ) -> Result<JobResult> {
        Err(Error::invalid_mode(
            "video_edit is not supported on fal MiniMax H3 (pass reference_videos on video_generate for Ref2VA)",
        ))
    }

    async fn video_extend(
        &self,
        _req: VideoExtendRequest,
        _library: &Library,
        _store: Option<&JobStore>,
        _wait: bool,
    ) -> Result<JobResult> {
        Err(Error::invalid_mode(
            "video_extend is not supported on fal MiniMax H3 (extract tail frame and chain via image=)",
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

fn normalize_fal_lipsync_res(res: Option<&str>) -> &'static str {
    match res.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        Some("480p") => "480P",
        Some("1080p") => "1080P",
        Some("2k") => "2K",
        _ => "768P",
    }
}

fn normalize_fal_video_res(res: Option<&str>) -> &'static str {
    match res.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        Some("480p") => "480P",
        Some("1080p") => "1080P",
        Some("2k") => "2K",
        _ => "768P",
    }
}

fn guess_mime_from_path<'a>(path: &Path, fallback: &'a str) -> &'a str {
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    };
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn spawn_mock_fal() -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let base = format!("http://{addr}");
        let base_for_task = base.clone();
        let requests = Arc::new(Mutex::new(Vec::<String>::new()));
        let reqs_clone = Arc::clone(&requests);
        let polls = Arc::new(AtomicUsize::new(0));

        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let base_url = base_for_task.clone();
                let reqs = Arc::clone(&reqs_clone);
                let poll_count = Arc::clone(&polls);
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 65536];
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    let raw = String::from_utf8_lossy(&buf[..n]).to_string();
                    let first_line = raw.lines().next().unwrap_or("").to_string();
                    reqs.lock().unwrap().push(first_line.clone());

                    let (status, ctype, body): (&str, &str, Vec<u8>) = if first_line
                        .starts_with("POST /storage/initiate")
                    {
                        (
                            "200 OK",
                            "application/json",
                            json!({
                                "upload_url": format!("{base_url}/upload/put1"),
                                "file_url": format!("{base_url}/cdn/audio.wav"),
                            })
                            .to_string()
                            .into_bytes(),
                        )
                    } else if first_line.starts_with("PUT /upload/put1") {
                        ("200 OK", "text/plain", b"ok".to_vec())
                    } else if first_line.starts_with("POST /minimax/h3-max/lip-sync/image-to-video")
                    {
                        (
                                "200 OK",
                                "application/json",
                                json!({
                                    "request_id": "fal-req-123",
                                    "status_url": format!("{base_url}/minimax/h3-max/requests/fal-req-123/status"),
                                    "response_url": format!("{base_url}/minimax/h3-max/requests/fal-req-123"),
                                })
                                .to_string()
                                .into_bytes(),
                            )
                    } else if first_line
                        .starts_with("GET /minimax/h3-max/requests/fal-req-123/status")
                    {
                        let c = poll_count.fetch_add(1, Ordering::SeqCst);
                        let st = if c == 0 { "IN_PROGRESS" } else { "COMPLETED" };
                        (
                            "200 OK",
                            "application/json",
                            json!({ "status": st }).to_string().into_bytes(),
                        )
                    } else if first_line.starts_with("GET /minimax/h3-max/requests/fal-req-123 ") {
                        (
                            "200 OK",
                            "application/json",
                            json!({
                                "video": { "url": format!("{base_url}/cdn/out.mp4") },
                                "seed": 42,
                                "duration": 6.0,
                            })
                            .to_string()
                            .into_bytes(),
                        )
                    } else if first_line.starts_with("GET /cdn/out.mp4") {
                        ("200 OK", "video/mp4", b"FAKE_MP4_BYTES_FAL".to_vec())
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

        (base, requests)
    }

    #[tokio::test]
    async fn fal_lipsync_uploads_audio_polls_and_downloads_mp4() {
        let (base, reqs) = spawn_mock_fal().await;
        let tmp = tempfile::tempdir().unwrap();
        let audio_file = tmp.path().join("chorus.wav");
        std::fs::write(&audio_file, b"RIFF_FAKE_WAV").unwrap();

        let mut cfg = Config::default();
        cfg.fal.api_key = Some("test-fal-key".into());
        cfg.fal.base_url = base.clone();
        cfg.fal.storage_url = format!("{base}/storage/initiate");
        cfg.poll.interval_ms = 500;
        let client = FalClient::from_config(&cfg).unwrap().without_local_rate();
        let lib = Library::new(tmp.path().join("lib"));
        let store = JobStore::open(&tmp.path().join("jobs.db")).unwrap();

        let res = client
            .video_generate(
                VideoGenerateRequest {
                    prompt: None,
                    model: Some(ModelId::MinimaxH3Lipsync),
                    explicit_model: true,
                    image: Some(MediaRef::Url {
                        url: "https://example.test/castor.png".into(),
                    }),
                    last_frame: None,
                    keyframes: vec![],
                    reference_images: vec![],
                    reference_videos: vec![],
                    reference_audios: vec![AudioReference::Media(MediaRef::Path {
                        path: audio_file.display().to_string(),
                    })],
                    duration: Some(6),
                    aspect_ratio: None,
                    resolution: Some("768p".into()),
                    seed: Some(42),
                    enable_transcription: Some(true),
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
        assert_eq!(std::fs::read(local).unwrap(), b"FAKE_MP4_BYTES_FAL");
        let seen = reqs.lock().unwrap();
        assert!(seen.iter().any(|r| r.starts_with("POST /storage/initiate")));
        assert!(seen.iter().any(|r| r.starts_with("PUT /upload/put1")));
        assert!(seen
            .iter()
            .any(|r| r.starts_with("POST /minimax/h3-max/lip-sync/image-to-video")));
    }
}
