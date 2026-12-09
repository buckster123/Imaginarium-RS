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
use std::time::Duration;

use async_trait::async_trait;
use base64::Engine as _;
use chrono::Utc;
use reqwest::header::{HeaderMap, HeaderValue, AUTHORIZATION, USER_AGENT};
use reqwest::multipart::{Form, Part};
use reqwest::Client;
use serde_json::{json, Value};
use tracing::{debug, info};

use crate::client::{
    ImageEditRequest, ImageGenerateRequest, VideoEditRequest, VideoExtendRequest,
    VideoGenerateRequest,
};
use crate::config::Config;
use crate::error::{Error, Result};
use crate::jobs::{self, JobStore};
use crate::library::Library;
use crate::models::{
    h3_dimensions_for, normalize_h3_prompt_tags, validate_h3_prompt_tags, validate_video, ModelId,
    ProviderId, VideoValidation,
};
use crate::provider::MediaProvider;
use crate::types::{
    Asset, AssetId, AssetKind, AudioReference, JobId, JobMode, JobResult, JobStatus, MediaRef,
    UsageInfo,
};

const USER_AGENT_VALUE: &str = concat!("Imaginarium-RS/", env!("CARGO_PKG_VERSION"));

#[derive(Clone)]
pub struct MinimaxOmniClient {
    http: Client,
    base_url: String,
    api_key: Option<String>,
    model_name: String,
    default_steps: u32,
    default_flow_shift: f32,
    default_audio_flow_shift: f32,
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
            http,
            base_url: cfg.resolve_minimax_omni_url(),
            api_key: cfg.resolve_minimax_omni_token(),
            model_name: cfg.minimax_omni.model.clone(),
            default_steps: cfg.minimax_omni.default_steps.max(1),
            default_flow_shift: cfg.minimax_omni.default_flow_shift,
            default_audio_flow_shift: cfg.minimax_omni.default_audio_flow_shift,
            auto_download: cfg.storage.auto_download,
            poll_interval: Duration::from_millis(cfg.poll.interval_ms.max(500)),
            poll_timeout: Duration::from_secs(timeout_s),
        })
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

    /// Auto-select the `MiniMaxAI/MiniMax-H3` DiT task partition from attached inputs.
    pub fn select_task(req: &VideoGenerateRequest) -> &'static str {
        if !req.reference_images.is_empty()
            || !req.reference_videos.is_empty()
            || !req.reference_audios.is_empty()
        {
            "ref2va"
        } else if req.image.is_some() || req.last_frame.is_some() {
            "fl2va"
        } else {
            "t2va"
        }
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
                let resp = self.http.get(url).send().await?;
                if !resp.status().is_success() {
                    return Err(Error::Upstream {
                        status: resp.status().as_u16(),
                        body: format!("failed to fetch reference URL {url}"),
                    });
                }
                let mime = resp
                    .headers()
                    .get(reqwest::header::CONTENT_TYPE)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|s| s.split(';').next())
                    .unwrap_or(fallback_mime)
                    .to_string();
                let data = resp.bytes().await?.to_vec();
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

    async fn build_multipart_form(
        &self,
        req: &VideoGenerateRequest,
        normalized_prompt: &str,
        task: &str,
    ) -> Result<Form> {
        let duration = req.duration.unwrap_or(8).clamp(4, 15);
        let (width, height) =
            h3_dimensions_for(req.resolution.as_deref(), req.aspect_ratio.as_deref());
        let extra_params = json!({
            "task": task,
            "duration": f64::from(duration),
            "audio_flow_shift": self.default_audio_flow_shift,
        });

        let mut form = Form::new()
            .text("model", self.model_name.clone())
            .text("prompt", normalized_prompt.to_string())
            .text("width", width.to_string())
            .text("height", height.to_string())
            .text("fps", "24")
            .text("num_inference_steps", self.default_steps.to_string())
            .text("flow_shift", format!("{:.2}", self.default_flow_shift))
            .text("extra_params", extra_params.to_string());

        if let Some(seed) = req.seed {
            form = form.text("seed", seed.to_string());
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
                    .read_media_part(m, &format!("audio_{}.wav", a_i + 1), "audio/wav")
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
                if self.auto_download {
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
                    let dir = library.ensure_job_dir(&job.job_id)?;
                    let out_path = dir.join("00.mp4");
                    std::fs::write(&out_path, &bytes)?;
                    let _ = crate::craft_video::generate_thumb(&out_path, &dir.join("thumb.jpg"));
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
                    local_path = Some(out_path.display().to_string());
                    content_url = Some(Library::content_url(&job.job_id, 0));
                }

                job.ok = true;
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
        loop {
            job = self.poll_once_inner(job, library, store).await?;
            if matches!(
                job.status,
                JobStatus::Done | JobStatus::Failed | JobStatus::Expired | JobStatus::Cancelled
            ) {
                return Ok(job);
            }
            if tokio::time::Instant::now() >= deadline {
                return Ok(job);
            }
            tokio::time::sleep(self.poll_interval).await;
        }
    }
}

#[async_trait]
impl MediaProvider for MinimaxOmniClient {
    fn id(&self) -> ProviderId {
        ProviderId::MinimaxOmni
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
        if raw_prompt.is_empty() && req.image.is_none() && req.last_frame.is_none() {
            return Err(Error::invalid_mode(
                "minimax-h3-omni requires a non-empty prompt unless first/last frames are pinned",
            ));
        }
        let normalized_prompt = normalize_h3_prompt_tags(raw_prompt);
        let img_count = req.reference_images.len()
            + usize::from(req.image.is_some())
            + usize::from(req.last_frame.is_some());
        validate_h3_prompt_tags(
            &normalized_prompt,
            img_count,
            req.reference_videos.len(),
            req.reference_audios.len(),
        )?;

        let task = Self::select_task(&req);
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

        let form = match self
            .build_multipart_form(&req, &normalized_prompt, task)
            .await
        {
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
        _req: VideoEditRequest,
        _library: &Library,
        _store: Option<&JobStore>,
        _wait: bool,
    ) -> Result<JobResult> {
        Err(Error::invalid_mode(
            "video_edit is not supported on minimax-h3-omni (pass reference_videos on video_generate for Ref2VA)",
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
        self.wait_inner(job, library, Some(store)).await
    }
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
        assert!(post_body.contains("1344"));
        assert!(post_body.contains("576"));
    }
}
