//! Configuration loading and defaults.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::paths::{self, ensure_layout};

pub const DEFAULT_BASE_URL: &str = "https://api.x.ai/v1";
pub const DEFAULT_GOOGLE_BASE_URL: &str = "https://generativelanguage.googleapis.com/v1beta";
pub const DEFAULT_GOOGLE_API_REVISION: &str = "2026-05-20";
pub const DEFAULT_LOCAL_TTS_URL: &str = "http://127.0.0.1:8770/synth";
pub const DEFAULT_FAL_BASE_URL: &str = "https://queue.fal.run";
pub const DEFAULT_FAL_STORAGE_URL: &str = "https://rest.alpha.fal.ai/storage/upload/initiate";
/// Default local tunnel port for ApexRouter-RS `studio-h3-*` (`STUDIO_H3_PORT = 8813`).
pub const DEFAULT_MINIMAX_OMNI_URL: &str = "http://127.0.0.1:8813";
/// Default local tunnel port for unified `vLLM-Omni` open video models (Wan2.2 / Wan-VACE / LTX-2.5).
pub const DEFAULT_VLLM_OMNI_URL: &str = "http://127.0.0.1:8813";
/// Default local tunnel/sidecar port for `Wan2.2-Animate-2-14B` (`diffusers` FastAPI worker).
pub const DEFAULT_WAN_ANIMATE_URL: &str = "http://127.0.0.1:8817";
/// Default local tunnel/sidecar port for self-hosted MiniMax-Music3 (`SGLang-Omni`).
pub const DEFAULT_MINIMAX_MUSIC_URL: &str = "http://127.0.0.1:8814";
/// Default local service/tunnel port for ACE Music v1 Flash (`acemusic service start`, https://acemusic.ai).
pub const DEFAULT_ACE_MUSIC_FLASH_URL: &str = "http://127.0.0.1:23765";
/// Default local tunnel/sidecar port for ACE-Step 1.5 / 1.5 XL (`api_server.py` or `acestep.cpp`).
pub const DEFAULT_ACESTEP_URL: &str = "http://127.0.0.1:8815";
/// Default local tunnel/sidecar port for Stable Audio 3.0 (`small-sfx` / `small-music` / `medium`).
pub const DEFAULT_STABLE_AUDIO_URL: &str = "http://127.0.0.1:8816";
pub const DEFAULT_BIND: &str = crate::DEFAULT_BIND;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub upstream: UpstreamConfig,
    #[serde(default)]
    pub google: GoogleConfig,
    #[serde(default)]
    pub fal: FalConfig,
    #[serde(default)]
    pub minimax_omni: MinimaxOmniConfig,
    #[serde(default)]
    pub vllm_omni: VllmOmniConfig,
    #[serde(default)]
    pub wan_animate: WanAnimateConfig,
    #[serde(default)]
    pub minimax_music: MinimaxMusicConfig,
    #[serde(default)]
    pub ace_music_flash: AceMusicFlashConfig,
    #[serde(default)]
    pub acestep: AceStepConfig,
    #[serde(default)]
    pub stable_audio: StableAudioConfig,
    #[serde(default)]
    pub local_tts: LocalTtsConfig,
    #[serde(default)]
    pub blender: BlenderConfig,
    #[serde(default)]
    pub svg: SvgConfig,
    #[serde(default)]
    pub video_qa: VideoQaConfig,
    #[serde(default)]
    pub storage: StorageConfig,
    #[serde(default)]
    pub library: LibraryConfig,
    #[serde(default)]
    pub poll: PollConfig,
    #[serde(default)]
    pub server: ServerConfig,
    #[serde(default)]
    pub defaults: DefaultsConfig,
    #[serde(default)]
    pub limits: LimitsConfig,
    /// Resolved data home (not always serialized from file).
    #[serde(skip)]
    pub data_home: PathBuf,
    #[serde(skip)]
    pub config_path: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpstreamConfig {
    /// Env var name to read for API key (default XAI_API_KEY).
    #[serde(default = "default_api_key_env")]
    pub api_key_env: String,
    /// Optional plaintext key in config (discouraged).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    #[serde(default = "default_base_url")]
    pub base_url: String,
    /// server | client | either — who may supply the xAI key.
    #[serde(default = "default_key_source")]
    pub key_source: String,
}

/// Optional Google Gemini Interactions API provider config (Nano Banana / Omni 1.2 Flash).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoogleConfig {
    /// Env var name to read for API key (default GEMINI_API_KEY; falls back to GOOGLE_API_KEY).
    #[serde(default = "default_google_api_key_env")]
    pub api_key_env: String,
    /// Optional plaintext key in config (discouraged).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    #[serde(default = "default_google_base_url")]
    pub base_url: String,
    #[serde(default = "default_google_api_revision")]
    pub api_revision: String,
}

impl Default for GoogleConfig {
    fn default() -> Self {
        Self {
            api_key_env: default_google_api_key_env(),
            api_key: None,
            base_url: default_google_base_url(),
            api_revision: default_google_api_revision(),
        }
    }
}

/// Optional `fal.ai` queue provider config (MiniMax H3 Max, Lip-Sync, Turbo).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FalConfig {
    /// Env var name to read for API key (default `FAL_KEY`).
    #[serde(default = "default_fal_api_key_env")]
    pub api_key_env: String,
    /// Optional plaintext key in config (discouraged).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    /// Queue API base URL (default `https://queue.fal.run`).
    #[serde(default = "default_fal_base_url")]
    pub base_url: String,
    /// Presigned storage upload initiate endpoint for large audio/video media refs.
    #[serde(default = "default_fal_storage_url")]
    pub storage_url: String,
}

impl Default for FalConfig {
    fn default() -> Self {
        Self {
            api_key_env: default_fal_api_key_env(),
            api_key: None,
            base_url: default_fal_base_url(),
            storage_url: default_fal_storage_url(),
        }
    }
}

