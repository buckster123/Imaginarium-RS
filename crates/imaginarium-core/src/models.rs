//! Model catalog and capability matrix — single source of truth.

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

/// Upstream media provider backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderId {
    Xai,
    Google,
    Local,
    Fal,
    MinimaxOmni,
    VllmOmni,
    WanAnimate,
    MinimaxMusic,
    AceMusicFlash,
    AceStep,
    StableAudio,
}

impl ProviderId {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Xai => "xai",
            Self::Google => "google",
            Self::Local => "local",
            Self::Fal => "fal",
            Self::MinimaxOmni => "minimax_omni",
            Self::VllmOmni => "vllm_omni",
            Self::WanAnimate => "wan_animate",
            Self::MinimaxMusic => "minimax_music",
            Self::AceMusicFlash => "ace_music_flash",
            Self::AceStep => "acestep",
            Self::StableAudio => "stable_audio",
        }
    }
}

/// First-class commercial license firewall taxonomy for every model in the catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LicenseTier {
    /// Unrestricted open Apache 2.0 / MIT weights (no geo exclusions, no revenue caps).
    Apache2,
    /// Indie-friendly open community licenses (free commercial use under revenue threshold, no EU ban).
    IndieSafe,
    /// Custom open community licenses with revenue caps, attribution, or territory clauses.
    CustomRestricted,
    /// Paid third-party cloud API governed by provider commercial terms.
    CommercialApi,
}

impl LicenseTier {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Apache2 => "apache2",
            Self::IndieSafe => "indie_safe",
            Self::CustomRestricted => "custom_restricted",
            Self::CommercialApi => "commercial_api",
        }
    }

    pub fn parse(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "apache2" | "apache-2" | "apache-2.0" | "apache" | "mit" | "open" => Ok(Self::Apache2),
            "indie-safe" | "indie_safe" | "indie" => Ok(Self::IndieSafe),
            "custom-restricted" | "custom_restricted" | "restricted" | "custom" => {
                Ok(Self::CustomRestricted)
            }
            "commercial-api" | "commercial_api" | "commercial" | "cloud" | "api" | "paid" => {
                Ok(Self::CommercialApi)
            }
            other => Err(Error::invalid_mode(format!(
                "unknown license_tier '{other}' (expected apache2, indie-safe, custom-restricted, or commercial-api)"
            ))),
        }
    }

    /// True if a model in `self` satisfies a caller's `--license-tier` policy filter.
    ///
    /// - `Apache2` strictly requires `Apache2` only.
    /// - `IndieSafe` permits both `Apache2` and `IndieSafe` (unrestricted + indie-safe open weights).
    /// - `CustomRestricted` matches `CustomRestricted`.
    /// - `CommercialApi` matches `CommercialApi`.
    pub fn matches_filter(self, filter: Self) -> bool {
        match filter {
            Self::Apache2 => self == Self::Apache2,
            Self::IndieSafe => matches!(self, Self::Apache2 | Self::IndieSafe),
            Self::CustomRestricted => self == Self::CustomRestricted,
            Self::CommercialApi => self == Self::CommercialApi,
        }
    }
}

impl std::fmt::Display for LicenseTier {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::fmt::Display for ProviderId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Known media model identifiers across configured providers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModelId {
    #[serde(rename = "grok-imagine-image")]
    Image,
    #[serde(rename = "grok-imagine-image-quality")]
    ImageQuality,
    #[serde(rename = "grok-imagine-image-2.0")]
    Image20,
    #[serde(rename = "grok-imagine-video")]
    Video,
    #[serde(rename = "grok-imagine-video-1.5")]
    Video15,
    #[serde(rename = "grok-imagine-video-1.5-lite")]
    Video15Lite,
    #[serde(rename = "gemini-nano-banana-3")]
    GeminiNanoBanana3,
    #[serde(rename = "gemini-nano-banana-2.1")]
    GeminiNanoBanana21,
    #[serde(rename = "gemini-3.1-flash-lite-image")]
    Gemini31FlashLiteImage,
    #[serde(rename = "gemini-3-pro-image")]
    Gemini3ProImage,
    #[serde(rename = "gemini-omni-1.2-flash")]
    GeminiOmni12Flash,
    #[serde(rename = "gemini-3.8-flash-tts")]
    Gemini38FlashTts,
    #[serde(rename = "gemini-3.8-flash-lite-tts")]
    Gemini38FlashLiteTts,
    #[serde(rename = "grok-tts")]
    GrokTts,
    #[serde(rename = "local-tts")]
    LocalTts,
    #[serde(rename = "minimax-h3-max")]
    MinimaxH3Max,
    #[serde(rename = "minimax-h3-lipsync")]
    MinimaxH3Lipsync,
    #[serde(rename = "minimax-h3-turbo")]
    MinimaxH3Turbo,
    #[serde(rename = "minimax-h3-omni")]
    MinimaxH3Omni,
    #[serde(rename = "minimax-music-3")]
    MinimaxMusic3,
    #[serde(rename = "ace-music-v1-flash")]
    AceMusicV1Flash,
    #[serde(rename = "acestep-1.5-xl")]
    AceStep15Xl,
    #[serde(rename = "acestep-1.5")]
    AceStep15,
    #[serde(rename = "stable-audio-3-medium")]
    StableAudio3Medium,
    #[serde(rename = "stable-audio-3-small-music")]
    StableAudio3SmallMusic,
    #[serde(rename = "stable-audio-3-small-sfx")]
    StableAudio3SmallSfx,
    #[serde(rename = "lyria-4")]
    GoogleLyria4,
    #[serde(rename = "wan22-ti2v-5b")]
    Wan22Ti2v5b,
    #[serde(rename = "wan22-t2v-a14b")]
    Wan22T2vA14b,
    #[serde(rename = "wan22-i2v-a14b")]
    Wan22I2vA14b,
    #[serde(rename = "wan-vace-14b")]
    WanVace14b,
    #[serde(rename = "ltx-2.5")]
    Ltx25,
    #[serde(rename = "wan-animate-2")]
    WanAnimate2,
}

impl ModelId {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Image => "grok-imagine-image",
            Self::ImageQuality => "grok-imagine-image-quality",
            Self::Image20 => "grok-imagine-image-2.0",
            Self::Video => "grok-imagine-video",
            Self::Video15 => "grok-imagine-video-1.5",
            Self::Video15Lite => "grok-imagine-video-1.5-lite",
            Self::GeminiNanoBanana3 => "gemini-nano-banana-3",
            Self::GeminiNanoBanana21 => "gemini-nano-banana-2.1",
            Self::Gemini31FlashLiteImage => "gemini-3.1-flash-lite-image",
            Self::Gemini3ProImage => "gemini-3-pro-image",
            Self::GeminiOmni12Flash => "gemini-omni-1.2-flash",
            Self::Gemini38FlashTts => "gemini-3.8-flash-tts",
            Self::Gemini38FlashLiteTts => "gemini-3.8-flash-lite-tts",
            Self::GrokTts => "grok-tts",
            Self::LocalTts => "local-tts",
            Self::MinimaxH3Max => "minimax-h3-max",
            Self::MinimaxH3Lipsync => "minimax-h3-lipsync",
            Self::MinimaxH3Turbo => "minimax-h3-turbo",
            Self::MinimaxH3Omni => "minimax-h3-omni",
            Self::MinimaxMusic3 => "minimax-music-3",
            Self::AceMusicV1Flash => "ace-music-v1-flash",
            Self::AceStep15Xl => "acestep-1.5-xl",
            Self::AceStep15 => "acestep-1.5",
            Self::StableAudio3Medium => "stable-audio-3-medium",
            Self::StableAudio3SmallMusic => "stable-audio-3-small-music",
            Self::StableAudio3SmallSfx => "stable-audio-3-small-sfx",
            Self::GoogleLyria4 => "lyria-4",
            Self::Wan22Ti2v5b => "wan22-ti2v-5b",
            Self::Wan22T2vA14b => "wan22-t2v-a14b",
            Self::Wan22I2vA14b => "wan22-i2v-a14b",
            Self::WanVace14b => "wan-vace-14b",
            Self::Ltx25 => "ltx-2.5",
            Self::WanAnimate2 => "wan-animate-2",
        }
    }

    pub fn provider(self) -> ProviderId {
        match self {
            Self::Image
            | Self::ImageQuality
            | Self::Image20
            | Self::Video
            | Self::Video15
            | Self::Video15Lite
            | Self::GrokTts => ProviderId::Xai,
            Self::GeminiNanoBanana3
            | Self::GeminiNanoBanana21
            | Self::Gemini31FlashLiteImage
            | Self::Gemini3ProImage
            | Self::GeminiOmni12Flash
            | Self::Gemini38FlashTts
            | Self::Gemini38FlashLiteTts
            | Self::GoogleLyria4 => ProviderId::Google,
            Self::LocalTts => ProviderId::Local,
            Self::MinimaxH3Max | Self::MinimaxH3Lipsync | Self::MinimaxH3Turbo => ProviderId::Fal,
            Self::MinimaxH3Omni => ProviderId::MinimaxOmni,
            Self::Wan22Ti2v5b
            | Self::Wan22T2vA14b
            | Self::Wan22I2vA14b
            | Self::WanVace14b
            | Self::Ltx25 => ProviderId::VllmOmni,
            Self::WanAnimate2 => ProviderId::WanAnimate,
            Self::MinimaxMusic3 => ProviderId::MinimaxMusic,
            Self::AceMusicV1Flash => ProviderId::AceMusicFlash,
            Self::AceStep15Xl | Self::AceStep15 => ProviderId::AceStep,
            Self::StableAudio3Medium
            | Self::StableAudio3SmallMusic
            | Self::StableAudio3SmallSfx => ProviderId::StableAudio,
        }
    }

    pub fn parse(s: &str) -> Result<Self> {
        match s.trim() {
            "grok-imagine-image" | "image" => Ok(Self::Image),
            "grok-imagine-image-quality" | "image-quality" | "quality" => Ok(Self::ImageQuality),
            "grok-imagine-image-2.0"
            | "grok-imagine-image-2.0-preview"
            | "image-2.0"
            | "image-2"
            | "2.0"
            | "imagine-2" => Ok(Self::Image20),
            "grok-imagine-video" | "video" => Ok(Self::Video),
            "grok-imagine-video-1.5" | "video-1.5" | "1.5" | "i2v" => Ok(Self::Video15),
            "grok-imagine-video-1.5-lite" | "video-1.5-lite" | "1.5-lite" | "lite" => {
                Ok(Self::Video15Lite)
            }
            "gemini-nano-banana-3"
            | "nano-banana-3"
            | "nano-banana"
            | "nb3"
            | "nb-3"
            | "banana-3"
            | "gemini-image"
            | "gemini-image-3"
            | "google-image" => Ok(Self::GeminiNanoBanana3),
            "gemini-nano-banana-2.1" | "gemini-3.1-flash-image" | "nano-banana-2.1" | "nb-2.1" => {
                Ok(Self::GeminiNanoBanana21)
            }
            "gemini-3.1-flash-lite-image"
            | "nano-banana-lite"
            | "nb-lite"
            | "gemini-image-lite" => Ok(Self::Gemini31FlashLiteImage),
            "gemini-3-pro-image" | "nano-banana-pro" | "nb-pro" | "gemini-pro-image" => {
                Ok(Self::Gemini3ProImage)
            }
            "gemini-omni-1.2-flash"
            | "gemini-omni-1.1-flash"
            | "omni-1.2"
            | "omni"
            | "gemini-video"
            | "google-video" => Ok(Self::GeminiOmni12Flash),
            "gemini-3.8-flash-tts" | "gemini-tts" | "google-tts" | "3.8-tts" | "tts" => {
                Ok(Self::Gemini38FlashTts)
            }
            "gemini-3.8-flash-lite-tts" | "gemini-tts-lite" | "tts-lite" => {
                Ok(Self::Gemini38FlashLiteTts)
            }
            "grok-tts" | "grok-voice" | "grok-voice-tts" | "xai-tts" => Ok(Self::GrokTts),
            "local-tts" | "local" | "kokoro" | "pocket-tts" | "apex-tts" => Ok(Self::LocalTts),
            "minimax-h3-max" | "minimax-h3" | "h3-max" | "h3-fal" | "minimax-video" => {
                Ok(Self::MinimaxH3Max)
            }
            "minimax-h3-lipsync" | "h3-lipsync" | "h3-lip-sync" | "lipsync" | "lip-sync" => {
                Ok(Self::MinimaxH3Lipsync)
            }
            "minimax-h3-turbo" | "h3-turbo" | "h3-max-turbo" => Ok(Self::MinimaxH3Turbo),
            "minimax-h3-omni" | "h3" | "h3-omni" | "h3-local" | "h3-ref2va" | "h3-fl2va"
            | "minimax-h3-ref2va" | "minimax-h3-fl2va" => Ok(Self::MinimaxH3Omni),
            "minimax-music-3" | "minimax-music3" | "minimax-music" | "music3" | "music-3"
            | "music" => Ok(Self::MinimaxMusic3),
            "ace-music-v1-flash" | "acemusic-v1-flash" | "acemusic-flash" | "ace-flash"
            | "ace-v1-flash" | "acemusic" => Ok(Self::AceMusicV1Flash),
            "acestep-1.5-xl" | "ace-step-1.5-xl" | "acestep-xl" | "ace-xl" => Ok(Self::AceStep15Xl),
            "acestep-1.5" | "ace-step-1.5" | "acestep" | "ace-step" | "ace" => Ok(Self::AceStep15),
            "stable-audio-3-medium" | "sa3-medium" | "sa3" | "stable-audio-3" | "stable-audio" => {
                Ok(Self::StableAudio3Medium)
            }
            "stable-audio-3-small-music" | "sa3-small-music" | "sa3-music" => {
                Ok(Self::StableAudio3SmallMusic)
            }
            "stable-audio-3-small-sfx"
            | "sa3-small-sfx"
            | "sa3-sfx"
            | "sfx"
            | "stable-audio-sfx" => Ok(Self::StableAudio3SmallSfx),
            "lyria-4" | "lyria4" | "lyria" | "google-lyria-4" | "google-music" | "gemini-music" => {
                Ok(Self::GoogleLyria4)
            }
            "wan22-ti2v-5b" | "wan2.2-ti2v-5b" | "wan22-5b" | "wan-ti2v" | "wan-5b" => {
                Ok(Self::Wan22Ti2v5b)
            }
            "wan22-t2v-a14b" | "wan2.2-t2v-a14b" | "wan22-t2v" | "wan-t2v" => {
                Ok(Self::Wan22T2vA14b)
            }
            "wan22-i2v-a14b" | "wan2.2-i2v-a14b" | "wan22-i2v" | "wan-i2v" => {
                Ok(Self::Wan22I2vA14b)
            }
            "wan-vace-14b" | "wan21-vace-14b" | "wan2.1-vace-14b" | "wan-vace" | "vace"
            | "wan-vace-1.3b" => Ok(Self::WanVace14b),
            "ltx-2.5" | "ltx2.5" | "ltx25" | "ltx" | "ltx-2.5-distilled" => Ok(Self::Ltx25),
            "wan-animate-2" | "wan22-animate-2" | "wan2.2-animate-2" | "wan-animate"
            | "animate2" | "animate-2" => Ok(Self::WanAnimate2),
            other => Err(Error::invalid_mode(format!("unknown model: {other}"))),
        }
    }

    pub fn is_minimax_h3(self) -> bool {
        matches!(
            self,
            Self::MinimaxH3Max
                | Self::MinimaxH3Lipsync
                | Self::MinimaxH3Turbo
                | Self::MinimaxH3Omni
        )
    }

    /// True for self-hosted open-weight video models (`vLLM-Omni` + `Wan2.2-Animate-2`).
    pub fn is_open_video(self) -> bool {
        matches!(
            self,
            Self::MinimaxH3Omni
                | Self::Wan22Ti2v5b
                | Self::Wan22T2vA14b
                | Self::Wan22I2vA14b
                | Self::WanVace14b
                | Self::Ltx25
                | Self::WanAnimate2
        )
    }

    /// True for models served over `vLLM-Omni` OpenAI-compatible `/v1/videos` multipart API.
    pub fn is_vllm_omni_video(self) -> bool {
        matches!(
            self,
            Self::MinimaxH3Omni
                | Self::Wan22Ti2v5b
                | Self::Wan22T2vA14b
                | Self::Wan22I2vA14b
                | Self::WanVace14b
                | Self::Ltx25
        )
    }

    /// True when this video model supports Visual Forge Mk2 5-pass `ControlConditioning`.
    pub fn supports_control_bridge(self) -> bool {
        matches!(self, Self::WanVace14b | Self::MinimaxH3Omni)
    }

    /// Canonical upstream Hugging Face repo identifier for self-hosted open video models.
    pub fn default_upstream_repo(self) -> Option<&'static str> {
        match self {
            Self::MinimaxH3Omni => Some("MiniMaxAI/MiniMax-H3"),
            Self::Wan22Ti2v5b => Some("Wan-AI/Wan2.2-TI2V-5B-Diffusers"),
            Self::Wan22T2vA14b => Some("Wan-AI/Wan2.2-T2V-A14B-Diffusers"),
            Self::Wan22I2vA14b => Some("Wan-AI/Wan2.2-I2V-A14B-Diffusers"),
            Self::WanVace14b => Some("Wan-AI/Wan2.1-VACE-14B-diffusers"),
            Self::Ltx25 => Some("Lightricks/LTX-2.5-Diffusers"),
            Self::WanAnimate2 => Some("Wan-AI/Wan2.2-Animate-2-14B"),
            _ => None,
        }
    }

    pub fn is_speech(self) -> bool {
        matches!(
            self,
            Self::Gemini38FlashTts | Self::Gemini38FlashLiteTts | Self::GrokTts | Self::LocalTts
        )
    }

    pub fn is_music(self) -> bool {
        matches!(
            self,
            Self::MinimaxMusic3
                | Self::AceMusicV1Flash
                | Self::AceStep15Xl
                | Self::AceStep15
                | Self::StableAudio3Medium
                | Self::StableAudio3SmallMusic
                | Self::GoogleLyria4
        )
    }

    pub fn is_sfx(self) -> bool {
        matches!(self, Self::StableAudio3SmallSfx | Self::StableAudio3Medium)
    }

    pub fn is_image(self) -> bool {
        matches!(
            self,
            Self::Image
                | Self::ImageQuality
                | Self::Image20
                | Self::GeminiNanoBanana3
                | Self::GeminiNanoBanana21
                | Self::Gemini31FlashLiteImage
                | Self::Gemini3ProImage
        )
    }
}

