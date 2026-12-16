//! Imaginarium CLI — `imaginarium`

use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand, ValueEnum};
use imaginarium_core::client::{
    ImageDecomposeRequest, ImageEditRequest, ImageGenerateRequest, ImageUpscaleRequest,
    ResponseFormat, VideoEditRequest, VideoExtendRequest, VideoGenerateRequest, VideoKeyframe,
};
use imaginarium_core::config::Config;
use imaginarium_core::estimate::{self, CostEstimate};
use imaginarium_core::jobs::JobStore;
use imaginarium_core::library::{audio_from_local_input, media_from_local_input, Library};
use imaginarium_core::models::{
    self, parse_optional_image_background, parse_optional_image_quality,
    parse_optional_thinking_level, ImageOutputFormat, ModelId,
};
use imaginarium_core::provider::ProviderRouter;
use imaginarium_core::types::MediaRef;
use imaginarium_core::{DEFAULT_BIND, PRODUCT, VERSION};
use tracing_subscriber::EnvFilter;

#[derive(Parser, Debug)]
#[command(
    name = "imaginarium",
    version = VERSION,
    about = "Imaginarium-RS — local-first xAI Imagine studio gateway (CLI / MCP / API)"
)]
struct Cli {
    /// Path to config.toml (default: XDG / IMAGINARIUM_CONFIG)
    #[arg(long, global = true, env = "IMAGINARIUM_CONFIG")]
    config: Option<PathBuf>,

    /// Override data home (default: XDG / IMAGINARIUM_HOME)
    #[arg(long, global = true, env = "IMAGINARIUM_HOME")]
    data_home: Option<PathBuf>,