/// Self-hosted MiniMax H3 (`vLLM-Omni` `/v1/videos` multipart server).
///
/// Works identically against an ApexRouter-RS Vast.ai SSH tunnel (`http://127.0.0.1:8813`),
/// a LAN GPU node, or a local workstation running `vllm serve MiniMaxAI/MiniMax-H3 --omni`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MinimaxOmniConfig {
    /// Base URL of the `vLLM-Omni` server (overridable via `IMAGINARIUM_MINIMAX_OMNI_URL`).
    #[serde(default = "default_minimax_omni_url")]
    pub base_url: String,
    /// Optional env var holding a bearer token for authenticated LAN/remote endpoints.
    #[serde(default = "default_minimax_omni_token_env")]
    pub api_key_env: String,
    /// Optional plaintext token (discouraged; tunnel-only loopback needs no token).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    /// Model name sent in `model` form field (default `MiniMaxAI/MiniMax-H3`).
    #[serde(default = "default_minimax_omni_model")]
    pub model: String,
    /// HTTP request / poll timeout in seconds (default 900s for 15s 1080p diffusion).
    #[serde(default = "default_minimax_omni_timeout_s")]
    pub timeout_s: u64,
    /// Default denoising steps (`num_inference_steps`, default 40).
    #[serde(default = "default_minimax_omni_steps")]
    pub default_steps: u32,
    /// Default video flow shift (`flow_shift`, default 12.0).
    #[serde(default = "default_minimax_omni_flow_shift")]
    pub default_flow_shift: f32,
    /// Default audio flow shift (`extra_params.audio_flow_shift`, default 3.0).
    #[serde(default = "default_minimax_omni_audio_flow_shift")]
    pub default_audio_flow_shift: f32,
    /// Optional informational hourly GPU rate (e.g. `0.836`) shown in estimates.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hourly_usd_hint: Option<f64>,
    /// Optional remote directory on the `vLLM-Omni` GPU worker where `.safetensors` LoRAs live
    /// when `:8813` is tunneled to a Vast.ai / LAN GPU node (e.g. `"/workspace/models/loras"`).
    /// Maps validated leaf filenames (`foo.safetensors`) without exposing arbitrary host paths.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_lora_dir: Option<String>,
}

impl Default for MinimaxOmniConfig {
    fn default() -> Self {
        Self {
            base_url: default_minimax_omni_url(),
            api_key_env: default_minimax_omni_token_env(),
            api_key: None,
            model: default_minimax_omni_model(),
            timeout_s: default_minimax_omni_timeout_s(),
            default_steps: default_minimax_omni_steps(),
            default_flow_shift: default_minimax_omni_flow_shift(),
            default_audio_flow_shift: default_minimax_omni_audio_flow_shift(),
            hourly_usd_hint: None,
            remote_lora_dir: None,
        }
    }
}

/// Self-hosted `vLLM-Omni` open video server (Wan2.2, Wan2.1-VACE, LTX-2.5).
///
/// Defaults to the same `:8813` tunnel port as `[minimax_omni]`, or override via
/// `IMAGINARIUM_VLLM_OMNI_URL` / `[vllm_omni] base_url`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VllmOmniConfig {
    #[serde(default = "default_vllm_omni_url")]
    pub base_url: String,
    #[serde(default = "default_vllm_omni_token_env")]
    pub api_key_env: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    /// Optional explicit upstream model override (default auto-discovers `/v1/models` or uses canonical HF repo ID).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// HTTP timeout in seconds (default 900s for 14B/LTX 2-stage video diffusion).
    #[serde(default = "default_minimax_omni_timeout_s")]
    pub timeout_s: u64,
}

impl Default for VllmOmniConfig {
    fn default() -> Self {
        Self {
            base_url: default_vllm_omni_url(),
            api_key_env: default_vllm_omni_token_env(),
            api_key: None,
            model: None,
            timeout_s: default_minimax_omni_timeout_s(),
        }
    }
}

/// Self-hosted `Wan-AI/Wan2.2-Animate-2-14B` FastAPI sidecar (`:8817`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WanAnimateConfig {
    #[serde(default = "default_wan_animate_url")]
    pub base_url: String,
    #[serde(default = "default_wan_animate_token_env")]
    pub api_key_env: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    /// HTTP timeout in seconds (default 900s).
    #[serde(default = "default_minimax_omni_timeout_s")]
    pub timeout_s: u64,
    /// Distilled denoising steps (official 10-step distillation default = 10).
    #[serde(default = "default_wan_animate_steps")]
    pub default_steps: u32,
    /// Guidance scale (official 10-step distilled default = 1.0).
    #[serde(default = "default_wan_animate_guidance")]
    pub default_guidance_scale: f32,
}

impl Default for WanAnimateConfig {
    fn default() -> Self {
        Self {
            base_url: default_wan_animate_url(),
            api_key_env: default_wan_animate_token_env(),
            api_key: None,
            timeout_s: default_minimax_omni_timeout_s(),
            default_steps: default_wan_animate_steps(),
            default_guidance_scale: default_wan_animate_guidance(),
        }
    }
}

/// Self-hosted MiniMax-Music3 (`SGLang-Omni` `/v1/audio/speech` server).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MinimaxMusicConfig {
    /// Base URL (`IMAGINARIUM_MINIMAX_MUSIC_URL` overrides).
    #[serde(default = "default_minimax_music_url")]
    pub base_url: String,
    #[serde(default = "default_minimax_music_token_env")]
    pub api_key_env: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    /// Model name sent in JSON payload (default `MiniMaxAI/MiniMax-Music3`).
    #[serde(default = "default_minimax_music_model")]
    pub model: String,
    /// HTTP timeout in seconds (default 600s for 5-min full-song generation).
    #[serde(default = "default_audio_gen_timeout_s")]
    pub timeout_s: u64,
    /// Default target song duration in seconds when omitted (default 180s -> 4,500 frames @ 25 Hz).
    #[serde(default = "default_music_duration_s")]
    pub default_duration_s: f64,
}

impl Default for MinimaxMusicConfig {
    fn default() -> Self {
        Self {
            base_url: default_minimax_music_url(),
            api_key_env: default_minimax_music_token_env(),
            api_key: None,
            model: default_minimax_music_model(),
            timeout_s: default_audio_gen_timeout_s(),
            default_duration_s: default_music_duration_s(),
        }
    }
}