impl std::fmt::Display for ModelId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelCapabilities {
    pub text_to_image: bool,
    pub image_edit: bool,
    pub text_to_video: bool,
    pub image_to_video: bool,
    pub reference_to_video: bool,
    pub video_edit: bool,
    pub video_extend: bool,
    pub max_image_resolution: Option<&'static str>,
    pub max_video_resolution: Option<&'static str>,
    pub max_duration_s: Option<u32>,
    pub max_source_images: Option<u32>,
    pub max_reference_images: Option<u32>,
    /// Reference video clips (`reference_videos`, e.g. MiniMax H3 `Ref2VA` max 3).
    pub max_reference_videos: Option<u32>,
    /// Preset `voice_id`s (xAI Video 1.5) or audio media clips (MiniMax H3) on `reference_audios`.
    pub max_reference_audios: Option<u32>,
    /// True when `reference_audios` expects real audio media clips (MiniMax H3) instead of preset voice IDs (xAI 1.5).
    pub reference_audio_media: bool,
    /// Native audio-conditioned lip-sync & 32 kHz stereo output (MiniMax H3).
    pub native_audio_lipsync: bool,
    /// Explicit reproducible `seed` support.
    pub supports_seed: bool,
    /// Pinned endpoint/interior frames (`last_frame` + `keyframes`, Video 1.5 only).
    pub pinned_frames: bool,
    /// Maximum mid-video `keyframes` anchors (Video 1.5: 4).
    pub max_keyframes: Option<u32>,
    /// Upstream `quality` (`low` | `medium`) — Image 2.0 only.
    pub quality_param: bool,
    /// Native RGBA alpha transparency (`background: "transparent"` — Nano Banana 3).
    pub transparent_background: bool,
    /// Multi-layer RGBA decomposition (`task: "layer_decomposition"` — Nano Banana 3).
    pub layer_decomposition: bool,
    /// Layered SVG with live editable text (`task: "svg_layering"` — Nano Banana 3).
    pub svg_layering: bool,
    /// Hard binary PNG mask inpainting (`reference_type: "mask"` — Nano Banana 3).
    pub hard_mask: bool,
    /// Direct resolution upscaling up to 8K (`task: "upscale"` — Nano Banana 3).
    pub upscale: bool,
    /// Stateful multi-turn refinement via `previous_interaction_id` (Google Interactions).
    pub multi_turn: bool,
    /// Configurable reasoning effort (`minimal` | `medium` | `high` — Nano Banana 3).
    pub thinking_level: bool,
    /// Grounding with Google Search (`tools: [{"type": "google_search"}]`).
    pub google_search: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelInfo {
    pub id: &'static str,
    pub provider: ProviderId,
    pub license_tier: LicenseTier,
    pub display: &'static str,
    pub kind: &'static str,
    pub notes: &'static str,
    /// Approximate output USD (image per image, video per second @ default tier).
    pub approx_usd_unit: f64,
    pub unit: &'static str,
    pub capabilities: ModelCapabilities,
}

/// Full static catalog.
pub fn catalog() -> &'static [ModelInfo] {
    &CATALOG
}

/// Filter the static catalog by commercial license firewall tier.
pub fn catalog_for_license_tier(tier: LicenseTier) -> Vec<&'static ModelInfo> {
    CATALOG
        .iter()
        .filter(|m| m.license_tier.matches_filter(tier))
        .collect()
}

pub fn get(id: ModelId) -> &'static ModelInfo {
    CATALOG
        .iter()
        .find(|m| m.id == id.as_str())
        .expect("catalog must contain all ModelId variants")
}

