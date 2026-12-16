//! Self-hosted `Wan-AI/Wan2.2-Animate-2-14B` FastAPI sidecar HTTP client (`:8817`).
//!
//! Apache-2.0 full-body dance & character transfer: takes a character `reference_image`
//! (`image=` or `reference_images[0]`) + `driving_video` (`reference_videos[0]`, e.g.,
//! a Blender 5.2 `motion_guide` or choreography clip) + strictly objective appearance/background
//! prompt (`10`-step distilled checkpoint, `guidance_scale = 1.0`).

use std::path::Path;
use std::time::Duration;

use async_trait::async_trait;
use base64::Engine as _;
use chrono::Utc;
use reqwest::header::{HeaderMap, HeaderValue, AUTHORIZATION, USER_AGENT};
use reqwest::multipart::{Form, Part};
use reqwest::Client;
use serde_json::{json, Value};
use tracing::{info, warn};

use crate::client::{
    ImageEditRequest, ImageGenerateRequest, VideoEditRequest, VideoExtendRequest,
    VideoGenerateRequest,
};
use crate::config::Config;
use crate::error::{Error, Result};
use crate::jobs::{self, JobStore};
use crate::library::Library;
use crate::models::{
    open_video_dimensions_for, snap_frame_count, validate_video, validate_wan_animate_prompt,
    ModelId, ProviderId, VideoValidation,
};
use crate::provider::MediaProvider;
use crate::types::{
    Asset, AssetId, AssetKind, JobId, JobMode, JobResult, JobStatus, MediaRef, UsageInfo,
};

const USER_AGENT_VALUE: &str = concat!("Imaginarium-RS/", env!("CARGO_PKG_VERSION"));

#[derive(Clone)]
pub struct WanAnimateClient {
    http: Client,
    base_url: String,
    api_key: Option<String>,
    default_steps: u32,
    default_guidance_scale: f32,
}

impl WanAnimateClient {
    pub fn from_config(cfg: &Config) -> Result<Self> {
        let timeout_s = cfg.wan_animate.timeout_s.max(60);
        let http = Client::builder()
            .user_agent(USER_AGENT_VALUE)
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(timeout_s))
            .build()?;
        Ok(Self {
            http,
            base_url: cfg.resolve_wan_animate_url(),
            api_key: cfg.resolve_wan_animate_token(),
            default_steps: cfg.wan_animate.default_steps.max(1),
            default_guidance_scale: cfg.wan_animate.default_guidance_scale,
        })
    }

    fn auth_headers(&self) -> Result<HeaderMap> {
        let mut h = HeaderMap::new();
        h.insert(USER_AGENT, HeaderValue::from_static(USER_AGENT_VALUE));
        if let Some(tok) = &self.api_key {
            let v = HeaderValue::from_str(&format!("Bearer {tok}")).map_err(|_| {
                Error::config("wan_animate token contains invalid header characters")
            })?;
            h.insert(AUTHORIZATION, v);
        }
        Ok(h)
    }

    async fn read_media_part(
        &self,
        m: &MediaRef,
        fallback_name: &str,
        fallback_mime: &str,
    ) -> Result<Part> {
        let (bytes, file_name, mime) = match m {
            MediaRef::Path { path } => {
                let p = Path::new(path);
                let data = tokio::fs::read(p)
                    .await
                    .map_err(|e| Error::other(format!("read {}: {e}", p.display())))?;
                let name = p
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or(fallback_name)
                    .to_string();
                let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("");
                let mime = crate::library::mime_for_ext(ext).to_string();
                (data, name, mime)
            }
            MediaRef::Url { url } => {
                let resp = self.http.get(url).send().await?;
                if !resp.status().is_success() {
                    return Err(Error::Upstream {
                        status: resp.status().as_u16(),
                        body: format!("failed to fetch media URL {url}"),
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
                    "xAI file id ({file_id}) cannot be sent to wan-animate-2; pass library:{{job_id}}, URL, or file path"
                )));
            }
        };
        Part::bytes(bytes)
            .file_name(file_name)
            .mime_str(&mime)
            .map_err(|e| Error::other(format!("invalid MIME {mime}: {e}")))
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
        job.error_type = Some("wan_animate_error".into());
        job.completed_at = Some(Utc::now());
        if let Some(s) = store {
            let _ = s.upsert_result(&job);
        }
        Err(err)
    }
}

