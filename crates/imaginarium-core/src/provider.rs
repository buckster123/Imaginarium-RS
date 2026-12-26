//! Multi-provider `MediaProvider` trait and lazy `ProviderRouter`.
//!
//! Routes requests transparently by [`ModelId::provider`] across xAI Imagine,
//! Google Gemini Interactions (Nano Banana / Omni 1.2 Flash), and future
//! self-hosted / third-party providers (`fal.ai`, local `ComfyUI`, lip-sync).

use std::sync::OnceLock;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::client::{
    ImageDecomposeRequest, ImageEditRequest, ImageGenerateRequest, ImageUpscaleRequest,
    ImagineClient, VideoEditRequest, VideoExtendRequest, VideoGenerateRequest,
};
use crate::config::Config;
use crate::error::{Error, Result};
use crate::fal::FalClient;
use crate::google::GoogleClient;
use crate::jobs::JobStore;
use crate::library::Library;
use crate::minimax_omni::MinimaxOmniClient;
use crate::models::{self, ModelId, ProviderId, VideoMode};
use crate::rate_limit::RateLimiter;
use crate::types::{JobId, JobResult};
use crate::wan_animate::WanAnimateClient;

#[async_trait]
pub trait MediaProvider: Send + Sync {
    fn id(&self) -> ProviderId;

    async fn image_generate(
        &self,
        req: ImageGenerateRequest,
        library: &Library,
        store: Option<&JobStore>,
    ) -> Result<JobResult>;

    async fn image_edit(
        &self,
        req: ImageEditRequest,
        library: &Library,
        store: Option<&JobStore>,
    ) -> Result<JobResult>;

    async fn video_generate(
        &self,
        req: VideoGenerateRequest,
        library: &Library,
        store: Option<&JobStore>,
        wait: bool,
    ) -> Result<JobResult>;

    async fn video_edit(
        &self,
        req: VideoEditRequest,
        library: &Library,
        store: Option<&JobStore>,
        wait: bool,
    ) -> Result<JobResult>;

    async fn video_extend(
        &self,
        req: VideoExtendRequest,
        library: &Library,
        store: Option<&JobStore>,
        wait: bool,
    ) -> Result<JobResult>;

    async fn video_status_once(
        &self,
        job_id: &JobId,
        library: &Library,
        store: &JobStore,
    ) -> Result<JobResult>;

    async fn video_wait(
        &self,
        job_id: &JobId,
        library: &Library,
        store: &JobStore,
    ) -> Result<JobResult>;
}

#[async_trait]
impl MediaProvider for ImagineClient {
    fn id(&self) -> ProviderId {
        ProviderId::Xai
    }

    async fn image_generate(
        &self,
        req: ImageGenerateRequest,
        library: &Library,
        store: Option<&JobStore>,
    ) -> Result<JobResult> {
        ImagineClient::image_generate(self, req, library, store).await
    }

    async fn image_edit(
        &self,
        req: ImageEditRequest,
        library: &Library,
        store: Option<&JobStore>,
    ) -> Result<JobResult> {
        ImagineClient::image_edit(self, req, library, store).await
    }

    async fn video_generate(
        &self,
        req: VideoGenerateRequest,
        library: &Library,
        store: Option<&JobStore>,
        wait: bool,
    ) -> Result<JobResult> {
        ImagineClient::video_generate(self, req, library, store, wait).await
    }

    async fn video_edit(
        &self,
        req: VideoEditRequest,
        library: &Library,
        store: Option<&JobStore>,
        wait: bool,
    ) -> Result<JobResult> {
        ImagineClient::video_edit(self, req, library, store, wait).await
    }

    async fn video_extend(
        &self,
        req: VideoExtendRequest,
        library: &Library,
        store: Option<&JobStore>,
        wait: bool,
    ) -> Result<JobResult> {
        ImagineClient::video_extend(self, req, library, store, wait).await
    }