/// Self-hosted ACE Music v1 Flash (`acemusic service start` HTTP API, https://acemusic.ai).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AceMusicFlashConfig {
    /// Base URL (`IMAGINARIUM_ACE_MUSIC_FLASH_URL` overrides; default `http://127.0.0.1:23765`).
    #[serde(default = "default_ace_music_flash_url")]
    pub base_url: String,
    #[serde(default = "default_ace_music_flash_token_env")]
    pub api_key_env: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    /// HTTP generation timeout in seconds (default 600s; supports up to 10-min 48 kHz tracks).
    #[serde(default = "default_ace_music_flash_timeout_s")]
    pub timeout_s: u64,
    /// Write editable ABC notation score before audio by default (`abc: true`).
    #[serde(default = "default_true")]
    pub default_abc: bool,
    /// Optional default `sampling.music.temperature` override (default `None` uses server 1.0; 1.10-1.22 boosts novelty).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_music_temperature: Option<f32>,
}

impl Default for AceMusicFlashConfig {
    fn default() -> Self {
        Self {
            base_url: default_ace_music_flash_url(),
            api_key_env: default_ace_music_flash_token_env(),
            api_key: None,
            timeout_s: default_ace_music_flash_timeout_s(),
            default_abc: true,
            default_music_temperature: None,
        }
    }
}

/// Self-hosted ACE-Step 1.5 / 1.5 XL (`acestep/api_server.py` or zero-Python `acestep.cpp`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AceStepConfig {
    /// Base URL (`IMAGINARIUM_ACESTEP_URL` overrides).
    #[serde(default = "default_acestep_url")]
    pub base_url: String,
    #[serde(default = "default_acestep_token_env")]
    pub api_key_env: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    /// Backend wire mode: `"auto"` (probes `GET /props` for `acestep.cpp` vs Python `/release_task`), `"python"`, or `"cpp"`.
    #[serde(default = "default_acestep_backend")]
    pub backend: String,
    #[serde(default = "default_audio_gen_timeout_s")]
    pub timeout_s: u64,
    /// Default DiT inference steps (8 for turbo, 50 for sft/base).
    #[serde(default = "default_acestep_steps")]
    pub default_steps: u32,
}

impl Default for AceStepConfig {
    fn default() -> Self {
        Self {
            base_url: default_acestep_url(),
            api_key_env: default_acestep_token_env(),
            api_key: None,
            backend: default_acestep_backend(),
            timeout_s: default_audio_gen_timeout_s(),
            default_steps: default_acestep_steps(),
        }
    }
}

/// Self-hosted Stable Audio 3.0 (`small-sfx`, `small-music`, `medium`) headless HTTP wrapper.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StableAudioConfig {
    /// Base URL (`IMAGINARIUM_STABLE_AUDIO_URL` overrides).
    #[serde(default = "default_stable_audio_url")]
    pub base_url: String,
    #[serde(default = "default_stable_audio_token_env")]
    pub api_key_env: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    #[serde(default = "default_sa3_timeout_s")]
    pub timeout_s: u64,
    /// Default diffusion steps (8 for post-trained models, 50 for `-base`).
    #[serde(default = "default_sa3_steps")]
    pub default_steps: u32,
}

impl Default for StableAudioConfig {
    fn default() -> Self {
        Self {
            base_url: default_stable_audio_url(),
            api_key_env: default_stable_audio_token_env(),
            api_key: None,
            timeout_s: default_sa3_timeout_s(),
            default_steps: default_sa3_steps(),
        }
    }
}

/// Optional local HTTP TTS sidecar config (ApexOS `apex-tts` Kokoro-82M or
/// OpenAI-compatible `/v1/audio/speech` servers such as Kyutai Pocket-TTS).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalTtsConfig {
    #[serde(default = "default_local_tts_url")]
    pub url: String,
    #[serde(default = "default_local_tts_voice")]
    pub default_voice: String,
}

impl Default for LocalTtsConfig {
    fn default() -> Self {
        Self {
            url: default_local_tts_url(),
            default_voice: default_local_tts_voice(),
        }
    }
}

/// Optional headless Blender 3D / procedural render engine config.
/// Auto-detected from `PATH` when `binary` is empty; completely invisible when
/// Blender is not installed or `enabled = false`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlenderConfig {
    /// Enable/disable the Blender render engine (default true; still requires binary present).
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Optional explicit path to the `blender` binary (empty = search `PATH`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub binary: String,
    /// Default render engine: `eevee` | `workbench` | `cycles`.
    #[serde(default = "default_blender_engine")]
    pub default_engine: String,
    /// Hard wall-clock timeout per render in seconds (default 240).
    #[serde(default = "default_blender_timeout_s")]
    pub timeout_s: u64,
    /// Maximum clip duration accepted via HTTP/MCP (default 30.0s).
    #[serde(default = "default_blender_max_dur_s")]
    pub max_duration_s: f64,
    /// Maximum output canvas longest edge in pixels (default 1920).
    #[serde(default = "default_blender_max_res")]
    pub max_resolution: u32,
}

impl Default for BlenderConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            binary: String::new(),
            default_engine: default_blender_engine(),
            timeout_s: default_blender_timeout_s(),
            max_duration_s: default_blender_max_dur_s(),
            max_resolution: default_blender_max_res(),
        }
    }
}

/// Optional headless Chromium animated SVG motion-graphics renderer (`$0` local).
/// Auto-detected from `PATH` when `binary` is empty; invisible when absent.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SvgConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Optional explicit path to Chromium/Chrome binary (empty = auto-detect on `PATH`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub binary: String,
    /// Hard wall-clock timeout per render in seconds (default 120).
    #[serde(default = "default_svg_timeout_s")]
    pub timeout_s: u64,
    /// Maximum clip duration in seconds (default 30.0s).
    #[serde(default = "default_blender_max_dur_s")]
    pub max_duration_s: f64,
    /// Maximum canvas edge in pixels (default 1920).
    #[serde(default = "default_blender_max_res")]
    pub max_resolution: u32,
}

fn default_svg_timeout_s() -> u64 {
    120
}