#[async_trait]
impl MediaProvider for WanAnimateClient {
    fn id(&self) -> ProviderId {
        ProviderId::WanAnimate
    }

    async fn image_generate(
        &self,
        _req: ImageGenerateRequest,
        _library: &Library,
        _store: Option<&JobStore>,
    ) -> Result<JobResult> {
        Err(Error::invalid_mode(
            "wan_animate provider supports wan-animate-2 video transfer only",
        ))
    }

    async fn image_edit(
        &self,
        _req: ImageEditRequest,
        _library: &Library,
        _store: Option<&JobStore>,
    ) -> Result<JobResult> {
        Err(Error::invalid_mode(
            "wan_animate provider supports wan-animate-2 video transfer only",
        ))
    }

    async fn video_generate(
        &self,
        req: VideoGenerateRequest,
        library: &Library,
        store: Option<&JobStore>,
        _wait: bool,
    ) -> Result<JobResult> {
        let model = req.model.unwrap_or(ModelId::WanAnimate2);
        let keyframe_timestamps: Vec<f64> = req.keyframes.iter().map(|k| k.timestamp_s).collect();
        validate_video(&VideoValidation {
            model,
            has_image: req.image.is_some(),
            has_last_frame: req.last_frame.is_some(),
            keyframe_timestamps: &keyframe_timestamps,
            reference_count: req.reference_images.len(),
            reference_video_count: req.reference_videos.len(),
            audio_count: req.reference_audios.len(),
            has_voice_id_audio: false,
            has_media_audio: false,
            aspect_ratio: req.aspect_ratio.as_deref(),
            resolution: req.resolution.as_deref(),
            duration: req.duration,
        })?;

        let prompt = req.prompt.as_deref().unwrap_or("").trim().to_string();
        for w in validate_wan_animate_prompt(&prompt) {
            warn!(model = %model, "{w}");
        }

        let char_img = req
            .image
            .as_ref()
            .or_else(|| req.reference_images.first())
            .ok_or_else(|| {
                Error::invalid_mode("wan-animate-2 requires a character reference image")
            })?;
        let driving_vid = req.reference_videos.first().ok_or_else(|| {
            Error::invalid_mode("wan-animate-2 requires a driving_video in reference_videos[0]")
        })?;

        let mut job =
            jobs::pending_job(JobMode::VideoGenerate, model.as_str(), Some(prompt.clone()));
        job.usage = Some(UsageInfo {
            estimated_usd: Some(0.0),
            upstream_ticks: None,
        });
        job.status = JobStatus::Running;
        if let Some(s) = store {
            s.upsert_result(&job)?;
        }

        let (width, height) = open_video_dimensions_for(
            model,
            req.resolution.as_deref(),
            req.aspect_ratio.as_deref(),
        );
        let dur_s = req.duration.unwrap_or(5).clamp(2, 15);
        let num_frames = snap_frame_count(model, dur_s * 24 + 1);

        let img_part = match self
            .read_media_part(char_img, "character.png", "image/png")
            .await
        {
            Ok(p) => p,
            Err(e) => return self.fail_job_err(job, store, e),
        };
        let vid_part = match self
            .read_media_part(driving_vid, "driving.mp4", "video/mp4")
            .await
        {
            Ok(p) => p,
            Err(e) => return self.fail_job_err(job, store, e),
        };

        let mut form = Form::new()
            .text("prompt", prompt.clone())
            .text("width", width.to_string())
            .text("height", height.to_string())
            .text("num_frames", num_frames.to_string())
            .text("num_inference_steps", self.default_steps.to_string())
            .text(
                "guidance_scale",
                format!("{:.2}", self.default_guidance_scale),
            )
            .part("reference_image", img_part)
            .part("driving_video", vid_part);
        if let Some(seed) = req.seed {
            form = form.text("seed", seed.to_string());
        }

        let headers = match self.auth_headers() {
            Ok(h) => h,
            Err(e) => return self.fail_job_err(job, store, e),
        };
        let url = format!("{}/v1/animate", self.base_url);
        let resp = match self.http.post(&url).headers(headers).multipart(form).send().await {
            Ok(r) => r,
            Err(e) => {
                return self.fail_job_err(
                    job,
                    store,
                    Error::other(format!(
                        "could not reach Wan2.2-Animate-2 sidecar at {} ({e}) — start `scripts/wan_animate2_server.py` on :8817 or set IMAGINARIUM_WAN_ANIMATE_URL",
                        self.base_url
                    )),
                )
            }
        };
        let status = resp.status();
        let ct = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return self.fail_job_err(
                job,
                store,
                Error::Upstream {
                    status: status.as_u16(),
                    body: format!("wan-animate-2 /v1/animate failed: {body}"),
                },
            );
        }