static CATALOG: [ModelInfo; 33] = [
    ModelInfo {
        id: "grok-imagine-image",
        provider: ProviderId::Xai,
        license_tier: LicenseTier::CommercialApi,
        display: "Grok Imagine Image",
        kind: "image",
        notes: "Fast text-to-image and edits; cheaper tier.",
        approx_usd_unit: 0.02,
        unit: "image",
        capabilities: ModelCapabilities {
            text_to_image: true,
            image_edit: true,
            text_to_video: false,
            image_to_video: false,
            reference_to_video: false,
            video_edit: false,
            video_extend: false,
            max_image_resolution: Some("2k"),
            max_video_resolution: None,
            max_duration_s: None,
            max_source_images: Some(3),
            max_reference_images: None,
            max_reference_audios: None,
            max_reference_videos: None,
            reference_audio_media: false,
            native_audio_lipsync: false,
            supports_seed: false,
            pinned_frames: false,
            max_keyframes: None,
            quality_param: false,
            transparent_background: false,
            layer_decomposition: false,
            svg_layering: false,
            hard_mask: false,
            upscale: false,
            multi_turn: false,
            thinking_level: false,
            google_search: false,
        },
    },
    ModelInfo {
        id: "grok-imagine-image-quality",
        provider: ProviderId::Xai,
        license_tier: LicenseTier::CommercialApi,
        display: "Grok Imagine Image Quality",
        kind: "image",
        notes: "Retired Nov 2, 2026 (xAI redirects to grok-imagine-image-2.0 with quality=low). Prefer 2.0.",
        approx_usd_unit: 0.05,
        unit: "image",
        capabilities: ModelCapabilities {
            text_to_image: true,
            image_edit: true,
            text_to_video: false,
            image_to_video: false,
            reference_to_video: false,
            video_edit: false,
            video_extend: false,
            max_image_resolution: Some("2k"),
            max_video_resolution: None,
            max_duration_s: None,
            max_source_images: Some(3),
            max_reference_images: None,
            max_reference_audios: None,
            max_reference_videos: None,
            reference_audio_media: false,
            native_audio_lipsync: false,
            supports_seed: false,
            pinned_frames: false,
            max_keyframes: None,
            quality_param: false,
            transparent_background: false,
            layer_decomposition: false,
            svg_layering: false,
            hard_mask: false,
            upscale: false,
            multi_turn: false,
            thinking_level: false,
            google_search: false,
        },
    },
    ModelInfo {
        id: "grok-imagine-image-2.0",
        provider: ProviderId::Xai,
        license_tier: LicenseTier::CommercialApi,
        display: "Grok Imagine Image 2.0",
        kind: "image",
        notes: "Image 2.0: up to 5 edit source images, 1k/1.5k/2k, cinema 21:9 & 5:2, optional quality=low|medium (default medium).",
        approx_usd_unit: 0.04,
        unit: "image",
        capabilities: ModelCapabilities {
            text_to_image: true,
            image_edit: true,
            text_to_video: false,
            image_to_video: false,
            reference_to_video: false,
            video_edit: false,
            video_extend: false,
            max_image_resolution: Some("2k"),
            max_video_resolution: None,
            max_duration_s: None,
            max_source_images: Some(5),
            max_reference_images: None,
            max_reference_audios: None,
            max_reference_videos: None,
            reference_audio_media: false,
            native_audio_lipsync: false,
            supports_seed: false,
            pinned_frames: false,
            max_keyframes: None,
            quality_param: true,
            transparent_background: false,
            layer_decomposition: false,
            svg_layering: false,
            hard_mask: false,
            upscale: false,
            multi_turn: false,
            thinking_level: false,
            google_search: false,
        },
    },
    ModelInfo {
        id: "grok-imagine-video",
        provider: ProviderId::Xai,
        license_tier: LicenseTier::CommercialApi,
        display: "Grok Imagine Video",
        kind: "video",
        notes: "Legacy T2V/I2V/R2V (max 7 refs, 10s R2V) plus edit/extend. Max 720p. No voices or pinned frames.",
        approx_usd_unit: 0.05,
        unit: "second",
        capabilities: ModelCapabilities {
            text_to_image: false,
            image_edit: false,
            text_to_video: true,
            image_to_video: true,
            reference_to_video: true,
            video_edit: true,
            video_extend: true,
            max_image_resolution: None,
            max_video_resolution: Some("720p"),
            max_duration_s: Some(15),
            max_source_images: None,
            max_reference_images: Some(7),
            max_reference_audios: None,
            max_reference_videos: None,
            reference_audio_media: false,
            native_audio_lipsync: false,
            supports_seed: false,
            pinned_frames: false,
            max_keyframes: None,
            quality_param: false,
            transparent_background: false,
            layer_decomposition: false,
            svg_layering: false,
            hard_mask: false,
            upscale: false,
            multi_turn: false,
            thinking_level: false,
            google_search: false,
        },
    },
    ModelInfo {
        id: "grok-imagine-video-1.5",
        provider: ProviderId::Xai,
        license_tier: LicenseTier::CommercialApi,
        display: "Grok Imagine Video 1.5",
        kind: "video",
        notes: "T2V, I2V, R2V, pinned first/last/key frames (max 4 keyframes). Up to 14 reference_images + 3 preset voices, combinable with image/last_frame/keyframes. Native 1080p on solo T2V/I2V; refs/voices/pinned frames cap 720p. Output ~$0.08/0.14/0.25 per s at 480/720/1080p.",
        approx_usd_unit: 0.08,
        unit: "second",
        capabilities: ModelCapabilities {
            text_to_image: false,
            image_edit: false,
            text_to_video: true,
            image_to_video: true,
            reference_to_video: true,
            video_edit: false,
            video_extend: false,
            max_image_resolution: None,
            max_video_resolution: Some("1080p"),
            max_duration_s: Some(15),
            max_source_images: None,
            max_reference_images: Some(14),
            max_reference_audios: Some(3),
            max_reference_videos: None,
            reference_audio_media: false,
            native_audio_lipsync: false,
            supports_seed: false,
            pinned_frames: true,
            max_keyframes: Some(4),
            quality_param: false,
            transparent_background: false,
            layer_decomposition: false,
            svg_layering: false,
            hard_mask: false,
            upscale: false,
            multi_turn: false,
            thinking_level: false,
            google_search: false,
        },
    },
    ModelInfo {
        id: "grok-imagine-video-1.5-lite",
        provider: ProviderId::Xai,
        license_tier: LicenseTier::CommercialApi,
        display: "Grok Imagine Video 1.5 Lite",
        kind: "video",
        notes: "Budget T2V and I2V with native lip-synced speech. 1–15s, 480p/720p/1080p (upscaled from 720p). No references, voices, pinned frames, edit, or extend. Output ~$0.02/0.03/0.14 per s at 480/720/1080p.",
        approx_usd_unit: 0.02,
        unit: "second",
        capabilities: ModelCapabilities {
            text_to_image: false,
            image_edit: false,
            text_to_video: true,
            image_to_video: true,
            reference_to_video: false,
            video_edit: false,
            video_extend: false,
            max_image_resolution: None,
            max_video_resolution: Some("1080p"),
            max_duration_s: Some(15),
            max_source_images: None,
            max_reference_images: None,
            max_reference_audios: None,
            max_reference_videos: None,
            reference_audio_media: false,
            native_audio_lipsync: false,
            supports_seed: false,
            pinned_frames: false,
            max_keyframes: None,
            quality_param: false,
            transparent_background: false,
            layer_decomposition: false,
            svg_layering: false,
            hard_mask: false,
            upscale: false,
            multi_turn: false,
            thinking_level: false,
            google_search: false,
        },
    },
    ModelInfo {
        id: "gemini-nano-banana-3",
        provider: ProviderId::Google,
        license_tier: LicenseTier::CommercialApi,
        display: "Google Nano Banana 3 (Flagship Gemini Image)",
        kind: "image",
        notes: "Flagship Google Interactions image model (Dec 2026, paid tier): 1k/2k/4k/8k, ultra-wide 1:4–8:1 & 21:9, native alpha transparency, layer decomposition, editable layered SVG, hard binary mask editing, direct upscale, multi-turn refinement, thinking_level, and Google Search grounding. Requires GEMINI_API_KEY.",
        approx_usd_unit: 0.034,
        unit: "image",
        capabilities: ModelCapabilities {
            text_to_image: true,
            image_edit: true,
            text_to_video: false,
            image_to_video: false,
            reference_to_video: false,
            video_edit: false,
            video_extend: false,
            max_image_resolution: Some("8k"),
            max_video_resolution: None,
            max_duration_s: None,
            max_source_images: Some(14),
            max_reference_images: None,
            max_reference_audios: None,
            max_reference_videos: None,
            reference_audio_media: false,
            native_audio_lipsync: false,
            supports_seed: false,
            pinned_frames: false,
            max_keyframes: None,
            quality_param: false,
            transparent_background: true,
            layer_decomposition: true,
            svg_layering: true,
            hard_mask: true,
            upscale: true,
            multi_turn: true,
            thinking_level: true,
            google_search: true,
        },
    },
    ModelInfo {
        id: "gemini-nano-banana-2.1",
        provider: ProviderId::Google,
        license_tier: LicenseTier::CommercialApi,
        display: "Google Nano Banana 2.1 (Gemini Image)",
        kind: "image",
        notes: "Google Interactions API workhorse image generation & editing (up to 14 source images, 1k/2k/4k, multi-turn, Google Search grounding). Requires GEMINI_API_KEY.",
        approx_usd_unit: 0.04,
        unit: "image",
        capabilities: ModelCapabilities {
            text_to_image: true,
            image_edit: true,
            text_to_video: false,
            image_to_video: false,
            reference_to_video: false,
            video_edit: false,
            video_extend: false,
            max_image_resolution: Some("4k"),
            max_video_resolution: None,
            max_duration_s: None,
            max_source_images: Some(14),
            max_reference_images: None,
            max_reference_audios: None,
            max_reference_videos: None,
            reference_audio_media: false,
            native_audio_lipsync: false,
            supports_seed: false,
            pinned_frames: false,
            max_keyframes: None,
            quality_param: false,
            transparent_background: false,
            layer_decomposition: false,
            svg_layering: false,
            hard_mask: false,
            upscale: false,
            multi_turn: true,
            thinking_level: false,
            google_search: true,
        },
    },
    ModelInfo {
        id: "gemini-3.1-flash-lite-image",
        provider: ProviderId::Google,
        license_tier: LicenseTier::CommercialApi,
        display: "Google Nano Banana 2 Lite (Gemini 3.1 Flash Lite Image)",
        kind: "image",
        notes: "Fast, low-cost Google image generation & single-image edit (1k/2k). Requires GEMINI_API_KEY.",
        approx_usd_unit: 0.02,
        unit: "image",
        capabilities: ModelCapabilities {
            text_to_image: true,
            image_edit: true,
            text_to_video: false,
            image_to_video: false,
            reference_to_video: false,
            video_edit: false,
            video_extend: false,
            max_image_resolution: Some("2k"),
            max_video_resolution: None,
            max_duration_s: None,
            max_source_images: Some(3),
            max_reference_images: None,
            max_reference_audios: None,
            max_reference_videos: None,
            reference_audio_media: false,
            native_audio_lipsync: false,
            supports_seed: false,
            pinned_frames: false,
            max_keyframes: None,
            quality_param: false,
            transparent_background: false,
            layer_decomposition: false,
            svg_layering: false,
            hard_mask: false,
            upscale: false,
            multi_turn: true,
            thinking_level: false,
            google_search: false,
        },
    },
    ModelInfo {
        id: "gemini-3-pro-image",
        provider: ProviderId::Google,
        license_tier: LicenseTier::CommercialApi,
        display: "Google Nano Banana Pro (Gemini 3 Pro Image)",
        kind: "image",
        notes: "Premium Google image generation & high-fidelity multi-reference editing (up to 14 source images, 1k/2k/4k, multi-turn, Google Search grounding). Requires GEMINI_API_KEY.",
        approx_usd_unit: 0.08,
        unit: "image",
        capabilities: ModelCapabilities {
            text_to_image: true,
            image_edit: true,
            text_to_video: false,
            image_to_video: false,
            reference_to_video: false,
            video_edit: false,
            video_extend: false,
            max_image_resolution: Some("4k"),
            max_video_resolution: None,
            max_duration_s: None,
            max_source_images: Some(14),
            max_reference_images: None,
            max_reference_audios: None,
            max_reference_videos: None,
            reference_audio_media: false,
            native_audio_lipsync: false,
            supports_seed: false,
            pinned_frames: false,
            max_keyframes: None,
            quality_param: false,
            transparent_background: false,
            layer_decomposition: false,
            svg_layering: false,
            hard_mask: false,
            upscale: false,
            multi_turn: true,
            thinking_level: false,
            google_search: true,
        },
    },
    ModelInfo {
        id: "gemini-omni-1.2-flash",
        provider: ProviderId::Google,
        license_tier: LicenseTier::CommercialApi,
        display: "Google Gemini Omni 1.2 Flash (Video)",
        kind: "video",
        notes: "Google Interactions API video (successor to Veo 3.1 Preview): T2V, I2V, first+last frame (3–10s), up to 6 reference images, video edit & extend, native audio. 3–15s, 360p/720p/1080p/4k. Requires GEMINI_API_KEY.",
        approx_usd_unit: 0.10,
        unit: "second",
        capabilities: ModelCapabilities {
            text_to_image: false,
            image_edit: false,
            text_to_video: true,
            image_to_video: true,
            reference_to_video: true,
            video_edit: true,
            video_extend: true,
            max_image_resolution: None,
            max_video_resolution: Some("4k"),
            max_duration_s: Some(15),
            max_source_images: None,
            max_reference_images: Some(6),
            max_reference_audios: None,
            max_reference_videos: None,
            reference_audio_media: false,
            native_audio_lipsync: false,
            supports_seed: false,
            pinned_frames: true,
            max_keyframes: None,
            quality_param: false,
            transparent_background: false,
            layer_decomposition: false,
            svg_layering: false,
            hard_mask: false,
            upscale: false,
            multi_turn: false,
            thinking_level: false,
            google_search: false,
        },
    },
    ModelInfo {
        id: "gemini-3.8-flash-tts",
        provider: ProviderId::Google,
        license_tier: LicenseTier::CommercialApi,
        display: "Google Gemini 3.8 Flash TTS",
        kind: "audio",
        notes: "Expressive acting-directed speech synthesis (30 voices: Kore, Aoede, Zephyr, Leda, Despina, Charon, … + natural-language style direction). Requires GEMINI_API_KEY.",
        approx_usd_unit: 0.018,
        unit: "1k chars",
        capabilities: ModelCapabilities {
            text_to_image: false,
            image_edit: false,
            text_to_video: false,
            image_to_video: false,
            reference_to_video: false,
            video_edit: false,
            video_extend: false,
            max_image_resolution: None,
            max_video_resolution: None,
            max_duration_s: None,
            max_source_images: None,
            max_reference_images: None,
            max_reference_audios: None,
            max_reference_videos: None,
            reference_audio_media: false,
            native_audio_lipsync: false,
            supports_seed: false,
            pinned_frames: false,
            max_keyframes: None,
            quality_param: false,
            transparent_background: false,
            layer_decomposition: false,
            svg_layering: false,
            hard_mask: false,
            upscale: false,
            multi_turn: false,
            thinking_level: false,
            google_search: false,
        },
    },
    ModelInfo {
        id: "gemini-3.8-flash-lite-tts",
        provider: ProviderId::Google,
        license_tier: LicenseTier::CommercialApi,
        display: "Google Gemini 3.8 Flash-Lite TTS",
        kind: "audio",
        notes: "Fast, low-cost Google expressive speech synthesis. Requires GEMINI_API_KEY.",
        approx_usd_unit: 0.010,
        unit: "1k chars",
        capabilities: ModelCapabilities {
            text_to_image: false,
            image_edit: false,
            text_to_video: false,
            image_to_video: false,
            reference_to_video: false,
            video_edit: false,
            video_extend: false,
            max_image_resolution: None,
            max_video_resolution: None,
            max_duration_s: None,
            max_source_images: None,
            max_reference_images: None,
            max_reference_audios: None,
            max_reference_videos: None,
            reference_audio_media: false,
            native_audio_lipsync: false,
            supports_seed: false,
            pinned_frames: false,
            max_keyframes: None,
            quality_param: false,
            transparent_background: false,
            layer_decomposition: false,
            svg_layering: false,
            hard_mask: false,
            upscale: false,
            multi_turn: false,
            thinking_level: false,
            google_search: false,
        },
    },
    ModelInfo {
        id: "grok-tts",
        provider: ProviderId::Xai,
        license_tier: LicenseTier::CommercialApi,
        display: "xAI Grok Voice TTS",
        kind: "audio",
        notes: "xAI POST /v1/tts ($0.015/1k chars). Voices: eve, ara, rex, sal, leo + custom cloned voices; inline tags like [pause], [whisper], [sigh]. Requires XAI_API_KEY.",
        approx_usd_unit: 0.015,
        unit: "1k chars",
        capabilities: ModelCapabilities {
            text_to_image: false,
            image_edit: false,
            text_to_video: false,
            image_to_video: false,
            reference_to_video: false,
            video_edit: false,
            video_extend: false,
            max_image_resolution: None,
            max_video_resolution: None,
            max_duration_s: None,
            max_source_images: None,
            max_reference_images: None,
            max_reference_audios: None,
            max_reference_videos: None,
            reference_audio_media: false,
            native_audio_lipsync: false,
            supports_seed: false,
            pinned_frames: false,
            max_keyframes: None,
            quality_param: false,
            transparent_background: false,
            layer_decomposition: false,
            svg_layering: false,
            hard_mask: false,
            upscale: false,
            multi_turn: false,
            thinking_level: false,
            google_search: false,
        },
    },
    ModelInfo {
        id: "local-tts",
        provider: ProviderId::Local,
        license_tier: LicenseTier::Apache2,
        display: "Local TTS Sidecar (Kokoro / Pocket-TTS)",
        kind: "audio",
        notes: "Zero-cost local HTTP TTS (default http://127.0.0.1:8770/synth for ApexOS Kokoro-82M, or set IMAGINARIUM_LOCAL_TTS_URL to an OpenAI-compatible /v1/audio/speech server such as Kyutai Pocket-TTS).",
        approx_usd_unit: 0.0,
        unit: "1k chars",
        capabilities: ModelCapabilities {
            text_to_image: false,
            image_edit: false,
            text_to_video: false,
            image_to_video: false,
            reference_to_video: false,
            video_edit: false,
            video_extend: false,
            max_image_resolution: None,
            max_video_resolution: None,
            max_duration_s: None,
            max_source_images: None,
            max_reference_images: None,
            max_reference_audios: None,
            max_reference_videos: None,
            reference_audio_media: false,
            native_audio_lipsync: false,
            supports_seed: false,
            pinned_frames: false,
            max_keyframes: None,
            quality_param: false,
            transparent_background: false,
            layer_decomposition: false,
            svg_layering: false,
            hard_mask: false,
            upscale: false,
            multi_turn: false,
            thinking_level: false,
            google_search: false,
        },
    },
    ModelInfo {
        id: "minimax-h3-max",
        provider: ProviderId::Fal,
        license_tier: LicenseTier::CommercialApi,
        display: "MiniMax H3 Max (fal.ai)",
        kind: "video",
        notes: "Serverless MiniMax H3 Max on fal.ai: T2VA, I2VA, and Ref2VA (up to 9 images, 3 reference videos, 3 reference audio clips), native 32 kHz stereo audio & lip-sync, 5–15s, 480p/768p/1080p/2k. ~$0.05/$0.08/$0.16 per s. Requires FAL_KEY.",
        approx_usd_unit: 0.08,
        unit: "second",
        capabilities: ModelCapabilities {
            text_to_image: false,
            image_edit: false,
            text_to_video: true,
            image_to_video: true,
            reference_to_video: true,
            video_edit: false,
            video_extend: false,
            max_image_resolution: None,
            max_video_resolution: Some("2k"),
            max_duration_s: Some(15),
            max_source_images: None,
            max_reference_images: Some(9),
            max_reference_videos: Some(3),
            max_reference_audios: Some(3),
            reference_audio_media: true,
            native_audio_lipsync: true,
            supports_seed: true,
            pinned_frames: true,
            max_keyframes: Some(1),
            quality_param: false,
            transparent_background: false,
            layer_decomposition: false,
            svg_layering: false,
            hard_mask: false,
            upscale: false,
            multi_turn: false,
            thinking_level: false,
            google_search: false,
        },
    },
    ModelInfo {
        id: "minimax-h3-lipsync",
        provider: ProviderId::Fal,
        license_tier: LicenseTier::CommercialApi,
        display: "MiniMax H3 Max Lip-Sync (fal.ai)",
        kind: "video",
        notes: "Dedicated portrait + audio lip-sync on fal.ai (minimax/h3-max/lip-sync/image-to-video): animates 1 portrait image to match exact speech or singing vocal stem (5s up to 15 minutes!), 480p/768p/1080p/2k, optional transcription guidance. Requires FAL_KEY.",
        approx_usd_unit: 0.08,
        unit: "second",
        capabilities: ModelCapabilities {
            text_to_image: false,
            image_edit: false,
            text_to_video: false,
            image_to_video: true,
            reference_to_video: true,
            video_edit: false,
            video_extend: false,
            max_image_resolution: None,
            max_video_resolution: Some("2k"),
            max_duration_s: Some(900),
            max_source_images: None,
            max_reference_images: None,
            max_reference_videos: None,
            max_reference_audios: Some(1),
            reference_audio_media: true,
            native_audio_lipsync: true,
            supports_seed: true,
            pinned_frames: false,
            max_keyframes: None,
            quality_param: false,
            transparent_background: false,
            layer_decomposition: false,
            svg_layering: false,
            hard_mask: false,
            upscale: false,
            multi_turn: false,
            thinking_level: false,
            google_search: false,
        },
    },
    ModelInfo {
        id: "minimax-h3-turbo",
        provider: ProviderId::Fal,
        license_tier: LicenseTier::CommercialApi,
        display: "MiniMax H3 Max Turbo (fal.ai)",
        kind: "video",
        notes: "Fast budget MiniMax H3 Max Turbo on fal.ai: T2VA & I2VA with native 32 kHz stereo audio, 5–15s, 480p ($0.025/s) & 768p ($0.04/s). Requires FAL_KEY.",
        approx_usd_unit: 0.04,
        unit: "second",
        capabilities: ModelCapabilities {
            text_to_image: false,
            image_edit: false,
            text_to_video: true,
            image_to_video: true,
            reference_to_video: false,
            video_edit: false,
            video_extend: false,
            max_image_resolution: None,
            max_video_resolution: Some("768p"),
            max_duration_s: Some(15),
            max_source_images: None,
            max_reference_images: None,
            max_reference_videos: None,
            max_reference_audios: None,
            reference_audio_media: false,
            native_audio_lipsync: true,
            supports_seed: true,
            pinned_frames: false,
            max_keyframes: None,
            quality_param: false,
            transparent_background: false,
            layer_decomposition: false,
            svg_layering: false,
            hard_mask: false,
            upscale: false,
            multi_turn: false,
            thinking_level: false,
            google_search: false,
        },
    },
    ModelInfo {
        id: "minimax-h3-omni",
        provider: ProviderId::MinimaxOmni,
        license_tier: LicenseTier::CustomRestricted,
        display: "MiniMax H3 Self-Hosted (vLLM-Omni / Vast.ai)",
        kind: "video",
        notes: "Zero-ComfyUI open-weight MiniMaxAI/MiniMax-H3 over vLLM-Omni multipart /v1/videos (default http://127.0.0.1:8813 via ApexRouter studio-h3 tunnel, or any local/LAN GPU). Auto-selects t2va / fl2va / ref2va (up to 9 images, 3 videos, 3 audio clips), 4–15s, 480p/768p/1080p/2k, native 32 kHz stereo audio & lip-sync. $0 marginal API spend.",
        approx_usd_unit: 0.0,
        unit: "second",
        capabilities: ModelCapabilities {
            text_to_image: false,
            image_edit: false,
            text_to_video: true,
            image_to_video: true,
            reference_to_video: true,
            video_edit: false,
            video_extend: false,
            max_image_resolution: None,
            max_video_resolution: Some("2k"),
            max_duration_s: Some(15),
            max_source_images: None,
            max_reference_images: Some(9),
            max_reference_videos: Some(3),
            max_reference_audios: Some(3),
            reference_audio_media: true,
            native_audio_lipsync: true,
            supports_seed: true,
            pinned_frames: true,
            max_keyframes: None,
            quality_param: false,
            transparent_background: false,
            layer_decomposition: false,
            svg_layering: false,
            hard_mask: false,
            upscale: false,
            multi_turn: false,
            thinking_level: false,
            google_search: false,
        },
    },
    ModelInfo {
        id: "lyria-4",
        provider: ProviderId::Google,
        license_tier: LicenseTier::CommercialApi,
        display: "Google Lyria 4 (48 kHz Music Co-Production · Interactions API)",
        kind: "music",
        notes: "Google DeepMind studio music generation & iterative co-production model on /v1beta/interactions (uses GEMINI_API_KEY). Generates 48 kHz stereo tracks up to 5 min (45s–300s) with upfront timestamped Song Planning (lyrics + structure returned alongside audio), audio-to-music conditioning (seed from Audio Forge / WAV / MP3 via reference_audio), and stateful multi-turn stem/section editing via continue_job (previous_interaction_id). Flat ~$0.10/request on paid tier; outputs include SynthID watermarking.",
        approx_usd_unit: 0.10,
        unit: "track",
        capabilities: ModelCapabilities {
            text_to_image: false,
            image_edit: false,
            text_to_video: false,
            image_to_video: false,
            reference_to_video: false,
            video_edit: false,
            video_extend: false,
            max_image_resolution: None,
            max_video_resolution: None,
            max_duration_s: Some(300),
            max_source_images: None,
            max_reference_images: None,
            max_reference_videos: None,
            max_reference_audios: Some(1),
            reference_audio_media: true,
            native_audio_lipsync: false,
            supports_seed: false,
            pinned_frames: false,
            max_keyframes: None,
            quality_param: false,
            transparent_background: false,
            layer_decomposition: false,
            svg_layering: false,
            hard_mask: false,
            upscale: false,
            multi_turn: true,
            thinking_level: false,
            google_search: false,
        },
    },
    ModelInfo {
        id: "minimax-music-3",
        provider: ProviderId::MinimaxMusic,
        license_tier: LicenseTier::CustomRestricted,
        display: "MiniMax Music 3 (SGLang-Omni / Self-Hosted)",
        kind: "music",
        notes: "Open-weight full-song vocal & instrumental music generator (MiniMax Community License, free commercial <$20M/yr) via SGLang-Omni POST /v1/audio/speech (default http://127.0.0.1:8814). 32 kHz stereo WAV, up to 6 min (9,000 frames @ 25 Hz), Structured Captions (Global Metadata / Vocal Details / Arrangement) + tagged lyrics, deterministic seed, multi-take parallel sweep. $0 marginal API spend.",
        approx_usd_unit: 0.0,
        unit: "track",
        capabilities: ModelCapabilities {
            text_to_image: false,
            image_edit: false,
            text_to_video: false,
            image_to_video: false,
            reference_to_video: false,
            video_edit: false,
            video_extend: false,
            max_image_resolution: None,
            max_video_resolution: None,
            max_duration_s: Some(360),
            max_source_images: None,
            max_reference_images: None,
            max_reference_videos: None,
            max_reference_audios: None,
            reference_audio_media: false,
            native_audio_lipsync: false,
            supports_seed: true,
            pinned_frames: false,
            max_keyframes: None,
            quality_param: false,
            transparent_background: false,
            layer_decomposition: false,
            svg_layering: false,
            hard_mask: false,
            upscale: false,
            multi_turn: false,
            thinking_level: false,
            google_search: false,
        },
    },
    ModelInfo {
        id: "ace-music-v1-flash",
        provider: ProviderId::AceMusicFlash,
        license_tier: LicenseTier::IndieSafe,
        display: "ACE Music v1 Flash (48 kHz · Looped 2B LM + DiT · Self-Hosted)",
        kind: "music",
        notes: "Next-gen ACE Music (https://acemusic.ai) open-weight looped Qwen3.5-2B LM + DiT + ear-VAE2 via local `acemusic` HTTP service (default http://127.0.0.1:23765). Generates up to 10 min of 48 kHz stereo WAV/FLAC (-16 LUFS) in 30 languages or structured instrumentals using `[Section - Arrangement Note]` tags, ABC notation score planning (`abc: true`), BPM/key/time-sig control, and fast ~48s/song BF16 inference on 24 GB GPUs (down to 8 GB VRAM / Apple Silicon MLX / Vulkan / CPU). Commercial community license (<$500k/yr; $0 marginal API spend).",
        approx_usd_unit: 0.0,
        unit: "track",
        capabilities: ModelCapabilities {
            text_to_image: false,
            image_edit: false,
            text_to_video: false,
            image_to_video: false,
            reference_to_video: false,
            video_edit: false,
            video_extend: false,
            max_image_resolution: None,
            max_video_resolution: None,
            max_duration_s: Some(600),
            max_source_images: None,
            max_reference_images: None,
            max_reference_videos: None,
            max_reference_audios: None,
            reference_audio_media: false,
            native_audio_lipsync: false,
            supports_seed: true,
            pinned_frames: false,
            max_keyframes: None,
            quality_param: false,
            transparent_background: false,
            layer_decomposition: false,
            svg_layering: false,
            hard_mask: false,
            upscale: false,
            multi_turn: false,
            thinking_level: false,
            google_search: false,
        },
    },
    ModelInfo {
        id: "acestep-1.5-xl",
        provider: ProviderId::AceStep,
        license_tier: LicenseTier::Apache2,
        display: "ACE-Step 1.5 XL (MIT / Self-Hosted)",
        kind: "music",
        notes: "MIT-licensed 4B LM + 4B/5B DiT music foundation model via ACE-Step Python FastAPI (/release_task) or zero-Python acestep.cpp (/lm + /synth) at default http://127.0.0.1:8815. Up to 10 min stereo (48 kHz on acestep.cpp), 50+ languages, BPM/key/time-sig control, covers, repainting, continuation & LoRA adapters. $0 marginal API spend.",
        approx_usd_unit: 0.0,
        unit: "track",
        capabilities: ModelCapabilities {
            text_to_image: false,
            image_edit: false,
            text_to_video: false,
            image_to_video: false,
            reference_to_video: false,
            video_edit: false,
            video_extend: false,
            max_image_resolution: None,
            max_video_resolution: None,
            max_duration_s: Some(600),
            max_source_images: None,
            max_reference_images: None,
            max_reference_videos: None,
            max_reference_audios: Some(1),
            reference_audio_media: true,
            native_audio_lipsync: false,
            supports_seed: true,
            pinned_frames: false,
            max_keyframes: None,
            quality_param: false,
            transparent_background: false,
            layer_decomposition: false,
            svg_layering: false,
            hard_mask: false,
            upscale: false,
            multi_turn: false,
            thinking_level: false,
            google_search: false,
        },
    },
    ModelInfo {
        id: "acestep-1.5",
        provider: ProviderId::AceStep,
        license_tier: LicenseTier::Apache2,
        display: "ACE-Step 1.5 Standard (MIT / Local Consumer GPU & CPU)",
        kind: "music",
        notes: "MIT-licensed lightweight 2B ACE-Step 1.5 (runs locally in <4 GB VRAM or ~7.7 GB GGUF Q8 via acestep.cpp on CPU/CUDA/Vulkan/Metal, default http://127.0.0.1:8815). Up to 10 min stereo, 8-step turbo, covers, repainting & LoRAs. $0 marginal API spend.",
        approx_usd_unit: 0.0,
        unit: "track",
        capabilities: ModelCapabilities {
            text_to_image: false,
            image_edit: false,
            text_to_video: false,
            image_to_video: false,
            reference_to_video: false,
            video_edit: false,
            video_extend: false,
            max_image_resolution: None,
            max_video_resolution: None,
            max_duration_s: Some(600),
            max_source_images: None,
            max_reference_images: None,
            max_reference_videos: None,
            max_reference_audios: Some(1),
            reference_audio_media: true,
            native_audio_lipsync: false,
            supports_seed: true,
            pinned_frames: false,
            max_keyframes: None,
            quality_param: false,
            transparent_background: false,
            layer_decomposition: false,
            svg_layering: false,
            hard_mask: false,
            upscale: false,
            multi_turn: false,
            thinking_level: false,
            google_search: false,
        },
    },
    ModelInfo {
        id: "stable-audio-3-medium",
        provider: ProviderId::StableAudio,
        license_tier: LicenseTier::IndieSafe,
        display: "Stable Audio 3.0 Medium (Licensed-Data Scores & SFX)",
        kind: "music",
        notes: "Stability AI 1.4B licensed-data (Freesound/AudioSparx) music, isolated stems & SFX engine (free commercial <$1M/yr, default http://127.0.0.1:8816). 44.1 kHz stereo SAME-Large, up to 380s (~6.3 min) in ~1.3s on GPU (~6.5 GB VRAM, requires flash-attn), 8 steps, Audio-to-Audio, multi-region inpainting & stackable LoRAs. $0 marginal API spend.",
        approx_usd_unit: 0.0,
        unit: "track",
        capabilities: ModelCapabilities {
            text_to_image: false,
            image_edit: false,
            text_to_video: false,
            image_to_video: false,
            reference_to_video: false,
            video_edit: false,
            video_extend: false,
            max_image_resolution: None,
            max_video_resolution: None,
            max_duration_s: Some(380),
            max_source_images: None,
            max_reference_images: None,
            max_reference_videos: None,
            max_reference_audios: Some(1),
            reference_audio_media: true,
            native_audio_lipsync: false,
            supports_seed: true,
            pinned_frames: false,
            max_keyframes: None,
            quality_param: false,
            transparent_background: false,
            layer_decomposition: false,
            svg_layering: false,
            hard_mask: false,
            upscale: false,
            multi_turn: false,
            thinking_level: false,
            google_search: false,
        },
    },
    ModelInfo {
        id: "stable-audio-3-small-music",
        provider: ProviderId::StableAudio,
        license_tier: LicenseTier::IndieSafe,
        display: "Stable Audio 3.0 Small-Music (CPU-Capable Scores)",
        kind: "music",
        notes: "433M CPU-capable instrumental & ambient score generator (~1.7–2.4 GB RAM, up to 120s, 44.1 kHz stereo, licensed Freesound/AudioSparx data, default http://127.0.0.1:8816). $0 marginal API spend.",
        approx_usd_unit: 0.0,
        unit: "track",
        capabilities: ModelCapabilities {
            text_to_image: false,
            image_edit: false,
            text_to_video: false,
            image_to_video: false,
            reference_to_video: false,
            video_edit: false,
            video_extend: false,
            max_image_resolution: None,
            max_video_resolution: None,
            max_duration_s: Some(120),
            max_source_images: None,
            max_reference_images: None,
            max_reference_videos: None,
            max_reference_audios: Some(1),
            reference_audio_media: true,
            native_audio_lipsync: false,
            supports_seed: true,
            pinned_frames: false,
            max_keyframes: None,
            quality_param: false,
            transparent_background: false,
            layer_decomposition: false,
            svg_layering: false,
            hard_mask: false,
            upscale: false,
            multi_turn: false,
            thinking_level: false,
            google_search: false,
        },
    },
    ModelInfo {
        id: "stable-audio-3-small-sfx",
        provider: ProviderId::StableAudio,
        license_tier: LicenseTier::IndieSafe,
        display: "Stable Audio 3.0 Small-SFX (CPU-Capable Foley & SFX)",
        kind: "sfx",
        notes: "433M CPU-capable sound effects, risers, impacts & foley generator (~1.7–2.4 GB RAM, 5s SFX in ~0.7s on CPU, up to 120s, 44.1 kHz stereo, licensed Freesound/AudioSparx data, default http://127.0.0.1:8816). $0 marginal API spend.",
        approx_usd_unit: 0.0,
        unit: "clip",
        capabilities: ModelCapabilities {
            text_to_image: false,
            image_edit: false,
            text_to_video: false,
            image_to_video: false,
            reference_to_video: false,
            video_edit: false,
            video_extend: false,
            max_image_resolution: None,
            max_video_resolution: None,
            max_duration_s: Some(120),
            max_source_images: None,
            max_reference_images: None,
            max_reference_videos: None,
            max_reference_audios: Some(1),
            reference_audio_media: true,
            native_audio_lipsync: false,
            supports_seed: true,
            pinned_frames: false,
            max_keyframes: None,
            quality_param: false,
            transparent_background: false,
            layer_decomposition: false,
            svg_layering: false,
            hard_mask: false,
            upscale: false,
            multi_turn: false,
            thinking_level: false,
            google_search: false,
        },
    },
    ModelInfo {
        id: "wan22-ti2v-5b",
        provider: ProviderId::VllmOmni,
        license_tier: LicenseTier::Apache2,
        display: "Wan 2.2 TI2V-5B (Apache 2.0 Workhorse T2V/I2V)",
        kind: "video",
        notes: "Pure Apache-2.0 Wan-AI/Wan2.2-TI2V-5B-Diffusers over vLLM-Omni /v1/videos (~21 GiB VRAM loaded, ~30 GiB peak BF16; runs on local 32–48 GB or single 96 GB Blackwell). 16px-aligned 1280x704 / 704x1280 @ 24 fps, 4k+1 frame cadence, flow_shift=5.0 @ 720p. $0 marginal API spend.",
        approx_usd_unit: 0.0,
        unit: "second",
        capabilities: ModelCapabilities {
            text_to_image: false,
            image_edit: false,
            text_to_video: true,
            image_to_video: true,
            reference_to_video: false,
            video_edit: false,
            video_extend: false,
            max_image_resolution: None,
            max_video_resolution: Some("720p"),
            max_duration_s: Some(10),
            max_source_images: None,
            max_reference_images: None,
            max_reference_videos: None,
            max_reference_audios: None,
            reference_audio_media: false,
            native_audio_lipsync: false,
            supports_seed: true,
            pinned_frames: false,
            max_keyframes: None,
            quality_param: false,
            transparent_background: false,
            layer_decomposition: false,
            svg_layering: false,
            hard_mask: false,
            upscale: false,
            multi_turn: false,
            thinking_level: false,
            google_search: false,
        },
    },
    ModelInfo {
        id: "wan22-t2v-a14b",
        provider: ProviderId::VllmOmni,
        license_tier: LicenseTier::Apache2,
        display: "Wan 2.2 T2V-A14B MoE (Apache 2.0 Flagship T2V)",
        kind: "video",
        notes: "Pure Apache-2.0 Wan-AI/Wan2.2-T2V-A14B-Diffusers (28B total / 14B active MoE, boundary_ratio=0.875) over vLLM-Omni /v1/videos. 16px-aligned 720p (1280x704), 4k+1 frames @ 24 fps, high-motion cinema. $0 marginal API spend.",
        approx_usd_unit: 0.0,
        unit: "second",
        capabilities: ModelCapabilities {
            text_to_image: false,
            image_edit: false,
            text_to_video: true,
            image_to_video: false,
            reference_to_video: false,
            video_edit: false,
            video_extend: false,
            max_image_resolution: None,
            max_video_resolution: Some("720p"),
            max_duration_s: Some(10),
            max_source_images: None,
            max_reference_images: None,
            max_reference_videos: None,
            max_reference_audios: None,
            reference_audio_media: false,
            native_audio_lipsync: false,
            supports_seed: true,
            pinned_frames: false,
            max_keyframes: None,
            quality_param: false,
            transparent_background: false,
            layer_decomposition: false,
            svg_layering: false,
            hard_mask: false,
            upscale: false,
            multi_turn: false,
            thinking_level: false,
            google_search: false,
        },
    },
    ModelInfo {
        id: "wan22-i2v-a14b",
        provider: ProviderId::VllmOmni,
        license_tier: LicenseTier::Apache2,
        display: "Wan 2.2 I2V-A14B MoE (Apache 2.0 Flagship I2V)",
        kind: "video",
        notes: "Pure Apache-2.0 Wan-AI/Wan2.2-I2V-A14B-Diffusers (28B total / 14B active MoE, boundary_ratio=0.875) over vLLM-Omni /v1/videos. 16px-aligned 720p (1280x704), 4k+1 frames @ 24 fps, flagship Apache-2.0 hero cinema I2V. $0 marginal API spend.",
        approx_usd_unit: 0.0,
        unit: "second",
        capabilities: ModelCapabilities {
            text_to_image: false,
            image_edit: false,
            text_to_video: false,
            image_to_video: true,
            reference_to_video: false,
            video_edit: false,
            video_extend: false,
            max_image_resolution: None,
            max_video_resolution: Some("720p"),
            max_duration_s: Some(10),
            max_source_images: None,
            max_reference_images: None,
            max_reference_videos: None,
            max_reference_audios: None,
            reference_audio_media: false,
            native_audio_lipsync: false,
            supports_seed: true,
            pinned_frames: true,
            max_keyframes: None,
            quality_param: false,
            transparent_background: false,
            layer_decomposition: false,
            svg_layering: false,
            hard_mask: false,
            upscale: false,
            multi_turn: false,
            thinking_level: false,
            google_search: false,
        },
    },
    ModelInfo {
        id: "wan-vace-14b",
        provider: ProviderId::VllmOmni,
        license_tier: LicenseTier::Apache2,
        display: "Wan 2.1 VACE-14B (Apache 2.0 Visual Forge 5-Pass Bridge)",
        kind: "video",
        notes: "Pure Apache-2.0 Wan-AI/Wan2.1-VACE-14B-diffusers (Wan22VACEPipeline in vLLM-Omni; 1.3B also works on 16–24 GB cards). Native Visual Forge Mk2 5-Pass ControlBridge target: depth/edges/flow/mask V2V, FLF2V, and reference editing at 16px alignment and 4k+1 cadence. $0 marginal API spend.",
        approx_usd_unit: 0.0,
        unit: "second",
        capabilities: ModelCapabilities {
            text_to_image: false,
            image_edit: false,
            text_to_video: true,
            image_to_video: true,
            reference_to_video: true,
            video_edit: true,
            video_extend: false,
            max_image_resolution: None,
            max_video_resolution: Some("720p"),
            max_duration_s: Some(10),
            max_source_images: None,
            max_reference_images: Some(4),
            max_reference_videos: Some(2),
            max_reference_audios: None,
            reference_audio_media: false,
            native_audio_lipsync: false,
            supports_seed: true,
            pinned_frames: true,
            max_keyframes: None,
            quality_param: false,
            transparent_background: false,
            layer_decomposition: false,
            svg_layering: false,
            hard_mask: true,
            upscale: false,
            multi_turn: false,
            thinking_level: false,
            google_search: false,
        },
    },
    ModelInfo {
        id: "ltx-2.5",
        provider: ProviderId::VllmOmni,
        license_tier: LicenseTier::IndieSafe,
        display: "Lightricks LTX-2.5 Distilled (Indie-Safe Native 48 kHz A/V)",
        kind: "video",
        notes: "Lightricks/LTX-2.5-Diffusers (free commercial use <$10M/yr, no EU ban; gated HF download --exclude transformer_full/* = 72 GB) over vLLM-Omni. Native 48 kHz stereo audio + video, 8k+1 frame cadence (or omit num_frames for dynamic duration_head), 32px 1-stage (960x544, 8 steps) / 64px 2-stage (1920x1088, 8+3 steps), CFG=1.0. $0 marginal API spend.",
        approx_usd_unit: 0.0,
        unit: "second",
        capabilities: ModelCapabilities {
            text_to_image: false,
            image_edit: false,
            text_to_video: true,
            image_to_video: true,
            reference_to_video: false,
            video_edit: false,
            video_extend: false,
            max_image_resolution: None,
            max_video_resolution: Some("1080p"),
            max_duration_s: Some(15),
            max_source_images: None,
            max_reference_images: None,
            max_reference_videos: None,
            max_reference_audios: None,
            reference_audio_media: false,
            native_audio_lipsync: false,
            supports_seed: true,
            pinned_frames: false,
            max_keyframes: None,
            quality_param: false,
            transparent_background: false,
            layer_decomposition: false,
            svg_layering: false,
            hard_mask: false,
            upscale: false,
            multi_turn: false,
            thinking_level: false,
            google_search: false,
        },
    },
    ModelInfo {
        id: "wan-animate-2",
        provider: ProviderId::WanAnimate,
        license_tier: LicenseTier::Apache2,
        display: "Wan 2.2 Animate-2-14B (Apache 2.0 Dance & Character Transfer)",
        kind: "video",
        notes: "Pure Apache-2.0 Wan-AI/Wan2.2-Animate-2-14B via thin :8817 diffusers FastAPI sidecar (10-step distilled, CFG=1.0). Takes reference_image (hero_fullbody A-pose or character plate) + driving_video (Blender dance guide or reference clip) with decoupled objective 'Character appearance description: ... Background description: ...' prompt. $0 marginal API spend.",
        approx_usd_unit: 0.0,
        unit: "second",
        capabilities: ModelCapabilities {
            text_to_image: false,
            image_edit: false,
            text_to_video: false,
            image_to_video: true,
            reference_to_video: true,
            video_edit: false,
            video_extend: false,
            max_image_resolution: None,
            max_video_resolution: Some("720p"),
            max_duration_s: Some(15),
            max_source_images: None,
            max_reference_images: Some(1),
            max_reference_videos: Some(1),
            max_reference_audios: None,
            reference_audio_media: false,
            native_audio_lipsync: false,
            supports_seed: true,
            pinned_frames: false,
            max_keyframes: None,
            quality_param: false,
            transparent_background: false,
            layer_decomposition: false,
            svg_layering: false,
            hard_mask: false,
            upscale: false,
            multi_turn: false,
            thinking_level: false,
            google_search: false,
        },
    },
];