impl Default for SvgConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            binary: String::new(),
            timeout_s: default_svg_timeout_s(),
            max_duration_s: default_blender_max_dur_s(),
            max_resolution: default_blender_max_res(),
        }
    }
}

/// 3-Tier Video Quality & Motion Gate configuration (`[video_qa]`).
///
/// - **Tier 0** (pure-Rust FFmpeg block optical flow + temporal stability) runs locally at `$0.00`.
/// - **Tier 1** (optional V-JEPA 2 PyTorch GPU sidecar on Vast.ai `:8817`) activates whenever
///   `jepa_url` or `IMAGINARIUM_JEPA_URL` is configured.
/// - **Tier 2** (optional Gemini Flash 4-frame semantic judge) activates only when explicitly
///   requested (`escalate_vlm`) or when `escalate_vlm_model` is set on borderline clips.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoQaConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Optional Tier 1 V-JEPA 2 HTTP sidecar base URL (`IMAGINARIUM_JEPA_URL` overrides).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jepa_url: Option<String>,
    /// Optional Bearer token env var for the V-JEPA 2 sidecar.
    #[serde(default = "default_jepa_token_env")]
    pub jepa_token_env: String,
    /// Timeout in seconds for Tier 1 V-JEPA 2 sidecar requests (default 30).
    #[serde(default = "default_jepa_timeout_s")]
    pub jepa_timeout_s: u64,
    /// Default minimum motion_similarity threshold when `reference_video` is provided.
    #[serde(default = "default_qa_min_motion")]
    pub default_min_motion_similarity: f32,
    /// Default minimum Tier 0 temporal stability threshold.
    #[serde(default = "default_qa_min_stability")]
    pub default_min_stability_score: f32,
    /// Default minimum Tier 1 V-JEPA 2 physics_score threshold.
    #[serde(default = "default_qa_min_physics")]
    pub default_min_physics_score: f32,
    /// Optional default Tier 2 VLM escalation model (e.g. `"gemini-3.8-flash"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub escalate_vlm_model: Option<String>,
}

fn default_jepa_token_env() -> String {
    "IMAGINARIUM_JEPA_TOKEN".into()
}
fn default_jepa_timeout_s() -> u64 {
    30
}
fn default_qa_min_motion() -> f32 {
    0.58
}
fn default_qa_min_stability() -> f32 {
    0.60
}
fn default_qa_min_physics() -> f32 {
    0.58
}

impl Default for VideoQaConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            jepa_url: None,
            jepa_token_env: default_jepa_token_env(),
            jepa_timeout_s: default_jepa_timeout_s(),
            default_min_motion_similarity: default_qa_min_motion(),
            default_min_stability_score: default_qa_min_stability(),
            default_min_physics_score: default_qa_min_physics(),
            escalate_vlm_model: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorageConfig {
    /// local | xai_files
    #[serde(default = "default_storage_profile")]
    pub profile: String,
    #[serde(default)]
    pub public_url: bool,
    #[serde(default = "default_true")]
    pub auto_download: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LibraryConfig {
    /// Override library root; default `$data_home/library`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PollConfig {
    #[serde(default = "default_poll_interval_ms")]
    pub interval_ms: u64,
    #[serde(default = "default_poll_timeout_s")]
    pub timeout_s: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerConfig {
    #[serde(default = "default_bind")]
    pub bind: String,
    #[serde(default)]
    pub allow_localhost_no_auth: bool,
    /// Opt-in tokenless access for RFC1918 private LAN peers (`192.168.x.x`, `10.x.x.x`, `172.16-31.x.x`, `127.x.x.x`)
    /// strictly scoped to Screening Room viewing & feedback routes (`/v1/reviews*` read/decide/media only).
    /// NEVER grants access to generation, craft, token, or paid API routes.
    #[serde(default)]
    pub allow_lan_review_no_auth: bool,
    /// Env var for shared node/admin token (ApexOS AGENTD_TOKEN analogue).
    #[serde(default = "default_node_token_env")]
    pub node_token_env: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DefaultsConfig {
    #[serde(default = "default_image_model")]
    pub image_model: String,
    #[serde(default = "default_video_model")]
    pub video_model: String,
    #[serde(default = "default_i2v_model")]
    pub i2v_model: String,
    #[serde(default = "default_image_res")]
    pub image_resolution: String,
    #[serde(default = "default_video_res")]
    pub video_resolution: String,
    #[serde(default = "default_duration")]
    pub video_duration: u32,
}

/// Optional spend gates + paid-request rate limit.
///
/// USD fields: `None` / `0` = unlimited.
/// `paid_rpm`: default **30** (on). Set `0` to disable. Independent of USD caps.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LimitsConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_usd_per_job: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_usd_per_day: Option<f64>,
    /// Optional execution-time model license policy gate (`apache2`, `indie_safe`, `custom_restricted`, `commercial_api`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license_tier: Option<crate::models::LicenseTier>,
    /// Paid (xAI-hitting) requests per minute, per identity. `0` = off.
    #[serde(default = "default_paid_rpm")]
    pub paid_rpm: u32,
    /// Token-bucket burst for paid requests. `0` is treated as 1.
    #[serde(default = "default_paid_burst")]
    pub paid_burst: u32,
}

impl Default for LimitsConfig {
    fn default() -> Self {
        Self {
            max_usd_per_job: None,
            max_usd_per_day: None,
            license_tier: None,
            paid_rpm: default_paid_rpm(),
            paid_burst: default_paid_burst(),
        }
    }
}

impl LimitsConfig {
    /// Reject this job if it would exceed a configured cap.
    pub fn check(&self, this_job_usd: f64, spent_today_usd: f64) -> Result<()> {
        if let Some(max) = self.max_usd_per_job {
            if max > 0.0 && this_job_usd > max {
                return Err(Error::spend_limit(format!(
                    "estimated ${this_job_usd:.4} exceeds max_usd_per_job ${max:.4}"
                )));
            }
        }
        if let Some(max) = self.max_usd_per_day {
            if max > 0.0 && spent_today_usd + this_job_usd > max {
                return Err(Error::spend_limit(format!(
                    "estimated ${this_job_usd:.4} + ${spent_today_usd:.4} today exceeds max_usd_per_day ${max:.4}"
                )));
            }
        }
        Ok(())
    }

    /// Enforce optional execution-time `[limits] license_tier` policy against a requested model.
    pub fn check_model_license(&self, model: crate::models::ModelId) -> Result<()> {
        if let Some(policy) = self.license_tier {
            let tier = crate::models::get(model).license_tier;
            if !tier.matches_filter(policy) {
                return Err(Error::invalid_mode(format!(
                    "model '{}' has license_tier '{}', which is blocked by configured [limits] license_tier = '{}'",
                    model.as_str(),
                    tier.as_str(),
                    policy.as_str()
                )));
            }
        }
        Ok(())
    }
}

impl Default for UpstreamConfig {
    fn default() -> Self {
        Self {
            api_key_env: default_api_key_env(),
            api_key: None,
            base_url: default_base_url(),
            key_source: default_key_source(),
        }
    }
}

impl Default for StorageConfig {
    fn default() -> Self {
        Self {
            profile: default_storage_profile(),
            public_url: false,
            auto_download: true,
        }
    }
}

impl Default for PollConfig {
    fn default() -> Self {
        Self {
            interval_ms: default_poll_interval_ms(),
            timeout_s: default_poll_timeout_s(),
        }
    }
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            bind: default_bind(),
            allow_localhost_no_auth: false,
            allow_lan_review_no_auth: false,
            node_token_env: default_node_token_env(),
        }
    }
}