    async fn video_status_once(
        &self,
        job_id: &JobId,
        library: &Library,
        store: &JobStore,
    ) -> Result<JobResult> {
        ImagineClient::video_status_once(self, job_id, library, store).await
    }

    async fn video_wait(
        &self,
        job_id: &JobId,
        library: &Library,
        store: &JobStore,
    ) -> Result<JobResult> {
        ImagineClient::video_wait(self, job_id, library, store).await
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderStatus {
    pub id: ProviderId,
    pub configured: bool,
    pub env_hint: String,
}

/// Lazy multi-provider router backed by [`Config`].
///
/// Each provider client is instantiated only when first used for one of its
/// models, so configuring only `XAI_API_KEY` or only `GEMINI_API_KEY` works
/// cleanly without requiring keys for unused providers.
pub struct ProviderRouter {
    cfg: Config,
    use_local_rate: bool,
    local_rate: Option<RateLimiter>,
    xai: OnceLock<ImagineClient>,
    google: OnceLock<GoogleClient>,
    fal: OnceLock<FalClient>,
    minimax_omni: OnceLock<MinimaxOmniClient>,
    vllm_omni: OnceLock<MinimaxOmniClient>,
    wan_animate: OnceLock<WanAnimateClient>,
}

impl ProviderRouter {
    pub fn from_config(cfg: Config) -> Self {
        let local_rate = RateLimiter::from_limits(&cfg.limits);
        Self {
            cfg,
            use_local_rate: true,
            local_rate,
            xai: OnceLock::new(),
            google: OnceLock::new(),
            fal: OnceLock::new(),
            minimax_omni: OnceLock::new(),
            vllm_omni: OnceLock::new(),
            wan_animate: OnceLock::new(),
        }
    }

    pub fn without_local_rate(mut self) -> Self {
        self.use_local_rate = false;
        self.local_rate = None;
        self
    }

    pub fn provider_statuses(&self) -> Vec<ProviderStatus> {
        vec![
            ProviderStatus {
                id: ProviderId::Xai,
                configured: self.cfg.resolve_api_key().is_ok(),
                env_hint: self.cfg.upstream.api_key_env.clone(),
            },
            ProviderStatus {
                id: ProviderId::Google,
                configured: self.cfg.resolve_google_api_key().is_ok(),
                env_hint: self.cfg.google.api_key_env.clone(),
            },
            ProviderStatus {
                id: ProviderId::Fal,
                configured: self.cfg.resolve_fal_api_key().is_ok(),
                env_hint: self.cfg.fal.api_key_env.clone(),
            },
            ProviderStatus {
                id: ProviderId::MinimaxOmni,
                configured: !self.cfg.resolve_minimax_omni_url().is_empty(),
                env_hint: format!(
                    "IMAGINARIUM_MINIMAX_OMNI_URL ({})",
                    self.cfg.resolve_minimax_omni_url()
                ),
            },
            ProviderStatus {
                id: ProviderId::VllmOmni,
                configured: !self.cfg.resolve_vllm_omni_url().is_empty(),
                env_hint: format!(
                    "IMAGINARIUM_VLLM_OMNI_URL ({})",
                    self.cfg.resolve_vllm_omni_url()
                ),
            },
            ProviderStatus {
                id: ProviderId::WanAnimate,
                configured: !self.cfg.resolve_wan_animate_url().is_empty(),
                env_hint: format!(
                    "IMAGINARIUM_WAN_ANIMATE_URL ({})",
                    self.cfg.resolve_wan_animate_url()
                ),
            },
            ProviderStatus {
                id: ProviderId::MinimaxMusic,
                configured: !self.cfg.resolve_minimax_music_url().is_empty(),
                env_hint: format!(
                    "IMAGINARIUM_MINIMAX_MUSIC_URL ({})",
                    self.cfg.resolve_minimax_music_url()
                ),
            },
            ProviderStatus {
                id: ProviderId::AceMusicFlash,
                configured: !self.cfg.resolve_ace_music_flash_url().is_empty(),
                env_hint: format!(
                    "IMAGINARIUM_ACE_MUSIC_FLASH_URL ({})",
                    self.cfg.resolve_ace_music_flash_url()
                ),
            },
            ProviderStatus {
                id: ProviderId::AceStep,
                configured: !self.cfg.resolve_acestep_url().is_empty(),
                env_hint: format!(
                    "IMAGINARIUM_ACESTEP_URL ({})",
                    self.cfg.resolve_acestep_url()
                ),
            },
            ProviderStatus {
                id: ProviderId::StableAudio,
                configured: !self.cfg.resolve_stable_audio_url().is_empty(),
                env_hint: format!(
                    "IMAGINARIUM_STABLE_AUDIO_URL ({})",
                    self.cfg.resolve_stable_audio_url()
                ),
            },
            ProviderStatus {
                id: ProviderId::Local,
                configured: true,
                env_hint: format!(
                    "IMAGINARIUM_LOCAL_TTS_URL ({})",
                    self.cfg.resolve_local_tts_url()
                ),
            },
        ]
    }

    pub fn has_any_provider_credentials(&self) -> bool {
        self.cfg.resolve_api_key().is_ok()
            || self.cfg.resolve_google_api_key().is_ok()
            || self.cfg.resolve_fal_api_key().is_ok()
    }

    fn xai(&self) -> Result<&ImagineClient> {
        if self.xai.get().is_none() {
            let mut c = ImagineClient::from_config(&self.cfg)?;
            if !self.use_local_rate {
                c = c.without_local_rate();
            }
            let _ = self.xai.set(c);
        }
        self.xai
            .get()
            .ok_or_else(|| Error::config("xAI client failed to initialize"))
    }

    fn google(&self) -> Result<&GoogleClient> {
        if self.google.get().is_none() {
            let mut c = GoogleClient::from_config(&self.cfg)?;
            if !self.use_local_rate {
                c = c.without_local_rate();
            }
            let _ = self.google.set(c);
        }
        self.google
            .get()
            .ok_or_else(|| Error::config("Google client failed to initialize"))
    }

    fn fal(&self) -> Result<&FalClient> {
        if self.fal.get().is_none() {
            let mut c = FalClient::from_config(&self.cfg)?;
            if !self.use_local_rate {
                c = c.without_local_rate();
            }
            let _ = self.fal.set(c);
        }
        self.fal
            .get()
            .ok_or_else(|| Error::config("fal client failed to initialize"))
    }

    fn minimax_omni(&self) -> Result<&MinimaxOmniClient> {
        if self.minimax_omni.get().is_none() {
            let c = MinimaxOmniClient::from_config(&self.cfg)?;
            let _ = self.minimax_omni.set(c);
        }
        self.minimax_omni
            .get()
            .ok_or_else(|| Error::config("MiniMax Omni client failed to initialize"))
    }

    fn vllm_omni(&self) -> Result<&MinimaxOmniClient> {
        if self.vllm_omni.get().is_none() {
            let c = MinimaxOmniClient::from_vllm_omni_config(&self.cfg)?;
            let _ = self.vllm_omni.set(c);
        }
        self.vllm_omni
            .get()
            .ok_or_else(|| Error::config("vLLM-Omni open video client failed to initialize"))
    }

    fn wan_animate(&self) -> Result<&WanAnimateClient> {
        if self.wan_animate.get().is_none() {
            let c = WanAnimateClient::from_config(&self.cfg)?;
            let _ = self.wan_animate.set(c);
        }
        self.wan_animate
            .get()
            .ok_or_else(|| Error::config("Wan2.2-Animate-2 client failed to initialize"))
    }

    fn provider_for(&self, id: ProviderId) -> Result<&dyn MediaProvider> {
        match id {
            ProviderId::Xai => Ok(self.xai()?),
            ProviderId::Google => Ok(self.google()?),
            ProviderId::Fal => Ok(self.fal()?),
            ProviderId::MinimaxOmni => Ok(self.minimax_omni()?),
            ProviderId::VllmOmni => Ok(self.vllm_omni()?),
            ProviderId::WanAnimate => Ok(self.wan_animate()?),
            ProviderId::Local => Err(Error::invalid_mode(
                "local provider supports speech/TTS models only",
            )),
            ProviderId::MinimaxMusic
            | ProviderId::AceMusicFlash
            | ProviderId::AceStep
            | ProviderId::StableAudio => Err(Error::invalid_mode(
                "open-weight audio providers support music/SFX generation only",
            )),
        }
    }

    pub async fn speech_generate(
        &self,
        req: crate::speech::SpeechGenerateRequest,
        library: &Library,
        store: Option<&JobStore>,
    ) -> Result<JobResult> {
        self.cfg.limits.check_model_license(req.model)?;
        if matches!(req.model.provider(), ProviderId::Google | ProviderId::Xai) {
            if let Some(lim) = &self.local_rate {
                lim.check("local")?;
            }
        }
        crate::speech::speech_generate(&self.cfg, req, library, store).await
    }

    pub async fn music_generate(
        &self,
        req: crate::audio_gen::MusicGenerateRequest,
        library: &Library,
        store: Option<&JobStore>,
    ) -> Result<JobResult> {
        self.cfg.limits.check_model_license(req.model)?;
        if req.model.provider() == ProviderId::Google {
            return self.google()?.music_generate(&req, library, store).await;
        }
        crate::audio_gen::music_generate(&self.cfg, req, library, store).await
    }

    pub async fn sfx_generate(
        &self,
        req: crate::audio_gen::SfxGenerateRequest,
        library: &Library,
        store: Option<&JobStore>,
    ) -> Result<JobResult> {
        self.cfg.limits.check_model_license(req.model)?;
        crate::audio_gen::sfx_generate(&self.cfg, req, library, store).await
    }

    pub async fn image_generate(
        &self,
        req: ImageGenerateRequest,
        library: &Library,
        store: Option<&JobStore>,
    ) -> Result<JobResult> {
        self.cfg.limits.check_model_license(req.model)?;
        self.provider_for(req.model.provider())?
            .image_generate(req, library, store)
            .await
    }

    pub async fn image_edit(
        &self,
        req: ImageEditRequest,
        library: &Library,
        store: Option<&JobStore>,
    ) -> Result<JobResult> {
        self.cfg.limits.check_model_license(req.model)?;
        self.provider_for(req.model.provider())?
            .image_edit(req, library, store)
            .await
    }

    pub async fn image_decompose(
        &self,
        req: ImageDecomposeRequest,
        library: &Library,
        store: Option<&JobStore>,
    ) -> Result<JobResult> {
        self.cfg.limits.check_model_license(req.model)?;
        if !models::get(req.model).capabilities.layer_decomposition {
            return Err(Error::invalid_mode(format!(
                "layer decomposition is only supported on gemini-nano-banana-3 (got {})",
                req.model.as_str()
            )));
        }
        self.google()?.image_decompose(req, library, store).await
    }

    pub async fn image_upscale(
        &self,
        req: ImageUpscaleRequest,
        library: &Library,
        store: Option<&JobStore>,
    ) -> Result<JobResult> {
        self.cfg.limits.check_model_license(req.model)?;
        if !models::get(req.model).capabilities.upscale {
            return Err(Error::invalid_mode(format!(
                "direct upscale is only supported on gemini-nano-banana-3 (got {})",
                req.model.as_str()
            )));
        }
        self.google()?.image_upscale(req, library, store).await
    }

    pub async fn video_generate(
        &self,
        req: VideoGenerateRequest,
        library: &Library,
        store: Option<&JobStore>,
        wait: bool,
    ) -> Result<JobResult> {
        let model = req
            .model
            .unwrap_or_else(|| models::default_video_model_for(VideoMode::TextToVideo));
        self.cfg.limits.check_model_license(model)?;
        self.provider_for(model.provider())?
            .video_generate(req, library, store, wait)
            .await
    }

    pub async fn video_edit(
        &self,
        req: VideoEditRequest,
        library: &Library,
        store: Option<&JobStore>,
        wait: bool,
    ) -> Result<JobResult> {
        let model = req.model.unwrap_or(ModelId::Video);
        self.cfg.limits.check_model_license(model)?;
        self.provider_for(model.provider())?
            .video_edit(req, library, store, wait)
            .await
    }

    pub async fn video_extend(
        &self,
        req: VideoExtendRequest,
        library: &Library,
        store: Option<&JobStore>,
        wait: bool,
    ) -> Result<JobResult> {
        let model = req.model.unwrap_or(ModelId::Video);
        self.cfg.limits.check_model_license(model)?;
        self.provider_for(model.provider())?
            .video_extend(req, library, store, wait)
            .await
    }

    pub async fn video_status_once(
        &self,
        job_id: &JobId,
        library: &Library,
        store: &JobStore,
    ) -> Result<JobResult> {
        let job = store
            .get(job_id)?
            .ok_or_else(|| Error::JobNotFound(job_id.to_string()))?;
        // Terminal rows and local craft/blender/svg jobs resolve straight from SQLite
        // without requiring any upstream cloud API keys (`MCP-07`, `MCP-10`).
        if matches!(
            job.status,
            crate::types::JobStatus::Done
                | crate::types::JobStatus::Failed
                | crate::types::JobStatus::Expired
                | crate::types::JobStatus::Cancelled
        ) || matches!(job.mode, crate::types::JobMode::CraftExport)
            || job.upstream_request_id.is_none()
        {
            return Ok(job);
        }
        let provider = ModelId::parse(&job.model)
            .map(ModelId::provider)
            .unwrap_or(ProviderId::Xai);
        self.provider_for(provider)?
            .video_status_once(job_id, library, store)
            .await
    }

    pub async fn video_wait(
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
            crate::types::JobStatus::Done
                | crate::types::JobStatus::Failed
                | crate::types::JobStatus::Expired
                | crate::types::JobStatus::Cancelled
        ) {
            return Ok(job);
        }
        // Local async CraftExport jobs (`craft_video` / `craft_blender` with `wait=false`)
        // advance in SQLite via background local worker tasks — poll SQLite directly
        // without touching any cloud provider (`MCP-07`, `MCP-10`).
        if matches!(job.mode, crate::types::JobMode::CraftExport)
            || job.upstream_request_id.is_none()
        {
            let timeout = std::time::Duration::from_secs(self.cfg.poll.timeout_s.max(30));
            let deadline = tokio::time::Instant::now() + timeout;
            let mut latest = job;
            loop {
                if matches!(
                    latest.status,
                    crate::types::JobStatus::Done
                        | crate::types::JobStatus::Failed
                        | crate::types::JobStatus::Expired
                        | crate::types::JobStatus::Cancelled
                ) {
                    return Ok(latest);
                }
                if tokio::time::Instant::now() >= deadline {
                    return Ok(latest);
                }
                tokio::time::sleep(std::time::Duration::from_millis(400)).await;
                latest = store
                    .get(job_id)?
                    .ok_or_else(|| Error::JobNotFound(job_id.to_string()))?;
            }
        }
        let provider = ModelId::parse(&job.model)
            .map(ModelId::provider)
            .unwrap_or(ProviderId::Xai);
        self.provider_for(provider)?
            .video_wait(job_id, library, store)
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn router_reports_provider_statuses_without_panicking() {
        let mut cfg = Config::default();
        cfg.upstream.api_key = Some("xai-test".into());
        cfg.google.api_key = None;
        cfg.google.api_key_env = "IMAGINARIUM_TEST_MISSING_GOOGLE_KEY".into();
        let router = ProviderRouter::from_config(cfg);
        assert!(router.has_any_provider_credentials());
        assert!(router.provider_for(ProviderId::Xai).is_ok());
    }
}