/// Supported image aspect ratios (includes Nano Banana 3 panoramic 1:4–8:1 and cinema 21:9 / 5:2).
pub const IMAGE_ASPECT_RATIOS: &[&str] = &[
    "1:1", "3:4", "4:3", "9:16", "16:9", "2:3", "3:2", "9:19.5", "19.5:9", "9:20", "20:9", "1:2",
    "2:1", "21:9", "5:2", "1:4", "4:1", "1:8", "8:1", "auto",
];

pub const VIDEO_ASPECT_RATIOS: &[&str] = &[
    "1:1", "16:9", "9:16", "4:3", "3:4", "3:2", "2:3", "21:9", "5:2",
];

pub const IMAGE_RESOLUTIONS: &[&str] = &["1k", "1.5k", "2k", "4k", "8k"];
pub const IMAGE_BACKGROUNDS: &[&str] = &["auto", "transparent"];
pub const IMAGE_OUTPUT_FORMATS: &[&str] = &["png", "svg"];
pub const THINKING_LEVELS: &[&str] = &["minimal", "medium", "high"];
pub const VIDEO_RESOLUTIONS: &[&str] = &["360p", "480p", "720p", "768p", "1080p", "2k", "4k"];
/// Common built-in TTS / Imagine voice ids (case-insensitive). Unknown ids are
/// forwarded upstream; xAI 400s with the live roster.
pub const PRESET_VOICE_IDS: &[&str] = &["ara", "eve", "leo", "rex"];
pub const MAX_REFERENCE_AUDIOS: u32 = 3;
pub const MAX_VIDEO_KEYFRAMES: u32 = 4;
pub const LEGACY_R2V_MAX_DURATION_S: u32 = 10;

/// Normalize a preset `voice_id`. Empty / junk rejected; unknown names pass.
pub fn parse_voice_id(s: &str) -> Result<String> {
    let t = s.trim().to_ascii_lowercase();
    if t.is_empty() {
        return Err(Error::invalid_mode("voice_id must be non-empty"));
    }
    if !t
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(Error::invalid_mode(format!("invalid voice_id: {s}")));
    }
    Ok(t)
}