impl Default for DefaultsConfig {
    fn default() -> Self {
        Self {
            image_model: default_image_model(),
            video_model: default_video_model(),
            i2v_model: default_i2v_model(),
            image_resolution: default_image_res(),
            video_resolution: default_video_res(),
            video_duration: default_duration(),
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            upstream: UpstreamConfig::default(),
            google: GoogleConfig::default(),
            fal: FalConfig::default(),
            minimax_omni: MinimaxOmniConfig::default(),
            vllm_omni: VllmOmniConfig::default(),
            wan_animate: WanAnimateConfig::default(),
            minimax_music: MinimaxMusicConfig::default(),
            ace_music_flash: AceMusicFlashConfig::default(),
            acestep: AceStepConfig::default(),
            stable_audio: StableAudioConfig::default(),
            local_tts: LocalTtsConfig::default(),
            blender: BlenderConfig::default(),
            svg: SvgConfig::default(),
            video_qa: VideoQaConfig::default(),
            storage: StorageConfig::default(),
            library: LibraryConfig::default(),
            poll: PollConfig::default(),
            server: ServerConfig::default(),
            defaults: DefaultsConfig::default(),
            limits: LimitsConfig::default(),
            data_home: PathBuf::new(),
            config_path: PathBuf::new(),
        }
    }
}

fn default_api_key_env() -> String {
    "XAI_API_KEY".into()
}
fn default_google_api_key_env() -> String {
    "GEMINI_API_KEY".into()
}
fn default_google_base_url() -> String {
    DEFAULT_GOOGLE_BASE_URL.into()
}
fn default_google_api_revision() -> String {
    DEFAULT_GOOGLE_API_REVISION.into()
}
fn default_fal_api_key_env() -> String {
    "FAL_KEY".into()
}
fn default_fal_base_url() -> String {
    DEFAULT_FAL_BASE_URL.into()
}
fn default_fal_storage_url() -> String {
    DEFAULT_FAL_STORAGE_URL.into()
}
fn default_minimax_omni_url() -> String {
    DEFAULT_MINIMAX_OMNI_URL.into()
}
fn default_vllm_omni_url() -> String {
    DEFAULT_VLLM_OMNI_URL.into()
}
fn default_vllm_omni_token_env() -> String {
    "VLLM_OMNI_TOKEN".into()
}
fn default_wan_animate_url() -> String {
    DEFAULT_WAN_ANIMATE_URL.into()
}
fn default_wan_animate_token_env() -> String {
    "WAN_ANIMATE_TOKEN".into()
}
fn default_wan_animate_steps() -> u32 {
    10
}
fn default_wan_animate_guidance() -> f32 {
    1.0
}
fn default_minimax_omni_token_env() -> String {
    "MINIMAX_OMNI_TOKEN".into()
}
fn default_minimax_omni_model() -> String {
    "MiniMaxAI/MiniMax-H3".into()
}
fn default_minimax_omni_timeout_s() -> u64 {
    900
}
fn default_minimax_omni_steps() -> u32 {
    40
}
fn default_minimax_omni_flow_shift() -> f32 {
    12.0
}
fn default_minimax_omni_audio_flow_shift() -> f32 {
    3.0
}
fn default_minimax_music_url() -> String {
    DEFAULT_MINIMAX_MUSIC_URL.into()
}
fn default_minimax_music_token_env() -> String {
    "MINIMAX_MUSIC_TOKEN".into()
}
fn default_minimax_music_model() -> String {
    "MiniMaxAI/MiniMax-Music3".into()
}
fn default_audio_gen_timeout_s() -> u64 {
    1800
}
fn default_music_duration_s() -> f64 {
    180.0
}
fn default_ace_music_flash_url() -> String {
    DEFAULT_ACE_MUSIC_FLASH_URL.into()
}
fn default_ace_music_flash_token_env() -> String {
    "ACE_MUSIC_FLASH_TOKEN".into()
}
fn default_ace_music_flash_timeout_s() -> u64 {
    600
}
fn default_acestep_url() -> String {
    DEFAULT_ACESTEP_URL.into()
}
fn default_acestep_token_env() -> String {
    "ACESTEP_TOKEN".into()
}
fn default_acestep_backend() -> String {
    "auto".into()
}
fn default_acestep_steps() -> u32 {
    8
}
fn default_stable_audio_url() -> String {
    DEFAULT_STABLE_AUDIO_URL.into()
}
fn default_stable_audio_token_env() -> String {
    "STABLE_AUDIO_TOKEN".into()
}
fn default_sa3_timeout_s() -> u64 {
    180
}
fn default_sa3_steps() -> u32 {
    8
}
fn default_local_tts_url() -> String {
    DEFAULT_LOCAL_TTS_URL.into()
}
fn default_local_tts_voice() -> String {
    "af_sky".into()
}
fn default_blender_engine() -> String {
    "eevee".into()
}
fn default_blender_timeout_s() -> u64 {
    240
}
fn default_blender_max_dur_s() -> f64 {
    30.0
}
fn default_blender_max_res() -> u32 {
    1920
}
fn default_base_url() -> String {
    DEFAULT_BASE_URL.into()
}
fn default_key_source() -> String {
    "server".into()
}
fn default_storage_profile() -> String {
    "local".into()
}
fn default_true() -> bool {
    true
}
fn default_poll_interval_ms() -> u64 {
    5000
}
fn default_poll_timeout_s() -> u64 {
    600
}
fn default_bind() -> String {
    DEFAULT_BIND.into()
}
fn default_node_token_env() -> String {
    "IMAGINARIUM_TOKEN".into()
}
fn default_image_model() -> String {
    "grok-imagine-image".into()
}
fn default_video_model() -> String {
    "grok-imagine-video-1.5".into()
}
fn default_i2v_model() -> String {
    "grok-imagine-video-1.5".into()
}
fn default_image_res() -> String {
    "1k".into()
}
fn default_video_res() -> String {
    "720p".into()
}
fn default_duration() -> u32 {
    8
}
fn default_paid_rpm() -> u32 {
    crate::rate_limit::DEFAULT_PAID_RPM
}
fn default_paid_burst() -> u32 {
    crate::rate_limit::DEFAULT_PAID_BURST
}