        let video_bytes = if ct.contains("application/json") {
            let body_txt = resp.text().await.unwrap_or_default();
            let v: Value = match serde_json::from_str(&body_txt) {
                Ok(v) => v,
                Err(e) => {
                    return self.fail_job_err(
                        job,
                        store,
                        Error::other(format!("wan-animate-2 JSON parse: {e}")),
                    )
                }
            };
            if let Some(b64) = v.get("video_b64").and_then(Value::as_str) {
                match base64::engine::general_purpose::STANDARD.decode(b64) {
                    Ok(b) => b,
                    Err(e) => {
                        return self.fail_job_err(
                            job,
                            store,
                            Error::other(format!("wan-animate-2 base64 decode: {e}")),
                        )
                    }
                }
            } else {
                return self.fail_job_err(
                    job,
                    store,
                    Error::other(format!("wan-animate-2 JSON missing video_b64: {body_txt}")),
                );
            }
        } else {
            match resp.bytes().await {
                Ok(b) => b.to_vec(),
                Err(e) => return self.fail_job_err(job, store, Error::from(e)),
            }
        };

        let job_dir = library.ensure_job_dir(&job.job_id)?;
        let _ = library.write_prompt(&job_dir, &prompt);
        let dest = job_dir.join("00.mp4");
        std::fs::write(&dest, &video_bytes)?;

        job.ok = true;
        job.status = JobStatus::Done;
        job.completed_at = Some(Utc::now());
        job.assets = vec![Asset {
            id: AssetId::new(),
            kind: AssetKind::Video,
            local_path: Some(dest.display().to_string()),
            content_url: Some(Library::content_url(&job.job_id, 0)),
            upstream_url: None,
            file_id: None,
            public_url: None,
            mime_type: Some("video/mp4".into()),
        }];
        let _ = library.write_meta(
            &job_dir,
            &json!({
                "job_id": job.job_id.as_str(),
                "mode": job.mode.as_str(),
                "model": job.model,
                "provider": "wan_animate",
                "license_tier": "apache2",
                "width": width,
                "height": height,
                "num_frames": num_frames,
                "created_at": job.created_at.to_rfc3339(),
            }),
        );
        if let Some(s) = store {
            s.upsert_result(&job)?;
        }
        info!(job_id = %job.job_id, width, height, num_frames, "Wan2.2-Animate-2 transfer complete");
        Ok(job)
    }

    async fn video_edit(
        &self,
        _req: VideoEditRequest,
        _library: &Library,
        _store: Option<&JobStore>,
        _wait: bool,
    ) -> Result<JobResult> {
        Err(Error::invalid_mode(
            "video_edit is not supported on wan-animate-2 (use video_generate with image= and reference_videos=)",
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
            "video_extend is not supported on wan-animate-2",
        ))
    }

    async fn video_status_once(
        &self,
        job_id: &JobId,
        _library: &Library,
        store: &JobStore,
    ) -> Result<JobResult> {
        store
            .get(job_id)?
            .ok_or_else(|| Error::JobNotFound(job_id.to_string()))
    }

    async fn video_wait(
        &self,
        job_id: &JobId,
        _library: &Library,
        store: &JobStore,
    ) -> Result<JobResult> {
        store
            .get(job_id)?
            .ok_or_else(|| Error::JobNotFound(job_id.to_string()))
    }
}