/// Parse caller voice ids: skip blanks, cap at 3, lowercase.
pub fn parse_reference_audios<I, S>(ids: I) -> Result<Vec<String>>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut out = Vec::new();
    for s in ids {
        let t = s.as_ref().trim();
        if t.is_empty() {
            continue;
        }
        out.push(parse_voice_id(t)?);
    }
    if out.len() as u32 > MAX_REFERENCE_AUDIOS {
        return Err(Error::invalid_mode(format!(
            "at most {MAX_REFERENCE_AUDIOS} reference voices (tag them <AUDIO_0>… in the prompt)"
        )));
    }
    Ok(out)
}
/// Upstream `quality` values. Only `grok-imagine-image-2.0` accepts this field.
pub const IMAGE_QUALITY_LEVELS: &[&str] = &["low", "medium"];

/// Optional generation-quality knob for Image 2.0 (`quality` in the xAI body).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ImageQuality {
    Low,
    Medium,
}

impl ImageQuality {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
        }
    }

    pub fn parse(s: &str) -> Result<Self> {
        match s.trim() {
            "low" => Ok(Self::Low),
            "medium" => Ok(Self::Medium),
            other => Err(Error::invalid_mode(format!(
                "quality must be low or medium (got {other})"
            ))),
        }
    }
}

/// `None` / empty / `"auto"` → no explicit quality (upstream default is `medium` on 2.0).
pub fn parse_optional_image_quality(s: Option<&str>) -> Result<Option<ImageQuality>> {
    match s.map(str::trim) {
        None | Some("") | Some("auto") => Ok(None),
        Some(q) => ImageQuality::parse(q).map(Some),
    }
}

/// Reject `quality` on models that do not advertise `quality_param`.
pub fn validate_image_quality(model: ModelId, quality: Option<ImageQuality>) -> Result<()> {
    if quality.is_some() && !get(model).capabilities.quality_param {
        return Err(Error::invalid_mode(
            "quality is only supported on grok-imagine-image-2.0",
        ));
    }
    Ok(())
}

/// Optional background transparency knob (`response_format.background` on Nano Banana 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ImageBackground {
    Auto,
    Transparent,
}

impl ImageBackground {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Transparent => "transparent",
        }
    }

    pub fn parse(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "auto" => Ok(Self::Auto),
            "transparent" | "alpha" => Ok(Self::Transparent),
            other => Err(Error::invalid_mode(format!(
                "background must be auto or transparent (got {other})"
            ))),
        }
    }
}

pub fn parse_optional_image_background(s: Option<&str>) -> Result<Option<ImageBackground>> {
    match s.map(str::trim) {
        None | Some("") => Ok(None),
        Some(v) => ImageBackground::parse(v).map(Some),
    }
}

/// Optional reasoning effort knob (`generation_config.thinking_level` on Nano Banana 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThinkingLevel {
    Minimal,
    Medium,
    High,
}

impl ThinkingLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Minimal => "minimal",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }

    pub fn parse(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "minimal" | "low" => Ok(Self::Minimal),
            "medium" | "med" => Ok(Self::Medium),
            "high" => Ok(Self::High),
            other => Err(Error::invalid_mode(format!(
                "thinking_level must be minimal, medium, or high (got {other})"
            ))),
        }
    }
}

pub fn parse_optional_thinking_level(s: Option<&str>) -> Result<Option<ThinkingLevel>> {
    match s.map(str::trim) {
        None | Some("") | Some("auto") => Ok(None),
        Some(v) => ThinkingLevel::parse(v).map(Some),
    }
}

/// Output format for image generate/edit (`png` raster vs `svg` layered editable vector on NB3).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ImageOutputFormat {
    #[default]
    Png,
    Svg,
}

impl ImageOutputFormat {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Svg => "svg",
        }
    }

    pub fn parse(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "png" | "raster" | "image/png" => Ok(Self::Png),
            "svg" | "svg_layering" | "image/svg+xml" => Ok(Self::Svg),
            other => Err(Error::invalid_mode(format!(
                "output_format must be png or svg (got {other})"
            ))),
        }
    }
}

pub fn parse_optional_image_output_format(s: Option<&str>) -> Result<ImageOutputFormat> {
    match s.map(str::trim) {
        None | Some("") => Ok(ImageOutputFormat::Png),
        Some(v) => ImageOutputFormat::parse(v),
    }
}

/// Validate Nano Banana 3 power-tool constraints (SVG layering & hard binary masks).
pub fn validate_image_power_options(
    model: ModelId,
    output_format: ImageOutputFormat,
    has_mask: bool,
    google_search: bool,
    has_previous_interaction: bool,
) -> Result<()> {
    let caps = &get(model).capabilities;
    if output_format == ImageOutputFormat::Svg {
        if !caps.svg_layering {
            return Err(Error::invalid_mode(format!(
                "output_format=svg (svg_layering) is only supported on gemini-nano-banana-3 (got {})",
                model.as_str()
            )));
        }
        if has_previous_interaction {
            return Err(Error::invalid_mode(
                "svg_layering is single-turn only; omit continue_job / previous_interaction_id",
            ));
        }
        if google_search {
            return Err(Error::invalid_mode(
                "svg_layering cannot be combined with google_search grounding",
            ));
        }
    }
    if has_mask && !caps.hard_mask {
        return Err(Error::invalid_mode(format!(
            "hard binary mask editing is only supported on gemini-nano-banana-3 (got {})",
            model.as_str()
        )));
    }
    Ok(())
}

/// Validate Nano Banana 3 / Google Interactions extended image parameters against the catalog.
pub fn validate_image_extras(
    model: ModelId,
    background: Option<ImageBackground>,
    thinking_level: Option<ThinkingLevel>,
    google_search: bool,
    has_previous_interaction: bool,
) -> Result<()> {
    let caps = &get(model).capabilities;
    if background == Some(ImageBackground::Transparent) && !caps.transparent_background {
        return Err(Error::invalid_mode(format!(
            "background=transparent is only supported on gemini-nano-banana-3 (got {})",
            model.as_str()
        )));
    }
    if thinking_level.is_some() && !caps.thinking_level {
        return Err(Error::invalid_mode(format!(
            "thinking_level is only supported on gemini-nano-banana-3 (got {})",
            model.as_str()
        )));
    }
    if google_search && !caps.google_search {
        return Err(Error::invalid_mode(format!(
            "google_search grounding is not supported on {} (use gemini-nano-banana-3, 2.1, or 3-pro-image)",
            model.as_str()
        )));
    }
    if has_previous_interaction && !caps.multi_turn {
        return Err(Error::invalid_mode(format!(
            "multi-turn continue_job / previous_interaction_id is only supported on Google Interactions image models (got {})",
            model.as_str()
        )));
    }
    Ok(())
}

pub const IMAGE_N_MIN: u32 = 1;
pub const IMAGE_N_MAX: u32 = 10;

/// Validate an image generate (`edit=false`) or edit (`edit=true`) against the catalog.
///
/// Checks: image model + mode, aspect_ratio, resolution vs max, quality, `n` in 1–10,
/// edit source count vs `max_source_images`. Omitted AR/res are fine (upstream default).
pub fn validate_image(
    model: ModelId,
    edit: bool,
    aspect_ratio: Option<&str>,
    resolution: Option<&str>,
    quality: Option<ImageQuality>,
    n: u32,
    source_count: usize,
) -> Result<()> {
    let info = get(model);
    let caps = &info.capabilities;

    if !model.is_image() {
        return Err(Error::invalid_mode(format!(
            "{} is not an image model",
            model.as_str()
        )));
    }
    if edit {
        if !caps.image_edit {
            return Err(Error::invalid_mode(format!(
                "{} does not support image edit",
                model.as_str()
            )));
        }
        if source_count == 0 {
            return Err(Error::invalid_mode(
                "image edit requires at least one image",
            ));
        }
        let max_src = caps.max_source_images.unwrap_or(3);
        if source_count as u32 > max_src {
            return Err(Error::invalid_mode(format!(
                "image edit supports at most {max_src} source images"
            )));
        }
    } else if !caps.text_to_image {
        return Err(Error::invalid_mode(format!(
            "{} does not support text-to-image",
            model.as_str()
        )));
    }

    if !(IMAGE_N_MIN..=IMAGE_N_MAX).contains(&n) {
        return Err(Error::invalid_mode(format!(
            "n must be {IMAGE_N_MIN}–{IMAGE_N_MAX} (got {n})"
        )));
    }

    if let Some(ar) = aspect_ratio.map(str::trim).filter(|s| !s.is_empty()) {
        if !IMAGE_ASPECT_RATIOS
            .iter()
            .any(|a| a.eq_ignore_ascii_case(ar))
        {
            return Err(Error::invalid_mode(format!(
                "invalid image aspect_ratio: {ar}"
            )));
        }
    }

    if let Some(res) = resolution.map(str::trim).filter(|s| !s.is_empty()) {
        let res_l = res.to_ascii_lowercase();
        if !IMAGE_RESOLUTIONS.contains(&res_l.as_str()) {
            return Err(Error::invalid_mode(format!(
                "invalid image resolution: {res} (use 1k, 1.5k, 2k, 4k, or 8k)"
            )));
        }
        if let Some(max) = caps.max_image_resolution {
            let rank = |r: &str| match r {
                "1k" => 1,
                "1.5k" => 2,
                "2k" => 3,
                "4k" => 4,
                "8k" => 5,
                _ => 0,
            };
            if rank(&res_l) > rank(max) {
                return Err(Error::invalid_mode(format!(
                    "{} max resolution is {max}",
                    model.as_str()
                )));
            }
        }
    }

    validate_image_quality(model, quality)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoMode {
    TextToVideo,
    ImageToVideo,
    ReferenceToVideo,
}

/// Full video generation validation input (xAI Imagine, Google Omni, MiniMax H3).
#[derive(Debug, Clone, Copy)]
pub struct VideoValidation<'a> {
    pub model: ModelId,
    pub has_image: bool,
    pub has_last_frame: bool,
    pub keyframe_timestamps: &'a [f64],
    pub reference_count: usize,
    pub reference_video_count: usize,
    pub audio_count: usize,
    pub has_voice_id_audio: bool,
    pub has_media_audio: bool,
    pub aspect_ratio: Option<&'a str>,
    pub resolution: Option<&'a str>,
    pub duration: Option<u32>,
}

/// Validate a video generation request against the capability matrix (including
/// Video 1.5 `last_frame`, `keyframes`, combined I2V+R2V, cinema aspect ratios,
/// 1.5-lite limits, legacy R2V 10s cap, and MiniMax H3 `Ref2VA` / `Lip-Sync`).
pub fn validate_video(v: &VideoValidation<'_>) -> Result<()> {
    let info = get(v.model);
    let caps = &info.capabilities;

    if v.model.is_image() || v.model.is_speech() {
        return Err(Error::invalid_mode(format!(
            "{} is not a video model",
            v.model.as_str()
        )));
    }

    let has_refs = v.reference_count > 0 || v.reference_video_count > 0 || v.audio_count > 0;
    let has_pinned_extras = v.has_last_frame || !v.keyframe_timestamps.is_empty();

    if v.has_image
        && has_refs
        && !matches!(
            v.model,
            ModelId::Video15
                | ModelId::GeminiOmni12Flash
                | ModelId::MinimaxH3Max
                | ModelId::MinimaxH3Lipsync
                | ModelId::MinimaxH3Omni
                | ModelId::WanVace14b
                | ModelId::WanAnimate2
        )
    {
        return Err(Error::invalid_mode(format!(
            "cannot combine image with reference_images / reference_videos / reference_audios on {}",
            v.model.as_str()
        )));
    }

    if has_refs && !caps.reference_to_video {
        return Err(Error::invalid_mode(format!(
            "{} does not support reference-to-video",
            v.model.as_str()
        )));
    }
    if v.has_image && !caps.image_to_video {
        return Err(Error::invalid_mode(format!(
            "{} does not support image-to-video",
            v.model.as_str()
        )));
    }
    if !v.has_image && !has_refs && !has_pinned_extras && !caps.text_to_video {
        return Err(Error::invalid_mode(format!(
            "{} does not support text-to-video",
            v.model.as_str()
        )));
    }

    if v.model == ModelId::MinimaxH3Lipsync {
        if !v.has_image {
            return Err(Error::invalid_mode(
                "minimax-h3-lipsync requires a portrait image (image=)",
            ));
        }
        if v.audio_count != 1 || !v.has_media_audio {
            return Err(Error::invalid_mode(
                "minimax-h3-lipsync requires exactly 1 audio clip in reference_audios (library:{job_id}, URL, or file path)",
            ));
        }
    }

    if v.model == ModelId::WanAnimate2 {
        if !v.has_image && v.reference_count == 0 {
            return Err(Error::invalid_mode(
                "wan-animate-2 requires a character reference image (image= or reference_images[0])",
            ));
        }
        if v.reference_video_count != 1 {
            return Err(Error::invalid_mode(
                "wan-animate-2 requires exactly 1 driving_video in reference_videos (Blender motion guide or choreography clip)",
            ));
        }
    }

    // MiniMax H3 Ref2VA rejects pure audio-only references without visual grounding.
    if matches!(v.model, ModelId::MinimaxH3Max | ModelId::MinimaxH3Omni)
        && v.audio_count > 0
        && !v.has_image
        && v.reference_count == 0
        && v.reference_video_count == 0
    {
        return Err(Error::invalid_mode(format!(
            "{} Ref2VA cannot run with reference_audios alone — supply at least one image, reference_image, or reference_video",
            v.model.as_str()
        )));
    }

    // MiniMax H3 (vLLM-Omni / fal.ai Ref2VA) enforces a hard 12-file combined ceiling across
    // all reference images, videos, and audios (even though per-modality caps sum to 15).
    if matches!(v.model, ModelId::MinimaxH3Max | ModelId::MinimaxH3Omni) {
        let total_refs = usize::from(v.has_image)
            + usize::from(v.has_last_frame)
            + v.reference_count
            + v.reference_video_count
            + v.audio_count;
        if total_refs > 12 {
            return Err(Error::invalid_mode(format!(
                "{} supports at most 12 combined reference files (images + videos + audios; got {total_refs}) — trim unused plates to the minimal effective kit",
                v.model.as_str()
            )));
        }
    }

    if v.has_last_frame && !caps.pinned_frames {
        return Err(Error::invalid_mode(format!(
            "{} does not support last_frame",
            v.model.as_str()
        )));
    }

    if let Some(d) = v.duration {
        let min_d = match v.model {
            ModelId::GeminiOmni12Flash => 3,
            ModelId::MinimaxH3Omni => 4,
            ModelId::MinimaxH3Max | ModelId::MinimaxH3Lipsync | ModelId::MinimaxH3Turbo => 5,
            _ => 1,
        };
        if d < min_d {
            return Err(Error::invalid_mode(format!(
                "{} duration must be >= {min_d}s",
                v.model.as_str()
            )));
        }
        if let Some(max) = caps.max_duration_s {
            if d > max {
                return Err(Error::invalid_mode(format!("duration max is {max}s")));
            }
        }
        if v.model == ModelId::Video && has_refs && d > LEGACY_R2V_MAX_DURATION_S {
            return Err(Error::invalid_mode(format!(
                "grok-imagine-video reference-to-video max duration is {LEGACY_R2V_MAX_DURATION_S}s (use grok-imagine-video-1.5 for up to 15s)"
            )));
        }
        if v.model == ModelId::GeminiOmni12Flash && v.has_image && v.has_last_frame && d > 10 {
            return Err(Error::invalid_mode(
                "gemini-omni-1.2-flash first+last frame interpolation supports 3–10s",
            ));
        }
    }

    if !v.keyframe_timestamps.is_empty() {
        let Some(max_kf) = caps.max_keyframes else {
            return Err(Error::invalid_mode(format!(
                "{} does not support keyframes",
                v.model.as_str()
            )));
        };
        if v.keyframe_timestamps.len() as u32 > max_kf {
            return Err(Error::invalid_mode(format!(
                "at most {max_kf} keyframes allowed (got {})",
                v.keyframe_timestamps.len()
            )));
        }
        let dur_s = v.duration.unwrap_or(8);
        let dur_f = f64::from(dur_s);
        let max_slot = i64::from(dur_s) * 3;
        let mut seen_slots: Vec<(i64, f64)> = Vec::with_capacity(v.keyframe_timestamps.len());
        for &t in v.keyframe_timestamps {
            if !t.is_finite() || t <= 0.0 || t >= dur_f {
                return Err(Error::invalid_mode(format!(
                    "keyframe timestamp_s must be strictly inside (0, {dur_s}) (got {t})"
                )));
            }
            let slot = (t * 3.0).round() as i64;
            if slot <= 0 || slot >= max_slot {
                return Err(Error::invalid_mode(format!(
                    "keyframe timestamp_s={t} snaps onto clip endpoint on the 1/3s grid (use image / last_frame for endpoints)"
                )));
            }
            if let Some((_, prev_t)) = seen_slots.iter().find(|(s, _)| *s == slot) {
                return Err(Error::invalid_mode(format!(
                    "keyframes at {prev_t}s and {t}s round to the same 1/3s grid slot; keep anchors at least 1/3s apart"
                )));
            }
            seen_slots.push((slot, t));
        }
    }

    if v.reference_count > 0 {
        match caps.max_reference_images {
            None => {
                return Err(Error::invalid_mode(format!(
                    "{} does not accept reference images",
                    v.model.as_str()
                )));
            }
            Some(max_refs) if v.reference_count as u32 > max_refs => {
                return Err(Error::invalid_mode(format!(
                    "at most {max_refs} reference images allowed on {}",
                    v.model.as_str()
                )));
            }
            Some(_) => {}
        }
    }

    if v.reference_video_count > 0 {
        match caps.max_reference_videos {
            None => {
                return Err(Error::invalid_mode(format!(
                    "{} does not accept reference_videos (supported on MiniMax H3 models)",
                    v.model.as_str()
                )));
            }
            Some(max_vids) if v.reference_video_count as u32 > max_vids => {
                return Err(Error::invalid_mode(format!(
                    "at most {max_vids} reference videos allowed on {}",
                    v.model.as_str()
                )));
            }
            Some(_) => {}
        }
    }

    if v.audio_count > 0 {
        match caps.max_reference_audios {
            None => {
                return Err(Error::invalid_mode(format!(
                    "{} does not accept reference_audios",
                    v.model.as_str()
                )));
            }
            Some(max) if v.audio_count as u32 > max => {
                return Err(Error::invalid_mode(format!(
                    "at most {max} reference_audios allowed on {}",
                    v.model.as_str()
                )));
            }
            Some(_) => {}
        }
        if caps.reference_audio_media && v.has_voice_id_audio {
            return Err(Error::invalid_mode(format!(
                "{} expects audio clip media refs (library:{{job_id}}, URL, or file path) in reference_audios, not xAI preset voice names",
                v.model.as_str()
            )));
        }
        if !caps.reference_audio_media && v.has_media_audio {
            return Err(Error::invalid_mode(format!(
                "{} only accepts preset voice names (eve, ara, leo, …) in reference_audios — use minimax-h3-max, minimax-h3-lipsync, or minimax-h3-omni for audio clip conditioning",
                v.model.as_str()
            )));
        }
    }

    if let Some(ar) = v.aspect_ratio.map(str::trim).filter(|s| !s.is_empty()) {
        if !VIDEO_ASPECT_RATIOS
            .iter()
            .any(|a| a.eq_ignore_ascii_case(ar))
        {
            return Err(Error::invalid_mode(format!(
                "invalid video aspect_ratio: {ar}"
            )));
        }
    }

    if let Some(res) = v.resolution.map(str::trim).filter(|s| !s.is_empty()) {
        let res_l = res.to_ascii_lowercase();
        if !VIDEO_RESOLUTIONS.contains(&res_l.as_str()) {
            return Err(Error::invalid_mode(format!(
                "invalid video resolution: {res}"
            )));
        }
        if v.model.provider() == ProviderId::Xai && matches!(res_l.as_str(), "360p" | "768p" | "2k")
        {
            return Err(Error::invalid_mode(format!(
                "{res_l} is not supported on xAI (use 480p, 720p, or 1080p)"
            )));
        }
        if v.model == ModelId::GeminiOmni12Flash && matches!(res_l.as_str(), "480p" | "768p" | "2k")
        {
            return Err(Error::invalid_mode(format!(
                "gemini-omni-1.2-flash supports 360p, 720p, 1080p, or 4k (not {res_l})"
            )));
        }
        if v.model.is_minimax_h3() && matches!(res_l.as_str(), "360p" | "4k") {
            return Err(Error::invalid_mode(format!(
                "{} supports 480p, 768p (or 720p alias), 1080p, or 2k (not {res_l})",
                v.model.as_str()
            )));
        }
        if let Some(max) = caps.max_video_resolution {
            let rank = |r: &str| match r {
                "360p" => 1,
                "480p" => 2,
                "720p" => 3,
                "768p" => 4,
                "1080p" => 5,
                "2k" => 6,
                "4k" => 7,
                _ => 0,
            };
            if rank(&res_l) > rank(max) {
                return Err(Error::invalid_mode(format!(
                    "{} max resolution is {max}",
                    v.model.as_str()
                )));
            }
        }
        if v.model.provider() == ProviderId::Xai
            && res_l == "1080p"
            && (has_refs || has_pinned_extras)
        {
            return Err(Error::invalid_mode(
                "1080p is not supported with reference_images, reference_audios, last_frame, or keyframes on xAI (max 720p)",
            ));
        }
    }

    Ok(())
}