impl Config {
    /// Load config from disk (or defaults), resolve paths, ensure layout.
    pub fn load() -> Result<Self> {
        Self::load_with_overrides(None, None)
    }

    /// Load config with optional explicit `--config` / `--data-home` overrides
    /// (avoiding multi-threaded `std::env::set_var` UB inside `#[tokio::main]`).
    pub fn load_with_overrides(
        config_override: Option<&Path>,
        data_home_override: Option<&Path>,
    ) -> Result<Self> {
        let config_path = match config_override {
            Some(p) => p.to_path_buf(),
            None => paths::config_path()?,
        };
        let data_home = match data_home_override {
            Some(p) => p.to_path_buf(),
            None => paths::data_home()?,
        };
        Self::load_from(&config_path, data_home)
    }

    pub fn load_from(config_path: &Path, data_home: PathBuf) -> Result<Self> {
        let mut cfg = if config_path.is_file() {
            let text = std::fs::read_to_string(config_path)?;
            toml::from_str::<Config>(&text)?
        } else {
            Config::default()
        };
        cfg.config_path = config_path.to_path_buf();
        cfg.data_home = data_home;
        ensure_layout(&cfg.data_home)?;
        if let Some(parent) = cfg.config_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        Ok(cfg)
    }

    /// Write default config if missing; return path.
    pub fn init_file() -> Result<PathBuf> {
        Self::init_file_with_overrides(None, None)
    }

    /// Write default config with optional explicit `--config` / `--data-home` overrides.
    pub fn init_file_with_overrides(
        config_override: Option<&Path>,
        data_home_override: Option<&Path>,
    ) -> Result<PathBuf> {
        let path = match config_override {
            Some(p) => p.to_path_buf(),
            None => paths::config_path()?,
        };
        let data_home = match data_home_override {
            Some(p) => p.to_path_buf(),
            None => paths::data_home()?,
        };
        ensure_layout(&data_home)?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        if path.is_file() {
            return Ok(path);
        }
        let cfg = Config {
            data_home,
            config_path: path.clone(),
            ..Config::default()
        };
        let body = toml::to_string_pretty(&cfg.serializable())?;
        std::fs::write(&path, body)?;
        crate::jobs::tighten_private_file_permissions(&path);
        Ok(path)
    }

    /// Strip non-serializable fields for writing.
    pub fn serializable(&self) -> ConfigFile {
        ConfigFile {
            upstream: self.upstream.clone(),
            google: self.google.clone(),
            fal: self.fal.clone(),
            minimax_omni: self.minimax_omni.clone(),
            vllm_omni: self.vllm_omni.clone(),
            wan_animate: self.wan_animate.clone(),
            minimax_music: self.minimax_music.clone(),
            ace_music_flash: self.ace_music_flash.clone(),
            acestep: self.acestep.clone(),
            stable_audio: self.stable_audio.clone(),
            local_tts: self.local_tts.clone(),
            blender: self.blender.clone(),
            svg: self.svg.clone(),
            video_qa: self.video_qa.clone(),
            storage: self.storage.clone(),
            library: self.library.clone(),
            poll: self.poll.clone(),
            server: self.server.clone(),
            defaults: self.defaults.clone(),
            limits: self.limits.clone(),
        }
    }

