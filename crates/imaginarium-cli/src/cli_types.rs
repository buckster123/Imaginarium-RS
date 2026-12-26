//! Imaginarium CLI — `imaginarium`

use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand, ValueEnum};
use imaginarium_core::client::{ResponseFormat, VideoKeyframe};
use imaginarium_core::config::Config;
use imaginarium_core::estimate::CostEstimate;
use imaginarium_core::library::media_from_local_input;
use imaginarium_core::models::{self, ModelId};
use imaginarium_core::{DEFAULT_BIND, VERSION};
use tracing_subscriber::EnvFilter;

#[derive(Parser, Debug)]
#[command(
    name = "imaginarium",
    version = VERSION,
    about = "Imaginarium-RS — local-first xAI Imagine studio gateway (CLI / MCP / API)"
)]
pub(crate) struct Cli {
    /// Path to config.toml (default: XDG / IMAGINARIUM_CONFIG)
    #[arg(long, global = true, env = "IMAGINARIUM_CONFIG")]
    pub(crate) config: Option<PathBuf>,

    /// Override data home (default: XDG / IMAGINARIUM_HOME)
    #[arg(long, global = true, env = "IMAGINARIUM_HOME")]
    pub(crate) data_home: Option<PathBuf>,

    #[arg(long, global = true, default_value = "info")]
    pub(crate) log_level: String,

    #[command(subcommand)]
    pub(crate) command: Commands,
}