/// Normalize shorthand multimodal reference tags into official MiniMax H3 syntax:
/// - `<IMAGE_N>` / `@ImageN` → `<Picture N>`
/// - `<VIDEO_N>` / `@VideoN` → `<Video N>`
/// - `<AUDIO_N>` / `@AudioN` → `<Audio N>`
///
/// Official `<Picture N>`, `<Video N>`, `<Audio N>`, `<Subject N>`, and `<d>...</d>`
/// tags are preserved verbatim.
pub fn normalize_h3_prompt_tags(prompt: &str) -> String {
    let mut out = String::with_capacity(prompt.len() + 16);
    let bytes = prompt.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        // Angle-bracket forms: <IMAGE_1>, <VIDEO_2>, <AUDIO_1> (case-insensitive)
        if bytes[i] == b'<' {
            if let Some((canonical, next_idx)) = parse_angle_shorthand(&prompt[i..]) {
                out.push_str(&canonical);
                i += next_idx;
                continue;
            }
        }
        // @-shorthand forms: @Image1, @Picture1, @Video2, @Audio1 (case-insensitive)
        if bytes[i] == b'@' {
            if let Some((canonical, next_idx)) = parse_at_shorthand(&prompt[i..]) {
                out.push_str(&canonical);
                i += next_idx;
                continue;
            }
        }
        let ch = prompt[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn parse_angle_shorthand(s: &str) -> Option<(String, usize)> {
    let rest = s.strip_prefix('<')?;
    let close = rest.find('>')?;
    let inner = &rest[..close];
    let (prefix, digits) = inner.split_once('_')?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let idx: usize = digits.parse().ok()?;
    let label = match prefix.to_ascii_uppercase().as_str() {
        "IMAGE" | "IMG" | "PICTURE" | "PIC" => "Picture",
        "VIDEO" | "VID" => "Video",
        "AUDIO" | "AUD" => "Audio",
        _ => return None,
    };
    Some((format!("<{label} {idx}>"), close + 2))
}

fn parse_at_shorthand(s: &str) -> Option<(String, usize)> {
    let rest = s.strip_prefix('@')?;
    let prefixes: &[(&str, &str)] = &[
        ("picture", "Picture"),
        ("image", "Picture"),
        ("video", "Video"),
        ("audio", "Audio"),
    ];
    let lower = rest.to_ascii_lowercase();
    for (p, label) in prefixes {
        if let Some(after) = lower.strip_prefix(p) {
            let after_orig = &rest[p.len()..];
            let (sep_len, digits_start) = if let Some(stripped) = after_orig.strip_prefix('_') {
                (1, stripped)
            } else {
                (0, after_orig)
            };
            let digit_len = digits_start
                .bytes()
                .take_while(|b| b.is_ascii_digit())
                .count();
            if digit_len == 0 {
                continue;
            }
            let next_after = &digits_start[digit_len..];
            if next_after
                .chars()
                .next()
                .map(|c| c.is_ascii_alphanumeric() || c == '_')
                .unwrap_or(false)
            {
                continue;
            }
            let idx: usize = digits_start[..digit_len].parse().ok()?;
            let _ = after;
            return Some((
                format!("<{label} {idx}>"),
                1 + p.len() + sep_len + digit_len,
            ));
        }
    }
    None
}

/// Validate that every 1-based `<Picture N>`, `<Video N>`, `<Audio N>` tag in a
/// normalized MiniMax H3 prompt points to an actually attached reference asset.
pub fn validate_h3_prompt_tags(
    prompt: &str,
    image_count: usize,
    video_count: usize,
    audio_count: usize,
) -> Result<()> {
    let mut rest = prompt;
    while let Some(open) = rest.find('<') {
        rest = &rest[open + 1..];
        let Some(close) = rest.find('>') else {
            break;
        };
        let inner = &rest[..close];
        rest = &rest[close + 1..];
        if let Some((kind, num_str)) = inner.split_once(' ') {
            if !num_str.is_empty() && num_str.bytes().all(|b| b.is_ascii_digit()) {
                let idx: usize = num_str.parse().unwrap_or(0);
                match kind {
                    "Picture" if idx == 0 || idx > image_count => {
                        return Err(Error::invalid_mode(format!(
                            "prompt references <Picture {idx}>, but only {image_count} image(s) are attached (1-based indexing)"
                        )));
                    }
                    "Video" if idx == 0 || idx > video_count => {
                        return Err(Error::invalid_mode(format!(
                            "prompt references <Video {idx}>, but only {video_count} reference_video(s) are attached (1-based indexing)"
                        )));
                    }
                    "Audio" if idx == 0 || idx > audio_count => {
                        return Err(Error::invalid_mode(format!(
                            "prompt references <Audio {idx}>, but only {audio_count} reference_audio(s) are attached (1-based indexing)"
                        )));
                    }
                    _ => {}
                }
            }
        }
    }
    Ok(())
}

/// Resolve `(width, height)` pixel dimensions for self-hosted `vLLM-Omni` MiniMax H3.
///
/// Matches `vllm-omni`'s `resolve_minimax_h3_output_canvas` policy:
/// - Every dimension is aligned to a multiple of **32** (`H3-VisualVAE` 16× × DiT 2×2 patch = 32×).
/// - At the native `768p` tier, total pixel area is capped at `768 * 1344 = 1,032,192` px so
///   `16:9` → `1344×768`, `9:16` → `768×1344`, `21:9` → `1536×672`, `4:3` → `1024×768`, `1:1` → `768×768`.
pub fn h3_dimensions_for(resolution: Option<&str>, aspect_ratio: Option<&str>) -> (u32, u32) {
    const H3_768P_MAX_PIXELS: f64 = 768.0 * 1344.0;
    let res = resolution
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_else(|| "768p".into());
    let short_side: f64 = match res.as_str() {
        "480p" => 480.0,
        "1080p" => 1088.0,
        "2k" => 1440.0,
        _ => 768.0, // 768p default (and 720p alias)
    };
    let (rw, rh): (f64, f64) = match aspect_ratio
        .map(|s| s.trim().to_ascii_lowercase())
        .as_deref()
    {
        Some("9:16") => (9.0, 16.0),
        Some("1:1") => (1.0, 1.0),
        Some("4:3") => (4.0, 3.0),
        Some("3:4") => (3.0, 4.0),
        Some("3:2") => (3.0, 2.0),
        Some("2:3") => (2.0, 3.0),
        Some("21:9") => (21.0, 9.0),
        Some("5:2") => (5.0, 2.0),
        _ => (16.0, 9.0),
    };
    let (mut raw_w, mut raw_h) = if rw >= rh {
        (short_side * (rw / rh), short_side)
    } else {
        (short_side, short_side * (rh / rw))
    };
    if (short_side - 768.0).abs() < f64::EPSILON {
        let area = raw_w * raw_h;
        if area > H3_768P_MAX_PIXELS {
            let scale = (H3_768P_MAX_PIXELS / area).sqrt();
            raw_w *= scale;
            raw_h *= scale;
        }
    }
    let round32 = |v: f64| (((v / 32.0).round() as u32).max(8)) * 32;
    (round32(raw_w), round32(raw_h))
}

/// Snap an output frame count to the exact latent temporal cadence required by an open video model.
///
/// - **Wan 2.2 / Wan-VACE / Wan-Animate-2:** `4k + 1` (minimum 5, e.g., `81`, `121` @ 24 fps)
/// - **Lightricks LTX-2.5:** `8k + 1` (minimum 9, e.g., `97`, `121`, `161`)
/// - **MiniMax H3 Omni:** `17k + 5` (minimum 90 = 4s @ 24 fps, max 362 ≈ 15s)
pub fn snap_frame_count(model: ModelId, target_frames: u32) -> u32 {
    match model {
        ModelId::Wan22Ti2v5b
        | ModelId::Wan22T2vA14b
        | ModelId::Wan22I2vA14b
        | ModelId::WanVace14b
        | ModelId::WanAnimate2 => {
            if target_frames <= 5 {
                return 5;
            }
            let k = ((f64::from(target_frames) - 1.0) / 4.0).round().max(1.0) as u32;
            k * 4 + 1
        }
        ModelId::Ltx25 => {
            if target_frames <= 9 {
                return 9;
            }
            let k = ((f64::from(target_frames) - 1.0) / 8.0).round().max(1.0) as u32;
            k * 8 + 1
        }
        ModelId::MinimaxH3Omni => {
            let clamped = target_frames.clamp(90, 362);
            let k = ((f64::from(clamped) - 5.0) / 17.0).round().clamp(5.0, 21.0) as u32;
            k * 17 + 5
        }
        _ => target_frames.max(1),
    }
}

/// Resolve `(width, height)` pixel dimensions aligned to each open video model's VAE/DiT grid.
///
/// - **`minimax-h3-omni`:** 32 px grid (`h3_dimensions_for`)
/// - **`wan22-*` / `wan-vace-14b` / `wan-animate-2`:** 16 px grid (`1280x704` @ 720p 16:9, `704x1280` @ 9:16, `832x480` @ 480p)
/// - **`ltx-2.5`:** 32 px grid for 1-stage (`960x544` default / `480p`–`720p`) and 64 px grid for 2-stage `1080p` (`1920x1088`)
pub fn open_video_dimensions_for(
    model: ModelId,
    resolution: Option<&str>,
    aspect_ratio: Option<&str>,
) -> (u32, u32) {
    if model == ModelId::MinimaxH3Omni {
        return h3_dimensions_for(resolution, aspect_ratio);
    }
    let res = resolution
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_default();
    let ar = aspect_ratio
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_else(|| "16:9".into());
    let (rw, rh): (f64, f64) = match ar.as_str() {
        "9:16" => (9.0, 16.0),
        "1:1" => (1.0, 1.0),
        "4:3" => (4.0, 3.0),
        "3:4" => (3.0, 4.0),
        "3:2" => (3.0, 2.0),
        "2:3" => (2.0, 3.0),
        "21:9" => (21.0, 9.0),
        "5:2" => (5.0, 2.0),
        _ => (16.0, 9.0),
    };

    if model == ModelId::Ltx25 {
        // Two-stage 1080p uses 64px alignment (1920x1088 for 16:9); 1-stage uses 32px (960x544 for 16:9).
        if res == "1080p" {
            let short = 1088.0;
            let (raw_w, raw_h) = if rw >= rh {
                (short * (rw / rh), short)
            } else {
                (short, short * (rh / rw))
            };
            let round64 = |v: f64| (((v / 64.0).round() as u32).max(4)) * 64;
            return (round64(raw_w), round64(raw_h));
        }
        let short = match res.as_str() {
            "720p" | "768p" => 704.0,
            _ => 544.0, // default 1-stage 960x544
        };
        let (raw_w, raw_h) = if rw >= rh {
            (short * (rw / rh), short)
        } else {
            (short, short * (rh / rw))
        };
        let round32 = |v: f64| (((v / 32.0).round() as u32).max(8)) * 32;
        return (round32(raw_w), round32(raw_h));
    }

    // Wan 2.2 / Wan-VACE / Wan-Animate-2: 16px grid (1280x704 @ 720p 16:9, 832x480 @ 480p 16:9)
    let is_480p = res == "480p";
    match (is_480p, ar.as_str()) {
        (false, "16:9") => return (1280, 704),
        (false, "9:16") => return (704, 1280),
        (true, "16:9") => return (832, 480),
        (true, "9:16") => return (480, 832),
        _ => {}
    }
    let short = if is_480p { 480.0 } else { 704.0 };
    let (raw_w, raw_h) = if rw >= rh {
        (short * (rw / rh), short)
    } else {
        (short, short * (rh / rw))
    };
    let round16 = |v: f64| (((v / 16.0).round() as u32).max(16)) * 16;
    (round16(raw_w), round16(raw_h))
}

/// Lint a `Wan2.2-Animate-2` prompt against the decoupled zero-action two-part schema.
///
/// Returns non-fatal advisory warnings when the prompt omits `Character appearance description:` /
/// `Background description:` or contains conflicting motion/camera verbs that fight the driving video.
pub fn validate_wan_animate_prompt(prompt: &str) -> Vec<String> {
    let lower = prompt.to_ascii_lowercase();
    let mut warnings = Vec::new();
    if !lower.contains("character appearance description") {
        warnings.push(
            "wan-animate-2 works best with an explicit 'Character appearance description: ...' section (face, hair, outfit/footwear — no motion verbs)".into(),
        );
    }
    if !lower.contains("background description") {
        warnings.push(
            "wan-animate-2 works best with an explicit 'Background description: ...' section (lighting, color palette, environment — no camera verbs)".into(),
        );
    }
    const CONFLICT_VERBS: &[&str] = &[
        "dances",
        "dancing",
        "spins",
        "spinning",
        "jumps",
        "jumping",
        "runs",
        "running",
        "walks",
        "walking",
        "panning",
        "dolly",
        "zoom in",
        "zoom out",
        "camera orbits",
    ];
    let hit: Vec<&str> = CONFLICT_VERBS
        .iter()
        .copied()
        .filter(|kw| lower.contains(kw))
        .collect();
    if !hit.is_empty() {
        warnings.push(format!(
            "wan-animate-2 prompt contains motion/camera words ({}) that may fight the driving video; keep text strictly objective appearance + static background",
            hit.join(", ")
        ));
    }
    warnings
}

/// Validate a video generation request against the capability matrix (legacy
/// positional signature; prefer [`validate_video`] for pinned-frame checks).
pub fn validate_video_generate(
    model: ModelId,
    mode: VideoMode,
    resolution: Option<&str>,
    duration: Option<u32>,
    reference_count: usize,
    audio_count: usize,
) -> Result<()> {
    let has_image = mode == VideoMode::ImageToVideo;
    let effective_refs =
        if mode == VideoMode::ReferenceToVideo && reference_count == 0 && audio_count == 0 {
            1
        } else {
            reference_count
        };
    let is_media_audio = get(model).capabilities.reference_audio_media;
    validate_video(&VideoValidation {
        model,
        has_image,
        has_last_frame: false,
        keyframe_timestamps: &[],
        reference_count: effective_refs,
        reference_video_count: 0,
        audio_count,
        has_voice_id_audio: audio_count > 0 && !is_media_audio,
        has_media_audio: audio_count > 0 && is_media_audio,
        aspect_ratio: None,
        resolution,
        duration,
    })
}

pub const VIDEO_EXTEND_MIN_S: u32 = 2;
pub const VIDEO_EXTEND_MAX_S: u32 = 10;
pub const VIDEO_EXTEND_DEFAULT_S: u32 = 6;

/// Extend segment length. Omitted → 6s. Out of 2–10 is an error (not clamped).
pub fn parse_video_extend_duration(duration: Option<u32>) -> Result<u32> {
    match duration {
        None => Ok(VIDEO_EXTEND_DEFAULT_S),
        Some(d) if (VIDEO_EXTEND_MIN_S..=VIDEO_EXTEND_MAX_S).contains(&d) => Ok(d),
        Some(d) => Err(Error::invalid_mode(format!(
            "video extend duration must be {VIDEO_EXTEND_MIN_S}–{VIDEO_EXTEND_MAX_S}s (got {d})"
        ))),
    }
}

/// Default generate model when the caller omitted / passed `auto`.
/// T2V, I2V, and R2V all pick Video 1.5. Edit/extend do not use this helper
/// (they stay on legacy `Video` at their call sites).
pub fn default_video_model_for(_mode: VideoMode) -> ModelId {
    ModelId::Video15
}

pub fn default_image_model() -> ModelId {
    ModelId::Image
}

/// Parse an optional model selector from an API / agent caller.
///
/// `None`, an empty string, and the literal `"auto"` all mean "let the server pick
/// the default for this operation" and return `Ok(None)`. Any other value is parsed
/// as a concrete model (error on unknown). This lets a caller pass `model: "auto"`
/// (as `docs/APEXOS_IMAGINARIUM.md` and the SPA do) instead of getting a 400.
pub fn parse_model_selector(s: Option<&str>) -> Result<Option<ModelId>> {
    match s.map(str::trim) {
        None | Some("") | Some("auto") => Ok(None),
        Some(m) => ModelId::parse(m).map(Some),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_15_allows_t2v_and_r2v() {
        assert!(validate_video_generate(
            ModelId::Video15,
            VideoMode::TextToVideo,
            Some("1080p"),
            Some(8),
            0,
            0
        )
        .is_ok());
        assert!(validate_video_generate(
            ModelId::Video15,
            VideoMode::ReferenceToVideo,
            Some("720p"),
            Some(8),
            3,
            1
        )
        .is_ok());
        assert!(validate_video_generate(
            ModelId::Video15,
            VideoMode::ReferenceToVideo,
            Some("1080p"),
            Some(8),
            1,
            0
        )
        .is_err());
        assert!(validate_video_generate(
            ModelId::Video,
            VideoMode::ReferenceToVideo,
            None,
            Some(8),
            1,
            1
        )
        .is_err());
    }

    #[test]
    fn only_15_allows_1080p_on_t2v_i2v() {
        assert!(validate_video_generate(
            ModelId::Video15,
            VideoMode::ImageToVideo,
            Some("1080p"),
            Some(8),
            0,
            0
        )
        .is_ok());
        assert!(validate_video_generate(
            ModelId::Video,
            VideoMode::TextToVideo,
            Some("1080p"),
            Some(8),
            0,
            0
        )
        .is_err());
    }

    #[test]
    fn extend_duration_rejects_out_of_range_instead_of_clamping() {
        assert_eq!(parse_video_extend_duration(None).unwrap(), 6);
        assert_eq!(parse_video_extend_duration(Some(2)).unwrap(), 2);
        assert_eq!(parse_video_extend_duration(Some(10)).unwrap(), 10);
        assert!(parse_video_extend_duration(Some(1)).is_err());
        assert!(parse_video_extend_duration(Some(11)).is_err());
        assert!(parse_video_extend_duration(Some(15)).is_err());
    }

    #[test]
    fn default_generate_model_is_15() {
        assert_eq!(
            default_video_model_for(VideoMode::TextToVideo),
            ModelId::Video15
        );
        assert_eq!(
            default_video_model_for(VideoMode::ReferenceToVideo),
            ModelId::Video15
        );
    }

    #[test]
    fn voice_ids_normalize() {
        assert_eq!(parse_voice_id("Eve").unwrap(), "eve");
        assert!(parse_voice_id("").is_err());
        assert_eq!(parse_reference_audios(["eve", "", "ARA"]).unwrap().len(), 2);
        assert!(parse_reference_audios(["a", "b", "c", "d"]).is_err());
        assert_eq!(
            open_video_dimensions_for(ModelId::Wan22T2vA14b, Some("720p"), Some("16:9")),
            (1280, 704)
        );
        assert_eq!(
            open_video_dimensions_for(ModelId::WanVace14b, Some("480p"), Some("16:9")),
            (832, 480)
        );
        assert_eq!(
            open_video_dimensions_for(ModelId::WanAnimate2, Some("720p"), Some("9:16")),
            (704, 1280)
        );
    }

    #[test]
    fn model_aliases_parse() {
        assert_eq!(ModelId::parse("quality").unwrap(), ModelId::ImageQuality);
        assert_eq!(ModelId::parse("1.5").unwrap(), ModelId::Video15);
        assert_eq!(ModelId::parse("1.5-lite").unwrap(), ModelId::Video15Lite);
        assert_eq!(ModelId::parse("lite").unwrap(), ModelId::Video15Lite);
        assert_eq!(
            ModelId::parse("grok-imagine-video-1.5-lite").unwrap(),
            ModelId::Video15Lite
        );
        assert_eq!(ModelId::parse("2.0").unwrap(), ModelId::Image20);
        assert_eq!(ModelId::parse("image-2.0").unwrap(), ModelId::Image20);
        assert_eq!(
            ModelId::parse("grok-imagine-image-2.0").unwrap(),
            ModelId::Image20
        );
        assert_eq!(
            ModelId::parse("grok-imagine-image-2.0-preview").unwrap(),
            ModelId::Image20
        );
        assert!(ModelId::Image20.is_image());
        assert!(!ModelId::Video.is_image());
        assert!(!ModelId::Video15Lite.is_image());
    }

    #[test]
    fn catalog_covers_every_model_id() {
        for id in [
            ModelId::Image,
            ModelId::ImageQuality,
            ModelId::Image20,
            ModelId::Video,
            ModelId::Video15,
            ModelId::Video15Lite,
            ModelId::GeminiNanoBanana3,
            ModelId::GeminiNanoBanana21,
            ModelId::Gemini31FlashLiteImage,
            ModelId::Gemini3ProImage,
            ModelId::GeminiOmni12Flash,
            ModelId::Gemini38FlashTts,
            ModelId::Gemini38FlashLiteTts,
            ModelId::GrokTts,
            ModelId::LocalTts,
            ModelId::MinimaxH3Max,
            ModelId::MinimaxH3Lipsync,
            ModelId::MinimaxH3Turbo,
            ModelId::MinimaxH3Omni,
            ModelId::MinimaxMusic3,
            ModelId::AceMusicV1Flash,
            ModelId::AceStep15Xl,
            ModelId::AceStep15,
            ModelId::StableAudio3Medium,
            ModelId::StableAudio3SmallMusic,
            ModelId::StableAudio3SmallSfx,
            ModelId::GoogleLyria4,
            ModelId::Wan22Ti2v5b,
            ModelId::Wan22T2vA14b,
            ModelId::Wan22I2vA14b,
            ModelId::WanVace14b,
            ModelId::Ltx25,
            ModelId::WanAnimate2,
        ] {
            assert_eq!(get(id).id, id.as_str());
            assert_eq!(get(id).provider, id.provider());
        }
        assert_eq!(catalog().len(), 33);
        assert!(ModelId::GoogleLyria4.is_music());
        assert_eq!(ModelId::GoogleLyria4.provider(), ProviderId::Google);
        assert_eq!(ModelId::parse("lyria").unwrap(), ModelId::GoogleLyria4);
        assert_eq!(ModelId::parse("lyria-4").unwrap(), ModelId::GoogleLyria4);
        assert_eq!(
            ModelId::parse("google-music").unwrap(),
            ModelId::GoogleLyria4
        );
        assert!(ModelId::MinimaxMusic3.is_music());
        assert!(ModelId::AceMusicV1Flash.is_music());
        assert!(ModelId::AceStep15Xl.is_music());
        assert!(ModelId::StableAudio3Medium.is_music());
        assert!(ModelId::StableAudio3Medium.is_sfx());
        assert!(ModelId::StableAudio3SmallSfx.is_sfx());
        assert_eq!(ModelId::parse("music3").unwrap(), ModelId::MinimaxMusic3);
        assert_eq!(
            ModelId::parse("ace-flash").unwrap(),
            ModelId::AceMusicV1Flash
        );
        assert_eq!(
            ModelId::parse("acemusic").unwrap(),
            ModelId::AceMusicV1Flash
        );
        assert_eq!(ModelId::parse("acestep-xl").unwrap(), ModelId::AceStep15Xl);
        assert_eq!(
            ModelId::parse("sa3-sfx").unwrap(),
            ModelId::StableAudio3SmallSfx
        );
        assert!(ModelId::Gemini38FlashTts.is_speech());
        assert!(ModelId::GrokTts.is_speech());
        assert!(ModelId::LocalTts.is_speech());
        assert_eq!(ModelId::parse("tts").unwrap(), ModelId::Gemini38FlashTts);
        assert_eq!(ModelId::parse("grok-tts").unwrap(), ModelId::GrokTts);
        assert_eq!(ModelId::parse("local-tts").unwrap(), ModelId::LocalTts);
        assert_eq!(ModelId::GeminiOmni12Flash.provider(), ProviderId::Google);
        assert_eq!(ModelId::GeminiNanoBanana3.provider(), ProviderId::Google);
        assert_eq!(ModelId::Video15.provider(), ProviderId::Xai);
        assert!(ModelId::GeminiNanoBanana3.is_image());
        assert!(ModelId::GeminiNanoBanana21.is_image());
        assert!(!ModelId::GeminiOmni12Flash.is_image());
        assert_eq!(ModelId::parse("omni").unwrap(), ModelId::GeminiOmni12Flash);
        // Latest flagship Nano Banana 3 is default for shorthand Google aliases, while 2.1 remains addressable.
        assert_eq!(
            ModelId::parse("nano-banana").unwrap(),
            ModelId::GeminiNanoBanana3
        );
        assert_eq!(ModelId::parse("nb3").unwrap(), ModelId::GeminiNanoBanana3);
        assert_eq!(
            ModelId::parse("nano-banana-2.1").unwrap(),
            ModelId::GeminiNanoBanana21
        );
        assert!(validate_image(
            ModelId::GeminiNanoBanana3,
            true,
            Some("8:1"),
            Some("8k"),
            None,
            1,
            14
        )
        .is_ok());
        assert!(validate_image(
            ModelId::GeminiNanoBanana21,
            false,
            Some("16:9"),
            Some("8k"),
            None,
            1,
            0
        )
        .is_err());
        assert!(validate_image_extras(
            ModelId::GeminiNanoBanana3,
            Some(ImageBackground::Transparent),
            Some(ThinkingLevel::High),
            true,
            true,
        )
        .is_ok());
        assert!(validate_image_extras(
            ModelId::Image20,
            Some(ImageBackground::Transparent),
            None,
            false,
            false,
        )
        .is_err());
        assert!(validate_image_extras(
            ModelId::GeminiNanoBanana21,
            None,
            Some(ThinkingLevel::Medium),
            false,
            false,
        )
        .is_err());
        assert!(validate_image(
            ModelId::GeminiNanoBanana21,
            true,
            Some("16:9"),
            Some("4k"),
            None,
            1,
            10
        )
        .is_ok());
        assert!(validate_video(&VideoValidation {
            model: ModelId::GeminiOmni12Flash,
            has_image: true,
            has_last_frame: true,
            keyframe_timestamps: &[],
            reference_count: 2,
            reference_video_count: 0,
            audio_count: 0,
            has_voice_id_audio: false,
            has_media_audio: false,
            aspect_ratio: Some("16:9"),
            resolution: Some("1080p"),
            duration: Some(8),
        })
        .is_ok());
        assert!(validate_video(&VideoValidation {
            model: ModelId::GeminiOmni12Flash,
            has_image: true,
            has_last_frame: true,
            keyframe_timestamps: &[],
            reference_count: 0,
            reference_video_count: 0,
            audio_count: 0,
            has_voice_id_audio: false,
            has_media_audio: false,
            aspect_ratio: Some("16:9"),
            resolution: Some("720p"),
            duration: Some(12), // first+last max 10s
        })
        .is_err());
        assert!((get(ModelId::Image20).approx_usd_unit - 0.04).abs() < f64::EPSILON);
        assert!(get(ModelId::Image20).capabilities.quality_param);
        assert_eq!(
            get(ModelId::Image20).capabilities.max_source_images,
            Some(5)
        );
        assert!(!get(ModelId::ImageQuality).capabilities.quality_param);
        assert!(get(ModelId::Video15).capabilities.text_to_video);
        assert!(get(ModelId::Video15).capabilities.reference_to_video);
        assert!(get(ModelId::Video15).capabilities.pinned_frames);
        assert_eq!(get(ModelId::Video15).capabilities.max_keyframes, Some(4));
        assert_eq!(
            get(ModelId::Video15).capabilities.max_reference_images,
            Some(14)
        );
        assert_eq!(
            get(ModelId::Video15).capabilities.max_reference_audios,
            Some(3)
        );
        assert!(get(ModelId::Video15Lite).capabilities.text_to_video);
        assert!(get(ModelId::Video15Lite).capabilities.image_to_video);
        assert!(!get(ModelId::Video15Lite).capabilities.reference_to_video);
        assert!(!get(ModelId::Video15Lite).capabilities.pinned_frames);
    }

    #[test]
    fn image_matrix_rejects_illegal_combos() {
        assert!(validate_image(ModelId::Image, false, None, None, None, 1, 0).is_ok());
        assert!(validate_image(
            ModelId::Image20,
            false,
            Some("9:19.5"),
            Some("2k"),
            Some(ImageQuality::Low),
            4,
            0
        )
        .is_ok());
        assert!(validate_image(
            ModelId::Image20,
            false,
            Some("21:9"),
            Some("1.5k"),
            None,
            1,
            0
        )
        .is_ok());
        assert!(validate_image(
            ModelId::Image20,
            false,
            Some("5:2"),
            Some("1.5K"),
            None,
            1,
            0
        )
        .is_ok());
        assert!(
            validate_image(ModelId::Image, false, Some("16:9"), Some("1K"), None, 1, 0).is_ok()
        );

        assert!(
            validate_image(ModelId::Video15, false, None, None, None, 1, 0).is_err(),
            "video model is not an image model"
        );
        assert!(validate_image(ModelId::Image, false, Some("7:3"), None, None, 1, 0).is_err());
        assert!(validate_image(ModelId::Image, false, None, Some("4k"), None, 1, 0).is_err());
        assert!(validate_image(ModelId::Image, false, None, None, None, 0, 0).is_err());
        assert!(validate_image(ModelId::Image, false, None, None, None, 11, 0).is_err());
        assert!(validate_image(
            ModelId::Image,
            false,
            None,
            None,
            Some(ImageQuality::Low),
            1,
            0
        )
        .is_err());
        assert!(validate_image(ModelId::Image20, true, None, None, None, 1, 0).is_err());
        assert!(validate_image(ModelId::Image20, true, None, None, None, 1, 5).is_ok());
        assert!(validate_image(ModelId::Image20, true, None, None, None, 1, 6).is_err());
        assert!(validate_image(ModelId::Image, true, None, None, None, 1, 3).is_ok());
        assert!(validate_image(ModelId::Image, true, None, None, None, 1, 4).is_err());
    }

    #[test]
    fn video_15_dec_2026_pinned_frames_refs_and_cinema_ratios() {
        // Video 1.5 allows combining image + last_frame + keyframes + 14 refs + 3 voices @ 720p in 21:9 / 5:2
        assert!(validate_video(&VideoValidation {
            model: ModelId::Video15,
            has_image: true,
            has_last_frame: true,
            keyframe_timestamps: &[1.0, 3.0, 5.0, 7.0],
            reference_count: 14,
            reference_video_count: 0,
            audio_count: 3,
            has_voice_id_audio: true,
            has_media_audio: false,
            aspect_ratio: Some("21:9"),
            resolution: Some("720p"),
            duration: Some(8),
        })
        .is_ok());

        // 5:2 cinema ratio accepted
        assert!(validate_video(&VideoValidation {
            model: ModelId::Video15,
            has_image: false,
            has_last_frame: false,
            keyframe_timestamps: &[],
            reference_count: 0,
            reference_video_count: 0,
            audio_count: 0,
            has_voice_id_audio: false,
            has_media_audio: false,
            aspect_ratio: Some("5:2"),
            resolution: Some("1080p"),
            duration: Some(15),
        })
        .is_ok());

        // 15 refs rejected on 1.5
        assert!(validate_video(&VideoValidation {
            model: ModelId::Video15,
            has_image: false,
            has_last_frame: false,
            keyframe_timestamps: &[],
            reference_count: 15,
            reference_video_count: 0,
            audio_count: 0,
            has_voice_id_audio: false,
            has_media_audio: false,
            aspect_ratio: None,
            resolution: Some("720p"),
            duration: Some(8),
        })
        .is_err());

        // 1080p rejected when last_frame or keyframes are present
        assert!(validate_video(&VideoValidation {
            model: ModelId::Video15,
            has_image: true,
            has_last_frame: true,
            keyframe_timestamps: &[],
            reference_count: 0,
            reference_video_count: 0,
            audio_count: 0,
            has_voice_id_audio: false,
            has_media_audio: false,
            aspect_ratio: None,
            resolution: Some("1080p"),
            duration: Some(8),
        })
        .is_err());

        // Keyframe grid collisions & bounds
        assert!(validate_video(&VideoValidation {
            model: ModelId::Video15,
            has_image: false,
            has_last_frame: false,
            keyframe_timestamps: &[2.0, 2.1],
            reference_count: 0,
            reference_video_count: 0,
            audio_count: 0,
            has_voice_id_audio: false,
            has_media_audio: false,
            aspect_ratio: None,
            resolution: Some("720p"),
            duration: Some(8),
        })
        .is_err());
        assert!(validate_video(&VideoValidation {
            model: ModelId::Video15,
            has_image: false,
            has_last_frame: false,
            keyframe_timestamps: &[0.0],
            reference_count: 0,
            reference_video_count: 0,
            audio_count: 0,
            has_voice_id_audio: false,
            has_media_audio: false,
            aspect_ratio: None,
            resolution: Some("720p"),
            duration: Some(8),
        })
        .is_err());
        assert!(validate_video(&VideoValidation {
            model: ModelId::Video15,
            has_image: false,
            has_last_frame: false,
            keyframe_timestamps: &[0.1], // snaps to slot 0
            reference_count: 0,
            reference_video_count: 0,
            audio_count: 0,
            has_voice_id_audio: false,
            has_media_audio: false,
            aspect_ratio: None,
            resolution: Some("720p"),
            duration: Some(8),
        })
        .is_err());
        assert!(validate_video(&VideoValidation {
            model: ModelId::Video15,
            has_image: false,
            has_last_frame: false,
            keyframe_timestamps: &[1.0, 2.0, 3.0, 4.0, 5.0], // > 4
            reference_count: 0,
            reference_video_count: 0,
            audio_count: 0,
            has_voice_id_audio: false,
            has_media_audio: false,
            aspect_ratio: None,
            resolution: Some("720p"),
            duration: Some(8),
        })
        .is_err());

        // Video 1.5 Lite allows 1080p T2V/I2V, rejects refs/voices/last_frame/keyframes
        assert!(validate_video(&VideoValidation {
            model: ModelId::Video15Lite,
            has_image: true,
            has_last_frame: false,
            keyframe_timestamps: &[],
            reference_count: 0,
            reference_video_count: 0,
            audio_count: 0,
            has_voice_id_audio: false,
            has_media_audio: false,
            aspect_ratio: Some("21:9"),
            resolution: Some("1080p"),
            duration: Some(15),
        })
        .is_ok());
        assert!(validate_video(&VideoValidation {
            model: ModelId::Video15Lite,
            has_image: false,
            has_last_frame: true,
            keyframe_timestamps: &[],
            reference_count: 0,
            reference_video_count: 0,
            audio_count: 0,
            has_voice_id_audio: false,
            has_media_audio: false,
            aspect_ratio: None,
            resolution: Some("720p"),
            duration: Some(8),
        })
        .is_err());
        assert!(validate_video(&VideoValidation {
            model: ModelId::Video15Lite,
            has_image: false,
            has_last_frame: false,
            keyframe_timestamps: &[],
            reference_count: 1,
            reference_video_count: 0,
            audio_count: 0,
            has_voice_id_audio: false,
            has_media_audio: false,
            aspect_ratio: None,
            resolution: Some("720p"),
            duration: Some(8),
        })
        .is_err());

        // Legacy Video caps R2V at 10s & 7 refs, rejects combining image + refs
        assert!(validate_video(&VideoValidation {
            model: ModelId::Video,
            has_image: false,
            has_last_frame: false,
            keyframe_timestamps: &[],
            reference_count: 7,
            reference_video_count: 0,
            audio_count: 0,
            has_voice_id_audio: false,
            has_media_audio: false,
            aspect_ratio: None,
            resolution: Some("720p"),
            duration: Some(10),
        })
        .is_ok());
        assert!(validate_video(&VideoValidation {
            model: ModelId::Video,
            has_image: false,
            has_last_frame: false,
            keyframe_timestamps: &[],
            reference_count: 1,
            reference_video_count: 0,
            audio_count: 0,
            has_voice_id_audio: false,
            has_media_audio: false,
            aspect_ratio: None,
            resolution: Some("720p"),
            duration: Some(11),
        })
        .is_err());
        assert!(validate_video(&VideoValidation {
            model: ModelId::Video,
            has_image: true,
            has_last_frame: false,
            keyframe_timestamps: &[],
            reference_count: 1,
            reference_video_count: 0,
            audio_count: 0,
            has_voice_id_audio: false,
            has_media_audio: false,
            aspect_ratio: None,
            resolution: Some("720p"),
            duration: Some(8),
        })
        .is_err());
    }

    #[test]
    fn quality_param_only_on_image_20() {
        assert!(validate_image_quality(ModelId::Image20, Some(ImageQuality::Low)).is_ok());
        assert!(validate_image_quality(ModelId::Image20, None).is_ok());
        assert!(validate_image_quality(ModelId::Image, Some(ImageQuality::Medium)).is_err());
        assert!(validate_image_quality(ModelId::ImageQuality, Some(ImageQuality::Low)).is_err());
        assert_eq!(ImageQuality::parse("low").unwrap(), ImageQuality::Low);
        assert_eq!(parse_optional_image_quality(Some("auto")).unwrap(), None);
        assert!(ImageQuality::parse("high").is_err());
    }

    #[test]
    fn auto_and_empty_select_no_model() {
        assert_eq!(parse_model_selector(None).unwrap(), None);
        assert_eq!(parse_model_selector(Some("auto")).unwrap(), None);
        assert_eq!(parse_model_selector(Some("  ")).unwrap(), None);
        assert_eq!(
            parse_model_selector(Some("quality")).unwrap(),
            Some(ModelId::ImageQuality)
        );
        assert!(parse_model_selector(Some("nope")).is_err());
    }

    #[test]
    fn minimax_h3_aliases_capabilities_and_guardrails() {
        assert_eq!(ModelId::parse("h3").unwrap(), ModelId::MinimaxH3Omni);
        assert_eq!(ModelId::parse("h3-omni").unwrap(), ModelId::MinimaxH3Omni);
        assert_eq!(ModelId::parse("h3-ref2va").unwrap(), ModelId::MinimaxH3Omni);
        assert_eq!(ModelId::parse("h3-max").unwrap(), ModelId::MinimaxH3Max);
        assert_eq!(
            ModelId::parse("h3-lipsync").unwrap(),
            ModelId::MinimaxH3Lipsync
        );
        assert_eq!(ModelId::parse("h3-turbo").unwrap(), ModelId::MinimaxH3Turbo);
        assert_eq!(ModelId::MinimaxH3Max.provider(), ProviderId::Fal);
        assert_eq!(ModelId::MinimaxH3Omni.provider(), ProviderId::MinimaxOmni);

        // Full Ref2VA at exact 12-file combined ceiling (6 images + 3 videos + 3 audios) @ 2K passes
        assert!(validate_video(&VideoValidation {
            model: ModelId::MinimaxH3Omni,
            has_image: false,
            has_last_frame: false,
            keyframe_timestamps: &[],
            reference_count: 6,
            reference_video_count: 3,
            audio_count: 3,
            has_voice_id_audio: false,
            has_media_audio: true,
            aspect_ratio: Some("21:9"),
            resolution: Some("2k"),
            duration: Some(15),
        })
        .is_ok());

        // > 12 combined reference files (e.g. 9 images + 3 videos + 3 audios = 15, or image + 9 refs + 2 vids + 1 audio = 13) fail fast
        let err_15 = validate_video(&VideoValidation {
            model: ModelId::MinimaxH3Omni,
            has_image: false,
            has_last_frame: false,
            keyframe_timestamps: &[],
            reference_count: 9,
            reference_video_count: 3,
            audio_count: 3,
            has_voice_id_audio: false,
            has_media_audio: true,
            aspect_ratio: Some("21:9"),
            resolution: Some("2k"),
            duration: Some(15),
        })
        .unwrap_err();
        assert!(
            err_15.to_string().contains("12 combined reference files"),
            "unexpected error: {err_15}"
        );

        let err_13 = validate_video(&VideoValidation {
            model: ModelId::MinimaxH3Max,
            has_image: true,
            has_last_frame: false,
            keyframe_timestamps: &[],
            reference_count: 9,
            reference_video_count: 2,
            audio_count: 1,
            has_voice_id_audio: false,
            has_media_audio: true,
            aspect_ratio: Some("16:9"),
            resolution: Some("768p"),
            duration: Some(8),
        })
        .unwrap_err();
        assert!(
            err_13.to_string().contains("12 combined reference files"),
            "unexpected error: {err_13}"
        );

        // Audio-only Ref2VA rejected
        assert!(validate_video(&VideoValidation {
            model: ModelId::MinimaxH3Omni,
            has_image: false,
            has_last_frame: false,
            keyframe_timestamps: &[],
            reference_count: 0,
            reference_video_count: 0,
            audio_count: 1,
            has_voice_id_audio: false,
            has_media_audio: true,
            aspect_ratio: None,
            resolution: Some("768p"),
            duration: Some(8),
        })
        .is_err());

        // Preset xAI voice_id rejected on H3; media audio rejected on xAI 1.5
        assert!(validate_video(&VideoValidation {
            model: ModelId::MinimaxH3Max,
            has_image: true,
            has_last_frame: false,
            keyframe_timestamps: &[],
            reference_count: 0,
            reference_video_count: 0,
            audio_count: 1,
            has_voice_id_audio: true,
            has_media_audio: false,
            aspect_ratio: None,
            resolution: Some("768p"),
            duration: Some(8),
        })
        .is_err());
        assert!(validate_video(&VideoValidation {
            model: ModelId::Video15,
            has_image: true,
            has_last_frame: false,
            keyframe_timestamps: &[],
            reference_count: 0,
            reference_video_count: 0,
            audio_count: 1,
            has_voice_id_audio: false,
            has_media_audio: true,
            aspect_ratio: None,
            resolution: Some("720p"),
            duration: Some(8),
        })
        .is_err());

        // Reference video rejected on xAI 1.5
        assert!(validate_video(&VideoValidation {
            model: ModelId::Video15,
            has_image: false,
            has_last_frame: false,
            keyframe_timestamps: &[],
            reference_count: 0,
            reference_video_count: 1,
            audio_count: 0,
            has_voice_id_audio: false,
            has_media_audio: false,
            aspect_ratio: None,
            resolution: Some("720p"),
            duration: Some(8),
        })
        .is_err());

        // Lip-sync requires portrait image + 1 media audio, allows up to 900s
        assert!(validate_video(&VideoValidation {
            model: ModelId::MinimaxH3Lipsync,
            has_image: true,
            has_last_frame: false,
            keyframe_timestamps: &[],
            reference_count: 0,
            reference_video_count: 0,
            audio_count: 1,
            has_voice_id_audio: false,
            has_media_audio: true,
            aspect_ratio: None,
            resolution: Some("1080p"),
            duration: Some(45),
        })
        .is_ok());
        assert!(validate_video(&VideoValidation {
            model: ModelId::MinimaxH3Lipsync,
            has_image: false,
            has_last_frame: false,
            keyframe_timestamps: &[],
            reference_count: 0,
            reference_video_count: 0,
            audio_count: 1,
            has_voice_id_audio: false,
            has_media_audio: true,
            aspect_ratio: None,
            resolution: Some("768p"),
            duration: Some(10),
        })
        .is_err());
    }

    #[test]
    fn h3_prompt_tags_normalize_and_validate() {
        let norm = normalize_h3_prompt_tags(
            "<IMAGE_1> sings @Audio1 following <VIDEO_1> and @Picture2 with <Picture 3>",
        );
        assert_eq!(
            norm,
            "<Picture 1> sings <Audio 1> following <Video 1> and <Picture 2> with <Picture 3>"
        );
        assert!(validate_h3_prompt_tags(&norm, 3, 1, 1).is_ok());
        assert!(validate_h3_prompt_tags(&norm, 2, 1, 1).is_err());
        assert!(validate_h3_prompt_tags(&norm, 3, 0, 1).is_err());
        assert!(validate_h3_prompt_tags(&norm, 3, 1, 0).is_err());

        assert_eq!(h3_dimensions_for(Some("768p"), Some("16:9")), (1344, 768));
        assert_eq!(h3_dimensions_for(Some("768p"), Some("9:16")), (768, 1344));
        assert_eq!(h3_dimensions_for(Some("768p"), Some("21:9")), (1536, 672));
        assert_eq!(h3_dimensions_for(Some("768p"), Some("4:3")), (1024, 768));
        assert_eq!(h3_dimensions_for(Some("768p"), Some("1:1")), (768, 768));
        assert_eq!(h3_dimensions_for(Some("480p"), Some("16:9")), (864, 480));
    }

    #[test]
    fn open_video_license_tier_filtering_and_aliases() {
        assert_eq!(catalog().len(), 33);
        assert_eq!(ModelId::parse("wan22-5b").unwrap(), ModelId::Wan22Ti2v5b);
        assert_eq!(ModelId::parse("vace").unwrap(), ModelId::WanVace14b);
        assert_eq!(ModelId::parse("ltx25").unwrap(), ModelId::Ltx25);
        assert_eq!(ModelId::parse("animate2").unwrap(), ModelId::WanAnimate2);

        let apache_only = catalog_for_license_tier(LicenseTier::Apache2);
        assert!(apache_only
            .iter()
            .all(|m| m.license_tier == LicenseTier::Apache2));
        assert!(apache_only.iter().any(|m| m.id == "wan-vace-14b"));
        assert!(apache_only.iter().any(|m| m.id == "wan-animate-2"));
        assert!(!apache_only.iter().any(|m| m.id == "ltx-2.5"));
        assert!(!apache_only.iter().any(|m| m.id == "minimax-h3-omni"));

        let indie_safe = catalog_for_license_tier(LicenseTier::IndieSafe);
        assert!(indie_safe.iter().any(|m| m.id == "wan22-ti2v-5b"));
        assert!(indie_safe.iter().any(|m| m.id == "ltx-2.5"));
        assert!(!indie_safe.iter().any(|m| m.id == "minimax-h3-omni"));
        assert!(!indie_safe.iter().any(|m| m.id == "grok-imagine-video-1.5"));
    }

    #[test]
    fn open_video_frame_cadence_and_canvas_alignment() {
        // Wan2.2 / VACE / Animate-2: 4k + 1 frames, 16px canvas
        assert_eq!(snap_frame_count(ModelId::Wan22Ti2v5b, 80), 81);
        assert_eq!(snap_frame_count(ModelId::WanVace14b, 121), 121);
        assert_eq!(snap_frame_count(ModelId::WanAnimate2, 122), 121);
        assert_eq!(
            open_video_dimensions_for(ModelId::Wan22Ti2v5b, Some("720p"), Some("16:9")),
            (1280, 704)
        );
        assert_eq!(
            open_video_dimensions_for(ModelId::Wan22Ti2v5b, Some("480p"), Some("16:9")),
            (832, 480)
        );
        let (ww, wh) = open_video_dimensions_for(ModelId::WanVace14b, Some("720p"), Some("9:16"));
        assert_eq!(ww % 16, 0);
        assert_eq!(wh % 16, 0);

        // LTX-2.5: 8k + 1 frames, 32px 1-stage & 64px 2-stage
        assert_eq!(snap_frame_count(ModelId::Ltx25, 96), 97);
        assert_eq!(snap_frame_count(ModelId::Ltx25, 120), 121);
        assert_eq!(
            open_video_dimensions_for(ModelId::Ltx25, None, Some("16:9")),
            (960, 544)
        );
        assert_eq!(
            open_video_dimensions_for(ModelId::Ltx25, Some("1080p"), Some("16:9")),
            (1920, 1088)
        );
        let (lw, lh) = open_video_dimensions_for(ModelId::Ltx25, Some("1080p"), Some("16:9"));
        assert_eq!(lw % 64, 0);
        assert_eq!(lh % 64, 0);

        // MiniMax H3: 17k + 5 frames, 32px canvas
        assert_eq!(snap_frame_count(ModelId::MinimaxH3Omni, 192), 192);
        assert_eq!((snap_frame_count(ModelId::MinimaxH3Omni, 200) - 5) % 17, 0);
    }

    #[test]
    fn wan_animate_2_validation_and_prompt_linter() {
        // Requires character image + driving video
        assert!(validate_video(&VideoValidation {
            model: ModelId::WanAnimate2,
            has_image: true,
            has_last_frame: false,
            keyframe_timestamps: &[],
            reference_count: 0,
            reference_video_count: 1,
            audio_count: 0,
            has_voice_id_audio: false,
            has_media_audio: false,
            aspect_ratio: Some("16:9"),
            resolution: Some("720p"),
            duration: Some(5),
        })
        .is_ok());
        assert!(validate_video(&VideoValidation {
            model: ModelId::WanAnimate2,
            has_image: true,
            has_last_frame: false,
            keyframe_timestamps: &[],
            reference_count: 0,
            reference_video_count: 0,
            audio_count: 0,
            has_voice_id_audio: false,
            has_media_audio: false,
            aspect_ratio: Some("16:9"),
            resolution: Some("720p"),
            duration: Some(5),
        })
        .is_err());

        let clean = validate_wan_animate_prompt(
            "Character appearance description: Nordic woman with silver hair, matte obsidian jacket, leather boots. Background description: Minimalist concrete observatory lit by cyan rim lights.",
        );
        assert!(clean.is_empty(), "expected zero warnings, got {clean:?}");

        let noisy = validate_wan_animate_prompt("She dances and spins while the camera orbits.");
        assert_eq!(noisy.len(), 3);
    }
}