    /// Resolve optional Tier 1 V-JEPA 2 sidecar base URL (`IMAGINARIUM_JEPA_URL` overrides config).
    pub fn resolve_jepa_url(&self) -> Option<String> {
        if let Ok(v) = std::env::var("IMAGINARIUM_JEPA_URL") {
            let trimmed = v.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.trim_end_matches('/').to_string());
            }
        }
        self.video_qa
            .jepa_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.trim_end_matches('/').to_string())
    }

    /// Resolve optional Tier 1 V-JEPA 2 sidecar Bearer token.
    pub fn resolve_jepa_token(&self) -> Option<String> {
        let env_name = self.video_qa.jepa_token_env.trim();
        if !env_name.is_empty() {
            if let Ok(v) = std::env::var(env_name) {
                let trimmed = v.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_string());
                }
            }
        }
        None
    }

    pub fn save(&self) -> Result<()> {
        if let Some(parent) = self.config_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let body = toml::to_string_pretty(&self.serializable())?;
        std::fs::write(&self.config_path, body)?;
        crate::jobs::tighten_private_file_permissions(&self.config_path);
        Ok(())
    }

    /// Resolve upstream API key: config plaintext → env.
    pub fn resolve_api_key(&self) -> Result<String> {
        if let Some(k) = self
            .upstream
            .api_key
            .as_ref()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        {
            return Ok(k);
        }
        let env_name = &self.upstream.api_key_env;
        match std::env::var(env_name) {
            Ok(v) if !v.trim().is_empty() => Ok(v.trim().to_string()),
            _ => Err(Error::MissingCredential(format!(
                "set {env_name} or upstream.api_key in config"
            ))),
        }
    }

    pub fn base_url(&self) -> &str {
        self.upstream.base_url.trim_end_matches('/')
    }

    /// Resolve Google Gemini API key: config plaintext → `google.api_key_env` → `GOOGLE_API_KEY`.
    pub fn resolve_google_api_key(&self) -> Result<String> {
        if let Some(k) = self
            .google
            .api_key
            .as_ref()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        {
            return Ok(k);
        }
        let env_name = &self.google.api_key_env;
        if let Ok(v) = std::env::var(env_name) {
            if !v.trim().is_empty() {
                return Ok(v.trim().to_string());
            }
        }
        if env_name != "GOOGLE_API_KEY" {
            if let Ok(v) = std::env::var("GOOGLE_API_KEY") {
                if !v.trim().is_empty() {
                    return Ok(v.trim().to_string());
                }
            }
        }
        Err(Error::MissingCredential(format!(
            "set {env_name} (or GOOGLE_API_KEY, or google.api_key in config)"
        )))
    }

    pub fn google_base_url(&self) -> &str {
        self.google.base_url.trim_end_matches('/')
    }

    /// Resolve `fal.ai` API key: config plaintext → `fal.api_key_env` (default `FAL_KEY`).
    pub fn resolve_fal_api_key(&self) -> Result<String> {
        if let Some(k) = self
            .fal
            .api_key
            .as_ref()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        {
            return Ok(k);
        }
        let env_name = &self.fal.api_key_env;
        if let Ok(v) = std::env::var(env_name) {
            if !v.trim().is_empty() {
                return Ok(v.trim().to_string());
            }
        }
        Err(Error::MissingCredential(format!(
            "set {env_name} (or fal.api_key in config)"
        )))
    }

    pub fn fal_base_url(&self) -> &str {
        self.fal.base_url.trim_end_matches('/')
    }

    pub fn fal_storage_url(&self) -> &str {
        self.fal.storage_url.trim_end_matches('/')
    }

    /// Resolve self-hosted MiniMax H3 `vLLM-Omni` base URL (`IMAGINARIUM_MINIMAX_OMNI_URL` overrides config).
    pub fn resolve_minimax_omni_url(&self) -> String {
        std::env::var("IMAGINARIUM_MINIMAX_OMNI_URL")
            .ok()
            .map(|s| s.trim().trim_end_matches('/').to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| self.minimax_omni.base_url.trim_end_matches('/').to_string())
    }

    /// Optional bearer token for a remote/LAN `vLLM-Omni` endpoint (loopback SSH tunnels need none).
    pub fn resolve_minimax_omni_token(&self) -> Option<String> {
        if let Some(k) = self
            .minimax_omni
            .api_key
            .as_ref()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        {
            return Some(k);
        }
        std::env::var(&self.minimax_omni.api_key_env)
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }

    /// Resolve self-hosted `vLLM-Omni` open video base URL (`IMAGINARIUM_VLLM_OMNI_URL` ->
    /// `[vllm_omni] base_url` -> falls back to `resolve_minimax_omni_url()`).
    pub fn resolve_vllm_omni_url(&self) -> String {
        if let Ok(env_url) = std::env::var("IMAGINARIUM_VLLM_OMNI_URL") {
            let trimmed = env_url.trim().trim_end_matches('/');
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
        let cfg_url = self.vllm_omni.base_url.trim().trim_end_matches('/');
        if !cfg_url.is_empty() && cfg_url != DEFAULT_VLLM_OMNI_URL {
            return cfg_url.to_string();
        }
        self.resolve_minimax_omni_url()
    }

    /// Optional bearer token for `vLLM-Omni` open video server (falls back to `resolve_minimax_omni_token`).
    pub fn resolve_vllm_omni_token(&self) -> Option<String> {
        if let Some(k) = self
            .vllm_omni
            .api_key
            .as_ref()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        {
            return Some(k);
        }
        if let Ok(k) = std::env::var(&self.vllm_omni.api_key_env) {
            let t = k.trim();
            if !t.is_empty() {
                return Some(t.to_string());
            }
        }
        self.resolve_minimax_omni_token()
    }

    /// Resolve self-hosted `Wan2.2-Animate-2-14B` sidecar base URL (`IMAGINARIUM_WAN_ANIMATE_URL` overrides).
    pub fn resolve_wan_animate_url(&self) -> String {
        std::env::var("IMAGINARIUM_WAN_ANIMATE_URL")
            .ok()
            .map(|s| s.trim().trim_end_matches('/').to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| self.wan_animate.base_url.trim_end_matches('/').to_string())
    }

    /// Optional bearer token for `Wan2.2-Animate-2-14B` sidecar.
    pub fn resolve_wan_animate_token(&self) -> Option<String> {
        if let Some(k) = self
            .wan_animate
            .api_key
            .as_ref()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        {
            return Some(k);
        }
        std::env::var(&self.wan_animate.api_key_env)
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }

    pub fn resolve_local_tts_url(&self) -> String {
        std::env::var("IMAGINARIUM_LOCAL_TTS_URL")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| self.local_tts.url.clone())
    }

    pub fn resolve_minimax_music_url(&self) -> String {
        std::env::var("IMAGINARIUM_MINIMAX_MUSIC_URL")
            .ok()
            .map(|s| s.trim().trim_end_matches('/').to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                self.minimax_music
                    .base_url
                    .trim_end_matches('/')
                    .to_string()
            })
    }

    pub fn resolve_minimax_music_token(&self) -> Option<String> {
        self.minimax_music
            .api_key
            .as_ref()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                std::env::var(&self.minimax_music.api_key_env)
                    .ok()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
            })
    }

    pub fn resolve_ace_music_flash_url(&self) -> String {
        std::env::var("IMAGINARIUM_ACE_MUSIC_FLASH_URL")
            .ok()
            .map(|s| s.trim().trim_end_matches('/').to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                self.ace_music_flash
                    .base_url
                    .trim_end_matches('/')
                    .to_string()
            })
    }

    pub fn resolve_ace_music_flash_token(&self) -> Option<String> {
        self.ace_music_flash
            .api_key
            .as_ref()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                std::env::var(&self.ace_music_flash.api_key_env)
                    .ok()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
            })
    }

    pub fn resolve_acestep_url(&self) -> String {
        std::env::var("IMAGINARIUM_ACESTEP_URL")
            .ok()
            .map(|s| s.trim().trim_end_matches('/').to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| self.acestep.base_url.trim_end_matches('/').to_string())
    }

    pub fn resolve_acestep_token(&self) -> Option<String> {
        self.acestep
            .api_key
            .as_ref()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                std::env::var(&self.acestep.api_key_env)
                    .ok()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
            })
    }

    pub fn resolve_stable_audio_url(&self) -> String {
        std::env::var("IMAGINARIUM_STABLE_AUDIO_URL")
            .ok()
            .map(|s| s.trim().trim_end_matches('/').to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| self.stable_audio.base_url.trim_end_matches('/').to_string())
    }

    pub fn resolve_stable_audio_token(&self) -> Option<String> {
        self.stable_audio
            .api_key
            .as_ref()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                std::env::var(&self.stable_audio.api_key_env)
                    .ok()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
            })
    }

    pub fn resolve_blender_enabled(&self) -> bool {
        if let Ok(v) = std::env::var("IMAGINARIUM_BLENDER_ENABLED") {
            let low = v.trim().to_ascii_lowercase();
            if matches!(low.as_str(), "0" | "false" | "no" | "off") {
                return false;
            }
            if matches!(low.as_str(), "1" | "true" | "yes" | "on") {
                return true;
            }
        }
        self.blender.enabled
    }

    pub fn resolve_blender_binary(&self) -> String {
        if let Ok(v) = std::env::var("IMAGINARIUM_BLENDER_BIN") {
            let trimmed = v.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
        if !self.blender.binary.trim().is_empty() {
            return self.blender.binary.trim().to_string();
        }
        "blender".to_string()
    }

    pub fn resolve_blender_engine(&self) -> String {
        if let Ok(v) = std::env::var("IMAGINARIUM_BLENDER_ENGINE") {
            let trimmed = v.trim();
            if !trimmed.is_empty() {
                return trimmed.to_ascii_lowercase();
            }
        }
        self.blender.default_engine.trim().to_ascii_lowercase()
    }

    pub fn library_dir(&self) -> PathBuf {
        self.library
            .dir
            .clone()
            .unwrap_or_else(|| paths::library_root(&self.data_home))
    }

    pub fn db_path(&self) -> PathBuf {
        paths::db_path(&self.data_home)
    }

    pub fn tokens_db_path(&self) -> PathBuf {
        paths::tokens_db_path(&self.data_home)
    }

    pub fn loras_dir(&self) -> PathBuf {
        paths::loras_root(&self.data_home)
    }

    pub fn video_forge_dir(&self) -> PathBuf {
        paths::video_forge_root(&self.data_home)
    }

    /// Shared node/admin token (env), ApexOS AGENTD_TOKEN style.
    pub fn resolve_node_token(&self) -> Option<String> {
        let env_name = &self.server.node_token_env;
        std::env::var(env_name)
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }
}