#[derive(Subcommand, Debug)]
pub(crate) enum Commands {
    /// Print version and product info
    Version,
    /// List Imagine models and capability matrix
    Models {
        /// Optional commercial license firewall filter (apache2 | indie-safe | custom-restricted | commercial-api)
        #[arg(long = "license-tier")]
        license_tier: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Configuration
    #[command(subcommand)]
    Config(ConfigCmd),
    /// Estimate approximate USD cost
    Estimate {
        #[command(subcommand)]
        kind: EstimateCmd,
    },
    /// Image generation / edit
    #[command(subcommand)]
    Image(ImageCmd),
    /// Video generation / edit / extend / frame extraction
    #[command(subcommand)]
    Video(VideoCmd),
    /// Audio analysis (BPM, beats, sections, beat-locked shot plan)
    #[command(subcommand)]
    Audio(AudioCmd),
    /// Optional headless Blender 3D / procedural render engine
    #[command(subcommand)]
    Blender(BlenderCmd),
    /// Local animated SVG motion-graphics renderer (Chromium CDP + ffmpeg, $0)
    #[command(subcommand)]
    Svg(SvgCmd),
    /// Local media craft (video timeline mastering & SVG JSON specs, $0)
    #[command(subcommand)]
    Craft(CraftCmd),
    /// Audio Forge (deterministic 48 kHz Rust Audio OS, sampler, MIDI & stems, $0)
    #[command(subcommand)]
    Forge(ForgeCmd),
    /// Visual Forge Mk2 (pure-Rust wgpu 30 + naga 30 audio-reactive GPU shaders & MP4 renders, $0)
    #[command(subcommand)]
    Visual(VisualCmd),
    /// Pure-Rust Video-Forge (H3 LoRA surgeon/composer, 5+17k timeline, audio envelope, EDT masks, Gemini autoprompt & multi-clip chain)
    #[command(name = "video-forge", subcommand)]
    VideoForge(VideoForgeCmd),
    /// Local job history
    #[command(subcommand)]
    Jobs(JobsCmd),
    /// Mint / list / revoke LAN API tokens (ApexOS-compatible)
    #[command(subcommand)]
    Token(TokenCmd),
    /// Local library helpers
    #[command(subcommand)]
    Library(LibraryCmd),
    /// Local LAN Screening Room reviews (create, list, wait for comfy-chair verdict)
    #[command(subcommand)]
    Review(ReviewCmd),
    /// Run MCP server (Phase 4 stub)
    Mcp {
        /// Proxy all tools to a remote Imaginarium node
        #[arg(long)]
        proxy: Option<String>,
    },
    /// Run HTTP API (LAN token gate; non-loopback requires token)
    Serve {
        #[arg(long, default_value = DEFAULT_BIND)]
        bind: String,
        /// Allow unauthenticated requests only when bind is loopback
        #[arg(long)]
        allow_localhost_no_auth: bool,
        /// Allow tokenless Screening Room viewing & feedback strictly from RFC1918 private LAN peers
        #[arg(long)]
        allow_lan_review_no_auth: bool,
    },
    /// Internal crash-isolated subprocess worker for CLAP & VST3 probing/introspection
    #[command(name = "internal-plugin-worker", hide = true)]
    InternalPluginWorker {
        #[command(subcommand)]
        action: PluginWorkerCmd,
    },
}

#[derive(Subcommand, Debug)]
pub(crate) enum PluginWorkerCmd {
    /// Probe a single .clap or .vst3 bundle and emit JSON descriptor array
    Probe {
        #[arg(long)]
        path: PathBuf,
    },
    /// Introspect a single .clap or .vst3 plugin's parameters and emit paginated JSON
    Inspect {
        #[arg(long)]
        path: PathBuf,
        #[arg(long = "plugin-id")]
        plugin_id: String,
        #[arg(long)]
        search: Option<String>,
        #[arg(long, default_value_t = 0)]
        offset: usize,
        #[arg(long, default_value_t = 40)]
        limit: usize,
    },
}

#[derive(Subcommand, Debug)]
pub(crate) enum ReviewCmd {
    /// Create a Screening Room review batch from a JSON spec file or inline --item entries
    Create {
        /// Path to a JSON CreateReviewRequest file (recommended for multi-item batches)
        #[arg(long)]
        spec: Option<PathBuf>,
        /// Short title (required unless --spec provides it)
        #[arg(long)]
        title: Option<String>,
        /// Optional question for the reviewer
        #[arg(long)]
        question: Option<String>,
        /// Inline item in 'label|source' or 'id|label|source' format (repeatable)
        #[arg(long = "item")]
        items: Vec<String>,
        /// Single-winner mode (default allows multiple picks)
        #[arg(long)]
        single_select: bool,
        #[arg(long)]
        json: bool,
    },
    /// List recent Screening Room batches
    List {
        #[arg(long, default_value_t = 20)]
        limit: usize,
        #[arg(long)]
        json: bool,
    },
    /// Show a single review session and its verdict
    Get { review_id: String },
    /// Block until the reviewer submits a verdict in the Screening Room (or timeout)
    Wait {
        review_id: String,
        /// Maximum seconds to wait (default 3600 = 1 hour)
        #[arg(long, default_value_t = 3600)]
        timeout: u64,
    },
    /// Submit a verdict from CLI (useful for testing or quick overrides)
    Decide {
        review_id: String,
        /// approved | revise | rejected
        #[arg(long)]
        verdict: String,
        /// Selected candidate item IDs (repeatable)
        #[arg(long = "pick")]
        picks: Vec<String>,
        /// Optional feedback note
        #[arg(long)]
        note: Option<String>,
    },
}

#[derive(Subcommand, Debug)]
pub(crate) enum ConfigCmd {
    /// Write default config.toml if missing
    Init,
    /// Show resolved config paths and redacted settings
    Show,
    /// Print config file path
    Path,
}

#[derive(Subcommand, Debug)]
pub(crate) enum EstimateCmd {
    Image {
        #[arg(long, default_value = "image")]
        model: String,
        #[arg(long, default_value_t = 1)]
        n: u32,
        #[arg(long = "res")]
        resolution: Option<String>,
    },
    Video {
        #[arg(long, default_value = "1.5")]
        model: String,
        #[arg(long, default_value_t = 8)]
        duration: u32,
        #[arg(long = "res")]
        resolution: Option<String>,
    },
    Music {
        #[arg(long, default_value = "music3")]
        model: String,
        #[arg(long, default_value_t = 180)]
        duration: u32,
        #[arg(long, default_value_t = 1)]
        n: u32,
    },
    Sfx {
        #[arg(long, default_value = "sa3-sfx")]
        model: String,
        #[arg(long, default_value_t = 5)]
        duration: u32,
        #[arg(long, default_value_t = 1)]
        n: u32,
    },
    Speech {
        #[arg(long, default_value = "gemini-tts")]
        model: String,
        #[arg(long, default_value_t = 500)]
        chars: usize,
    },
}

#[derive(Subcommand, Debug)]
pub(crate) enum ImageCmd {
    /// Text-to-image
    Gen {
        #[arg(short = 'p', long)]
        prompt: String,
        #[arg(long, default_value = "image")]
        model: String,
        #[arg(long, default_value_t = 1)]
        n: u32,
        #[arg(long = "ar")]
        aspect_ratio: Option<String>,
        #[arg(long = "res")]
        resolution: Option<String>,
        /// Image 2.0 only: low | medium (omit for upstream default medium)
        #[arg(long)]
        quality: Option<String>,
        /// Nano Banana 3 only: auto | transparent (4-channel RGBA PNG)
        #[arg(long)]
        background: Option<String>,
        /// Nano Banana 3 only: minimal | medium | high
        #[arg(long)]
        thinking: Option<String>,
        /// Enable Grounding with Google Search (Google Nano Banana 3 / 2.1 / Pro)
        #[arg(long)]
        grounding: bool,
        /// Continue a prior Google Interactions job (local job_id or raw interaction id)
        #[arg(long = "continue-job")]
        continue_job: Option<String>,
        /// Output layered editable SVG with live text (Nano Banana 3 `svg_layering`, single-turn)
        #[arg(long)]
        svg: bool,
        #[arg(long, value_enum, default_value_t = CliResponseFormat::Url)]
        format: CliResponseFormat,
        #[arg(long)]
        json: bool,
    },
    /// Edit one or more images (up to 14 on Google Nano Banana, 5 on Image 2.0, 3 on xAI 1.x)
    Edit {
        #[arg(short = 'p', long)]
        prompt: String,
        /// Source image path, URL, data URI, or file_id (repeatable)
        #[arg(long = "image", required = true)]
        images: Vec<String>,
        /// Optional binary PNG mask matching base image dimensions (Nano Banana 3 hard mask)
        #[arg(long)]
        mask: Option<String>,
        #[arg(long, default_value = "image")]
        model: String,
        #[arg(long, default_value_t = 1)]
        n: u32,
        #[arg(long = "ar")]
        aspect_ratio: Option<String>,
        #[arg(long = "res")]
        resolution: Option<String>,
        /// Image 2.0 only: low | medium (omit for upstream default medium)
        #[arg(long)]
        quality: Option<String>,
        /// Nano Banana 3 only: auto | transparent (4-channel RGBA PNG)
        #[arg(long)]
        background: Option<String>,
        /// Nano Banana 3 only: minimal | medium | high
        #[arg(long)]
        thinking: Option<String>,
        /// Enable Grounding with Google Search (Google Nano Banana 3 / 2.1 / Pro)
        #[arg(long)]
        grounding: bool,
        /// Continue a prior Google Interactions job (local job_id or raw interaction id)
        #[arg(long = "continue-job")]
        continue_job: Option<String>,
        /// Output layered editable SVG with live text (Nano Banana 3 `svg_layering`, single-turn)
        #[arg(long)]
        svg: bool,
        #[arg(long, value_enum, default_value_t = CliResponseFormat::Url)]
        format: CliResponseFormat,
        #[arg(long)]
        json: bool,
    },
    /// Decompose a flat image into 3–6 full-canvas RGBA PNG layers (Nano Banana 3)
    Decompose {
        /// Source image path, library:{job_id}, URL, or file_id
        #[arg(long)]
        image: String,
        /// Optional decomposition instructions
        #[arg(short = 'p', long)]
        prompt: Option<String>,
        #[arg(long, default_value = "nb3")]
        model: String,
        #[arg(long = "res")]
        resolution: Option<String>,
        /// Thinking level (minimal | medium | high; default high)
        #[arg(long)]
        thinking: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Upscale an image directly to 2K, 4K, or 8K (Nano Banana 3)
    Upscale {
        /// Source image path, library:{job_id}, URL, or file_id
        #[arg(long)]
        image: String,
        #[arg(long, default_value = "nb3")]
        model: String,
        /// Target resolution: 2k | 4k | 8k
        #[arg(long = "res", default_value = "4k")]
        resolution: String,
        /// Optional GCS bucket URI (`gs://...`) for Vertex Enterprise URI delivery
        #[arg(long = "gcs-uri")]
        gcs_uri: Option<String>,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand, Debug)]
pub(crate) enum VideoCmd {
    /// Text-to-video (or pinned-frame / voice R2V on Video 1.5)
    Gen {
        #[arg(short = 'p', long)]
        prompt: Option<String>,
        #[arg(long)]
        model: Option<String>,
        #[arg(long, default_value_t = 8)]
        duration: u32,
        #[arg(long = "ar")]
        aspect_ratio: Option<String>,
        #[arg(long = "res")]
        resolution: Option<String>,
        /// Video 1.5 closing frame pin (path, library:{job_id}, URL, or file_id)
        #[arg(long = "last-frame")]
        last_frame: Option<String>,
        /// Video 1.5 mid-video keyframe anchor as TIMESTAMP_S=IMAGE (repeatable, max 4)
        #[arg(long = "keyframe")]
        keyframes: Vec<String>,
        /// Video 1.5 preset voice_id OR MiniMax H3 audio clip (repeatable, max 3)
        #[arg(long = "voice", alias = "ref-audio")]
        voices: Vec<String>,
        /// MiniMax H3 reference video clip (repeatable, max 3; path, library:{job_id}, URL)
        #[arg(long = "ref-video")]
        ref_videos: Vec<String>,
        /// Optional reproducible random seed (MiniMax H3 / open video)
        #[arg(long)]
        seed: Option<u64>,
        /// Visual Forge Mk2 5-pass ControlBridge modality (canny|edges|depth|flow|pose|inpaint)
        #[arg(long = "control-type")]
        control_type: Option<String>,
        /// Control video reference (library:{job_id} or local path to edges/depth/flow pass)
        #[arg(long = "control-ref")]
        control_reference: Option<String>,
        /// Optional source video (beauty.mp4) for V2V restyle/inpaint
        #[arg(long = "source-ref")]
        source_reference: Option<String>,
        /// Optional static PNG or Visual Forge beauty_alpha.webm temporal mask
        #[arg(long = "mask-ref")]
        mask_reference: Option<String>,
        /// Optional control conditioning strength (default 1.0)
        #[arg(long = "control-scale")]
        control_scale: Option<f32>,
        /// Optional beat-pinned or signed-tail H3 timeline guide as FRAME_INDEX:UPLOAD_INDEX or -22:video=1,audio=2 (repeatable, max 8)
        #[arg(long = "timeline-guide", allow_hyphen_values = true)]
        timeline_guides: Vec<String>,
        /// Dedicated vLLM-Omni guide_files upload referenced by --timeline-guide (repeatable, max 16)
        #[arg(long = "guide-file")]
        guide_files: Vec<String>,
        /// Request-time vLLM-Omni H3 LoRA as [NAME=]FILENAME.safetensors[:SCALE] (repeatable, max 8; confined to loras/)
        #[arg(long = "lora")]
        loras: Vec<String>,
        /// Continue seamlessly from a prior vLLM-Omni H3 job (library:{job_id} or upstream video_id)
        #[arg(long = "continue-from")]
        continue_from: Option<String>,
        /// Continuation overlap frames (5 + 17k, default 22)
        #[arg(long = "continue-overlap")]
        continue_overlap: Option<u32>,
        /// vLLM-Omni H3 audio mode (auto | lock_source)
        #[arg(long = "audio-mode")]
        audio_mode: Option<String>,
        /// Curated H3 sigma / flow_shift preset (t2v_max_surreal_6 | t2v_balanced_7 | t2v_safest_8 | i2v_surreal_7 | i2v_safe_surreal_8)
        #[arg(long = "sigma-preset")]
        sigma_preset: Option<String>,
        /// Submit and return immediately (poll with status/wait)
        #[arg(long)]
        no_wait: bool,
        #[arg(long)]
        json: bool,
    },
    /// Image-to-video / MiniMax H3 Lip-Sync (defaults to grok-imagine-video-1.5)
    I2v {
        #[arg(long)]
        image: String,
        #[arg(short = 'p', long)]
        prompt: Option<String>,
        #[arg(long)]
        model: Option<String>,
        #[arg(long, default_value_t = 8)]
        duration: u32,
        #[arg(long = "ar")]
        aspect_ratio: Option<String>,
        #[arg(long = "res")]
        resolution: Option<String>,
        /// Video 1.5 / H3 closing frame pin (same as --image creates a loop)
        #[arg(long = "last-frame")]
        last_frame: Option<String>,
        /// Video 1.5 mid-video keyframe anchor as TIMESTAMP_S=IMAGE (repeatable, max 4)
        #[arg(long = "keyframe")]
        keyframes: Vec<String>,
        /// Reference images (repeatable; max 14 on 1.5, 9 on H3)
        #[arg(long = "ref", alias = "ref-image")]
        references: Vec<String>,
        /// MiniMax H3 reference video clips (repeatable, max 3)
        #[arg(long = "ref-video")]
        ref_videos: Vec<String>,
        /// Video 1.5 preset voice_id OR MiniMax H3 / Lip-Sync audio clip (repeatable, max 3)
        #[arg(long = "voice", alias = "ref-audio")]
        voices: Vec<String>,
        /// Optional reproducible random seed (MiniMax H3)
        #[arg(long)]
        seed: Option<u64>,
        /// Enable transcription guidance on minimax-h3-lipsync (default true)
        #[arg(long)]
        transcription: Option<bool>,
        /// Request-time vLLM-Omni H3 LoRA as [NAME=]FILENAME.safetensors[:SCALE] (repeatable, max 8; confined to loras/)
        #[arg(long = "lora")]
        loras: Vec<String>,
        /// Continue seamlessly from a prior vLLM-Omni H3 job (library:{job_id} or upstream video_id)
        #[arg(long = "continue-from")]
        continue_from: Option<String>,
        /// Continuation overlap frames (5 + 17k, default 22)
        #[arg(long = "continue-overlap")]
        continue_overlap: Option<u32>,
        /// vLLM-Omni H3 audio mode (auto | lock_source)
        #[arg(long = "audio-mode")]
        audio_mode: Option<String>,
        /// Curated H3 sigma / flow_shift preset (t2v_max_surreal_6 | t2v_balanced_7 | t2v_safest_8 | i2v_surreal_7 | i2v_safe_surreal_8)
        #[arg(long = "sigma-preset")]
        sigma_preset: Option<String>,
        #[arg(long)]
        no_wait: bool,
        #[arg(long)]
        json: bool,
    },
    /// Reference-to-video (R2V / MiniMax H3 Ref2VA with --ref, --ref-video, --ref-audio)
    Ref {
        #[arg(short = 'p', long)]
        prompt: Option<String>,
        #[arg(long = "ref", alias = "ref-image")]
        references: Vec<String>,
        /// MiniMax H3 reference video clips (repeatable, max 3)
        #[arg(long = "ref-video")]
        ref_videos: Vec<String>,
        /// Optional first frame pin
        #[arg(long)]
        image: Option<String>,
        /// Optional closing frame pin
        #[arg(long = "last-frame")]
        last_frame: Option<String>,
        /// Optional Video 1.5 mid-video keyframe anchor as TIMESTAMP_S=IMAGE (repeatable, max 4)
        #[arg(long = "keyframe")]
        keyframes: Vec<String>,
        #[arg(long)]
        model: Option<String>,
        #[arg(long, default_value_t = 8)]
        duration: u32,
        #[arg(long = "ar")]
        aspect_ratio: Option<String>,
        #[arg(long = "res")]
        resolution: Option<String>,
        /// Video 1.5 preset voice_id OR MiniMax H3 audio clip (repeatable, max 3)
        #[arg(long = "voice", alias = "ref-audio")]
        voices: Vec<String>,
        /// Optional reproducible random seed (MiniMax H3)
        #[arg(long)]
        seed: Option<u64>,
        #[arg(long)]
        no_wait: bool,
        #[arg(long)]
        json: bool,
    },
    /// Edit an existing video
    Edit {
        #[arg(short = 'p', long)]
        prompt: String,
        #[arg(long)]
        video: String,
        #[arg(long)]
        model: Option<String>,
        /// Optional Visual Forge Mk2 ControlBridge modality (wan-vace-14b)
        #[arg(long = "control-type")]
        control_type: Option<String>,
        #[arg(long = "control-ref")]
        control_reference: Option<String>,
        #[arg(long = "mask-ref")]
        mask_reference: Option<String>,
        #[arg(long = "control-scale")]
        control_scale: Option<f32>,
        #[arg(long)]
        no_wait: bool,
        #[arg(long)]
        json: bool,
    },
    /// Extend a video from its last frame (duration = extension segment)
    Extend {
        #[arg(short = 'p', long)]
        prompt: String,
        #[arg(long)]
        video: String,
        #[arg(long, default_value_t = 6)]
        duration: u32,
        #[arg(long)]
        model: Option<String>,
        #[arg(long)]
        no_wait: bool,
        #[arg(long)]
        json: bool,
    },
    /// Extract a lossless PNG frame (last, first, or timestamp) into the library
    ExtractFrame {
        /// Source video path, library:{job_id}, or bare job_id
        video: String,
        /// Which frame: last (default) | first | timestamp
        #[arg(long, default_value = "last")]
        position: String,
        /// Seconds into the video (implies --position timestamp)
        #[arg(long = "at")]
        timestamp_s: Option<f64>,
        #[arg(long)]
        note: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Run 3-tier Video Quality & Motion Gate ($0 Tier 0 optical flow + optional Tier 1 V-JEPA 2 sidecar + optional Tier 2 VLM)
    Qa {
        /// Target video path, library:{job_id}, or bare job_id
        video: String,
        /// Optional reference clip (e.g. Blender motion_guide) for trajectory alignment
        #[arg(long = "ref-video")]
        reference_video: Option<String>,
        /// Optional prompt text (used only when --escalate-vlm fires)
        #[arg(long)]
        prompt: Option<String>,
        /// Frames sampled by Tier 1 V-JEPA 2 sidecar (16..=64)
        #[arg(long)]
        sample_frames: Option<u32>,
        /// Override minimum motion_similarity threshold
        #[arg(long = "min-motion")]
        min_motion_similarity: Option<f32>,
        /// Override minimum Tier 0 stability_score threshold
        #[arg(long = "min-stability")]
        min_stability_score: Option<f32>,
        /// Override minimum Tier 1 physics_score threshold
        #[arg(long = "min-physics")]
        min_physics_score: Option<f32>,
        /// Optional Tier 2 VLM model (e.g. gemini-3.8-flash) for borderline/failed clips
        #[arg(long = "escalate-vlm")]
        escalate_vlm: Option<String>,
        /// Force Tier 2 VLM even when Tier 0/1 pass
        #[arg(long)]
        always_run_vlm: bool,
        #[arg(long)]
        json: bool,
    },
    /// One-shot status poll (also checks upstream if pending)
    Status {
        job_id: String,
        #[arg(long)]
        json: bool,
    },
    /// Block until job completes or poll timeout
    Wait {
        job_id: String,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand, Debug)]
pub(crate) enum AudioCmd {
    /// Analyze BPM, downbeats, vocal pauses, and (with --semantic) Gemini Native-Audio musical structure & safe lip-sync blocks
    Analyze {
        /// Local audio/video file, library:{job_id}, or bare job_id
        source: String,
        #[arg(long, default_value_t = 5.0)]
        min_shot_s: f64,
        #[arg(long, default_value_t = 12.0)]
        max_shot_s: f64,
        #[arg(long)]
        include_beats: bool,
        /// Enable Stage-2 Gemini Native-Audio Musical Director + Stage-3 unbroken lip-sync cut planner
        #[arg(long)]
        semantic: bool,
        /// Gemini audio model override when --semantic is enabled (default: gemini-4-neon; also gemini-3.8-flash, etc.)
        #[arg(long)]
        model: Option<String>,
        /// Optional inline reference lyrics for verbatim line alignment (implies --semantic)
        #[arg(long)]
        lyrics: Option<String>,
        /// Optional path to a lyrics.txt file for verbatim line alignment (implies --semantic)
        #[arg(long)]
        lyrics_file: Option<PathBuf>,
        /// Optional visual/transition style direction hint (e.g. "dark Nordic noir — prefer dip_black")
        #[arg(long)]
        style_context: Option<String>,
        /// Maximum unbroken lip-sync block length in seconds (default 24.0s)
        #[arg(long)]
        lipsync_max_shot_s: Option<f64>,
        #[arg(long)]
        json: bool,
    },
    /// Slice an exact audio window [start_s, start_s + duration_s] into library:{job_id} (for H3 Lip-Sync / Ref2VA)
    Slice {
        /// Local audio/video file, library:{job_id}, or bare job_id
        source: String,
        /// Start offset in seconds
        #[arg(long = "start")]
        start_s: f64,
        /// Slice duration in seconds (0 < duration <= 900)
        #[arg(long = "duration")]
        duration_s: f64,
        /// Output format: wav (default) or mp3
        #[arg(long, default_value = "wav")]
        format: String,
        #[arg(long)]
        note: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Synthesize speech/narration (Google Gemini 3.8 TTS, xAI Grok TTS, or Local Kokoro/Pocket-TTS) into library:{job_id}
    Speak {
        /// Text to speak
        #[arg(short, long)]
        text: String,
        /// Model: gemini-tts (default), gemini-tts-lite, grok-tts, or local-tts
        #[arg(long, default_value = "gemini-tts")]
        model: String,
        /// Voice persona (Google: Kore/Aoede/Zephyr/Leda/...; xAI: eve/ara/rex/sal/leo; Local: af_sky/...)
        #[arg(long)]
        voice: Option<String>,
        /// Optional acting/delivery direction (Google Gemini TTS)
        #[arg(long)]
        style: Option<String>,
        /// Language code (xAI default: en)
        #[arg(long)]
        lang: Option<String>,
        /// Output format: wav (default) or mp3
        #[arg(long)]
        format: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Generate open-weight vocal/instrumental music (MiniMax-Music3, ACE-Step 1.5/XL, Stable Audio 3) into library:{job_id}
    Music {
        /// Style description or MiniMax-Music3 3-tier Structured Caption
        #[arg(short, long)]
        style: String,
        /// Optional inline lyrics with [Verse]/[Chorus] tags on separate lines
        #[arg(long)]
        lyrics: Option<String>,
        /// Optional path to a lyrics.txt file
        #[arg(long)]
        lyrics_file: Option<PathBuf>,
        /// Model: lyria-4 (Google Gemini API ~$0.10/track), minimax-music-3 (default, self-hosted), ace-music-v1-flash (ACE Music, https://acemusic.ai), acestep-1.5-xl, acestep-1.5, sa3-medium, sa3-small-music
        #[arg(long, default_value = "minimax-music-3")]
        model: String,
        /// Pure instrumental (no vocals)
        #[arg(long)]
        instrumental: bool,
        /// Target duration in seconds
        #[arg(long = "duration")]
        duration_s: Option<f64>,
        /// Explicit tempo in BPM (ACE-Step)
        #[arg(long)]
        bpm: Option<u32>,
        /// Musical key/scale e.g. "C Major" or "Am" (ACE-Step)
        #[arg(long)]
        key: Option<String>,
        /// Time signature e.g. "4/4" (ACE-Step)
        #[arg(long)]
        time_sig: Option<String>,
        /// Vocal language code e.g. en, ja, zh (ACE-Step)
        #[arg(long)]
        lang: Option<String>,
        /// Number of parallel candidate takes (1..=8, deterministic seed + i sweep)
        #[arg(short = 'n', long, default_value_t = 1)]
        takes: u32,
        /// Optional reproducible base seed
        #[arg(long)]
        seed: Option<u64>,
        /// Optional DiT steps override
        #[arg(long)]
        steps: Option<u32>,
        /// Optional reference audio (library:{job_id} or local path) for covers/audio-to-music/repainting/continuation
        #[arg(long = "ref")]
        reference_audio: Option<String>,
        /// Optional prior job ID (library:{job_id} or interaction ID) for stateful multi-turn editing on lyria-4
        #[arg(long = "continue-job")]
        continue_job: Option<String>,
        /// Output format preference: wav (default), mp3, or flac
        #[arg(long)]
        format: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Generate open-weight SFX, foley, risers & ambient beds (Stable Audio 3.0 Small-SFX / Medium) into library:{job_id}
    Sfx {
        /// Sound description (prefix "TrackType: SFX, " for best results)
        #[arg(short, long)]
        prompt: String,
        /// Optional negative prompt (Stable Audio 3 -base checkpoints)
        #[arg(long)]
        negative: Option<String>,
        /// Model: stable-audio-3-small-sfx (default) or stable-audio-3-medium
        #[arg(long, default_value = "stable-audio-3-small-sfx")]
        model: String,
        /// Clip duration in seconds (default 5.0)
        #[arg(long = "duration", default_value_t = 5.0)]
        duration_s: f64,
        /// Diffusion steps (default 8)
        #[arg(long)]
        steps: Option<u32>,
        /// CFG scale (default 1.0 for post-trained)
        #[arg(long)]
        cfg_scale: Option<f32>,
        /// Number of candidate variations (1..=8)
        #[arg(short = 'n', long, default_value_t = 1)]
        takes: u32,
        /// Optional reproducible base seed
        #[arg(long)]
        seed: Option<u64>,
        /// Optional seed audio (library:{job_id} or local path) for Audio-to-Audio or inpainting
        #[arg(long)]
        init_audio: Option<String>,
        /// Audio-to-audio noise level (0.0..=1.0)
        #[arg(long)]
        init_noise: Option<f32>,
        /// Inpainting window start (seconds)
        #[arg(long)]
        inpaint_start: Option<f64>,
        /// Inpainting window end (seconds)
        #[arg(long)]
        inpaint_end: Option<f64>,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand, Debug)]
pub(crate) enum VisualCmd {
    /// List built-in MIT/Apache-2.0 WGSL, Post-Human SynthAnatomy, and ISF v2.0 presets
    Presets {
        #[arg(long)]
        json: bool,
    },
    /// Pure-Rust ISF v2.0 transpiler (list, transpile, or hot-load onto a visual layer)
    Isf {
        /// Built-in ISF ID (isf_chromatic_vortex, isf_plasma_lattice) or path to a .fs file
        source: String,
        /// Optional visual project ID to load the ISF shader into (if omitted, prints transpiled WGSL summary)
        #[arg(long)]
        project: Option<String>,
        #[arg(long, default_value = "bg")]
        layer: String,
        #[arg(long)]
        json: bool,
    },
    /// Create a new Visual Forge project
    New {
        name: String,
        #[arg(long, default_value_t = 1920)]
        width: u32,
        #[arg(long, default_value_t = 1080)]
        height: u32,
        #[arg(long, default_value_t = 60)]
        fps: u32,
        #[arg(long, default_value_t = 42)]
        seed: u64,
        /// Initial built-in WGSL preset on layer 'bg' (obsidian_meridian, liquid_chrome_wave, aurora_ribbon, cyber_sub_reactor, or none)
        #[arg(long)]
        preset: Option<String>,
        #[arg(long)]
        audio_project: Option<String>,
        #[arg(long)]
        audio_source: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// List Visual Forge projects
    Ls {
        #[arg(long)]
        json: bool,
    },
    /// Print full JSON state of a Visual Forge project
    State { project_id: String },
    /// Validate WGSL via naga 30 and hot-swap onto a visual layer
    EvalWgsl {
        project_id: String,
        /// Path to a .wgsl shader file
        #[arg(long)]
        file: PathBuf,
        #[arg(long, default_value = "bg")]
        layer: String,
        #[arg(long, default_value = "fs_main")]
        entry: String,
        #[arg(long, default_value_t = 1)]
        feedback_taps: u8,
        #[arg(long)]
        json: bool,
    },
    /// Capture a single headless GPU frame + VisionTelemetry PNG into library:{job_id}
    Capture {
        project_id: String,
        #[arg(long, default_value_t = 2.0)]
        time: f32,
        #[arg(long)]
        width: Option<u32>,
        #[arg(long)]
        height: Option<u32>,
        #[arg(long)]
        audio_project: Option<String>,
        #[arg(long)]
        audio_source: Option<String>,
        #[arg(long)]
        bpm: Option<f64>,
        #[arg(long)]
        json: bool,
    },
    /// Render a deterministic audio-reactive H.264 MP4 clip on GPU into library:{job_id}
    Render {
        project_id: String,
        #[arg(long)]
        audio_project: Option<String>,
        #[arg(long)]
        audio_source: Option<String>,
        #[arg(long, default_value_t = 0.0)]
        start_s: f64,
        #[arg(long = "dur-s")]
        duration_s: Option<f64>,
        #[arg(long)]
        start_beat: Option<f64>,
        #[arg(long)]
        end_beat: Option<f64>,
        #[arg(long)]
        width: Option<u32>,
        #[arg(long)]
        height: Option<u32>,
        #[arg(long)]
        fps: Option<u32>,
        #[arg(long)]
        bpm: Option<f64>,
        #[arg(long)]
        note: Option<String>,
        /// Primary pass: beauty (default MP4) | beauty_alpha (VP9 WebM) | edges | depth | flow
        #[arg(long, default_value = "beauty")]
        pass: String,
        /// Optional extra passes rendered simultaneously in the same GPU sweep
        #[arg(long = "extra-pass")]
        extra_passes: Vec<String>,
        #[arg(long)]
        json: bool,
    },
    /// Evolve the active shader layer's @param uniform genome on the GPU against visual targets
    Evolve {
        project_id: String,
        #[arg(long, default_value_t = 8)]
        generations: usize,
        #[arg(long, default_value_t = 10)]
        population: usize,
        #[arg(long, default_value_t = 3)]
        top_k: usize,
        #[arg(long, default_value_t = 215878099244306u64)]
        seed: u64,
        #[arg(long)]
        no_mount: bool,
        #[arg(long)]
        json: bool,
    },
    /// Pro VJ I/O & Room Lighting (OSC, Art-Net 4, sACN E1.31, WLED DDP, MIDI, stage status)
    Io {
        #[command(subcommand)]
        cmd: VisualIoCmd,
    },
}

#[derive(Subcommand, Debug)]
pub(crate) enum VisualIoCmd {
    /// Print compiled & runtime Pro VJ I/O capabilities (OSC, DMX, WLED, MIDI, OMT/Syphon/Spout2)
    Status {
        #[arg(long)]
        json: bool,
    },
    /// Enumerate connected MIDI controller ports
    Midi {
        #[arg(long)]
        json: bool,
    },
    /// Send a typed UDP OSC message (e.g. /visual/param/bg/glow_intensity 1.5)
    Osc {
        /// Destination host:port (e.g. 127.0.0.1:9000)
        target: String,
        /// OSC address starting with '/'
        address: String,
        /// Optional float argument
        #[arg(long)]
        float: Option<f32>,
        /// Optional string argument
        #[arg(long)]
        text: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Send a DMX512 (Art-Net 4 / sACN) or WLED DDP lighting frame
    Dmx {
        /// Protocol: artnet | sacn | wled_ddp
        #[arg(long, default_value = "wled_ddp")]
        protocol: String,
        /// Destination host:port (Art-Net :6454, sACN :5568, WLED DDP :4048)
        target: String,
        #[arg(long, default_value_t = 1)]
        universe: u16,
        /// Hex RGB color (e.g. #EEBA58)
        #[arg(long, default_value = "#EEBA58")]
        color: String,
        #[arg(long, default_value_t = 30)]
        leds: usize,
        #[arg(long, default_value_t = 1.0)]
        brightness: f32,
        #[arg(long)]
        json: bool,
    },
    /// Sync a Visual Forge project's live GPU dominant color to LAN DMX/WLED room lights
    SyncLights {
        project_id: String,
        /// Destination host:port
        target: String,
        #[arg(long, default_value = "wled_ddp")]
        protocol: String,
        #[arg(long)]
        color: Option<String>,
        #[arg(long, default_value_t = 1.0)]
        brightness: f32,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand, Debug)]
pub(crate) enum ForgeCmd {
    /// Create a new Audio Forge project
    New {
        name: String,
        #[arg(long, default_value_t = 128.0)]
        bpm: f64,
        #[arg(long = "key")]
        key_hint: Option<String>,
        #[arg(long)]
        seed: Option<u64>,
        #[arg(long)]
        json: bool,
    },
    /// List Audio Forge projects
    Ls {
        #[arg(long)]
        json: bool,
    },
    /// Print full JSON state of an Audio Forge project
    State { project_id: String },
    /// Dispatch one or more AudioCommand JSON objects (inline JSON or @file.json)
    Cmd {
        project_id: String,
        /// Inline JSON (single AudioCommand object or JSON array) or path to a JSON file
        payload: String,
        /// Actor: agent (default) | human
        #[arg(long, default_value = "agent")]
        actor: String,
        #[arg(long)]
        json: bool,
    },
    /// Create a named atomic checkpoint
    Checkpoint {
        project_id: String,
        label: String,
        #[arg(long)]
        json: bool,
    },
    /// Roll back a project to a saved checkpoint
    Rollback {
        project_id: String,
        checkpoint_id: String,
        #[arg(long)]
        json: bool,
    },
    /// Deterministically render a beat range at 48 kHz stereo 24-bit WAV into library:{job_id}
    Render {
        project_id: String,
        #[arg(long, default_value_t = 0.0)]
        start_beat: f64,
        #[arg(long, default_value_t = 16.0)]
        end_beat: f64,
        /// Also export individual per-track stereo WAV stems into the library
        #[arg(long)]
        stems: bool,
        /// Include full BS.1770 LUFS/True Peak, 7-band FFT, and stem clash analysis
        #[arg(long)]
        analyze: bool,
        /// Also export a compact log-frequency spectrogram PNG into library:{job_id}
        #[arg(long)]
        spectrogram: bool,
        #[arg(long)]
        note: Option<String>,
        /// Optional path to copy the rendered master WAV
        #[arg(long)]
        export: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Run pure-Rust MIR analysis (LUFS, True Peak, 7-band FFT, clash detector, spectrogram PNG)
    Analyze {
        /// Audio Forge project_id OR standalone library:{job_id} / local audio file path
        target: String,
        #[arg(long, default_value_t = 0.0)]
        start_beat: f64,
        #[arg(long, default_value_t = 16.0)]
        end_beat: f64,
        /// Export compact log-frequency spectrogram PNG into library:{job_id}
        #[arg(long)]
        spectrogram: bool,
        #[arg(long)]
        json: bool,
    },
    /// Sub-50ms single-track patch audition with optional temporary parameter overrides
    Audition {
        project_id: String,
        track_id: String,
        /// Phrase: bass_riff_c2 | chord_c3_maj | arp16th | single_note | drum_hit | JSON
        #[arg(long, default_value = "bass_riff_c2")]
        phrase: String,
        /// Optional JSON map of temporary parameter overrides (e.g. '{"cutoff":0.75}')
        #[arg(long)]
        params: Option<String>,
        #[arg(long)]
        seed: Option<u64>,
        /// Persist audition WAV into library:{job_id} for Screening Room / ref-audio
        #[arg(long)]
        save: bool,
        /// Also export audition spectrogram PNG into library:{job_id}
        #[arg(long)]
        spectrogram: bool,
        #[arg(long)]
        json: bool,
    },
    /// Read or drain full-duplex DuplexEvents from a project inbox
    Events {
        project_id: String,
        #[arg(long)]
        all: bool,
        #[arg(long)]
        keep_unread: bool,
    },
    /// Import a Standard MIDI File (.mid) into a project pattern
    MidiImport {
        project_id: String,
        midi_file: PathBuf,
        #[arg(long, default_value = "midi_in")]
        pattern_id: String,
        #[arg(long)]
        json: bool,
    },
    /// Export a project pattern to a Standard MIDI File (.mid)
    MidiExport {
        project_id: String,
        pattern_id: String,
        out_file: PathBuf,
    },
    /// Sample Forge & Mic Capture (ingest, inspect, recipe, slice, pitch-to-midi, bounce)
    Sample {
        #[command(subcommand)]
        cmd: ForgeSampleCmd,
    },
    /// Native VA/Classic Synths, Manifests, Preset Morphing & Sandboxed Live DSP Scripts
    Synth {
        #[command(subcommand)]
        cmd: ForgeSynthCmd,
    },
    /// Pure-Rust CLAP Plugin Scanner & JSON Parameter Introspection (`clack-host`)
    Clap {
        #[command(subcommand)]
        cmd: ForgeClapCmd,
    },
    /// Post-Human Phase 7 Evolutionary Sound Discovery over Hyper-Matrix 16x16 circuits (rayon)
    Evolve {
        #[arg(long, default_value_t = 24)]
        generations: usize,
        #[arg(long, default_value_t = 20)]
        population: usize,
        #[arg(long, default_value_t = 3)]
        top_k: usize,
        #[arg(long, default_value_t = 600.0)]
        centroid_min: f32,
        #[arg(long, default_value_t = 1400.0)]
        centroid_max: f32,
        #[arg(long, default_value_t = 0.55)]
        harmonicity_min: f32,
        #[arg(long, default_value = "plucked")]
        attack: String,
        #[arg(long, default_value_t = 0.45)]
        stereo_width: f32,
        #[arg(long)]
        shimmer_hz: Option<f32>,
        #[arg(long)]
        project_id: Option<String>,
        #[arg(long)]
        mount_track_id: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Post-Human Phase 9 Sub-Acoustic DNA Cross-Breeding (Chimera-Splice)
    Chimera {
        #[arg(long, default_value = "chimera_hybrid")]
        name: String,
        #[arg(long)]
        transient_from: String,
        #[arg(long)]
        pitch_from: String,
        #[arg(long)]
        body_from: String,
        #[arg(long)]
        overtones_from: String,
        #[arg(long, default_value_t = 0.0)]
        mutation_rate: f32,
        #[arg(long)]
        project_id: Option<String>,
        #[arg(long)]
        mount_track_id: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Mk1.2 Seed-vs-Reference Acoustic X-Ray & Calibration Log
    Compare {
        #[arg(long)]
        seed: String,
        #[arg(long)]
        reference: String,
        #[arg(long)]
        project_id: Option<String>,
        #[arg(long)]
        model: Option<String>,
        #[arg(long)]
        audio_weight: Option<f32>,
        #[arg(long)]
        notes: Option<String>,
        #[arg(long)]
        no_log: bool,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand, Debug)]
pub(crate) enum ForgeClapCmd {
    /// Scan OS CLAP search paths (or custom --dir paths) for installed .clap plugins
    Scan {
        #[arg(long = "dir")]
        dirs: Vec<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Inspect a .clap plugin's JSON parameter schema and InstrumentManifest
    Inspect {
        plugin_path: PathBuf,
        plugin_id: String,
    },
}

#[derive(Subcommand, Debug)]
pub(crate) enum ForgeSynthCmd {
    /// List registered native synth models (Forge-37, Macro-24, Live DSP, SoundFont)
    Models {
        #[arg(long)]
        json: bool,
    },
    /// Inspect full self-describing InstrumentManifest (controls, macros, probes)
    Manifest {
        #[arg(default_value = "forge37")]
        model_id: String,
    },
    /// List curated presets (30 Forge-37 patches or 24 Macro engines)
    Presets {
        #[arg(default_value = "forge37")]
        model_id: String,
        #[arg(long)]
        json: bool,
    },
    /// Smoothly morph two named Forge-37 presets onto a track
    Morph {
        project_id: String,
        track_id: String,
        preset_a: String,
        preset_b: String,
        #[arg(long, default_value_t = 0.5)]
        alpha: f64,
        #[arg(long)]
        json: bool,
    },
    /// Hot-evaluate a sandboxed Live Runtime DSP algebraic script onto a track
    EvalDsp {
        project_id: String,
        track_id: String,
        script: String,
        #[arg(long)]
        audition: bool,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand, Debug)]
pub(crate) enum ForgeSampleCmd {
    /// Ingest a library:{job_id} asset or local audio/video file into a project's Sample Vault
    Ingest {
        project_id: String,
        sample_id: String,
        source: String,
        /// Auto-apply StripSilence + 75 Hz HighPass + -1 dBFS Normalize (ideal for mic takes)
        #[arg(long)]
        mic_trim: bool,
        #[arg(long)]
        note: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Inspect pitch, root MIDI, BPM, transients, and loudness of a project sample
    Inspect {
        project_id: String,
        sample_id: String,
        #[arg(long)]
        json: bool,
    },
    /// Non-destructively apply SampleOp JSON array (inline JSON or @file.json)
    Recipe {
        project_id: String,
        sample_id: String,
        payload: String,
        /// Replace existing recipe chain instead of appending
        #[arg(long)]
        replace: bool,
        #[arg(long)]
        json: bool,
    },
    /// Auto-slice a sample with STFT spectral-flux slicer (+ optional BPM warp & SlicedKit track)
    Slice {
        project_id: String,
        sample_id: String,
        #[arg(long, default_value_t = 0.5)]
        sensitivity: f32,
        #[arg(long, default_value_t = 60.0)]
        min_ms: f32,
        #[arg(long)]
        choke_group: Option<u8>,
        #[arg(long)]
        target_bpm: Option<f64>,
        #[arg(long)]
        kit_track: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Convert a hummed melody / vocal sample into a quantized MIDI Pattern via pitch-core
    PitchToMidi {
        project_id: String,
        sample_id: String,
        #[arg(long, default_value = "hum_melody")]
        pattern: String,
        #[arg(long, default_value_t = 0.0)]
        bpm: f64,
        #[arg(long, default_value_t = 4)]
        subdiv: u8,
        #[arg(long)]
        microtiming: bool,
        #[arg(long)]
        json: bool,
    },
    /// Bounce selected tracks into a new SampleAsset (+ optional playable chromatic Sampler track)
    Bounce {
        project_id: String,
        target_sample_id: String,
        /// Comma-separated source track IDs (omit to bounce master mix)
        #[arg(long)]
        tracks: Option<String>,
        #[arg(long, default_value_t = 0.0)]
        start_beat: f64,
        #[arg(long, default_value_t = 4.0)]
        end_beat: f64,
        #[arg(long)]
        sampler_track: Option<String>,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand, Debug)]
pub(crate) enum CraftCmd {
    /// Render a VideoTimeline JSON file into the local library (and optionally export MP4)
    Video {
        /// Path to a VideoTimeline JSON file (top-level timeline or `{"timeline": ...}`)
        timeline: PathBuf,
        /// Optional path to copy the rendered MP4 once finished
        #[arg(long)]
        export: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Render an SvgRenderRequest JSON file into the local library (and optionally export)
    Svg {
        /// Path to an SvgRenderRequest JSON file
        spec: PathBuf,
        /// Optional path to copy the rendered WebM/MP4 once finished
        #[arg(long)]
        export: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand, Debug)]
pub(crate) enum JobsCmd {
    Ls {
        #[arg(long, default_value_t = 20)]
        limit: usize,
        #[arg(long)]
        json: bool,
    },
    Get {
        job_id: String,
        #[arg(long)]
        json: bool,
    },
    /// Wait until one or more jobs reach terminal status (`done` or `failed`)
    Wait {
        /// One or more job IDs (bare ULID or `library:<id>`)
        #[arg(required = true)]
        job_ids: Vec<String>,
        /// Poll interval in milliseconds
        #[arg(long, default_value_t = 1500)]
        interval_ms: u64,
        /// Maximum seconds to wait before timing out
        #[arg(long, default_value_t = 1800)]
        timeout_s: u64,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand, Debug)]
pub(crate) enum TokenCmd {
    /// Create a token (prints plaintext once)
    Create {
        #[arg(long, default_value = "default")]
        label: String,
        /// admin | write | read
        #[arg(long, default_value = "write")]
        scope: String,
        #[arg(long)]
        json: bool,
    },
    /// List minted tokens (hashes never shown)
    Ls {
        #[arg(long)]
        json: bool,
    },
    /// Revoke by id
    Revoke { id: String },
}

#[derive(Subcommand, Debug)]
pub(crate) enum LibraryCmd {
    /// Print library root path
    Path,
    /// Import a local media file (MP3, WAV, PNG, JPEG, WebP, MP4) into the library
    Import {
        /// Local file path to import
        path: PathBuf,
        #[arg(long)]
        note: Option<String>,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand, Debug)]
pub(crate) enum BlenderCmd {
    /// Probe Blender availability, version, and built-in presets
    Status {
        #[arg(long)]
        json: bool,
    },
    /// Render a declarative 3D / procedural preset directly into the local library
    Render(Box<BlenderRenderArgs>),
}

#[derive(Subcommand, Debug)]
pub(crate) enum SvgCmd {
    /// Probe headless Chromium availability and built-in SVG motion presets
    Status {
        #[arg(long)]
        json: bool,
    },
    /// Render an animated SVG or built-in preset to MP4 or transparent alpha WebM ($0)
    Render(Box<SvgRenderArgs>),
}

#[derive(clap::Args, Debug)]
pub(crate) struct SvgRenderArgs {
    /// Preset: custom (default), lower_third, rubber_stamp, terminal_type, kinetic_lyrics
    #[arg(long, default_value = "custom")]
    pub(crate) preset: String,
    /// Path to an .svg file (preset=custom)
    #[arg(long)]
    pub(crate) svg_file: Option<PathBuf>,
    /// Existing library:{job_id} SVG asset (e.g. from Nano Banana 3 --svg)
    #[arg(long)]
    pub(crate) source: Option<String>,
    /// Optional CSS file to inject (@keyframes, glows)
    #[arg(long)]
    pub(crate) css_file: Option<PathBuf>,
    /// Optional JS file defining window.__setTime(t, dur)
    #[arg(long)]
    pub(crate) script_file: Option<PathBuf>,
    /// Primary title text (lower_third, rubber_stamp, terminal_type)
    #[arg(long)]
    pub(crate) title: Option<String>,
    /// Secondary subtitle text
    #[arg(long)]
    pub(crate) subtitle: Option<String>,
    /// Repeatable lines for terminal_type
    #[arg(long = "line")]
    pub(crate) lines: Vec<String>,
    /// Path to JSON array of {text, start_s, end_s} cues (kinetic_lyrics)
    #[arg(long)]
    pub(crate) cues_file: Option<PathBuf>,
    /// Visual theme: noir (default), vhs, cyber_hud, bureau
    #[arg(long)]
    pub(crate) theme: Option<String>,
    /// Optional #RRGGBB accent color
    #[arg(long)]
    pub(crate) accent: Option<String>,
    /// Optional #RRGGBB background color (ignored when --transparent)
    #[arg(long)]
    pub(crate) bg: Option<String>,
    /// Optional progress bar target % (0..100) for terminal_type
    #[arg(long)]
    pub(crate) progress_end: Option<u8>,
    /// Duration in seconds (0.25..30.0)
    #[arg(long = "dur", default_value_t = 4.0)]
    pub(crate) dur_s: f64,
    #[arg(long, default_value_t = 24)]
    pub(crate) fps: u32,
    #[arg(long = "ar", default_value = "16:9")]
    pub(crate) aspect_ratio: String,
    #[arg(long)]
    pub(crate) width: Option<u32>,
    #[arg(long)]
    pub(crate) height: Option<u32>,
    /// Render with transparent alpha -> VP9 yuva420p .webm for craft_video image_overlays
    #[arg(long)]
    pub(crate) transparent: bool,
    #[arg(long)]
    pub(crate) note: Option<String>,
    #[arg(long)]
    pub(crate) json: bool,
}

#[derive(clap::Args, Debug)]
pub(crate) struct BlenderRenderArgs {
    /// Preset: parallax_3d | motion_guide | audio_reactive | emblem_3d
    #[arg(long)]
    pub(crate) preset: String,
    /// Source library job ref for parallax_3d or emblem_3d (library:{id})
    #[arg(long)]
    pub(crate) source: Option<String>,
    /// Audio library job ref for audio_reactive (library:{id})
    #[arg(long)]
    pub(crate) audio: Option<String>,
    /// Scene name for motion_guide or audio_reactive
    #[arg(long)]
    pub(crate) scene: Option<String>,
    /// Camera move for parallax_3d or emblem_3d
    #[arg(long)]
    pub(crate) camera_move: Option<String>,
    /// Visual style for motion_guide (shaded|clay|wireframe|silhouette)
    #[arg(long)]
    pub(crate) style: Option<String>,
    /// Material for emblem_3d (brushed_copper|obsidian_glass|chrome|matte_gold)
    #[arg(long)]
    pub(crate) material: Option<String>,
    /// Palette (obsidian_copper|nordic_slate|monochrome|emerald_abyss|solar_ember)
    #[arg(long)]
    pub(crate) palette: Option<String>,
    /// Engine override (eevee|workbench|cycles)
    #[arg(long)]
    pub(crate) engine: Option<String>,
    /// 3D particles for parallax_3d (none|embers|dust|snow)
    #[arg(long)]
    pub(crate) particles: Option<String>,
    /// Aspect ratio (21:9, 16:9, 9:16, 1:1, 4:3, 5:2)
    #[arg(long = "ar")]
    pub(crate) aspect_ratio: Option<String>,
    #[arg(long, default_value_t = 0)]
    pub(crate) width: u32,
    #[arg(long, default_value_t = 0)]
    pub(crate) height: u32,
    #[arg(long, default_value_t = 24)]
    pub(crate) fps: u32,
    #[arg(long = "dur", default_value_t = 6.0)]
    pub(crate) dur_s: f64,
    #[arg(long, default_value_t = 0.0)]
    pub(crate) in_s: f64,
    #[arg(long, default_value_t = 1.0)]
    pub(crate) intensity: f64,
    #[arg(long, default_value_t = 1.0)]
    pub(crate) speed: f64,
    #[arg(long, default_value_t = 7.5)]
    pub(crate) depth_spread: f64,
    #[arg(long, default_value_t = 0.0)]
    pub(crate) dof_fstop: f64,
    #[arg(long, default_value_t = 0.14)]
    pub(crate) extrude_depth: f64,
    #[arg(long, default_value_t = 42)]
    pub(crate) seed: u32,
    #[arg(long, default_value_t = 0)]
    pub(crate) samples: u32,
    /// Optional extra passes (repeatable: --pass depth --pass normal)
    #[arg(long = "pass")]
    pub(crate) export_passes: Vec<String>,
    /// Spawn a grounded 1.75m articulated humanoid mannequin at world origin for motion_guide / H3 Ref2VA
    #[arg(long)]
    pub(crate) subject_proxy: bool,
    /// Beat-synced procedural choreography for motion_guide (stage_sway_sing|groove_step|spin_360|walk_forward|walk_away_ots|dj_deck_groove|club_shuffle|liquid_arms|drop_headnod_deck|vinyl_cue_lean|crowd_hands_up|slow_trance_sway|shoulder_groove_turn)
    #[arg(long)]
    pub(crate) choreo_motion: Option<String>,
    /// Directional key-light azimuth in degrees for motion_guide (-45=camera-left, 45=camera-right)
    #[arg(long, allow_hyphen_values = true)]
    pub(crate) key_light_azimuth_deg: Option<f32>,
    /// Camera focal length in mm for motion_guide (default 35.0)
    #[arg(long)]
    pub(crate) lens_mm: Option<f32>,
    /// Frame subject_proxy inside the middle ~78% vertical band of 16:9 output for 21:9 crop safety
    #[arg(long)]
    pub(crate) safe_zone_21_9: bool,
    #[arg(long)]
    pub(crate) note: Option<String>,
    #[arg(long)]
    pub(crate) json: bool,
}

#[derive(Subcommand, Debug)]
pub(crate) enum VideoForgeCmd {
    /// List confined .safetensors LoRAs in {IMAGINARIUM_HOME}/loras/
    Loras {
        #[arg(long)]
        json: bool,
    },
    /// Inspect an H3 .safetensors LoRA (208-target coverage, rank, alpha, dtype, metadata)
    LoraInspect {
        filename: String,
        #[arg(long)]
        json: bool,
    },
    /// Export a selective H3 LoRA (block/refiner/component preset or range surgery)
    LoraExport {
        #[arg(long)]
        source: String,
        #[arg(long)]
        output: String,
        #[arg(long, default_value_t = 1.0, allow_hyphen_values = true)]
        strength: f64,
        /// Preset: full | late_mlp_refiner | main_blocks_only | motion_peak_34_37 | mid_style_12_32 | attn_only | mlp_only
        #[arg(long)]
        preset: Option<String>,
        #[arg(long)]
        overwrite: bool,
        #[arg(long)]
        json: bool,
    },
    /// Compose multiple H3 LoRAs offline via alpha-normalized rank concatenation
    LoraCompose {
        /// Repeatable FILENAME.safetensors[:STRENGTH[:PRESET]]
        #[arg(long = "input", required = true)]
        inputs: Vec<String>,
        #[arg(long)]
        output: String,
        /// Target dtype: BF16 | F16 | F32
        #[arg(long = "dtype")]
        output_dtype: Option<String>,
        #[arg(long)]
        overwrite: bool,
        #[arg(long)]
        json: bool,
    },
    /// Plan deterministic H3 5+17k frames, (1,4,4,4,4) video latents, 40 Hz audio ticks & sigma schedule
    TimelinePlan {
        #[arg(long = "anchors", default_value_t = 3)]
        anchor_count: usize,
        #[arg(long = "window", default_value_t = 124)]
        window_frames: usize,
        #[arg(long = "context", default_value_t = 22)]
        context_frames: usize,
        #[arg(long)]
        loop_all: bool,
        #[arg(long = "inset", default_value_t = 0, allow_hyphen_values = true)]
        endpoint_inset_frames: i32,
        #[arg(long = "sigma-preset")]
        sigma_preset: Option<String>,
        #[arg(long, default_value_t = 20)]
        steps: usize,
        #[arg(long)]
        json: bool,
    },
    /// Extract 5-mode H3 audio-reactive (1,4,4,4,4) envelope & diagnostic 960x360 PNG chart
    Envelope {
        #[arg(long)]
        audio: String,
        /// onset_bass | onset_full | bass_energy | rms_energy | hybrid
        #[arg(long, default_value = "onset_bass")]
        mode: String,
        #[arg(long, default_value_t = 124)]
        frames: usize,
        #[arg(long = "start-s", default_value_t = 0.0)]
        start_seconds: f64,
        #[arg(long)]
        no_chart: bool,
        #[arg(long)]
        json: bool,
    },
    /// Profile a PNG spatial mask via O(W*H) 2D EDT + export 3-panel preview PNG
    MaskProfile {
        #[arg(long)]
        mask: String,
        /// original | gaussian | interior_gradient | outward_overlap | average_inside
        #[arg(long, default_value = "interior_gradient")]
        mode: String,
        #[arg(long = "transition", default_value_t = 96.0)]
        transition_width: f32,
        #[arg(long = "outer-fade", default_value_t = 24.0)]
        outer_fade: f32,
        /// smoothstep | linear
        #[arg(long, default_value = "smoothstep")]
        curve: String,
        #[arg(long)]
        no_preview: bool,
        #[arg(long)]
        json: bool,
    },
    /// Run 2-stage SQLite-cached Gemini FFLF/Img2Vid auto-prompt batch
    Autoprompt {
        #[arg(long = "anchor", required = true)]
        anchors: Vec<String>,
        #[arg(long)]
        loop_all: bool,
        #[arg(long)]
        preset: Option<String>,
        #[arg(long)]
        guidance: Option<String>,
        #[arg(long = "lora-trigger")]
        lora_trigger: Option<String>,
        #[arg(long = "audio-prompt")]
        audio_prompt: Option<String>,
        #[arg(long)]
        model: Option<String>,
        #[arg(long)]
        force_refresh: bool,
        #[arg(long)]
        json: bool,
    },
    /// List Video-Forge multi-clip chain projects
    List {
        #[arg(long)]
        json: bool,
    },
    /// Show a Video-Forge project and its planned master timeline spans
    Get {
        project_id: String,
        #[arg(long)]
        json: bool,
    },
    /// Create a new Video-Forge multi-clip chain project ([S_i] ⇄ [B_k])
    Create {
        /// Optional JSON VideoForgeCreateRequest spec file
        #[arg(long)]
        spec: Option<PathBuf>,
        #[arg(long)]
        name: Option<String>,
        /// Repeatable anchor media (library:{job_id} or local file imported automatically)
        #[arg(long = "anchor")]
        anchors: Vec<String>,
        /// Repeatable prompt for each source slot (when creating without --spec)
        #[arg(long = "prompt")]
        prompts: Vec<String>,
        /// endpoint_fl2va | continue_from_chain | timeline_guide_clips | latent_mask_seam
        #[arg(long, default_value = "endpoint_fl2va")]
        bridge: String,
        #[arg(long)]
        loop_all: bool,
        #[arg(long)]
        model: Option<String>,
        #[arg(long = "window", default_value_t = 124)]
        window_frames: usize,
        #[arg(long = "bridge-frames", default_value_t = 73)]
        bridge_frames: usize,
        #[arg(long = "lora")]
        loras: Vec<String>,
        #[arg(long = "master-audio")]
        master_audio: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Auto-prompt all source/bridge pairs in a Video-Forge project via Gemini
    ProjectAutoprompt {
        project_id: String,
        #[arg(long)]
        model: Option<String>,
        #[arg(long)]
        force_refresh: bool,
        #[arg(long)]
        json: bool,
    },
    /// Selectively reroll dirty slots or ingest Screening Room verdict/timeline notes without cascading
    Reroll {
        project_id: String,
        /// Repeatable slot ID (e.g. source:1 or bridge:0)
        #[arg(long = "slot")]
        slots: Vec<String>,
        /// Repeatable timestamped note as TIMESTAMP_S:NOTE (e.g. 4.2:fix hand motion)
        #[arg(long = "note")]
        notes: Vec<String>,
        #[arg(long = "review-id")]
        review_id: Option<String>,
        #[arg(long = "ingest-review")]
        ingest_review: bool,
        #[arg(long)]
        json: bool,
    },
    /// Render all dirty source/bridge slots and assemble zero-drift master MP4
    Render {
        project_id: String,
        #[arg(long)]
        no_master: bool,
        #[arg(long)]
        json: bool,
    },
    /// Publish project master cut & segment takes to LAN Screening Room
    PublishReview {
        project_id: String,
        #[arg(long)]
        question: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// List, create, or rollback atomic Video-Forge project checkpoints
    Checkpoint {
        project_id: String,
        #[arg(long)]
        create: Option<String>,
        #[arg(long)]
        rollback: Option<String>,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub(crate) enum CliResponseFormat {
    Url,
    B64,
}

impl From<CliResponseFormat> for ResponseFormat {
    fn from(value: CliResponseFormat) -> Self {
        match value {
            CliResponseFormat::Url => ResponseFormat::Url,
            CliResponseFormat::B64 => ResponseFormat::B64Json,
        }
    }
}

pub(crate) fn init_tracing(level: &str) {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| {
        EnvFilter::new(format!("imaginarium={level},imaginarium_core={level}"))
    });
    // Log to stderr: the `mcp` subcommand owns stdout for the JSON-RPC stream, and
    // any log line on stdout corrupts it. stderr is correct for every subcommand.
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .with_writer(std::io::stderr)
        .try_init();
}

pub(crate) fn load_cfg(cli: &Cli) -> Result<Config> {
    Config::load_with_overrides(cli.config.as_deref(), cli.data_home.as_deref()).map_err(Into::into)
}

pub(crate) fn print_estimate(e: &CostEstimate) {
    let res = e
        .resolution
        .as_deref()
        .map(|r| format!("  res={r}"))
        .unwrap_or_default();
    println!(
        "model={}{}  units={} {}  ≈ ${:.4}  ({})",
        e.model, res, e.units, e.unit, e.estimated_usd, e.note
    );
}

pub(crate) fn parse_optional_model(s: Option<&str>) -> Result<(Option<ModelId>, bool)> {
    match models::parse_model_selector(s)? {
        None => Ok((None, false)),
        Some(m) => Ok((Some(m), true)),
    }
}

pub(crate) fn resolve_cli_media_path(
    raw: &str,
    lib_root: &std::path::Path,
) -> Result<(PathBuf, Option<String>)> {
    if let Some((job_id, idx)) = imaginarium_core::library::parse_library_ref(raw) {
        let p = imaginarium_core::library::resolve_job_asset(lib_root, &job_id, idx)
            .ok_or_else(|| anyhow::anyhow!("library asset not found: {job_id}#{idx}"))?;
        return Ok((p, Some(job_id)));
    }
    let trimmed = raw.trim();
    if imaginarium_core::library::is_safe_asset_id(trimmed) {
        if let Some(p) = imaginarium_core::library::resolve_job_asset(lib_root, trimmed, 0) {
            return Ok((p, Some(trimmed.to_string())));
        }
    }
    let p = PathBuf::from(trimmed);
    if p.is_file() {
        return Ok((p, None));
    }
    bail!("file or library job_id not found: {trimmed}")
}

pub(crate) fn parse_cli_keyframes(
    specs: &[String],
    lib_root: &std::path::Path,
) -> Result<Vec<VideoKeyframe>> {
    let mut out = Vec::with_capacity(specs.len());
    for spec in specs {
        let (ts_raw, img_raw) = spec.split_once('=').ok_or_else(|| {
            anyhow::anyhow!(
                "invalid --keyframe '{spec}': expected TIMESTAMP_S=IMAGE (e.g. 2.5=frame.png)"
            )
        })?;
        let timestamp_s: f64 = ts_raw
            .trim()
            .parse()
            .with_context(|| format!("invalid keyframe timestamp '{ts_raw}' in '{spec}'"))?;
        let img = img_raw.trim();
        if img.is_empty() {
            bail!("empty image path/url in --keyframe '{spec}'");
        }
        out.push(VideoKeyframe {
            image: media_from_local_input(img, lib_root),
            timestamp_s,
        });
    }
    Ok(out)
}

pub(crate) fn print_job_result(
    result: &imaginarium_core::types::JobResult,
    json: bool,
) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string_pretty(result)?);
        return Ok(());
    }
    println!(
        "job_id={} status={} model={}",
        result.job_id,
        result.status.as_str(),
        result.model
    );
    if let Some(rid) = &result.upstream_request_id {
        println!("upstream_request_id={rid}");
    }
    for (i, a) in result.assets.iter().enumerate() {
        println!(
            "  [{i}] kind={:?} local={} upstream={} public={}",
            a.kind,
            a.local_path.as_deref().unwrap_or("-"),
            a.upstream_url.as_deref().unwrap_or("-"),
            a.public_url.as_deref().unwrap_or("-")
        );
    }
    if let Some(err) = &result.error {
        println!("error={err}");
    }
    if let Some(u) = &result.usage {
        if let Some(usd) = u.estimated_usd {
            println!("estimated_usd≈{usd:.4}");
        }
    }
    Ok(())
}