    #[arg(long, global = true, default_value = "info")]
    log_level: String,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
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
enum PluginWorkerCmd {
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
enum ReviewCmd {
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
enum ConfigCmd {
    /// Write default config.toml if missing
    Init,
    /// Show resolved config paths and redacted settings
    Show,
    /// Print config file path
    Path,
}

#[derive(Subcommand, Debug)]
enum EstimateCmd {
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
}

#[derive(Subcommand, Debug)]
enum ImageCmd {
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
enum VideoCmd {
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
        /// Optional beat-pinned H3 timeline guide as FRAME_INDEX:UPLOAD_INDEX (repeatable, max 8)
        #[arg(long = "timeline-guide")]
        timeline_guides: Vec<String>,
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
enum AudioCmd {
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
enum VisualCmd {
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
enum VisualIoCmd {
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
enum ForgeCmd {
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
enum ForgeClapCmd {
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
enum ForgeSynthCmd {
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
enum ForgeSampleCmd {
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
enum CraftCmd {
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
enum JobsCmd {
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
enum TokenCmd {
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
enum LibraryCmd {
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
enum BlenderCmd {
    /// Probe Blender availability, version, and built-in presets
    Status {
        #[arg(long)]
        json: bool,
    },
    /// Render a declarative 3D / procedural preset directly into the local library
    Render(Box<BlenderRenderArgs>),
}

#[derive(Subcommand, Debug)]
enum SvgCmd {
    /// Probe headless Chromium availability and built-in SVG motion presets
    Status {
        #[arg(long)]
        json: bool,
    },
    /// Render an animated SVG or built-in preset to MP4 or transparent alpha WebM ($0)
    Render(Box<SvgRenderArgs>),
}

#[derive(clap::Args, Debug)]
struct SvgRenderArgs {
    /// Preset: custom (default), lower_third, rubber_stamp, terminal_type, kinetic_lyrics
    #[arg(long, default_value = "custom")]
    preset: String,
    /// Path to an .svg file (preset=custom)
    #[arg(long)]
    svg_file: Option<PathBuf>,
    /// Existing library:{job_id} SVG asset (e.g. from Nano Banana 3 --svg)
    #[arg(long)]
    source: Option<String>,
    /// Optional CSS file to inject (@keyframes, glows)
    #[arg(long)]
    css_file: Option<PathBuf>,
    /// Optional JS file defining window.__setTime(t, dur)
    #[arg(long)]
    script_file: Option<PathBuf>,
    /// Primary title text (lower_third, rubber_stamp, terminal_type)
    #[arg(long)]
    title: Option<String>,
    /// Secondary subtitle text
    #[arg(long)]
    subtitle: Option<String>,
    /// Repeatable lines for terminal_type
    #[arg(long = "line")]
    lines: Vec<String>,
    /// Path to JSON array of {text, start_s, end_s} cues (kinetic_lyrics)
    #[arg(long)]
    cues_file: Option<PathBuf>,
    /// Visual theme: noir (default), vhs, cyber_hud, bureau
    #[arg(long)]
    theme: Option<String>,
    /// Optional #RRGGBB accent color
    #[arg(long)]
    accent: Option<String>,
    /// Optional #RRGGBB background color (ignored when --transparent)
    #[arg(long)]
    bg: Option<String>,
    /// Optional progress bar target % (0..100) for terminal_type
    #[arg(long)]
    progress_end: Option<u8>,
    /// Duration in seconds (0.25..30.0)
    #[arg(long = "dur", default_value_t = 4.0)]
    dur_s: f64,
    #[arg(long, default_value_t = 24)]
    fps: u32,
    #[arg(long = "ar", default_value = "16:9")]
    aspect_ratio: String,
    #[arg(long)]
    width: Option<u32>,
    #[arg(long)]
    height: Option<u32>,
    /// Render with transparent alpha -> VP9 yuva420p .webm for craft_video image_overlays
    #[arg(long)]
    transparent: bool,
    #[arg(long)]
    note: Option<String>,
    #[arg(long)]
    json: bool,
}

#[derive(clap::Args, Debug)]
struct BlenderRenderArgs {
    /// Preset: parallax_3d | motion_guide | audio_reactive | emblem_3d
    #[arg(long)]
    preset: String,
    /// Source library job ref for parallax_3d or emblem_3d (library:{id})
    #[arg(long)]
    source: Option<String>,
    /// Audio library job ref for audio_reactive (library:{id})
    #[arg(long)]
    audio: Option<String>,
    /// Scene name for motion_guide or audio_reactive
    #[arg(long)]
    scene: Option<String>,
    /// Camera move for parallax_3d or emblem_3d
    #[arg(long)]
    camera_move: Option<String>,
    /// Visual style for motion_guide (shaded|clay|wireframe|silhouette)
    #[arg(long)]
    style: Option<String>,
    /// Material for emblem_3d (brushed_copper|obsidian_glass|chrome|matte_gold)
    #[arg(long)]
    material: Option<String>,
    /// Palette (obsidian_copper|nordic_slate|monochrome|emerald_abyss|solar_ember)
    #[arg(long)]
    palette: Option<String>,
    /// Engine override (eevee|workbench|cycles)
    #[arg(long)]
    engine: Option<String>,
    /// 3D particles for parallax_3d (none|embers|dust|snow)
    #[arg(long)]
    particles: Option<String>,
    /// Aspect ratio (21:9, 16:9, 9:16, 1:1, 4:3, 5:2)
    #[arg(long = "ar")]
    aspect_ratio: Option<String>,
    #[arg(long, default_value_t = 0)]
    width: u32,
    #[arg(long, default_value_t = 0)]
    height: u32,
    #[arg(long, default_value_t = 24)]
    fps: u32,
    #[arg(long = "dur", default_value_t = 6.0)]
    dur_s: f64,
    #[arg(long, default_value_t = 0.0)]
    in_s: f64,
    #[arg(long, default_value_t = 1.0)]
    intensity: f64,
    #[arg(long, default_value_t = 1.0)]
    speed: f64,
    #[arg(long, default_value_t = 7.5)]
    depth_spread: f64,
    #[arg(long, default_value_t = 0.0)]
    dof_fstop: f64,
    #[arg(long, default_value_t = 0.14)]
    extrude_depth: f64,
    #[arg(long, default_value_t = 42)]
    seed: u32,
    #[arg(long, default_value_t = 0)]
    samples: u32,
    /// Optional extra passes (repeatable: --pass depth --pass normal)
    #[arg(long = "pass")]
    export_passes: Vec<String>,
    /// Spawn a grounded 1.75m articulated humanoid mannequin at world origin for motion_guide / H3 Ref2VA
    #[arg(long)]
    subject_proxy: bool,
    /// Beat-synced procedural choreography for motion_guide (stage_sway_sing|groove_step|spin_360|walk_forward|walk_away_ots|dj_deck_groove|club_shuffle|liquid_arms|drop_headnod_deck|vinyl_cue_lean|crowd_hands_up|slow_trance_sway|shoulder_groove_turn)
    #[arg(long)]
    choreo_motion: Option<String>,
    /// Directional key-light azimuth in degrees for motion_guide (-45=camera-left, 45=camera-right)
    #[arg(long, allow_hyphen_values = true)]
    key_light_azimuth_deg: Option<f32>,
    /// Camera focal length in mm for motion_guide (default 35.0)
    #[arg(long)]
    lens_mm: Option<f32>,
    /// Frame subject_proxy inside the middle ~78% vertical band of 16:9 output for 21:9 crop safety
    #[arg(long)]
    safe_zone_21_9: bool,
    #[arg(long)]
    note: Option<String>,
    #[arg(long)]
    json: bool,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum CliResponseFormat {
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

fn init_tracing(level: &str) {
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

fn load_cfg(cli: &Cli) -> Result<Config> {
    if let Some(home) = &cli.data_home {
        std::env::set_var("IMAGINARIUM_HOME", home);
    }
    if let Some(cfg) = &cli.config {
        std::env::set_var("IMAGINARIUM_CONFIG", cfg);
    }
    Config::load().map_err(Into::into)
}

fn print_estimate(e: &CostEstimate) {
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

fn parse_optional_model(s: Option<&str>) -> Result<(Option<ModelId>, bool)> {
    match s {
        None => Ok((None, false)),
        Some(raw) => Ok((Some(ModelId::parse(raw)?), true)),
    }
}

fn resolve_cli_media_path(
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

fn parse_cli_keyframes(specs: &[String], lib_root: &std::path::Path) -> Result<Vec<VideoKeyframe>> {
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

fn print_job_result(result: &imaginarium_core::types::JobResult, json: bool) -> Result<()> {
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

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    init_tracing(&cli.log_level);

    match cli.command {
        Commands::Version => {
            println!("{PRODUCT} v{VERSION}");
            println!("bin=imaginarium  default_bind={DEFAULT_BIND}");
        }
        Commands::Models { license_tier, json } => {
            let tier = match license_tier
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"))
            {
                Some(s) => Some(imaginarium_core::LicenseTier::parse(s)?),
                None => None,
            };
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(
                        &imaginarium_core::client::models_table_json_filtered(tier)
                    )?
                );
            } else {
                println!("{PRODUCT} models\n");
                let list: Vec<&models::ModelInfo> = match tier {
                    Some(t) => models::catalog_for_license_tier(t),
                    None => models::catalog().iter().collect(),
                };
                for m in list {
                    println!(
                        "  {}  [{}/{}/{}]\n    {}\n    ≈ ${:.3} / {}\n",
                        m.id,
                        m.provider,
                        m.kind,
                        m.license_tier,
                        m.notes,
                        m.approx_usd_unit,
                        m.unit
                    );
                }
            }
        }
        Commands::Config(ref cmd) => match cmd {
            ConfigCmd::Init => {
                let path = Config::init_file()?;
                println!("config ready: {}", path.display());
            }
            ConfigCmd::Path => {
                println!("{}", imaginarium_core::paths::config_path()?.display());
            }
            ConfigCmd::Show => {
                let cfg = load_cfg(&cli)?;
                println!("config_path: {}", cfg.config_path.display());
                println!("data_home:   {}", cfg.data_home.display());
                println!("library:     {}", cfg.library_dir().display());
                println!("db:          {}", cfg.db_path().display());
                println!("base_url:    {}", cfg.base_url());
                println!("bind:        {}", cfg.server.bind);
                println!("storage:     {}", cfg.storage.profile);
                println!("auto_download: {}", cfg.storage.auto_download);
                let key_state = match cfg.resolve_api_key() {
                    Ok(k) => format!("set ({} chars)", k.len()),
                    Err(_) => "missing".into(),
                };
                let google_key_state = match cfg.resolve_google_api_key() {
                    Ok(k) => format!("set ({} chars)", k.len()),
                    Err(_) => "missing".into(),
                };
                println!("xai_api_key:    {key_state}");
                println!("google_api_key: {google_key_state}");
                println!("google_base:    {}", cfg.google_base_url());
            }
        },
        Commands::Estimate { kind } => match kind {
            EstimateCmd::Image {
                model,
                n,
                resolution,
            } => {
                let m = ModelId::parse(&model)?;
                print_estimate(&estimate::estimate_image_with_resolution(
                    m,
                    n,
                    resolution.as_deref(),
                ));
            }
            EstimateCmd::Video {
                model,
                duration,
                resolution,
            } => {
                let m = ModelId::parse(&model)?;
                print_estimate(&estimate::estimate_video(
                    m,
                    duration,
                    resolution.as_deref(),
                ));
            }
        },
        Commands::Image(ref cmd) => {
            let cfg = load_cfg(&cli)?;
            let client = ProviderRouter::from_config(cfg.clone());
            let library = Library::new(cfg.library_dir());
            let store = JobStore::open(&cfg.db_path())?;
            match cmd {
                ImageCmd::Gen {
                    prompt,
                    model,
                    n,
                    aspect_ratio,
                    resolution,
                    quality,
                    background,
                    thinking,
                    grounding,
                    continue_job,
                    svg,
                    format,
                    json,
                } => {
                    let model = ModelId::parse(model)?;
                    let quality = parse_optional_image_quality(quality.as_deref())?;
                    let background = parse_optional_image_background(background.as_deref())?;
                    let thinking_level = parse_optional_thinking_level(thinking.as_deref())?;
                    let output_format = if *svg {
                        ImageOutputFormat::Svg
                    } else {
                        ImageOutputFormat::Png
                    };
                    let result = client
                        .image_generate(
                            ImageGenerateRequest {
                                prompt: prompt.clone(),
                                model,
                                n: *n,
                                aspect_ratio: aspect_ratio.clone(),
                                resolution: resolution
                                    .clone()
                                    .or_else(|| Some(cfg.defaults.image_resolution.clone())),
                                quality,
                                response_format: (*format).into(),
                                background,
                                thinking_level,
                                google_search: *grounding,
                                previous_interaction_id: continue_job.clone(),
                                output_format,
                            },
                            &library,
                            Some(&store),
                        )
                        .await
                        .context("image generate failed")?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&result)?);
                    } else {
                        println!("job_id={} status={}", result.job_id, result.status.as_str());
                        for (i, a) in result.assets.iter().enumerate() {
                            println!(
                                "  [{i}] local={} upstream={}",
                                a.local_path.as_deref().unwrap_or("-"),
                                a.upstream_url.as_deref().unwrap_or("-")
                            );
                        }
                        if let Some(u) = &result.usage {
                            if let Some(usd) = u.estimated_usd {
                                println!("estimated_usd≈{usd:.4}");
                            }
                        }
                    }
                }
                ImageCmd::Edit {
                    prompt,
                    images,
                    mask,
                    model,
                    n,
                    aspect_ratio,
                    resolution,
                    quality,
                    background,
                    thinking,
                    grounding,
                    continue_job,
                    svg,
                    format,
                    json,
                } => {
                    let model = ModelId::parse(model)?;
                    let quality = parse_optional_image_quality(quality.as_deref())?;
                    let background = parse_optional_image_background(background.as_deref())?;
                    let thinking_level = parse_optional_thinking_level(thinking.as_deref())?;
                    let output_format = if *svg {
                        ImageOutputFormat::Svg
                    } else {
                        ImageOutputFormat::Png
                    };
                    let refs: Vec<MediaRef> = images
                        .iter()
                        .map(|s| media_from_local_input(s, &cfg.library_dir()))
                        .collect();
                    let mask_ref = mask
                        .as_deref()
                        .map(|s| media_from_local_input(s, &cfg.library_dir()));
                    let result = client
                        .image_edit(
                            ImageEditRequest {
                                prompt: prompt.clone(),
                                model,
                                images: refs,
                                mask: mask_ref,
                                n: *n,
                                aspect_ratio: aspect_ratio.clone(),
                                resolution: resolution.clone(),
                                quality,
                                response_format: (*format).into(),
                                background,
                                thinking_level,
                                google_search: *grounding,
                                previous_interaction_id: continue_job.clone(),
                                output_format,
                            },
                            &library,
                            Some(&store),
                        )
                        .await
                        .context("image edit failed")?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&result)?);
                    } else {
                        println!("job_id={} status={}", result.job_id, result.status.as_str());
                        for (i, a) in result.assets.iter().enumerate() {
                            println!("  [{i}] local={}", a.local_path.as_deref().unwrap_or("-"));
                        }
                    }
                }
                ImageCmd::Decompose {
                    image,
                    prompt,
                    model,
                    resolution,
                    thinking,
                    json,
                } => {
                    let model = ModelId::parse(model)?;
                    let thinking_level = parse_optional_thinking_level(thinking.as_deref())?;
                    let img_ref = media_from_local_input(image, &cfg.library_dir());
                    let result = client
                        .image_decompose(
                            ImageDecomposeRequest {
                                image: img_ref,
                                prompt: prompt.clone(),
                                model,
                                resolution: resolution.clone(),
                                thinking_level,
                            },
                            &library,
                            Some(&store),
                        )
                        .await
                        .context("image decompose failed")?;
                    print_job_result(&result, *json)?;
                }
                ImageCmd::Upscale {
                    image,
                    model,
                    resolution,
                    gcs_uri,
                    json,
                } => {
                    let model = ModelId::parse(model)?;
                    let img_ref = media_from_local_input(image, &cfg.library_dir());
                    let result = client
                        .image_upscale(
                            ImageUpscaleRequest {
                                image: img_ref,
                                model,
                                resolution: resolution.clone(),
                                gcs_uri: gcs_uri.clone(),
                            },
                            &library,
                            Some(&store),
                        )
                        .await
                        .context("image upscale failed")?;
                    print_job_result(&result, *json)?;
                }
            }
        }
        Commands::Video(ref cmd) => {
            let cfg = load_cfg(&cli)?;
            match cmd {
                VideoCmd::Gen {
                    prompt,
                    model,
                    duration,
                    aspect_ratio,
                    resolution,
                    last_frame,
                    keyframes,
                    voices,
                    ref_videos,
                    seed,
                    control_type,
                    control_reference,
                    source_reference,
                    mask_reference,
                    control_scale,
                    timeline_guides,
                    no_wait,
                    json,
                } => {
                    let client = ProviderRouter::from_config(cfg.clone());
                    let library = Library::new(cfg.library_dir());
                    let store = JobStore::open(&cfg.db_path())?;
                    let (model, explicit) = parse_optional_model(model.as_deref())?;
                    let lib_dir = cfg.library_dir();
                    let control = match (control_type.as_deref(), control_reference.as_deref()) {
                        (Some(ct), Some(cr)) => Some(imaginarium_core::ControlConditioning {
                            control_type: imaginarium_core::ControlType::parse(ct)?,
                            control_reference: media_from_local_input(cr, &lib_dir),
                            source_reference: source_reference
                                .as_deref()
                                .map(|s| media_from_local_input(s, &lib_dir)),
                            mask_reference: mask_reference
                                .as_deref()
                                .map(|s| media_from_local_input(s, &lib_dir)),
                            control_context_scale: *control_scale,
                        }),
                        (None, None) => None,
                        _ => anyhow::bail!(
                            "--control-type and --control-ref must be provided together"
                        ),
                    };
                    let reference_audios = voices
                        .iter()
                        .map(|s| audio_from_local_input(s, &lib_dir))
                        .collect::<std::result::Result<Vec<_>, _>>()?;
                    let reference_videos: Vec<MediaRef> = ref_videos
                        .iter()
                        .map(|s| media_from_local_input(s, &lib_dir))
                        .collect();
                    let last_frame = last_frame
                        .as_deref()
                        .map(|s| media_from_local_input(s, &lib_dir));
                    let keyframes = parse_cli_keyframes(keyframes, &lib_dir)?;
                    let parsed_timeline_guides = timeline_guides
                        .iter()
                        .map(|s| imaginarium_core::TimelineGuide::parse_spec(s))
                        .collect::<std::result::Result<Vec<_>, _>>()?;
                    let default_res = if model.map(ModelId::is_minimax_h3).unwrap_or(false) {
                        "768p".into()
                    } else {
                        cfg.defaults.video_resolution.clone()
                    };
                    let result = client
                        .video_generate(
                            VideoGenerateRequest {
                                prompt: prompt.clone(),
                                model,
                                explicit_model: explicit,
                                image: None,
                                last_frame,
                                keyframes,
                                reference_images: vec![],
                                reference_videos,
                                reference_audios,
                                duration: Some(*duration),
                                aspect_ratio: aspect_ratio.clone().or_else(|| Some("16:9".into())),
                                resolution: resolution.clone().or(Some(default_res)),
                                seed: *seed,
                                enable_transcription: None,
                                control,
                                timeline_guides: parsed_timeline_guides,
                            },
                            &library,
                            Some(&store),
                            !*no_wait,
                        )
                        .await
                        .context("video generate failed")?;
                    print_job_result(&result, *json)?;
                }
                VideoCmd::I2v {
                    image,
                    prompt,
                    model,
                    duration,
                    aspect_ratio,
                    resolution,
                    last_frame,
                    keyframes,
                    references,
                    ref_videos,
                    voices,
                    seed,
                    transcription,
                    no_wait,
                    json,
                } => {
                    let client = ProviderRouter::from_config(cfg.clone());
                    let library = Library::new(cfg.library_dir());
                    let store = JobStore::open(&cfg.db_path())?;
                    let (model, explicit) = parse_optional_model(model.as_deref())?;
                    let lib_dir = cfg.library_dir();
                    let last_frame = last_frame
                        .as_deref()
                        .map(|s| media_from_local_input(s, &lib_dir));
                    let keyframes = parse_cli_keyframes(keyframes, &lib_dir)?;
                    let refs: Vec<MediaRef> = references
                        .iter()
                        .map(|s| media_from_local_input(s, &lib_dir))
                        .collect();
                    let reference_videos: Vec<MediaRef> = ref_videos
                        .iter()
                        .map(|s| media_from_local_input(s, &lib_dir))
                        .collect();
                    let reference_audios = voices
                        .iter()
                        .map(|s| audio_from_local_input(s, &lib_dir))
                        .collect::<std::result::Result<Vec<_>, _>>()?;
                    let result = client
                        .video_generate(
                            VideoGenerateRequest {
                                prompt: prompt.clone(),
                                model,
                                explicit_model: explicit,
                                image: Some(media_from_local_input(image, &lib_dir)),
                                last_frame,
                                keyframes,
                                reference_images: refs,
                                reference_videos,
                                reference_audios,
                                duration: Some(*duration),
                                aspect_ratio: aspect_ratio.clone(),
                                resolution: resolution.clone(),
                                seed: *seed,
                                enable_transcription: *transcription,
                                control: None,
                                timeline_guides: vec![],
                            },
                            &library,
                            Some(&store),
                            !*no_wait,
                        )
                        .await
                        .context("video i2v failed")?;
                    print_job_result(&result, *json)?;
                }
                VideoCmd::Ref {
                    prompt,
                    references,
                    ref_videos,
                    image,
                    last_frame,
                    keyframes,
                    model,
                    duration,
                    aspect_ratio,
                    resolution,
                    voices,
                    seed,
                    no_wait,
                    json,
                } => {
                    let client = ProviderRouter::from_config(cfg.clone());
                    let library = Library::new(cfg.library_dir());
                    let store = JobStore::open(&cfg.db_path())?;
                    let (model, explicit) = parse_optional_model(model.as_deref())?;
                    let lib_dir = cfg.library_dir();
                    let refs: Vec<MediaRef> = references
                        .iter()
                        .map(|s| media_from_local_input(s, &lib_dir))
                        .collect();
                    let reference_videos: Vec<MediaRef> = ref_videos
                        .iter()
                        .map(|s| media_from_local_input(s, &lib_dir))
                        .collect();
                    let image = image
                        .as_deref()
                        .map(|s| media_from_local_input(s, &lib_dir));
                    let last_frame = last_frame
                        .as_deref()
                        .map(|s| media_from_local_input(s, &lib_dir));
                    let keyframes = parse_cli_keyframes(keyframes, &lib_dir)?;
                    let reference_audios = voices
                        .iter()
                        .map(|s| audio_from_local_input(s, &lib_dir))
                        .collect::<std::result::Result<Vec<_>, _>>()?;
                    let default_res = if model.map(ModelId::is_minimax_h3).unwrap_or(false) {
                        "768p".into()
                    } else {
                        cfg.defaults.video_resolution.clone()
                    };
                    let result = client
                        .video_generate(
                            VideoGenerateRequest {
                                prompt: prompt.clone(),
                                model,
                                explicit_model: explicit,
                                image,
                                last_frame,
                                keyframes,
                                reference_images: refs,
                                reference_videos,
                                reference_audios,
                                duration: Some(*duration),
                                aspect_ratio: aspect_ratio.clone().or_else(|| Some("16:9".into())),
                                resolution: resolution.clone().or(Some(default_res)),
                                seed: *seed,
                                enable_transcription: None,
                                control: None,
                                timeline_guides: vec![],
                            },
                            &library,
                            Some(&store),
                            !*no_wait,
                        )
                        .await
                        .context("video ref failed")?;
                    print_job_result(&result, *json)?;
                }
                VideoCmd::Edit {
                    prompt,
                    video,
                    model,
                    control_type,
                    control_reference,
                    mask_reference,
                    control_scale,
                    no_wait,
                    json,
                } => {
                    let client = ProviderRouter::from_config(cfg.clone());
                    let library = Library::new(cfg.library_dir());
                    let store = JobStore::open(&cfg.db_path())?;
                    let (model, _) = parse_optional_model(model.as_deref())?;
                    let lib_dir = cfg.library_dir();
                    let vid_ref = media_from_local_input(video, &lib_dir);
                    let control = match control_type.as_deref() {
                        Some(ct) => Some(imaginarium_core::ControlConditioning {
                            control_type: imaginarium_core::ControlType::parse(ct)?,
                            control_reference: control_reference
                                .as_deref()
                                .map(|s| media_from_local_input(s, &lib_dir))
                                .unwrap_or_else(|| vid_ref.clone()),
                            source_reference: Some(vid_ref.clone()),
                            mask_reference: mask_reference
                                .as_deref()
                                .map(|s| media_from_local_input(s, &lib_dir)),
                            control_context_scale: *control_scale,
                        }),
                        None => None,
                    };
                    let result = client
                        .video_edit(
                            VideoEditRequest {
                                prompt: prompt.clone(),
                                video: vid_ref,
                                model,
                                control,
                            },
                            &library,
                            Some(&store),
                            !*no_wait,
                        )
                        .await
                        .context("video edit failed")?;
                    print_job_result(&result, *json)?;
                }
                VideoCmd::Extend {
                    prompt,
                    video,
                    duration,
                    model,
                    no_wait,
                    json,
                } => {
                    let client = ProviderRouter::from_config(cfg.clone());
                    let library = Library::new(cfg.library_dir());
                    let store = JobStore::open(&cfg.db_path())?;
                    let (model, _) = parse_optional_model(model.as_deref())?;
                    let result = client
                        .video_extend(
                            VideoExtendRequest {
                                prompt: prompt.clone(),
                                video: media_from_local_input(video, &cfg.library_dir()),
                                duration: Some(*duration),
                                model,
                            },
                            &library,
                            Some(&store),
                            !*no_wait,
                        )
                        .await
                        .context("video extend failed")?;
                    print_job_result(&result, *json)?;
                }
                VideoCmd::ExtractFrame {
                    video,
                    position,
                    timestamp_s,
                    note,
                    json,
                } => {
                    let library = Library::new(cfg.library_dir());
                    let store = JobStore::open(&cfg.db_path())?;
                    let (src_path, src_job_id) = resolve_cli_media_path(video, &cfg.library_dir())?;
                    let pos = if let Some(t) = timestamp_s {
                        imaginarium_core::craft_video::FramePosition::Timestamp(*t)
                    } else {
                        match position.trim() {
                            "first" => imaginarium_core::craft_video::FramePosition::First,
                            "last" => imaginarium_core::craft_video::FramePosition::Last,
                            other => bail!(
                                "invalid --position {other:?} (use last, first, or pass --at <seconds>)"
                            ),
                        }
                    };
                    let result = imaginarium_core::craft_video::extract_frame(
                        &library,
                        &store,
                        &src_path,
                        pos,
                        note.as_deref(),
                        src_job_id.as_deref(),
                    )
                    .context("extract frame failed")?;
                    print_job_result(&result, *json)?;
                }
                VideoCmd::Qa {
                    video,
                    reference_video,
                    prompt,
                    sample_frames,
                    min_motion_similarity,
                    min_stability_score,
                    min_physics_score,
                    escalate_vlm,
                    always_run_vlm,
                    json,
                } => {
                    let lib_root = cfg.library_dir();
                    let vid_path =
                        imaginarium_core::resolve_local_or_library_video(video, &lib_root)?;
                    let ref_path = match reference_video.as_deref() {
                        Some(r) if !r.trim().is_empty() => Some(
                            imaginarium_core::resolve_local_or_library_video(r, &lib_root)?,
                        ),
                        _ => None,
                    };
                    let store = JobStore::open(&cfg.db_path())?;
                    let req = imaginarium_core::VideoQaRequest {
                        video: video.clone(),
                        reference_video: reference_video.clone(),
                        prompt: prompt.clone(),
                        sample_frames: *sample_frames,
                        min_motion_similarity: *min_motion_similarity,
                        min_stability_score: *min_stability_score,
                        min_physics_score: *min_physics_score,
                        escalate_vlm: escalate_vlm.clone(),
                        always_run_vlm: *always_run_vlm,
                    };
                    let report = imaginarium_core::run_video_qa(
                        &cfg,
                        &vid_path,
                        ref_path.as_deref(),
                        &req,
                        Some(&store),
                    )
                    .await?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&report)?);
                    } else {
                        println!("{}", report.summary);
                        println!(
                            "  tiers={}  ms={}  dur={:.2}s  glitches={:?}",
                            report.tiers_executed.join("+"),
                            report.inference_ms,
                            report.duration_s,
                            report.glitch_timestamps_s
                        );
                    }
                    if !report.passed {
                        std::process::exit(2);
                    }
                }
                VideoCmd::Status { job_id, json } => {
                    let store = JobStore::open(&cfg.db_path())?;
                    let library = Library::new(cfg.library_dir());
                    let jid = imaginarium_core::types::JobId(job_id.clone());
                    // If we have credentials for the job's provider, poll upstream once; else local only.
                    let router = ProviderRouter::from_config(cfg.clone());
                    let result = match router.video_status_once(&jid, &library, &store).await {
                        Ok(r) => r,
                        Err(imaginarium_core::Error::MissingCredential(_)) => store
                            .get(&jid)?
                            .ok_or_else(|| anyhow::anyhow!("job not found: {job_id}"))?,
                        Err(e) => return Err(e).context("status failed"),
                    };
                    print_job_result(&result, *json)?;
                }
                VideoCmd::Wait { job_id, json } => {
                    let client = ProviderRouter::from_config(cfg.clone());
                    let library = Library::new(cfg.library_dir());
                    let store = JobStore::open(&cfg.db_path())?;
                    let result = client
                        .video_wait(
                            &imaginarium_core::types::JobId(job_id.clone()),
                            &library,
                            &store,
                        )
                        .await
                        .context("wait failed")?;
                    print_job_result(&result, *json)?;
                }
            }
        }
        Commands::Audio(ref cmd) => {
            let cfg = load_cfg(&cli)?;
            match cmd {
                AudioCmd::Analyze {
                    source,
                    min_shot_s,
                    max_shot_s,
                    include_beats,
                    semantic,
                    model,
                    lyrics,
                    lyrics_file,
                    style_context,
                    lipsync_max_shot_s,
                    json,
                } => {
                    let (src_path, _) = resolve_cli_media_path(source, &cfg.library_dir())?;
                    let opts = imaginarium_core::audio_analysis::AudioAnalysisOptions {
                        min_shot_s: *min_shot_s,
                        max_shot_s: *max_shot_s,
                        include_beats: *include_beats,
                    };
                    let loaded_lyrics = match (lyrics, lyrics_file) {
                        (Some(t), _) => Some(t.clone()),
                        (None, Some(p)) => Some(
                            std::fs::read_to_string(p)
                                .with_context(|| format!("read lyrics file {}", p.display()))?,
                        ),
                        (None, None) => None,
                    };
                    let want_semantic = *semantic || loaded_lyrics.is_some() || model.is_some();
                    let sem_opts =
                        want_semantic.then_some(imaginarium_core::SemanticAudioOptions {
                            model: model.clone(),
                            lyrics: loaded_lyrics,
                            style_context: style_context.clone(),
                            lipsync_max_shot_s: *lipsync_max_shot_s,
                        });
                    let store = JobStore::open(&cfg.db_path()).ok();
                    let analysis = imaginarium_core::analyze_audio_hybrid(
                        &cfg,
                        &src_path,
                        &opts,
                        sem_opts.as_ref(),
                        store.as_ref(),
                    )
                    .await
                    .context("audio analysis failed")?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&analysis)?);
                    } else {
                        println!(
                            "duration={:.2}s  bpm={:.1} (conf={:.2})  beats={}  downbeats={}  pauses={}  sections={}  shots={}",
                            analysis.duration_s,
                            analysis.bpm,
                            analysis.bpm_confidence,
                            analysis.beat_count,
                            analysis.downbeats_s.len(),
                            analysis.vocal_pauses.len(),
                            analysis.sections.len(),
                            analysis.suggested_shots.len()
                        );
                        if let Some(sem) = &analysis.semantic {
                            println!(
                                "\nSemantic Musical Director (model={}{}):",
                                sem.model,
                                analysis
                                    .usage
                                    .as_ref()
                                    .and_then(|u| u.estimated_usd)
                                    .map(|u| format!(", est=${u:.4}"))
                                    .unwrap_or_default()
                            );
                            println!(
                                "  Key: {}  |  Genres: {}",
                                sem.musical_profile.key,
                                sem.musical_profile.genre_tags.join(", ")
                            );
                            println!("  Vocal timbre: {}", sem.musical_profile.vocal_timbre);
                            println!("  Arc: {}", sem.musical_profile.overall_arc);
                            println!("\nMusical Sections (snapped to DSP pauses/downbeats):");
                            for s in &sem.sections {
                                println!(
                                    "  {:<13} {:6.2}s..{:6.2}s | voc={:<5} | {:<12} | int={:2}/10 | {:<11} | {}",
                                    s.label,
                                    s.start_s,
                                    s.end_s,
                                    s.has_vocals,
                                    s.vocal_delivery,
                                    s.intensity_0_10,
                                    s.recommended_transition_in,
                                    s.facial_expression_cue
                                );
                            }
                            if !sem.emotional_peaks.is_empty() {
                                println!("\nEmotional Peaks:");
                                for ep in &sem.emotional_peaks {
                                    println!(
                                        "  @{:6.2}s  {} — {}",
                                        ep.t_s, ep.label, ep.description
                                    );
                                }
                            }
                        }
                        if let Some(blocks) = &analysis.lipsync_blocks {
                            println!("\nSafe Lip-Sync & B-Roll Blocks (never split mid-sentence):");
                            for b in blocks {
                                let tag = if b.has_vocals { "SING" } else { "BROL" };
                                println!(
                                    "  #{:02} [{}] {:<12} {:6.2}s..{:6.2}s ({:5.2}s) trans={:<11}({:.2}s) cut={:<16} | {}",
                                    b.index,
                                    tag,
                                    b.section,
                                    b.start_s,
                                    b.end_s,
                                    b.duration_s,
                                    b.recommended_transition_in,
                                    b.recommended_transition_dur_s,
                                    b.cut_safety,
                                    if b.sung_lyrics.is_empty() {
                                        &b.facial_expression_cue
                                    } else {
                                        &b.sung_lyrics
                                    }
                                );
                            }
                        } else {
                            println!("\nSections:");
                            for s in &analysis.sections {
                                println!(
                                    "  [{:02}] {:<8} {:6.2}s..{:6.2}s ({:5.2}s)  energy={:.2} ({})",
                                    s.index,
                                    s.label,
                                    s.start_s,
                                    s.end_s,
                                    s.duration_s,
                                    s.avg_energy,
                                    s.energy_tier
                                );
                            }
                            println!("\nSuggested beat-locked shots:");
                            for sh in &analysis.suggested_shots {
                                println!(
                                    "  #{:02} {:6.2}s..{:6.2}s ({:5.2}s -> gen {:2}s) [{:<6} / {:<6}] keyframes={:?}",
                                    sh.index,
                                    sh.start_s,
                                    sh.end_s,
                                    sh.duration_s,
                                    sh.recommended_gen_duration_s,
                                    sh.section_label,
                                    sh.energy_tier,
                                    sh.recommended_keyframe_timestamps_s
                                );
                            }
                        }
                    }
                }
                AudioCmd::Slice {
                    source,
                    start_s,
                    duration_s,
                    format,
                    note,
                    json,
                } => {
                    let library = Library::new(cfg.library_dir());
                    let store = JobStore::open(&cfg.db_path())?;
                    let (src_path, src_job_id) =
                        resolve_cli_media_path(source, &cfg.library_dir())?;
                    let fmt = imaginarium_core::audio_analysis::AudioSliceFormat::parse(format)?;
                    let req = imaginarium_core::audio_analysis::AudioSliceRequest {
                        start_s: *start_s,
                        duration_s: *duration_s,
                        format: fmt,
                        note: note.clone(),
                        source_job_id: src_job_id,
                    };
                    let result = imaginarium_core::audio_analysis::slice_audio_to_library(
                        &src_path, &req, &library, &store,
                    )
                    .context("audio slice failed")?;
                    print_job_result(&result, *json)?;
                }
                AudioCmd::Speak {
                    text,
                    model,
                    voice,
                    style,
                    lang,
                    format,
                    json,
                } => {
                    let model = ModelId::parse(model)?;
                    let client = ProviderRouter::from_config(cfg.clone());
                    let library = Library::new(cfg.library_dir());
                    let store = JobStore::open(&cfg.db_path())?;
                    let result = client
                        .speech_generate(
                            imaginarium_core::SpeechGenerateRequest {
                                text: text.clone(),
                                model,
                                voice: voice.clone(),
                                style: style.clone(),
                                language: lang.clone(),
                                output_format: format.clone(),
                            },
                            &library,
                            Some(&store),
                        )
                        .await
                        .context("speech synthesis failed")?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&result)?);
                    } else {
                        println!(
                            "job_id={} status={} model={}",
                            result.job_id,
                            result.status.as_str(),
                            result.model
                        );
                        for (i, a) in result.assets.iter().enumerate() {
                            println!("  [{i}] local={}", a.local_path.as_deref().unwrap_or("-"));
                        }
                    }
                }
                AudioCmd::Music {
                    style,
                    lyrics,
                    lyrics_file,
                    model,
                    instrumental,
                    duration_s,
                    bpm,
                    key,
                    time_sig,
                    lang,
                    takes,
                    seed,
                    steps,
                    reference_audio,
                    continue_job,
                    format,
                    json,
                } => {
                    let model = ModelId::parse(model)?;
                    let lyrics_text = if let Some(path) = lyrics_file {
                        Some(
                            std::fs::read_to_string(path)
                                .with_context(|| format!("read lyrics file {}", path.display()))?,
                        )
                    } else {
                        lyrics.clone()
                    };
                    let ref_media = match reference_audio.as_deref() {
                        Some(s) => {
                            let (p, _) = resolve_cli_media_path(s, &cfg.library_dir())?;
                            Some(MediaRef::Path {
                                path: p.display().to_string(),
                            })
                        }
                        None => None,
                    };
                    let client = ProviderRouter::from_config(cfg.clone());
                    let library = Library::new(cfg.library_dir());
                    let store = JobStore::open(&cfg.db_path())?;
                    let result = client
                        .music_generate(
                            imaginarium_core::MusicGenerateRequest {
                                model,
                                style: style.clone(),
                                lyrics: lyrics_text,
                                instrumental: *instrumental,
                                duration_s: *duration_s,
                                bpm: *bpm,
                                key_scale: key.clone(),
                                time_signature: time_sig.clone(),
                                vocal_language: lang.clone(),
                                n: *takes,
                                seed: *seed,
                                steps: *steps,
                                thinking: None,
                                reference_audio: ref_media,
                                continue_job: continue_job.clone(),
                                init_noise_level: None,
                                repaint_start_s: None,
                                repaint_end_s: None,
                                output_format: format.clone(),
                            },
                            &library,
                            Some(&store),
                        )
                        .await
                        .context("open-weight music generation failed")?;
                    print_job_result(&result, *json)?;
                }
                AudioCmd::Sfx {
                    prompt,
                    negative,
                    model,
                    duration_s,
                    steps,
                    cfg_scale,
                    takes,
                    seed,
                    init_audio,
                    init_noise,
                    inpaint_start,
                    inpaint_end,
                    json,
                } => {
                    let model = ModelId::parse(model)?;
                    let init_media = match init_audio.as_deref() {
                        Some(s) => {
                            let (p, _) = resolve_cli_media_path(s, &cfg.library_dir())?;
                            Some(MediaRef::Path {
                                path: p.display().to_string(),
                            })
                        }
                        None => None,
                    };
                    let client = ProviderRouter::from_config(cfg.clone());
                    let library = Library::new(cfg.library_dir());
                    let store = JobStore::open(&cfg.db_path())?;
                    let result = client
                        .sfx_generate(
                            imaginarium_core::SfxGenerateRequest {
                                model,
                                prompt: prompt.clone(),
                                negative_prompt: negative.clone(),
                                duration_s: *duration_s,
                                steps: *steps,
                                cfg_scale: *cfg_scale,
                                n: *takes,
                                seed: *seed,
                                init_audio: init_media,
                                init_noise_level: *init_noise,
                                inpaint_start_s: *inpaint_start,
                                inpaint_end_s: *inpaint_end,
                            },
                            &library,
                            Some(&store),
                        )
                        .await
                        .context("SFX generation failed")?;
                    print_job_result(&result, *json)?;
                }
            }
        }
        Commands::Visual(ref cmd) => {
            let cfg = load_cfg(&cli)?;
            match cmd {
                VisualCmd::Presets { json } => {
                    let presets = imaginarium_core::visual_list_presets();
                    let anatomy = imaginarium_core::visual_list_anatomy_presets();
                    let isf = imaginarium_core::visual_list_isf_shaders();
                    if *json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&serde_json::json!({
                                "presets": presets,
                                "anatomy": anatomy,
                                "isf": isf,
                            }))?
                        );
                    } else {
                        println!("── WGSL Showcase Presets ──");
                        for p in presets {
                            println!(
                                "{:<22} {:<24} ({} params) — {}",
                                p.id,
                                p.name,
                                p.manifest.params.len(),
                                p.description
                            );
                        }
                        println!("\n── Post-Human SynthAnatomy Modes ──");
                        for a in anatomy {
                            println!(
                                "{:<22} {:<28} ({} params) — {}",
                                a.id,
                                a.name,
                                a.manifest.params.len(),
                                a.description
                            );
                        }
                        println!("\n── Built-In MIT ISF v2.0 Shaders ──");
                        for s in isf {
                            println!(
                                "{:<22} {:<24} ({} inputs) — {}",
                                s.id,
                                s.name,
                                s.manifest.params.len(),
                                s.description
                            );
                        }
                    }
                }
                VisualCmd::Isf {
                    source,
                    project,
                    layer,
                    json,
                } => {
                    if let Some(pid) = project {
                        let res = imaginarium_core::visual_load_isf_on_layer(
                            &cfg,
                            pid,
                            layer,
                            source,
                            imaginarium_core::audio_core::Actor::Human,
                        )?;
                        if *json {
                            println!("{}", serde_json::to_string_pretty(&res)?);
                        } else {
                            println!(
                                "LOADED ISF {} -> project={} layer={} ({} inputs)",
                                res.source_ref,
                                res.project_id,
                                res.layer_id,
                                res.manifest.params.len()
                            );
                        }
                    } else {
                        let tr = imaginarium_core::visual_transpile_isf(source)?;
                        if *json {
                            println!("{}", serde_json::to_string_pretty(&tr)?);
                        } else {
                            println!(
                                "TRANSPILED ISF -> {} bytes WGSL ({} inputs, {} persistent passes)",
                                tr.wgsl.len(),
                                tr.manifest.params.len(),
                                tr.persistent_passes
                            );
                        }
                    }
                }
                VisualCmd::New {
                    name,
                    width,
                    height,
                    fps,
                    seed,
                    preset,
                    audio_project,
                    audio_source,
                    json,
                } => {
                    let req = imaginarium_core::VisualCreateProjectRequest {
                        name: name.clone(),
                        width: *width,
                        height: *height,
                        fps: *fps,
                        seed: *seed,
                        preset_id: preset.clone(),
                        audio_project_id: audio_project.clone(),
                        audio_source: audio_source.clone(),
                    };
                    let proj = imaginarium_core::visual_create_project(&cfg, &req)?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&proj)?);
                    } else {
                        println!(
                            "project_id={}  name={:?}  {}x{}@{}fps  layers={}",
                            proj.id,
                            proj.name,
                            proj.resolution.0,
                            proj.resolution.1,
                            proj.target_fps,
                            proj.layers.len()
                        );
                    }
                }
                VisualCmd::Ls { json } => {
                    let list = imaginarium_core::visual_list_projects(&cfg)?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&list)?);
                    } else if list.is_empty() {
                        println!("(no visual-forge projects yet)");
                    } else {
                        for p in list {
                            println!(
                                "{}  {}x{}@{}fps  layers={}  bindings={}  {}",
                                p.id,
                                p.resolution.0,
                                p.resolution.1,
                                p.target_fps,
                                p.layers.len(),
                                p.bindings.len(),
                                p.name
                            );
                        }
                    }
                }
                VisualCmd::State { project_id } => {
                    let proj = imaginarium_core::visual_get_project(&cfg, project_id)?;
                    println!("{}", serde_json::to_string_pretty(&proj)?);
                }
                VisualCmd::EvalWgsl {
                    project_id,
                    file,
                    layer,
                    entry,
                    feedback_taps,
                    json,
                } => {
                    let code = std::fs::read_to_string(file)
                        .with_context(|| format!("read WGSL file {}", file.display()))?;
                    let res = imaginarium_core::visual_eval_wgsl_on_layer(
                        &cfg,
                        project_id,
                        layer,
                        &code,
                        entry,
                        *feedback_taps,
                        imaginarium_core::audio_core::Actor::Human,
                    )?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&res)?);
                    } else if res.compiled {
                        println!(
                            "COMPILED layer={} params={} — {}",
                            res.layer_id,
                            res.manifest.params.len(),
                            res.summary
                        );
                    } else {
                        eprintln!("WGSL ERROR on layer={}: {}", res.layer_id, res.summary);
                        for d in &res.diagnostics {
                            eprintln!("  line {}:{} — {}", d.line, d.col, d.message);
                        }
                        std::process::exit(1);
                    }
                }
                VisualCmd::Capture {
                    project_id,
                    time,
                    width,
                    height,
                    audio_project,
                    audio_source,
                    bpm,
                    json,
                } => {
                    let library = Library::new(cfg.library_dir());
                    let jobs = JobStore::open(&cfg.db_path())?;
                    let req = imaginarium_core::VisualCaptureRequest {
                        time_sec: *time,
                        width: *width,
                        height: *height,
                        audio_project_id: audio_project.clone(),
                        audio_source: audio_source.clone(),
                        bpm: *bpm,
                    };
                    let res = imaginarium_core::visual_capture_frame_to_library(
                        &cfg, project_id, &req, &library, &jobs,
                    )?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&res)?);
                    } else {
                        println!(
                            "{}  ({}x{} on {} {})  luma={:.3}  contrast={:.2}  gpu={:.2}ms  path={}",
                            res.library_ref,
                            res.telemetry.width,
                            res.telemetry.height,
                            res.adapter_name,
                            res.backend,
                            res.telemetry.mean_relative_luminance,
                            res.telemetry.contrast_ratio,
                            res.telemetry.gpu_frame_ms,
                            res.local_path.as_deref().unwrap_or("-")
                        );
                    }
                }
                VisualCmd::Render {
                    project_id,
                    audio_project,
                    audio_source,
                    start_s,
                    duration_s,
                    start_beat,
                    end_beat,
                    width,
                    height,
                    fps,
                    bpm,
                    note,
                    pass,
                    extra_passes,
                    json,
                } => {
                    let library = Library::new(cfg.library_dir());
                    let jobs = JobStore::open(&cfg.db_path())?;
                    let pass_kind = imaginarium_core::visual_engine::RenderPassKind::parse(pass)
                        .ok_or_else(|| {
                            anyhow::anyhow!(
                                "unknown render pass '{pass}' (use beauty, beauty_alpha, edges, depth, or flow)"
                            )
                        })?;
                    let mut parsed_extras = Vec::new();
                    for ep in extra_passes {
                        let k = imaginarium_core::visual_engine::RenderPassKind::parse(ep)
                            .ok_or_else(|| anyhow::anyhow!("unknown extra pass '{ep}'"))?;
                        parsed_extras.push(k);
                    }
                    let req = imaginarium_core::VisualRenderRequest {
                        audio_project_id: audio_project.clone(),
                        audio_source: audio_source.clone(),
                        start_s: *start_s,
                        duration_s: *duration_s,
                        start_beat: *start_beat,
                        end_beat: *end_beat,
                        width: *width,
                        height: *height,
                        fps: *fps,
                        bpm: *bpm,
                        note: note.clone(),
                        pass: pass_kind,
                        extra_passes: parsed_extras,
                        alpha_luma_threshold: None,
                    };
                    let res = imaginarium_core::visual_render_clip_to_library(
                        &cfg, project_id, &req, &library, &jobs,
                    )?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&res)?);
                    } else {
                        println!(
                            "{} [{}] ({}x{} @ {}fps, {} frames, {:.2}s in {:.2}s wall, avg GPU {:.2}ms on {} {})  clamps={}  path={}",
                            res.library_ref,
                            res.pass,
                            res.stats.width,
                            res.stats.height,
                            res.stats.fps,
                            res.stats.frames_rendered,
                            res.stats.duration_s,
                            res.stats.wall_time_s,
                            res.stats.avg_gpu_frame_ms,
                            res.stats.adapter_name,
                            res.stats.backend,
                            res.stats.safety_clamps_triggered,
                            res.local_path.as_deref().unwrap_or("-")
                        );
                        for (pname, exp) in &res.extra_pass_exports {
                            println!(
                                "  + extra pass [{pname}]: {}  path={}",
                                exp.library_ref,
                                exp.local_path.as_deref().unwrap_or("-")
                            );
                        }
                    }
                }
                VisualCmd::Evolve {
                    project_id,
                    generations,
                    population,
                    top_k,
                    seed,
                    no_mount,
                    json,
                } => {
                    let library = Library::new(cfg.library_dir());
                    let jobs = JobStore::open(&cfg.db_path())?;
                    let req = imaginarium_core::visual_engine::VisualEvolveRequest {
                        generations: *generations,
                        population: *population,
                        return_top_k: *top_k,
                        seed: *seed,
                        target_profile: Default::default(),
                        mount_winner: !*no_mount,
                    };
                    let res = imaginarium_core::visual_evolve_look_to_library(
                        &cfg, project_id, &req, &library, &jobs,
                    )?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&res)?);
                    } else {
                        println!(
                            "EVOLVED {} genomes in {:.1}ms on {} (mounted={})",
                            res.total_evaluated,
                            res.elapsed_ms,
                            res.adapter_name,
                            res.mounted_winner
                        );
                        for c in &res.candidates {
                            println!(
                                "  #{} {}  fit={:.3}  luma={:.3}  contrast={:.1}  motion={:.3}  {}",
                                c.rank,
                                c.name,
                                c.fitness,
                                c.metrics.luminance,
                                c.metrics.contrast_ratio,
                                c.metrics.motion_energy,
                                c.preview_library_ref
                            );
                        }
                    }
                }
                VisualCmd::Io { cmd } => match cmd {
                    VisualIoCmd::Status { json } => {
                        let caps = imaginarium_core::visual_io::io_capabilities();
                        if *json {
                            println!("{}", serde_json::to_string_pretty(&caps)?);
                        } else {
                            println!("Visual Forge Pro VJ I/O (platform={}):", caps.platform);
                            for (k, v) in [
                                ("OSC", &caps.osc),
                                ("Art-Net 4", &caps.artnet),
                                ("sACN E1.31", &caps.sacn),
                                ("WLED DDP", &caps.wled_ddp),
                                ("MIDI", &caps.midi),
                                ("LAN TV Stage", &caps.lan_tv_stage),
                                ("OMT", &caps.omt),
                                ("Syphon", &caps.syphon),
                                ("Spout2", &caps.spout2),
                            ] {
                                let mark = if v.available { "READY" } else { "OPTIONAL" };
                                println!("  {:<13} [{:<8}] {} — {}", k, mark, v.license, v.detail);
                            }
                        }
                    }
                    VisualIoCmd::Midi { json } => {
                        let rep = imaginarium_core::visual_io::list_midi_devices();
                        if *json {
                            println!("{}", serde_json::to_string_pretty(&rep)?);
                        } else {
                            println!(
                                "MIDI inputs={} outputs={} (midir={})",
                                rep.inputs.len(),
                                rep.outputs.len(),
                                rep.midir_enabled
                            );
                            for p in &rep.inputs {
                                println!("  IN  [{}] {} ({})", p.index, p.name, p.backend);
                            }
                        }
                    }
                    VisualIoCmd::Osc {
                        target,
                        address,
                        float,
                        text,
                        json,
                    } => {
                        let mut args = Vec::new();
                        if let Some(f) = float {
                            args.push(imaginarium_core::visual_io::OscArgValue::Float(*f));
                        }
                        if let Some(t) = text {
                            args.push(imaginarium_core::visual_io::OscArgValue::Text(t.clone()));
                        }
                        let res = imaginarium_core::visual_io::send_osc_message(
                            &imaginarium_core::visual_io::OscSendRequest {
                                target: target.clone(),
                                address: address.clone(),
                                args,
                            },
                        )?;
                        if *json {
                            println!("{}", serde_json::to_string_pretty(&res)?);
                        } else {
                            println!(
                                "OSC SENT {} -> {} ({} bytes, {} args)",
                                res.address, res.target, res.bytes_sent, res.arg_count
                            );
                        }
                    }
                    VisualIoCmd::Dmx {
                        protocol,
                        target,
                        universe,
                        color,
                        leds,
                        brightness,
                        json,
                    } => {
                        let proto =
                            imaginarium_core::visual_io::LightingProtocol::parse(protocol)
                                .ok_or_else(|| {
                                    anyhow::anyhow!(
                                        "unknown lighting protocol '{protocol}' (use artnet, sacn, or wled_ddp)"
                                    )
                                })?;
                        let res = imaginarium_core::visual_io::send_lighting_frame(
                            &imaginarium_core::visual_io::LightingSendRequest {
                                protocol: proto,
                                target: target.clone(),
                                universe: *universe,
                                channels: Vec::new(),
                                color_hex: Some(color.clone()),
                                led_count: Some(*leds),
                                brightness: *brightness,
                            },
                        )?;
                        if *json {
                            println!("{}", serde_json::to_string_pretty(&res)?);
                        } else {
                            println!(
                                "LIGHTING SENT [{}] -> {} univ={} ({} bytes, {} channels)",
                                res.protocol,
                                res.target,
                                res.universe,
                                res.bytes_sent,
                                res.channels_written
                            );
                        }
                    }
                    VisualIoCmd::SyncLights {
                        project_id,
                        target,
                        protocol,
                        color,
                        brightness,
                        json,
                    } => {
                        let proto = imaginarium_core::visual_io::LightingProtocol::parse(protocol)
                            .ok_or_else(|| {
                                anyhow::anyhow!("unknown lighting protocol '{protocol}'")
                            })?;
                        let res = imaginarium_core::visual_sync_project_lights(
                            &cfg,
                            project_id,
                            proto,
                            target,
                            color.as_deref(),
                            *brightness,
                        )?;
                        if *json {
                            println!("{}", serde_json::to_string_pretty(&res)?);
                        } else {
                            println!(
                                "SYNCED LIGHTS project={} color={} brightness={:.2} ({} packet(s))",
                                res.project_id,
                                res.color_hex,
                                res.brightness,
                                res.packets.len()
                            );
                        }
                    }
                },
            }
        }
        Commands::Forge(ref cmd) => {
            let cfg = load_cfg(&cli)?;
            let store = imaginarium_core::open_forge_store(&cfg)?;
            match cmd {
                ForgeCmd::New {
                    name,
                    bpm,
                    key_hint,
                    seed,
                    json,
                } => {
                    let proj = store.create_project(name, *bpm, key_hint.clone(), *seed)?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&proj)?);
                    } else {
                        println!(
                            "project_id={}  name={:?}  bpm={:.1}  sr={}Hz",
                            proj.id,
                            proj.name,
                            proj.bpm_at(0.0),
                            proj.sample_rate
                        );
                    }
                }
                ForgeCmd::Ls { json } => {
                    let list = store.list_projects()?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&list)?);
                    } else if list.is_empty() {
                        println!("(no audio-forge projects yet)");
                    } else {
                        for p in list {
                            println!(
                                "{}  {:.1} BPM  tracks={}  patterns={}  locks={}  {}",
                                p.id, p.bpm, p.track_count, p.pattern_count, p.lock_count, p.name
                            );
                        }
                    }
                }
                ForgeCmd::State { project_id } => {
                    let proj = store.load_project(project_id)?;
                    println!("{}", serde_json::to_string_pretty(&proj)?);
                }
                ForgeCmd::Cmd {
                    project_id,
                    payload,
                    actor,
                    json,
                } => {
                    let raw = if let Some(path) = payload.strip_prefix('@') {
                        std::fs::read_to_string(path)
                            .with_context(|| format!("read command file {path}"))?
                    } else if std::path::Path::new(payload).is_file() {
                        std::fs::read_to_string(payload)
                            .with_context(|| format!("read command file {payload}"))?
                    } else {
                        payload.clone()
                    };
                    let val: serde_json::Value =
                        serde_json::from_str(&raw).context("parse AudioCommand JSON")?;
                    let commands: Vec<imaginarium_core::audio_core::AudioCommand> =
                        if val.is_array() {
                            serde_json::from_value(val).context("deserialize AudioCommand array")?
                        } else {
                            vec![serde_json::from_value(val).context("deserialize AudioCommand")?]
                        };
                    let act = match actor.trim().to_ascii_lowercase().as_str() {
                        "human" => imaginarium_core::audio_core::Actor::Human,
                        _ => imaginarium_core::audio_core::Actor::Agent,
                    };
                    let (proj, outcomes) = store.apply_commands(project_id, act, commands)?;
                    if *json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&serde_json::json!({
                                "ok": true,
                                "outcomes": outcomes,
                                "project_id": proj.id,
                            }))?
                        );
                    } else {
                        for o in &outcomes {
                            println!(
                                "{}  {}  warnings={}",
                                if o.applied { "APPLIED" } else { "BLOCKED" },
                                o.path,
                                o.warnings.len()
                            );
                        }
                    }
                }
                ForgeCmd::Checkpoint {
                    project_id,
                    label,
                    json,
                } => {
                    let meta = store.create_checkpoint(project_id, label)?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&meta)?);
                    } else {
                        println!(
                            "checkpoint_id={}  label={:?}",
                            meta.checkpoint_id, meta.label
                        );
                    }
                }
                ForgeCmd::Rollback {
                    project_id,
                    checkpoint_id,
                    json,
                } => {
                    let proj = store.rollback_checkpoint(project_id, checkpoint_id)?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&proj)?);
                    } else {
                        println!("rolled back {} to {}", proj.id, checkpoint_id);
                    }
                }
                ForgeCmd::Render {
                    project_id,
                    start_beat,
                    end_beat,
                    stems,
                    analyze,
                    spectrogram,
                    note,
                    export,
                    json,
                } => {
                    let library = Library::new(cfg.library_dir());
                    let jobs = JobStore::open(&cfg.db_path())?;
                    let opts = imaginarium_core::audio_core::RenderOptions {
                        start_beat: *start_beat,
                        end_beat: *end_beat,
                        render_stems: *stems,
                    };
                    let res = imaginarium_core::render_project_to_library_with_analysis(
                        &cfg,
                        project_id,
                        &opts,
                        note.as_deref(),
                        *analyze,
                        *spectrogram,
                        &library,
                        &jobs,
                    )?;
                    if let Some(dst) = export {
                        let src = res
                            .master_local_path
                            .as_deref()
                            .ok_or_else(|| anyhow::anyhow!("rendered master has no local path"))?;
                        if let Some(parent) = dst.parent() {
                            if !parent.as_os_str().is_empty() {
                                std::fs::create_dir_all(parent)?;
                            }
                        }
                        std::fs::copy(src, dst)
                            .with_context(|| format!("export master WAV to {}", dst.display()))?;
                    }
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&res)?);
                    } else {
                        println!(
                            "master={}  dur={:.2}s  sha256={}  stems={}",
                            res.master_library_ref,
                            res.duration_s,
                            &res.sha256[..12],
                            res.stems.len()
                        );
                        if let Some(p) = &res.master_local_path {
                            println!("  wav: {p}");
                        }
                        if let Some(sref) = &res.spectrogram_library_ref {
                            println!("  spectrogram: {sref}");
                        }
                        if let Some(rep) = &res.analysis {
                            println!(
                                "  MIR: {:.1} LUFS · {:.2} dBTP · dom={} · diag={}",
                                rep.master.integrated_lufs,
                                rep.master.true_peak_dbtp,
                                rep.master.dominant_band,
                                rep.diagnostics.len()
                            );
                        }
                    }
                }
                ForgeCmd::Analyze {
                    target,
                    start_beat,
                    end_beat,
                    spectrogram,
                    json,
                } => {
                    let library = Library::new(cfg.library_dir());
                    let jobs = JobStore::open(&cfg.db_path())?;
                    let is_source =
                        target.starts_with("library:") || std::path::Path::new(target).exists();
                    let rep = if is_source {
                        imaginarium_core::analyze_audio_source_to_library(
                            &cfg,
                            target,
                            *spectrogram,
                            &library,
                            &jobs,
                        )?
                    } else {
                        imaginarium_core::analyze_project_to_library(
                            &cfg,
                            target,
                            *start_beat,
                            *end_beat,
                            *spectrogram,
                            &library,
                            &jobs,
                        )?
                    };
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&rep)?);
                    } else {
                        println!(
                            "LUFS={:.1}  LRA={:.1}  TruePeak={:.2} dBTP  Corr={:.2} (low={:.2})  Dom={}  Onsets={}",
                            rep.master.integrated_lufs,
                            rep.master.loudness_range_lu,
                            rep.master.true_peak_dbtp,
                            rep.master.stereo_correlation,
                            rep.master.low_end_correlation,
                            rep.master.dominant_band,
                            rep.master.onset_count
                        );
                        if let Some(sref) = &rep.spectrogram_ref {
                            println!("  spectrogram: {sref}");
                        }
                        for d in &rep.diagnostics {
                            println!("  [{:?}] {}: {}", d.severity, d.code, d.detail);
                        }
                    }
                }
                ForgeCmd::Audition {
                    project_id,
                    track_id,
                    phrase,
                    params,
                    seed,
                    save,
                    spectrogram,
                    json,
                } => {
                    let library = Library::new(cfg.library_dir());
                    let jobs = JobStore::open(&cfg.db_path())?;
                    let parsed_phrase = imaginarium_core::parse_audition_phrase_str(phrase)?;
                    let param_overrides: std::collections::BTreeMap<String, f64> =
                        if let Some(raw) = params {
                            serde_json::from_str(raw)
                                .with_context(|| "parse --params JSON object (param_id -> f64)")?
                        } else {
                            Default::default()
                        };
                    let req = imaginarium_core::audio_analyze::AuditionRequest {
                        phrase: parsed_phrase,
                        param_overrides,
                        seed: *seed,
                        include_wav: *save,
                        include_spectrogram: *spectrogram,
                    };
                    let res = imaginarium_core::audition_track_to_library(
                        &cfg, project_id, track_id, &req, *save, &library, &jobs,
                    )?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&res)?);
                    } else {
                        println!(
                            "audition track={}  elapsed={:.2}ms  LUFS={:.1}  TruePeak={:.2} dBTP  centroid={:.0}Hz  dom={}",
                            res.track_id,
                            res.elapsed_ms,
                            res.analysis.integrated_lufs,
                            res.analysis.true_peak_dbtp,
                            res.analysis.spectral_centroid_hz,
                            res.analysis.dominant_band
                        );
                        if let Some(aref) = &res.audio_library_ref {
                            println!("  audio: {aref}");
                        }
                        if let Some(sref) = &res.spectrogram_library_ref {
                            println!("  spectrogram: {sref}");
                        }
                    }
                }
                ForgeCmd::Events {
                    project_id,
                    all,
                    keep_unread,
                } => {
                    let events = store.read_events(project_id, !*all, !*keep_unread)?;
                    println!("{}", serde_json::to_string_pretty(&events)?);
                }
                ForgeCmd::MidiImport {
                    project_id,
                    midi_file,
                    pattern_id,
                    json,
                } => {
                    let bytes = std::fs::read(midi_file)
                        .with_context(|| format!("read MIDI file {}", midi_file.display()))?;
                    let (pat, detected_bpm) =
                        imaginarium_core::audio_core::import_midi_bytes(&bytes, pattern_id)?;
                    let ev_count = pat.events.len();
                    let mut cmds =
                        vec![imaginarium_core::audio_core::AudioCommand::UpsertPattern {
                            pattern: pat,
                        }];
                    if let Some(bpm) = detected_bpm {
                        cmds.push(imaginarium_core::audio_core::AudioCommand::SetTempo {
                            bpm,
                            at_beat: 0.0,
                        });
                    }
                    let (_, outcomes) = store.apply_commands(
                        project_id,
                        imaginarium_core::audio_core::Actor::Agent,
                        cmds,
                    )?;
                    if *json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&serde_json::json!({
                                "ok": true,
                                "pattern_id": pattern_id,
                                "events": ev_count,
                                "detected_bpm": detected_bpm,
                                "outcomes": outcomes,
                            }))?
                        );
                    } else {
                        println!(
                            "imported {} MIDI notes into pattern '{}' (bpm={:?})",
                            ev_count, pattern_id, detected_bpm
                        );
                    }
                }
                ForgeCmd::MidiExport {
                    project_id,
                    pattern_id,
                    out_file,
                } => {
                    let proj = store.load_project(project_id)?;
                    let pat = proj
                        .patterns
                        .get(pattern_id)
                        .ok_or_else(|| anyhow::anyhow!("pattern not found: {pattern_id}"))?;
                    let bytes = imaginarium_core::audio_core::export_pattern_to_midi_bytes(
                        pat,
                        proj.bpm_at(0.0),
                    )?;
                    std::fs::write(out_file, bytes)
                        .with_context(|| format!("write MIDI file {}", out_file.display()))?;
                    println!(
                        "exported pattern '{}' ({} notes) -> {}",
                        pattern_id,
                        pat.events.len(),
                        out_file.display()
                    );
                }
                ForgeCmd::Sample { cmd: scmd } => match scmd {
                    ForgeSampleCmd::Ingest {
                        project_id,
                        sample_id,
                        source,
                        mic_trim,
                        note,
                        json,
                    } => {
                        let rep = imaginarium_core::ingest_sample_to_project(
                            &cfg,
                            project_id,
                            sample_id,
                            source,
                            note.as_deref(),
                            *mic_trim,
                        )?;
                        if *json {
                            println!("{}", serde_json::to_string_pretty(&rep)?);
                        } else {
                            println!(
                                "ingested '{}' dur={:.2}s root=MIDI {} ({:?} Hz) bpm={:?} transients={} notes={:?}",
                                rep.sample_id,
                                rep.duration_s,
                                rep.recommended_root_midi,
                                rep.detected_pitch_hz,
                                rep.estimated_bpm,
                                rep.transient_count,
                                rep.detected_notes
                            );
                        }
                    }
                    ForgeSampleCmd::Inspect {
                        project_id,
                        sample_id,
                        json,
                    } => {
                        let rep = imaginarium_core::inspect_sample_in_project(
                            &cfg, project_id, sample_id,
                        )?;
                        if *json {
                            println!("{}", serde_json::to_string_pretty(&rep)?);
                        } else {
                            println!(
                                "sample '{}' dur={:.2}s peak={:.1}dBFS LUFS={:.1} root={} pitch={:?}Hz bpm={:?} slices={}",
                                rep.sample_id,
                                rep.duration_s,
                                rep.peak_dbfs,
                                rep.integrated_lufs,
                                rep.recommended_root_midi,
                                rep.detected_pitch_hz,
                                rep.estimated_bpm,
                                rep.transient_count
                            );
                        }
                    }
                    ForgeSampleCmd::Recipe {
                        project_id,
                        sample_id,
                        payload,
                        replace,
                        json,
                    } => {
                        let raw_json = if let Some(path) = payload.strip_prefix('@') {
                            std::fs::read_to_string(path)
                                .with_context(|| format!("read recipe file {path}"))?
                        } else if std::path::Path::new(payload).exists() {
                            std::fs::read_to_string(payload)
                                .with_context(|| format!("read recipe file {payload}"))?
                        } else {
                            payload.clone()
                        };
                        let trimmed = raw_json.trim();
                        let ops: Vec<imaginarium_core::audio_sample_forge::SampleOp> =
                            if trimmed.starts_with('[') {
                                serde_json::from_str(trimmed)
                                    .with_context(|| "parse SampleOp JSON array")?
                            } else {
                                vec![serde_json::from_str(trimmed)
                                    .with_context(|| "parse SampleOp JSON object")?]
                            };
                        let rep = imaginarium_core::apply_sample_recipe_in_project(
                            &cfg, project_id, sample_id, ops, *replace,
                        )?;
                        if *json {
                            println!("{}", serde_json::to_string_pretty(&rep)?);
                        } else {
                            println!(
                                "cooked '{}' dur={:.2}s peak={:.1}dBFS root={} loop={:?}",
                                rep.sample_id,
                                rep.duration_s,
                                rep.peak_dbfs,
                                rep.recommended_root_midi,
                                rep.loop_points
                            );
                        }
                    }
                    ForgeSampleCmd::Slice {
                        project_id,
                        sample_id,
                        sensitivity,
                        min_ms,
                        choke_group,
                        target_bpm,
                        kit_track,
                        json,
                    } => {
                        let res = imaginarium_core::auto_slice_sample_in_project(
                            &cfg,
                            project_id,
                            sample_id,
                            *sensitivity,
                            *min_ms,
                            *choke_group,
                            *target_bpm,
                            kit_track.as_deref(),
                        )?;
                        if *json {
                            println!("{}", serde_json::to_string_pretty(&res)?);
                        } else {
                            println!(
                                "sliced '{}' -> {} slices (warped_bpm={:?}, kit_track={:?})",
                                res.sample_id, res.slice_count, res.warped_to_bpm, res.kit_track_id
                            );
                        }
                    }
                    ForgeSampleCmd::PitchToMidi {
                        project_id,
                        sample_id,
                        pattern,
                        bpm,
                        subdiv,
                        microtiming,
                        json,
                    } => {
                        let opts = imaginarium_core::audio_sample_forge::HumToMidiOptions {
                            bpm: *bpm,
                            quantize_subdivision: *subdiv,
                            preserve_microtiming: *microtiming,
                            ..Default::default()
                        };
                        let res = imaginarium_core::pitch_to_midi_in_project(
                            &cfg, project_id, sample_id, pattern, &opts,
                        )?;
                        if *json {
                            println!("{}", serde_json::to_string_pretty(&res)?);
                        } else {
                            println!(
                                "pitch-to-MIDI '{}' -> pattern '{}' ({} notes: {:?})",
                                sample_id,
                                res.pattern.id,
                                res.pattern.events.len(),
                                res.note_names
                            );
                        }
                    }
                    ForgeSampleCmd::Bounce {
                        project_id,
                        target_sample_id,
                        tracks,
                        start_beat,
                        end_beat,
                        sampler_track,
                        json,
                    } => {
                        let source_tracks: Vec<String> = tracks
                            .as_deref()
                            .map(|s| {
                                s.split(',')
                                    .map(str::trim)
                                    .filter(|x| !x.is_empty())
                                    .map(str::to_string)
                                    .collect()
                            })
                            .unwrap_or_default();
                        let res = imaginarium_core::bounce_tracks_to_sample_in_project(
                            &cfg,
                            project_id,
                            target_sample_id,
                            source_tracks,
                            *start_beat,
                            *end_beat,
                            sampler_track.as_deref(),
                        )?;
                        if *json {
                            println!("{}", serde_json::to_string_pretty(&res)?);
                        } else {
                            println!(
                                "bounced '{}' dur={:.2}s root=MIDI {} sampler_track={:?}",
                                res.sample_id,
                                res.inspect.duration_s,
                                res.inspect.recommended_root_midi,
                                res.sampler_track_id
                            );
                        }
                    }
                },
                ForgeCmd::Synth { cmd: scmd } => match scmd {
                    ForgeSynthCmd::Models { json } => {
                        let models = imaginarium_core::audio_synths::list_synth_models();
                        if *json {
                            println!("{}", serde_json::to_string_pretty(&models)?);
                        } else {
                            for m in models {
                                println!(
                                    "{:<12} {:<28} poly={:<2} presets={:<2} {}",
                                    m.model_id,
                                    m.display_name,
                                    m.max_polyphony,
                                    m.preset_count,
                                    m.description
                                );
                            }
                        }
                    }
                    ForgeSynthCmd::Manifest { model_id } => {
                        let m = imaginarium_core::audio_synths::inspect_synth_manifest(model_id)
                            .ok_or_else(|| anyhow::anyhow!("unknown synth model '{model_id}'"))?;
                        println!("{}", serde_json::to_string_pretty(&m)?);
                    }
                    ForgeSynthCmd::Presets { model_id, json } => {
                        if model_id.eq_ignore_ascii_case("macro24") {
                            let engines = imaginarium_core::audio_synths::MACRO_ENGINE_NAMES;
                            if *json {
                                println!("{}", serde_json::to_string_pretty(&engines)?);
                            } else {
                                for (i, e) in engines.iter().enumerate() {
                                    println!("{i:02}  {e}");
                                }
                            }
                        } else if model_id.eq_ignore_ascii_case("fm_6op") {
                            let presets = imaginarium_core::audio_synths::FM6OP_PRESET_NAMES;
                            if *json {
                                println!("{}", serde_json::to_string_pretty(&presets)?);
                            } else {
                                for (i, p) in presets.iter().enumerate() {
                                    println!("{i:02}  {p}");
                                }
                            }
                        } else if model_id.eq_ignore_ascii_case("hyper_matrix") {
                            let presets = imaginarium_core::audio_synths::HYPER_MATRIX_PRESETS;
                            if *json {
                                println!("{}", serde_json::to_string_pretty(&presets)?);
                            } else {
                                for (i, p) in presets.iter().enumerate() {
                                    println!("{i:02}  {p}");
                                }
                            }
                        } else if model_id.eq_ignore_ascii_case("chimera_splice") {
                            let presets = imaginarium_core::audio_synths::CHIMERA_PRESETS;
                            if *json {
                                println!("{}", serde_json::to_string_pretty(&presets)?);
                            } else {
                                for (i, p) in presets.iter().enumerate() {
                                    println!("{i:02}  {p}");
                                }
                            }
                        } else {
                            let presets = imaginarium_core::audio_synths::list_forge37_presets();
                            if *json {
                                println!("{}", serde_json::to_string_pretty(&presets)?);
                            } else {
                                for p in presets {
                                    println!("{:<22} [{:<5}]  {}", p.id, p.category, p.description);
                                }
                            }
                        }
                    }
                    ForgeSynthCmd::Morph {
                        project_id,
                        track_id,
                        preset_a,
                        preset_b,
                        alpha,
                        json,
                    } => {
                        let morphed = imaginarium_core::morph_forge37_into_track(
                            &cfg, project_id, track_id, preset_a, preset_b, *alpha,
                        )?;
                        if *json {
                            println!("{}", serde_json::to_string_pretty(&morphed)?);
                        } else {
                            println!(
                                "morphed '{preset_a}' -> '{preset_b}' ({:.0}%) onto track '{track_id}' (cutoff={:.0}Hz res={:.2} drive={:.2})",
                                alpha * 100.0,
                                morphed.cutoff_hz,
                                morphed.resonance,
                                morphed.multidrive
                            );
                        }
                    }
                    ForgeSynthCmd::EvalDsp {
                        project_id,
                        track_id,
                        script,
                        audition,
                        json,
                    } => {
                        let library = Library::new(cfg.library_dir());
                        let jobs = JobStore::open(&cfg.db_path())?;
                        let res = imaginarium_core::eval_live_dsp_on_track(
                            &cfg,
                            project_id,
                            track_id,
                            script,
                            Default::default(),
                            *audition,
                            &library,
                            &jobs,
                        )?;
                        if *json {
                            println!("{}", serde_json::to_string_pretty(&res)?);
                        } else {
                            println!(
                                "live_dsp track='{}' ast_nodes={} params={}",
                                res.track_id,
                                res.ast_nodes,
                                res.manifest.controls.len()
                            );
                            if let Some(a) = &res.audition {
                                println!(
                                    "  audition: {:.2}ms · {:.1} LUFS · centroid={:.0}Hz",
                                    a.elapsed_ms,
                                    a.analysis.integrated_lufs,
                                    a.analysis.spectral_centroid_hz
                                );
                            }
                        }
                    }
                },
                ForgeCmd::Clap { cmd: ccmd } => match ccmd {
                    ForgeClapCmd::Scan { dirs, json } => {
                        let report = imaginarium_core::clap_scan_plugins(dirs);
                        if *json {
                            println!("{}", serde_json::to_string_pretty(&report)?);
                        } else {
                            println!(
                                "scanned {} dirs -> {} CLAP plugins ({} errors)",
                                report.searched_dirs.len(),
                                report.plugins.len(),
                                report.errors.len()
                            );
                            for p in &report.plugins {
                                println!("  {:<36} {:<24} {}", p.plugin_id, p.name, p.path);
                            }
                        }
                    }
                    ForgeClapCmd::Inspect {
                        plugin_path,
                        plugin_id,
                    } => {
                        let info =
                            imaginarium_core::clap_inspect_plugin_params(plugin_path, plugin_id)?;
                        println!("{}", serde_json::to_string_pretty(&info)?);
                    }
                },
                ForgeCmd::Evolve {
                    generations,
                    population,
                    top_k,
                    centroid_min,
                    centroid_max,
                    harmonicity_min,
                    attack,
                    stereo_width,
                    shimmer_hz,
                    project_id,
                    mount_track_id,
                    json,
                } => {
                    let attack_sharpness = match attack.trim().to_ascii_lowercase().as_str() {
                        "percussive" => imaginarium_core::audio_synths::AttackProfile::Percussive,
                        "bowed" => imaginarium_core::audio_synths::AttackProfile::Bowed,
                        "pad" => imaginarium_core::audio_synths::AttackProfile::Pad,
                        _ => imaginarium_core::audio_synths::AttackProfile::Plucked,
                    };
                    let req = imaginarium_core::audio_synths::EvolveRequest {
                        generations: *generations,
                        population: *population,
                        return_top_k: *top_k,
                        target_profile: imaginarium_core::audio_synths::EvolveTarget {
                            spectral_centroid_hz: (*centroid_min, *centroid_max),
                            harmonicity_min: *harmonicity_min,
                            attack_sharpness,
                            stereo_width: *stereo_width,
                            shimmer_hz: *shimmer_hz,
                        },
                        ..Default::default()
                    };
                    let library = Library::new(cfg.library_dir());
                    let jobs = JobStore::open(&cfg.db_path())?;
                    let res = imaginarium_core::evolve_instrument_to_library(
                        &cfg,
                        &req,
                        project_id.as_deref(),
                        mount_track_id.as_deref(),
                        &library,
                        &jobs,
                    )?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&res)?);
                    } else {
                        println!(
                            "evolved {} candidates across {} gens ({} evals in {:.1} ms):",
                            res.candidates.len(),
                            res.generations,
                            res.total_evaluated,
                            res.elapsed_ms
                        );
                        for c in &res.candidates {
                            println!(
                                "  #{} {} fit={:.3} centroid={:.0}Hz harm={:.2} width={:.2} wav={}",
                                c.rank,
                                c.name,
                                c.fitness,
                                c.metrics.spectral_centroid_hz,
                                c.metrics.harmonicity,
                                c.metrics.stereo_width,
                                c.audio_library_ref
                            );
                        }
                    }
                }
                ForgeCmd::Chimera {
                    name,
                    transient_from,
                    pitch_from,
                    body_from,
                    overtones_from,
                    mutation_rate,
                    project_id,
                    mount_track_id,
                    json,
                } => {
                    let req = imaginarium_core::ForgeChimeraBreedRequest {
                        name: name.clone(),
                        transient_from: transient_from.clone(),
                        pitch_from: pitch_from.clone(),
                        body_from: body_from.clone(),
                        overtones_from: overtones_from.clone(),
                        mutation_rate: *mutation_rate,
                        seed: 0x4348_494D_0009,
                    };
                    let library = Library::new(cfg.library_dir());
                    let jobs = JobStore::open(&cfg.db_path())?;
                    let res = imaginarium_core::chimera_breed_to_library(
                        &cfg,
                        &req,
                        project_id.as_deref(),
                        mount_track_id.as_deref(),
                        &library,
                        &jobs,
                    )?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&res)?);
                    } else {
                        println!(
                            "chimera '{}' bred in {:.1} ms (attack={:.1}ms, rough={:.2}) wav={} donors={:?}",
                            res.name,
                            res.elapsed_ms,
                            res.attack_ms,
                            res.phase_roughness,
                            res.audio_library_ref,
                            res.donor_labels
                        );
                    }
                }
                ForgeCmd::Compare {
                    seed,
                    reference,
                    project_id,
                    model,
                    audio_weight,
                    notes,
                    no_log,
                    json,
                } => {
                    let req = imaginarium_core::ForgeCompareReferenceRequest {
                        seed_source: seed.clone(),
                        reference_source: reference.clone(),
                        metadata: imaginarium_core::audio_analyze::CalibrationMetadata {
                            seed_project_id: project_id.clone(),
                            seed_label: None,
                            reference_label: None,
                            target_model: model.clone(),
                            audio_weight: *audio_weight,
                            style_prompt: None,
                            notes: notes.clone(),
                        },
                        log_datapoint: !*no_log,
                    };
                    let library = Library::new(cfg.library_dir());
                    let jobs = JobStore::open(&cfg.db_path())?;
                    let rep = imaginarium_core::compare_audio_reference_and_log(
                        &cfg, &req, &library, &jobs,
                    )?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&rep)?);
                    } else {
                        println!(
                            "Compare (model={}): LUFS {:+.2} dB | LRA {:+.1} LU | Width {:+.3} | Centroid {:+.0} Hz",
                            rep.metadata.target_model.as_deref().unwrap_or("n/a"),
                            rep.deltas.lufs_delta_db,
                            rep.deltas.lra_delta_lu,
                            rep.deltas.width_delta,
                            rep.deltas.centroid_delta_hz
                        );
                        println!(
                            "  Recommended eq3: low={:+.1} dB, mid={:+.1} dB, high={:+.1} dB | air_exciter={:.2} (room={:.0} dB)",
                            rep.recommended.eq3_low_db,
                            rep.recommended.eq3_mid_db,
                            rep.recommended.eq3_high_db,
                            rep.recommended.air_exciter_amount,
                            rep.recommended.room_air_db
                        );
                        for t in &rep.recommended.takeaways {
                            println!("  • {t}");
                        }
                    }
                }
            }
        }
        Commands::Craft(ref cmd) => {
            let cfg = load_cfg(&cli)?;
            let library = Library::new(cfg.library_dir());
            let store = JobStore::open(&cfg.db_path())?;
            match cmd {
                CraftCmd::Video {
                    timeline,
                    export,
                    json,
                } => {
                    let raw = std::fs::read_to_string(timeline).with_context(|| {
                        format!("read video timeline JSON {}", timeline.display())
                    })?;
                    let val: serde_json::Value =
                        serde_json::from_str(&raw).context("parse video timeline JSON")?;
                    let tl_val = val.get("timeline").cloned().unwrap_or(val);
                    let tl: imaginarium_core::craft_video::VideoTimeline =
                        serde_json::from_value(tl_val).context("deserialize VideoTimeline JSON")?;
                    let lib_root = cfg.library_dir();
                    let result = tokio::task::spawn_blocking(move || {
                        imaginarium_core::craft_video::render_timeline(
                            &library, &store, &lib_root, &tl, None,
                        )
                    })
                    .await
                    .context("craft video task panicked")??;
                    if let Some(dst) = export {
                        let src = result
                            .assets
                            .first()
                            .and_then(|a| a.local_path.as_deref())
                            .ok_or_else(|| anyhow::anyhow!("rendered job has no local_path"))?;
                        if let Some(parent) = dst.parent() {
                            if !parent.as_os_str().is_empty() {
                                std::fs::create_dir_all(parent)?;
                            }
                        }
                        std::fs::copy(src, dst).with_context(|| {
                            format!("export rendered video to {}", dst.display())
                        })?;
                    }
                    print_job_result(&result, *json)?;
                }
                CraftCmd::Svg { spec, export, json } => {
                    let raw = std::fs::read_to_string(spec)
                        .with_context(|| format!("read SVG spec JSON {}", spec.display()))?;
                    let req: imaginarium_core::SvgRenderRequest =
                        serde_json::from_str(&raw).context("deserialize SvgRenderRequest JSON")?;
                    let result =
                        imaginarium_core::render_svg_to_library(&cfg, req, &library, &store)
                            .await?;
                    if let Some(dst) = export {
                        let src = result
                            .assets
                            .first()
                            .and_then(|a| a.local_path.as_deref())
                            .ok_or_else(|| anyhow::anyhow!("rendered SVG job has no local_path"))?;
                        if let Some(parent) = dst.parent() {
                            if !parent.as_os_str().is_empty() {
                                std::fs::create_dir_all(parent)?;
                            }
                        }
                        std::fs::copy(src, dst).with_context(|| {
                            format!("export rendered SVG asset to {}", dst.display())
                        })?;
                    }
                    print_job_result(&result, *json)?;
                }
            }
        }
        Commands::Jobs(ref cmd) => {
            let cfg = load_cfg(&cli)?;
            let store = JobStore::open(&cfg.db_path())?;
            match cmd {
                JobsCmd::Ls { limit, json } => {
                    let items = store.list_recent(*limit)?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&items)?);
                    } else if items.is_empty() {
                        println!("(no jobs yet)");
                    } else {
                        for it in items {
                            println!(
                                "{}  {}  {}  {}  {}",
                                it.job_id, it.status, it.mode, it.model, it.created_at
                            );
                        }
                    }
                }
                JobsCmd::Get { job_id, json: _ } => {
                    match store.get(&imaginarium_core::types::JobId(job_id.clone()))? {
                        Some(j) => {
                            println!("{}", serde_json::to_string_pretty(&j)?);
                        }
                        None => bail!("job not found: {job_id}"),
                    }
                }
                JobsCmd::Wait {
                    job_ids,
                    interval_ms,
                    timeout_s,
                    json,
                } => {
                    let clean_ids: Vec<String> = job_ids
                        .iter()
                        .map(|s| {
                            s.trim()
                                .strip_prefix("library:")
                                .unwrap_or(s.trim())
                                .to_string()
                        })
                        .collect();
                    let start = std::time::Instant::now();
                    let deadline = std::time::Duration::from_secs((*timeout_s).max(1));
                    let interval = std::time::Duration::from_millis((*interval_ms).max(200));
                    let mut final_jobs: Vec<imaginarium_core::JobResult> = Vec::new();
                    loop {
                        final_jobs.clear();
                        let mut all_terminal = true;
                        for id in &clean_ids {
                            let Some(j) = store.get(&imaginarium_core::types::JobId(id.clone()))?
                            else {
                                bail!("job not found: {id}");
                            };
                            if !matches!(
                                j.status,
                                imaginarium_core::JobStatus::Done
                                    | imaginarium_core::JobStatus::Failed
                            ) {
                                all_terminal = false;
                            }
                            final_jobs.push(j);
                        }
                        if all_terminal {
                            break;
                        }
                        if start.elapsed() >= deadline {
                            bail!(
                                "timed out after {}s waiting for jobs: {}",
                                timeout_s,
                                clean_ids.join(", ")
                            );
                        }
                        tokio::time::sleep(interval).await;
                    }
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&final_jobs)?);
                    } else {
                        for j in &final_jobs {
                            let path = j
                                .assets
                                .first()
                                .and_then(|a| a.local_path.as_deref())
                                .unwrap_or("-");
                            println!("{}  {}  {}", j.job_id, j.status.as_str(), path);
                        }
                    }
                    let failed: Vec<String> = final_jobs
                        .iter()
                        .filter(|j| j.status == imaginarium_core::JobStatus::Failed)
                        .map(|j| j.job_id.to_string())
                        .collect();
                    if !failed.is_empty() {
                        bail!("one or more jobs failed: {}", failed.join(", "));
                    }
                }
            }
        }
        Commands::Library(ref cmd) => match cmd {
            LibraryCmd::Path => {
                let cfg = load_cfg(&cli)?;
                println!("{}", cfg.library_dir().display());
            }
            LibraryCmd::Import { path, note, json } => {
                let cfg = load_cfg(&cli)?;
                let meta = std::fs::metadata(path)
                    .with_context(|| format!("failed to stat {}", path.display()))?;
                if meta.len() as usize > imaginarium_core::library::IMPORT_MAX_BYTES {
                    bail!("file exceeds max 40MB import limit ({} bytes)", meta.len());
                }
                let bytes = std::fs::read(path)
                    .with_context(|| format!("failed to read {}", path.display()))?;
                let filename = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("import.bin");
                let library = Library::new(cfg.library_dir());
                let store = JobStore::open(&cfg.db_path())?;
                let result = library
                    .import_bytes(&store, &bytes, filename, note.as_deref(), None, None)
                    .context("library import failed")?;
                print_job_result(&result, *json)?;
            }
        },
        Commands::Token(ref cmd) => {
            let cfg = load_cfg(&cli)?;
            let store = imaginarium_core::TokenStore::open(
                &cfg.tokens_db_path(),
                cfg.resolve_node_token(),
            )?;
            match cmd {
                TokenCmd::Create { label, scope, json } => {
                    let scope = imaginarium_core::TokenScope::parse(scope)?;
                    let minted = store.mint(label, scope)?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&minted)?);
                    } else {
                        println!("id={}", minted.id);
                        println!("label={}", minted.label);
                        println!("scope={}", minted.scope);
                        println!("token={}  (store now — shown once)", minted.token);
                        println!(
                            "export IMAGINARIUM_TOKEN={}  # optional node-wide admin alias",
                            minted.token
                        );
                    }
                }
                TokenCmd::Ls { json } => {
                    let list = store.list()?;
                    if *json {
                        let pub_list: Vec<_> = list
                            .iter()
                            .map(|t| {
                                serde_json::json!({
                                    "id": t.id,
                                    "label": t.label,
                                    "scope": t.scope,
                                    "created_at": t.created_at,
                                })
                            })
                            .collect();
                        println!("{}", serde_json::to_string_pretty(&pub_list)?);
                    } else if list.is_empty() {
                        println!("(no minted tokens — set IMAGINARIUM_TOKEN or create one)");
                    } else {
                        for t in list {
                            println!("{}  {}  {}  {}", t.id, t.scope, t.label, t.created_at);
                        }
                    }
                }
                TokenCmd::Revoke { id } => {
                    if store.revoke(id)? {
                        println!("revoked {id}");
                    } else {
                        bail!("token not found: {id}");
                    }
                }
            }
        }
        Commands::Mcp { ref proxy } => {
            // Apply --config / --data-home before MCP's own Config::load().
            let _cfg = load_cfg(&cli)?;
            // Logs must stay on stderr; this takes over stdio for JSON-RPC.
            imaginarium_mcp::run(proxy.clone()).await?;
        }
        Commands::Blender(ref cmd) => {
            let cfg = load_cfg(&cli)?;
            match cmd {
                BlenderCmd::Status { json } => {
                    let st = imaginarium_core::blender::probe_status(&cfg);
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&st)?);
                    } else {
                        println!(
                            "blender: {} (enabled={}, binary={}, version={})",
                            if st.ready { "READY" } else { "UNAVAILABLE" },
                            st.enabled,
                            st.binary,
                            st.version.as_deref().unwrap_or("not found")
                        );
                        for p in &st.presets {
                            println!("  - {:16} {}", p.id, p.description);
                        }
                    }
                }
                BlenderCmd::Render(args) => {
                    let preset = imaginarium_core::blender::BlenderPreset::parse(&args.preset)?;
                    let req = imaginarium_core::blender::BlenderRenderRequest {
                        preset,
                        source_job_id: args.source.clone(),
                        audio_job_id: args.audio.clone(),
                        scene: args.scene.clone(),
                        camera_move: args.camera_move.clone(),
                        style: args.style.clone(),
                        material: args.material.clone(),
                        palette: args.palette.clone(),
                        bg_color: None,
                        accent_color: None,
                        engine: args.engine.clone(),
                        particles: args.particles.clone(),
                        aspect_ratio: args.aspect_ratio.clone(),
                        width: args.width,
                        height: args.height,
                        fps: args.fps,
                        dur_s: args.dur_s,
                        in_s: args.in_s,
                        intensity: args.intensity,
                        speed: args.speed,
                        depth_spread_m: args.depth_spread,
                        dof_fstop: args.dof_fstop,
                        extrude_depth: args.extrude_depth,
                        seed: args.seed,
                        samples: args.samples,
                        export_passes: args.export_passes.clone(),
                        subject_proxy: args.subject_proxy,
                        choreo_motion: args.choreo_motion.clone(),
                        key_light_azimuth_deg: args.key_light_azimuth_deg,
                        lens_mm: args.lens_mm,
                        safe_zone_21_9: args.safe_zone_21_9,
                        note: args.note.clone(),
                    };
                    let lib = Library::new(cfg.library_dir());
                    let jobs = JobStore::open(&cfg.db_path())?;
                    let job = imaginarium_core::blender::render_to_library(
                        &cfg, &lib, &jobs, &req, None,
                    )?;
                    if args.json {
                        println!("{}", serde_json::to_string_pretty(&job)?);
                    } else {
                        println!("job_id={}  status={}", job.job_id, job.status.as_str());
                        for (i, a) in job.assets.iter().enumerate() {
                            if let Some(p) = &a.local_path {
                                println!("  [{i}] {p}");
                            }
                        }
                    }
                }
            }
        }
        Commands::Svg(ref cmd) => {
            let cfg = load_cfg(&cli)?;
            match cmd {
                SvgCmd::Status { json } => {
                    let st = imaginarium_core::detect_svg_renderer(&cfg);
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&st)?);
                    } else {
                        println!(
                            "svg-renderer: {} (binary={}, version={})",
                            if st.available { "READY" } else { "UNAVAILABLE" },
                            st.binary.as_deref().unwrap_or("not found"),
                            st.version.as_deref().unwrap_or("-")
                        );
                        for p in &st.presets {
                            println!("  - {:16} {}", p.id, p.description);
                        }
                    }
                }
                SvgCmd::Render(args) => {
                    let preset = imaginarium_core::SvgPreset::parse(&args.preset)?;
                    let svg_xml = match &args.svg_file {
                        Some(p) => Some(
                            std::fs::read_to_string(p)
                                .with_context(|| format!("read svg file {}", p.display()))?,
                        ),
                        None => None,
                    };
                    let inject_css = match &args.css_file {
                        Some(p) => Some(
                            std::fs::read_to_string(p)
                                .with_context(|| format!("read css file {}", p.display()))?,
                        ),
                        None => None,
                    };
                    let inject_script = match &args.script_file {
                        Some(p) => Some(
                            std::fs::read_to_string(p)
                                .with_context(|| format!("read script file {}", p.display()))?,
                        ),
                        None => None,
                    };
                    let cues: Vec<imaginarium_core::svg_render::KineticCue> = match &args.cues_file
                    {
                        Some(p) => {
                            let raw = std::fs::read_to_string(p)
                                .with_context(|| format!("read cues file {}", p.display()))?;
                            serde_json::from_str(&raw).context("parse cues JSON")?
                        }
                        None => Vec::new(),
                    };
                    let req = imaginarium_core::SvgRenderRequest {
                        preset,
                        svg_xml,
                        source_job_id: args.source.clone(),
                        inject_css,
                        inject_script,
                        title: args.title.clone(),
                        subtitle: args.subtitle.clone(),
                        lines: args.lines.clone(),
                        cues,
                        theme: args.theme.clone(),
                        accent_color: args.accent.clone(),
                        bg_color: args.bg.clone(),
                        progress_end: args.progress_end,
                        dur_s: args.dur_s,
                        fps: args.fps,
                        aspect_ratio: args.aspect_ratio.clone(),
                        width: args.width,
                        height: args.height,
                        transparent: args.transparent,
                        note: args.note.clone(),
                    };
                    let lib = Library::new(cfg.library_dir());
                    let jobs = JobStore::open(&cfg.db_path())?;
                    let job =
                        imaginarium_core::render_svg_to_library(&cfg, req, &lib, &jobs).await?;
                    if args.json {
                        println!("{}", serde_json::to_string_pretty(&job)?);
                    } else {
                        println!("job_id={}  status={}", job.job_id, job.status.as_str());
                        for (i, a) in job.assets.iter().enumerate() {
                            if let Some(p) = &a.local_path {
                                println!("  [{i}] {p}");
                            }
                        }
                    }
                }
            }
        }
        Commands::Review(ref rcmd) => {
            let cfg = load_cfg(&cli)?;
            let store = imaginarium_core::reviews::ReviewStore::open(&cfg.db_path())?;
            match rcmd {
                ReviewCmd::Create {
                    spec,
                    title,
                    question,
                    items,
                    single_select,
                    json,
                } => {
                    let req: imaginarium_core::reviews::CreateReviewRequest =
                        if let Some(spec_path) = spec {
                            let raw = std::fs::read_to_string(spec_path).with_context(|| {
                                format!("reading review spec {}", spec_path.display())
                            })?;
                            serde_json::from_str(&raw).context("parsing review spec JSON")?
                        } else {
                            let title = title
                                .clone()
                                .ok_or_else(|| anyhow::anyhow!("--title or --spec is required"))?;
                            let parsed_items: Vec<imaginarium_core::reviews::CreateReviewItem> =
                                items
                                    .iter()
                                    .map(|s| {
                                        let parts: Vec<&str> = s.splitn(3, '|').collect();
                                        match parts.as_slice() {
                                            [id, label, src] => {
                                                imaginarium_core::reviews::CreateReviewItem {
                                                    id: Some((*id).trim().to_string()),
                                                    label: (*label).trim().to_string(),
                                                    subtitle: None,
                                                    group: None,
                                                    kind: None,
                                                    source: Some((*src).trim().to_string()),
                                                    inline_text: None,
                                                    notes: None,
                                                }
                                            }
                                            [label, src] => {
                                                imaginarium_core::reviews::CreateReviewItem {
                                                    id: None,
                                                    label: (*label).trim().to_string(),
                                                    subtitle: None,
                                                    group: None,
                                                    kind: None,
                                                    source: Some((*src).trim().to_string()),
                                                    inline_text: None,
                                                    notes: None,
                                                }
                                            }
                                            _ => imaginarium_core::reviews::CreateReviewItem {
                                                id: None,
                                                label: s.trim().to_string(),
                                                subtitle: None,
                                                group: None,
                                                kind: None,
                                                source: Some(s.trim().to_string()),
                                                inline_text: None,
                                                notes: None,
                                            },
                                        }
                                    })
                                    .collect();
                            imaginarium_core::reviews::CreateReviewRequest {
                                title,
                                question: question.clone(),
                                allow_multi_select: !single_select,
                                items: parsed_items,
                            }
                        };
                    let rec = store.create(req, &cfg.library_dir())?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&rec)?);
                    } else {
                        println!("review_id: {}", rec.review_id);
                        println!("title:     {}", rec.title);
                        println!("items:     {}", rec.items.len());
                        println!("screen:    /#/screening/{}", rec.review_id);
                    }
                }
                ReviewCmd::List { limit, json } => {
                    let list = store.list_recent(*limit)?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&list)?);
                    } else if list.is_empty() {
                        println!("(no reviews)");
                    } else {
                        for r in list {
                            let picks = r
                                .decision
                                .as_ref()
                                .map(|d| d.selected_ids.join(","))
                                .unwrap_or_default();
                            println!(
                                "{}  {:8}  {} ({} items){}",
                                r.review_id,
                                r.status.as_str(),
                                r.title,
                                r.items.len(),
                                if picks.is_empty() {
                                    String::new()
                                } else {
                                    format!("  picks=[{picks}]")
                                }
                            );
                        }
                    }
                }
                ReviewCmd::Get { review_id } => {
                    let rec = store
                        .get(review_id)?
                        .ok_or_else(|| anyhow::anyhow!("review not found: {review_id}"))?;
                    println!("{}", serde_json::to_string_pretty(&rec)?);
                }
                ReviewCmd::Wait { review_id, timeout } => {
                    let deadline =
                        tokio::time::Instant::now() + std::time::Duration::from_secs(*timeout);
                    loop {
                        let rec = store
                            .get(review_id)?
                            .ok_or_else(|| anyhow::anyhow!("review not found: {review_id}"))?;
                        if rec.status.is_decided() || tokio::time::Instant::now() >= deadline {
                            println!(
                                "{}",
                                serde_json::to_string_pretty(
                                    &imaginarium_core::reviews::redact_for_client(rec)
                                )?
                            );
                            break;
                        }
                        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                    }
                }
                ReviewCmd::Decide {
                    review_id,
                    verdict,
                    picks,
                    note,
                } => {
                    let v = imaginarium_core::reviews::ReviewStatus::parse_verdict(verdict)?;
                    let rec = store.decide(review_id, v, picks.clone(), note.clone())?;
                    println!("{}", serde_json::to_string_pretty(&rec)?);
                }
            }
        }
        Commands::Serve {
            ref bind,
            allow_localhost_no_auth,
            allow_lan_review_no_auth,
        } => {
            let cfg = load_cfg(&cli)?;
            imaginarium_server::serve_from_config(
                cfg,
                Some(bind.clone()),
                allow_localhost_no_auth,
                allow_lan_review_no_auth,
            )
            .await?;
        }
        Commands::InternalPluginWorker { ref action } => match action {
            PluginWorkerCmd::Probe { path } => {
                let descs = imaginarium_core::audio_clap::probe_bundle_in_process(path)?;
                println!("{}", serde_json::to_string(&descs)?);
            }
            PluginWorkerCmd::Inspect {
                path,
                plugin_id,
                search,
                offset,
                limit,
            } => {
                let res = imaginarium_core::audio_clap::inspect_plugin_in_process(
                    path,
                    plugin_id,
                    search.as_deref(),
                    *offset,
                    *limit,
                )?;
                println!("{}", serde_json::to_string(&res)?);
            }
        },
    }

    Ok(())
}