/// On-disk TOML shape (no skip fields).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigFile {
    pub upstream: UpstreamConfig,
    #[serde(default)]
    pub google: GoogleConfig,
    #[serde(default)]
    pub fal: FalConfig,
    #[serde(default)]
    pub minimax_omni: MinimaxOmniConfig,
    #[serde(default)]
    pub vllm_omni: VllmOmniConfig,
    #[serde(default)]
    pub wan_animate: WanAnimateConfig,
    #[serde(default)]
    pub minimax_music: MinimaxMusicConfig,
    #[serde(default)]
    pub ace_music_flash: AceMusicFlashConfig,
    #[serde(default)]
    pub acestep: AceStepConfig,
    #[serde(default)]
    pub stable_audio: StableAudioConfig,
    #[serde(default)]
    pub local_tts: LocalTtsConfig,
    #[serde(default)]
    pub blender: BlenderConfig,
    #[serde(default)]
    pub svg: SvgConfig,
    #[serde(default)]
    pub video_qa: VideoQaConfig,
    pub storage: StorageConfig,
    pub library: LibraryConfig,
    pub poll: PollConfig,
    pub server: ServerConfig,
    pub defaults: DefaultsConfig,
    #[serde(default)]
    pub limits: LimitsConfig,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spend_caps_reject_overage_and_ignore_zero() {
        let open = LimitsConfig::default();
        assert!(open.check(99.0, 0.0).is_ok());

        let per_job = LimitsConfig {
            max_usd_per_job: Some(0.10),
            max_usd_per_day: None,
            ..Default::default()
        };
        assert!(per_job.check(0.04, 0.0).is_ok());
        assert!(per_job.check(0.50, 0.0).is_err());

        let daily = LimitsConfig {
            max_usd_per_job: None,
            max_usd_per_day: Some(1.00),
            ..Default::default()
        };
        assert!(daily.check(0.40, 0.50).is_ok());
        assert!(daily.check(0.40, 0.70).is_err());

        let disabled = LimitsConfig {
            max_usd_per_job: Some(0.0),
            max_usd_per_day: Some(0.0),
            ..Default::default()
        };
        assert!(disabled.check(99.0, 99.0).is_ok());
    }

    #[test]
    fn paid_rpm_defaults_on_when_omitted() {
        let cfg: Config = toml::from_str("").unwrap();
        assert_eq!(cfg.limits.paid_rpm, crate::rate_limit::DEFAULT_PAID_RPM);
        assert_eq!(cfg.limits.paid_burst, crate::rate_limit::DEFAULT_PAID_BURST);

        let off: LimitsConfig = toml::from_str("paid_rpm = 0").unwrap();
        assert_eq!(off.paid_rpm, 0);
    }
}
