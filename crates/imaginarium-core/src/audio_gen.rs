//! Multi-provider open-weight Music & Sound Effects (SFX) generation.
//!
//! Zero ComfyUI — talks over loopback HTTP (local CPU/GPU or `ApexRouter-RS` Vast.ai SSH tunnel)
//! to three commercially open-weight backends:
//!
//! 1. **MiniMax-Music3 (`SGLang-Omni`, `:8814`)** — `POST /v1/audio/speech` returning 32 kHz stereo WAV.
//!    Supports 3-tier Structured Captions (`### Global Metadata` / `### Vocal Details` /
//!    `### Arrangement`), tagged lyrics (`[Verse]` on its own line), deterministic seeds,
//!    `max_new_tokens` at 25 frames/sec (max 9,000 = 360s), and parallel multi-take sweeps (`n=1..=8`).
//! 2. **ACE-Step 1.5 / 1.5 XL (`:8815`, MIT)** — dual wire adapter auto-detecting:
//!    - Official Python FastAPI (`POST /release_task` -> `POST /query_result` -> `GET /v1/audio?path=...`), or
//!    - Zero-Python C++17 GGML **`acestep.cpp` (`./ace-server`)** (`GET /props` -> `POST /lm` -> `POST /synth`
//!      `multipart/mixed` returning 48 kHz stereo audio + reusable latents).
//! 3. **Stable Audio 3.0 (`:8816`, licensed Freesound/AudioSparx data)** — `small-sfx` (433M CPU),
//!    `small-music` (433M CPU), and `medium` (1.4B GPU, 44.1 kHz stereo, up to 380s) via
//!    `POST /v1/audio/generate` (JSON or multipart for Audio-to-Audio / multi-region inpainting).

use std::path::Path;
use std::time::Duration;

use chrono::Utc;
use reqwest::header::{HeaderMap, HeaderValue, AUTHORIZATION, CONTENT_TYPE, USER_AGENT};
use reqwest::multipart::{Form, Part};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::task::JoinSet;
use tracing::{debug, info, warn};

use crate::config::Config;
use crate::error::{Error, Result};
use crate::estimate::estimate_open_audio;
use crate::jobs::JobStore;
use crate::library::{self, Library};
use crate::models::{ModelId, ProviderId};
use crate::types::{
    Asset, AssetId, AssetKind, JobId, JobMode, JobResult, JobStatus, MediaRef, UsageInfo,
};

const USER_AGENT_VALUE: &str = concat!("Imaginarium-RS/", env!("CARGO_PKG_VERSION"));
/// MiniMax-Music3 SGLang-Omni acoustic frame rate (25 frames/sec, max 9,000 frames = 360s).
pub const MUSIC3_FRAMES_PER_SEC: f64 = 25.0;
pub const MUSIC3_MAX_FRAMES: u32 = 9_000;
/// Maximum parallel takes per single music/SFX generation call.
pub const MAX_AUDIO_TAKES: u32 = 8;

/// Request payload for open-weight full-song / instrumental music generation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MusicGenerateRequest {
    pub model: ModelId,
    /// Style description or MiniMax-Music3 3-tier Structured Caption
    /// (`### Global Metadata` / `### Vocal Details` / `### Arrangement`).
    pub style: String,
    /// Optional structured lyrics with section tags (`[Verse]`, `[Chorus]`, ... on their own lines).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lyrics: Option<String>,
    /// True for pure instrumental output (maps to `[inst]` on ACE-Step, instrumental cue on Music3/SA3).
    #[serde(default)]
    pub instrumental: bool,
    /// Target duration in seconds (`1..=600` depending on model).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_s: Option<f64>,
    /// Optional explicit tempo in BPM (ACE-Step `bpm` field).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bpm: Option<u32>,
    /// Optional musical key/scale (e.g. `"C Major"`, `"Am"` — ACE-Step `key_scale`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_scale: Option<String>,
    /// Optional time signature (e.g. `"4/4"`, `"3/4"` — ACE-Step `time_signature`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_signature: Option<String>,
    /// Vocal language code (e.g. `"en"`, `"ja"`, `"zh"` — ACE-Step `vocal_language`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vocal_language: Option<String>,
    /// Number of candidate takes to generate (`1..=8`, default `1`; deterministic `seed + i` sweep).
    #[serde(default = "default_one")]
    pub n: u32,
    /// Optional reproducible base seed (take `i` uses `seed + i`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<u64>,
    /// Optional DiT sampling steps override (`8` for ACE-Step turbo / SA3 post-trained).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steps: Option<u32>,
    /// Optional ACE-Step 5Hz LM planner (`thinking: true`, default `true` on ACE-Step).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking: Option<bool>,
    /// Optional source audio for covers, audio-to-audio restyle, inpainting, or continuation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference_audio: Option<MediaRef>,
    /// Optional prior Imaginarium job ID (`library:{job_id}` or raw interaction ID) for stateful
    /// multi-turn stem/section editing on Google `lyria-4` (`previous_interaction_id`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continue_job: Option<String>,
    /// Audio-to-audio noise level (`0.0..=1.0`, Stable Audio 3 `init_noise_level`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub init_noise_level: Option<f32>,
    /// Optional inpaint/repaint window start (seconds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repaint_start_s: Option<f64>,
    /// Optional inpaint/repaint window end (seconds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repaint_end_s: Option<f64>,
    /// Output container preference (`"wav"` default, `"mp3"`, `"flac"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_format: Option<String>,
}

/// Request payload for open-weight SFX, foley, risers & ambient bed generation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SfxGenerateRequest {
    pub model: ModelId,
    /// Detailed sonic description (core source + action/decay + room/mic texture).
    pub prompt: String,
    /// Optional negative prompt (takes effect on Stable Audio 3 `-base` checkpoints).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub negative_prompt: Option<String>,
    /// Target clip duration in seconds (`1.0..=120.0` for `small-sfx`, up to `380.0` for `medium`).
    #[serde(default = "default_sfx_duration_s")]
    pub duration_s: f64,
    /// Optional sampling steps (default `8` for post-trained Stable Audio 3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steps: Option<u32>,
    /// Optional CFG scale (default `1.0` for post-trained; `7.0` for `-base`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cfg_scale: Option<f32>,
    /// Number of candidate takes (`1..=8`, default `1`).
    #[serde(default = "default_one")]
    pub n: u32,
    /// Optional reproducible base seed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<u64>,
    /// Optional seed audio for Audio-to-Audio or Inpainting/Continuation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub init_audio: Option<MediaRef>,
    /// Audio-to-audio noise strength (`0.0..=1.0`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub init_noise_level: Option<f32>,
    /// Optional inpainting start (seconds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inpaint_start_s: Option<f64>,
    /// Optional inpainting end (seconds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inpaint_end_s: Option<f64>,
}

fn default_one() -> u32 {
    1
}

fn default_sfx_duration_s() -> f64 {
    5.0
}

/// Lint a MiniMax-Music3 prompt against `sglang-omni` & `music-caption-rewriter` official rules.
pub fn lint_music3_prompt(instructions: &str, lyrics: Option<&str>) -> Vec<&'static str> {
    let mut warnings = Vec::new();
    let lower_inst = instructions.to_ascii_lowercase();
    if !lower_inst.contains("global metadata")
        || !lower_inst.contains("vocal details")
        || !lower_inst.contains("arrangement")
    {
        warnings.push(
            "MiniMax-Music3 `instructions` omits 3-tier Structured Caption headings \
             (`### Global Metadata`, `### Vocal Details`, `### Arrangement`) — structured captions \
             dramatically improve vocal & section progression control",
        );
    }
    if let Some(lyr) = lyrics {
        let has_inline_tag_text = lyr.lines().any(|line| {
            let mut rest = line.trim();
            let mut saw_tag = false;
            while let Some(after_open) = rest.strip_prefix('[') {
                if let Some(end) = after_open.find(']') {
                    saw_tag = true;
                    rest = after_open[end + 1..].trim_start();
                } else {
                    break;
                }
            }
            saw_tag && !rest.is_empty()
        });
        if has_inline_tag_text {
            warnings.push(
                "MiniMax-Music3 lyrics place text on the same line as a `[Tag]` (e.g. `[Verse] Hello`) — \
                 `sglang-omni` normalization silently drops text after a tag on the same line; put every `[Section]` tag on its own line",
            );
        }
    }
    warnings
}

/// Lint a Stable Audio 3 prompt against AudioSparx / Freesound metadata conventions.
pub fn lint_sa3_prompt(model: ModelId, prompt: &str) -> Vec<&'static str> {
    let mut warnings = Vec::new();
    let lower = prompt.to_ascii_lowercase();
    if !lower.contains("tracktype:") {
        match model {
            ModelId::StableAudio3SmallSfx => warnings.push(
                "Stable Audio 3 `small-sfx` benefits from prefixing `TrackType: SFX, ` plus core source, action/decay, and room character",
            ),
            ModelId::StableAudio3SmallMusic | ModelId::StableAudio3Medium => warnings.push(
                "Stable Audio 3 music/scores benefit from prefixing `TrackType: Music, VocalType: Instrumental, ` (or `TrackType: Instrument` for solo stems)",
            ),
            _ => {}
        }
    }
    warnings
}

/// Convert a target song duration in seconds to MiniMax-Music3 `max_new_tokens` (25 frames/sec, `1..=9000`).
pub fn music3_frames_for_duration(duration_s: f64) -> u32 {
    (duration_s.max(1.0) * MUSIC3_FRAMES_PER_SEC)
        .round()
        .clamp(25.0, f64::from(MUSIC3_MAX_FRAMES)) as u32
}

/// Build the exact `SGLang-Omni` `POST /v1/audio/speech` JSON body for `MiniMax-Music3`.
///
/// Deliberately omits all parameters rejected by `sglang-omni`'s MiniMax-Music3 endpoint
/// (`temperature`, `top_p`, `top_k`, `repetition_penalty`, `voice`, `speed`, `language`, `stream: true`).
pub fn build_music3_payload(
    model_name: &str,
    req: &MusicGenerateRequest,
    default_duration_s: f64,
    seed: u64,
) -> Value {
    let dur = req.duration_s.unwrap_or(default_duration_s);
    let max_new_tokens = music3_frames_for_duration(dur);
    let input = match req.lyrics.as_deref().map(str::trim) {
        Some(l) if !l.is_empty() => l.to_string(),
        _ if req.instrumental => "[Instrumental]".to_string(),
        _ => "[Instrumental]".to_string(),
    };
    json!({
        "model": model_name,
        "input": input,
        "instructions": req.style.trim(),
        "response_format": "wav",
        "seed": seed,
        "max_new_tokens": max_new_tokens,
        "stream": false,
    })
}

/// Build the exact `ACE-Step 1.5` Python FastAPI `POST /release_task` JSON body.
pub fn build_acestep_python_payload(
    req: &MusicGenerateRequest,
    default_steps: u32,
    seed: i64,
    batch_size: u32,
) -> Value {
    let lyrics = if req.instrumental {
        "[inst]".to_string()
    } else {
        req.lyrics
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("[inst]")
            .to_string()
    };
    let fmt = normalize_audio_format(req.output_format.as_deref(), "wav");
    let task_type = if req.repaint_start_s.is_some() || req.repaint_end_s.is_some() {
        "repainting"
    } else if req.reference_audio.is_some() {
        "continuation"
    } else {
        "text2music"
    };
    let mut body = json!({
        "prompt": req.style.trim(),
        "lyrics": lyrics,
        "thinking": req.thinking.unwrap_or(true),
        "vocal_language": req.vocal_language.as_deref().unwrap_or("en"),
        "audio_format": fmt,
        "inference_steps": req.steps.unwrap_or(default_steps).max(1),
        "guidance_scale": 7.0,
        "seed": seed,
        "batch_size": batch_size.clamp(1, MAX_AUDIO_TAKES),
        "task_type": task_type,
    });
    if let Some(d) = req.duration_s {
        body["audio_duration"] = json!(d.clamp(5.0, 600.0));
    }
    if let Some(bpm) = req.bpm {
        body["bpm"] = json!(bpm.clamp(30, 300));
    }
    if let Some(ref k) = req.key_scale {
        if !k.trim().is_empty() {
            body["key_scale"] = json!(k.trim());
        }
    }
    if let Some(ref ts) = req.time_signature {
        if !ts.trim().is_empty() {
            body["time_signature"] = json!(ts.trim());
        }
    }
    if let Some(MediaRef::Path { ref path }) = req.reference_audio {
        body["src_audio_path"] = json!(path);
    }
    if let Some(s) = req.repaint_start_s {
        body["repainting_start"] = json!(s.max(0.0));
    }
    if let Some(e) = req.repaint_end_s {
        body["repainting_end"] = json!(e.max(0.0));
    }
    body
}

/// Build the `acestep.cpp` (`./ace-server`) `POST /lm` JSON request.
pub fn build_acestep_cpp_lm_payload(
    req: &MusicGenerateRequest,
    default_steps: u32,
    seed: i64,
) -> Value {
    // `acestep.cpp` DiT was trained on exact `"[Instrumental]"` as the no-vocal condition.
    let lyrics = if req.instrumental {
        "[Instrumental]".to_string()
    } else {
        req.lyrics
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("[Instrumental]")
            .to_string()
    };
    let steps = req.steps.unwrap_or(default_steps).max(1);
    let cpp_fmt = match normalize_audio_format(req.output_format.as_deref(), "wav") {
        "mp3" => "mp3",
        _ => "wav16",
    };
    let mut body = json!({
        "caption": req.style.trim(),
        "lyrics": lyrics,
        "seed": seed,
        "inference_steps": steps,
        "guidance_scale": 1.0,
        "shift": 3.0,
        "vocal_language": req.vocal_language.as_deref().unwrap_or("en"),
        "output_format": cpp_fmt,
    });
    if let Some(d) = req.duration_s {
        body["duration"] = json!(d.clamp(5.0, 600.0));
    }
    if let Some(bpm) = req.bpm {
        body["bpm"] = json!(bpm.clamp(30, 300));
    }
    if let Some(ref k) = req.key_scale {
        if !k.trim().is_empty() {
            body["keyscale"] = json!(k.trim());
        }
    }
    if let Some(ref ts) = req.time_signature {
        let trimmed = ts.trim();
        if !trimmed.is_empty() {
            // `acestep.cpp` expects numerator string e.g. "4" rather than "4/4".
            let num = trimmed.split('/').next().unwrap_or(trimmed).trim();
            body["timesignature"] = json!(num);
        }
    }
    body
}

/// Map `ModelId` to the exact `Stability-AI/stable-audio-3` model slug (`small-sfx` / `small-music` / `medium`).
pub fn stable_audio_model_slug(model: ModelId) -> Result<&'static str> {
    match model {
        ModelId::StableAudio3SmallSfx => Ok("small-sfx"),
        ModelId::StableAudio3SmallMusic => Ok("small-music"),
        ModelId::StableAudio3Medium => Ok("medium"),
        other => Err(Error::invalid_mode(format!(
            "{} is not a Stable Audio 3 model",
            other.as_str()
        ))),
    }
}

/// Build the `Stable Audio 3` headless server `POST /v1/audio/generate` JSON payload.
#[allow(clippy::too_many_arguments)]
pub fn build_sa3_payload(
    model_slug: &str,
    prompt: &str,
    negative_prompt: Option<&str>,
    duration_s: f64,
    steps: u32,
    cfg_scale: f32,
    seed: i64,
    batch_size: u32,
    init_noise_level: Option<f32>,
    inpaint_start_s: Option<f64>,
    inpaint_end_s: Option<f64>,
) -> Value {
    let max_dur = if model_slug == "medium" { 380.0 } else { 120.0 };
    let mut body = json!({
        "model": model_slug,
        "prompt": prompt.trim(),
        "duration": duration_s.clamp(1.0, max_dur),
        "steps": steps.max(1),
        "cfg_scale": cfg_scale,
        "seed": seed,
        "batch_size": batch_size.clamp(1, MAX_AUDIO_TAKES),
    });
    if let Some(neg) = negative_prompt.map(str::trim).filter(|s| !s.is_empty()) {
        body["negative_prompt"] = json!(neg);
    }
    if let Some(nl) = init_noise_level {
        body["init_noise_level"] = json!(nl.clamp(0.0, 1.0));
    }
    if let Some(s) = inpaint_start_s {
        body["inpaint_mask_start_seconds"] = json!(s.max(0.0));
    }
    if let Some(e) = inpaint_end_s {
        body["inpaint_mask_end_seconds"] = json!(e.max(0.0));
    }
    body
}

struct GeneratedTake {
    bytes: Vec<u8>,
    ext: &'static str,
    seed: Option<u64>,
}

/// Execute an open-weight music generation request across MiniMax-Music3, ACE-Step 1.5/XL, or Stable Audio 3.
pub async fn music_generate(
    cfg: &Config,
    req: MusicGenerateRequest,
    library: &Library,
    store: Option<&JobStore>,
) -> Result<JobResult> {
    if !req.model.is_music() {
        return Err(Error::invalid_mode(format!(
            "{} is not a music model (use lyria-4, minimax-music-3, ace-music-v1-flash, acestep-1.5-xl, acestep-1.5, stable-audio-3-medium, or stable-audio-3-small-music)",
            req.model.as_str()
        )));
    }
    cfg.limits.check_model_license(req.model)?;
    if req.model.provider() == ProviderId::Google {
        let client = crate::google::GoogleClient::from_config(cfg)?;
        return client.music_generate(&req, library, store).await;
    }
    let style = req.style.trim();
    if style.is_empty() {
        return Err(Error::invalid_mode("music style / caption cannot be empty"));
    }
    let n = req.n.clamp(1, MAX_AUDIO_TAKES);
    let base_seed = req.seed.unwrap_or_else(random_seed_u64);
    let est_dur = req
        .duration_s
        .unwrap_or(cfg.minimax_music.default_duration_s);

    let takes = match req.model.provider() {
        ProviderId::MinimaxMusic => {
            for hint in lint_music3_prompt(style, req.lyrics.as_deref()) {
                warn!(model = %req.model, "{hint}");
            }
            run_minimax_music3(cfg, &req, n, base_seed).await?
        }
        ProviderId::AceMusicFlash => run_acemusic_flash(cfg, &req, n, base_seed).await?,
        ProviderId::AceStep => run_acestep(cfg, &req, n, base_seed).await?,
        ProviderId::StableAudio => {
            for hint in lint_sa3_prompt(req.model, style) {
                warn!(model = %req.model, "{hint}");
            }
            let slug = stable_audio_model_slug(req.model)?;
            run_stable_audio_3(
                cfg,
                slug,
                style,
                None,
                req.duration_s.unwrap_or(60.0),
                req.steps.unwrap_or(cfg.stable_audio.default_steps),
                1.0,
                n,
                base_seed,
                req.reference_audio.as_ref(),
                req.init_noise_level,
                req.repaint_start_s,
                req.repaint_end_s,
            )
            .await?
        }
        other => {
            return Err(Error::invalid_mode(format!(
                "provider {} does not support open-weight music generation",
                other.as_str()
            )));
        }
    };

    persist_audio_job(
        JobMode::MusicGenerate,
        req.model,
        style,
        takes,
        est_dur,
        json!({
            "style": style,
            "lyrics": req.lyrics,
            "instrumental": req.instrumental,
            "bpm": req.bpm,
            "key_scale": req.key_scale,
            "time_signature": req.time_signature,
            "vocal_language": req.vocal_language,
            "base_seed": base_seed,
            "requested_takes": n,
        }),
        library,
        store,
    )
}

/// Execute an open-weight SFX / foley / riser / ambient bed generation request via Stable Audio 3.0.
pub async fn sfx_generate(
    cfg: &Config,
    req: SfxGenerateRequest,
    library: &Library,
    store: Option<&JobStore>,
) -> Result<JobResult> {
    if !req.model.is_sfx() {
        return Err(Error::invalid_mode(format!(
            "{} is not an SFX model (use stable-audio-3-small-sfx or stable-audio-3-medium)",
            req.model.as_str()
        )));
    }
    cfg.limits.check_model_license(req.model)?;
    let prompt = req.prompt.trim();
    if prompt.is_empty() {
        return Err(Error::invalid_mode("SFX prompt cannot be empty"));
    }
    for hint in lint_sa3_prompt(req.model, prompt) {
        warn!(model = %req.model, "{hint}");
    }
    let n = req.n.clamp(1, MAX_AUDIO_TAKES);
    let base_seed = req.seed.unwrap_or_else(random_seed_u64);
    let slug = stable_audio_model_slug(req.model)?;
    let takes = run_stable_audio_3(
        cfg,
        slug,
        prompt,
        req.negative_prompt.as_deref(),
        req.duration_s,
        req.steps.unwrap_or(cfg.stable_audio.default_steps),
        req.cfg_scale.unwrap_or(1.0),
        n,
        base_seed,
        req.init_audio.as_ref(),
        req.init_noise_level,
        req.inpaint_start_s,
        req.inpaint_end_s,
    )
    .await?;

    persist_audio_job(
        JobMode::SfxGenerate,
        req.model,
        prompt,
        takes,
        req.duration_s,
        json!({
            "prompt": prompt,
            "negative_prompt": req.negative_prompt,
            "duration_s": req.duration_s,
            "steps": req.steps.unwrap_or(cfg.stable_audio.default_steps),
            "cfg_scale": req.cfg_scale.unwrap_or(1.0),
            "base_seed": base_seed,
            "requested_takes": n,
        }),
        library,
        store,
    )
}

async fn run_minimax_music3(
    cfg: &Config,
    req: &MusicGenerateRequest,
    n: u32,
    base_seed: u64,
) -> Result<Vec<GeneratedTake>> {
    let base_url = cfg.resolve_minimax_music_url();
    let token = cfg.resolve_minimax_music_token();
    let timeout_s = cfg.minimax_music.timeout_s.max(60);
    let client = build_http_client(timeout_s)?;
    let headers = auth_headers(token.as_deref())?;
    let endpoint = format!("{base_url}/v1/audio/speech");
    let model_name = cfg.minimax_music.model.clone();
    let default_dur = cfg.minimax_music.default_duration_s;

    let mut set = JoinSet::new();
    for i in 0..n {
        let seed = base_seed.wrapping_add(u64::from(i)) & ((1u64 << 62) - 1);
        let payload = build_music3_payload(&model_name, req, default_dur, seed);
        let http = client.clone();
        let hdrs = headers.clone();
        let url = endpoint.clone();
        set.spawn(async move {
            let resp = http
                .post(&url)
                .headers(hdrs)
                .json(&payload)
                .send()
                .await
                .map_err(|e| {
                    Error::other(format!(
                        "could not reach MiniMax-Music3 SGLang-Omni at {url} ({e}) — start `sgl-omni serve --model-path MiniMaxAI/MiniMax-Music3 --port 8814` or set IMAGINARIUM_MINIMAX_MUSIC_URL"
                    ))
                })?;
            let status = resp.status();
            let ct = resp
                .headers()
                .get(CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_ascii_lowercase();
            let raw = resp.bytes().await?;
            if !status.is_success() {
                return Err(Error::Upstream {
                    status: status.as_u16(),
                    body: format!(
                        "MiniMax-Music3 SGLang-Omni failed: {}",
                        String::from_utf8_lossy(&raw).chars().take(400).collect::<String>()
                    ),
                });
            }
            if raw.is_empty() {
                return Err(Error::other("MiniMax-Music3 returned empty audio response"));
            }
            let ext = detect_audio_ext(&raw, &ct);
            Ok((
                i,
                GeneratedTake {
                    bytes: raw.to_vec(),
                    ext,
                    seed: Some(seed),
                },
            ))
        });
    }

    let mut indexed = Vec::with_capacity(n as usize);
    while let Some(joined) = set.join_next().await {
        let (idx, take) = joined.map_err(|e| Error::other(format!("music3 task join: {e}")))??;
        indexed.push((idx, take));
    }
    indexed.sort_by_key(|(idx, _)| *idx);
    Ok(indexed.into_iter().map(|(_, t)| t).collect())
}

/// Format lyrics for ACE Music v1 Flash (`POST /api/sessions`).
///
/// When `instrumental` is `true`, ACE Music v1 Flash still supports dynamic structural arcs
/// via empty-line `[Section - Arrangement Note]` tags (e.g. `[Intro - Filtered Acid Pulse]`,
/// `[Breakdown - Sub-Bass Only]`, `[Drop 2 - Chopped Breakcore Glitches]`). We preserve all
/// bracketed section tags and strip any sung prose lines so instrumentals stay 100% wordless
/// while keeping full dynamic evolution.
pub fn format_acemusic_flash_lyrics(lyrics: Option<&str>, instrumental: bool) -> String {
    let raw = lyrics.map(str::trim).unwrap_or("");
    if !instrumental {
        return raw.lines().map(str::trim).collect::<Vec<_>>().join("\n");
    }
    if raw.is_empty() {
        return String::new();
    }
    let tags: Vec<&str> = raw
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with('[') && line.ends_with(']') && line.len() >= 3)
        .collect();
    tags.join("\n\n")
}

/// Build the ACE Music v1 Flash (`https://acemusic.ai`) `POST /api/sessions` JSON payload.
pub fn build_acemusic_flash_payload(
    req: &MusicGenerateRequest,
    cfg: &Config,
    seed: i64,
    batch_n: u32,
) -> Value {
    let lyrics = format_acemusic_flash_lyrics(req.lyrics.as_deref(), req.instrumental);
    let abc = req.thinking.unwrap_or(cfg.ace_music_flash.default_abc);
    let mut body = json!({
        "caption": req.style.trim(),
        "lyrics": lyrics,
        "seed": seed,
        "abc": abc,
        "streaming": false,
        "batch": batch_n.clamp(1, MAX_AUDIO_TAKES),
    });
    if let Some(dur) = req.duration_s {
        body["duration"] = json!(dur.clamp(0.08, 600.0));
    }
    if let Some(bpm) = req.bpm {
        body["bpm"] = json!(bpm.clamp(30, 300));
    }
    if let Some(ks) = req
        .key_scale
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        body["keyscale"] = json!(ks);
    }
    if let Some(ts) = req
        .time_signature
        .as_deref()
        .and_then(|s| s.trim().split('/').next())
        .and_then(|s| s.trim().parse::<u32>().ok())
        .filter(|&n| n > 0)
    {
        body["timesignature"] = json!(ts);
    }
    if let Some(steps) = req.steps.filter(|&s| s > 0) {
        body["steps"] = json!(steps);
    }
    if let Some(temp) = cfg.ace_music_flash.default_music_temperature {
        body["sampling"] = json!({
            "music": {
                "temperature": temp.clamp(0.1, 2.0),
            }
        });
    }
    body
}

async fn run_acemusic_flash(
    cfg: &Config,
    req: &MusicGenerateRequest,
    n: u32,
    base_seed: u64,
) -> Result<Vec<GeneratedTake>> {
    let base_url = cfg.resolve_ace_music_flash_url();
    let token = cfg.resolve_ace_music_flash_token();
    let timeout_s = cfg.ace_music_flash.timeout_s.max(60);
    let client = build_http_client(timeout_s)?;
    let headers = auth_headers(token.as_deref())?;

    let seed_i64 = (base_seed & ((1u64 << 31) - 1)) as i64;
    let payload = build_acemusic_flash_payload(req, cfg, seed_i64, n);
    let submit_url = format!("{base_url}/api/sessions");
    debug!(url = %submit_url, batch = n, seed = seed_i64, "submitting ACE Music v1 Flash session");

    let resp = client
        .post(&submit_url)
        .headers(headers.clone())
        .json(&payload)
        .send()
        .await
        .map_err(|e| {
            Error::other(format!(
                "could not reach ACE Music v1 Flash service at {submit_url} ({e}) — start `acemusic service start` (https://acemusic.ai) or set IMAGINARIUM_ACE_MUSIC_FLASH_URL"
            ))
        })?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(Error::Upstream {
            status: status.as_u16(),
            body: format!("ACE Music v1 Flash /api/sessions failed: {text}"),
        });
    }
    let body: Value = serde_json::from_str(&text)
        .map_err(|e| Error::other(format!("ACE Music v1 Flash submit JSON parse: {e}")))?;

    let mut session_ids: Vec<String> = body
        .get("batch")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default();
    if session_ids.is_empty() {
        let single_id = body
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                Error::other(format!(
                    "ACE Music v1 Flash response missing id/batch: {text}"
                ))
            })?
            .to_string();
        session_ids.push(single_id);
    }

    let ext: &'static str = match req
        .output_format
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .as_deref()
    {
        Some("flac") => "flac",
        Some("mp3") => "mp3",
        _ => "wav",
    };

    let poll_interval = Duration::from_millis(cfg.poll.interval_ms.clamp(100, 3000));
    let deadline = tokio::time::Instant::now() + Duration::from_secs(timeout_s);
    let mut takes = Vec::with_capacity(session_ids.len());

    for (idx, sid) in session_ids.iter().enumerate() {
        let status_url = format!("{base_url}/api/sessions/{sid}");
        loop {
            let pr = match client
                .get(&status_url)
                .headers(headers.clone())
                .send()
                .await
            {
                Ok(r) => r,
                Err(e) if tokio::time::Instant::now() < deadline => {
                    warn!(session = %sid, "ACE Music v1 Flash transient poll error (retrying): {e}");
                    tokio::time::sleep(poll_interval).await;
                    continue;
                }
                Err(e) => return Err(e.into()),
            };
            let pcode = pr.status();
            let ptxt = pr.text().await.unwrap_or_default();
            if !pcode.is_success() {
                return Err(Error::Upstream {
                    status: pcode.as_u16(),
                    body: format!("ACE Music v1 Flash status poll failed for {sid}: {ptxt}"),
                });
            }
            let pdoc: Value = serde_json::from_str(&ptxt)
                .map_err(|e| Error::other(format!("ACE Music v1 Flash status JSON: {e}")))?;
            let state = pdoc.get("status").and_then(Value::as_str).unwrap_or("");
            match state {
                "complete" => break,
                "failed" | "stopped" => {
                    let ev_url = format!("{base_url}/api/sessions/{sid}/events?since=0");
                    let detail = match client.get(&ev_url).headers(headers.clone()).send().await {
                        Ok(er) => er.text().await.unwrap_or_default(),
                        Err(_) => ptxt,
                    };
                    return Err(Error::other(format!(
                        "ACE Music v1 Flash session {sid} ended with status '{state}': {detail}"
                    )));
                }
                _ => {
                    if tokio::time::Instant::now() >= deadline {
                        return Err(Error::other(format!(
                            "ACE Music v1 Flash session {sid} timed out after {timeout_s}s (last status: '{state}')"
                        )));
                    }
                    tokio::time::sleep(poll_interval).await;
                }
            }
        }

        let dl_url = format!("{base_url}/api/sessions/{sid}/{ext}");
        let audio_resp = client.get(&dl_url).headers(headers.clone()).send().await?;
        let dl_status = audio_resp.status();
        let bytes = audio_resp.bytes().await?.to_vec();
        if !dl_status.is_success() || bytes.is_empty() {
            return Err(Error::Upstream {
                status: dl_status.as_u16(),
                body: format!(
                    "ACE Music v1 Flash audio download failed ({dl_url}, {} bytes)",
                    bytes.len()
                ),
            });
        }
        info!(
            session = %sid,
            bytes = bytes.len(),
            format = ext,
            "ACE Music v1 Flash track downloaded (48 kHz stereo)"
        );
        takes.push(GeneratedTake {
            bytes,
            ext,
            seed: Some((seed_i64 as u64).saturating_add(idx as u64)),
        });
    }

    Ok(takes)
}

async fn run_acestep(
    cfg: &Config,
    req: &MusicGenerateRequest,
    n: u32,
    base_seed: u64,
) -> Result<Vec<GeneratedTake>> {
    let base_url = cfg.resolve_acestep_url();
    let token = cfg.resolve_acestep_token();
    let timeout_s = cfg.acestep.timeout_s.max(60);
    let client = build_http_client(timeout_s)?;
    let headers = auth_headers(token.as_deref())?;

    let mode = match cfg.acestep.backend.trim().to_ascii_lowercase().as_str() {
        "cpp" | "acestep.cpp" | "ggml" => "cpp",
        "python" | "py" | "fastapi" => "python",
        _ => {
            // Auto-detect `acestep.cpp` via its signature `GET /props` endpoint.
            let probe = client
                .get(format!("{base_url}/props"))
                .headers(headers.clone())
                .timeout(Duration::from_secs(5))
                .send()
                .await;
            match probe {
                Ok(r) if r.status().is_success() => "cpp",
                _ => "python",
            }
        }
    };
    debug!(backend = mode, url = %base_url, "ACE-Step backend selected");

    if mode == "cpp" {
        run_acestep_cpp(&client, &headers, &base_url, cfg, req, n, base_seed).await
    } else {
        run_acestep_python(&client, &headers, &base_url, cfg, req, n, base_seed).await
    }
}

async fn run_acestep_python(
    client: &Client,
    headers: &HeaderMap,
    base_url: &str,
    cfg: &Config,
    req: &MusicGenerateRequest,
    n: u32,
    base_seed: u64,
) -> Result<Vec<GeneratedTake>> {
    let seed_i64 = (base_seed & ((1u64 << 31) - 1)) as i64;
    let payload = build_acestep_python_payload(req, cfg.acestep.default_steps, seed_i64, n);
    let submit_url = format!("{base_url}/release_task");
    let resp = client
        .post(&submit_url)
        .headers(headers.clone())
        .json(&payload)
        .send()
        .await
        .map_err(|e| {
            Error::other(format!(
                "could not reach ACE-Step server at {submit_url} ({e}) — start `acestep/api_server.py` or `./ace-server --port 8815` or set IMAGINARIUM_ACESTEP_URL"
            ))
        })?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(Error::Upstream {
            status: status.as_u16(),
            body: format!("ACE-Step /release_task failed: {text}"),
        });
    }
    let body: Value = serde_json::from_str(&text)
        .map_err(|e| Error::other(format!("ACE-Step submit JSON parse: {e}")))?;
    let task_id = body
        .pointer("/data/task_id")
        .or_else(|| body.get("task_id"))
        .and_then(Value::as_str)
        .ok_or_else(|| Error::other(format!("ACE-Step response missing task_id: {text}")))?
        .to_string();

    let poll_interval = Duration::from_millis(cfg.poll.interval_ms.clamp(100, 5000));
    let deadline = tokio::time::Instant::now() + Duration::from_secs(cfg.acestep.timeout_s.max(60));
    let query_url = format!("{base_url}/query_result");

    let file_urls: Vec<String> = loop {
        let pr = match client
            .post(&query_url)
            .headers(headers.clone())
            .json(&json!({ "task_id_list": [task_id] }))
            .send()
            .await
        {
            Ok(resp) => resp,
            Err(e) if tokio::time::Instant::now() < deadline => {
                warn!("ACE-Step /query_result transient poll error (retrying): {e}");
                tokio::time::sleep(poll_interval).await;
                continue;
            }
            Err(e) => return Err(e.into()),
        };
        let pcode = pr.status();
        let ptxt = pr.text().await.unwrap_or_default();
        if !pcode.is_success() {
            return Err(Error::Upstream {
                status: pcode.as_u16(),
                body: format!("ACE-Step /query_result failed: {ptxt}"),
            });
        }
        let pdoc: Value = serde_json::from_str(&ptxt)
            .map_err(|e| Error::other(format!("ACE-Step query JSON: {e}")))?;
        let item = pdoc
            .get("data")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
            .ok_or_else(|| {
                Error::other(format!("ACE-Step query_result missing data[0]: {ptxt}"))
            })?;
        let state = item.get("status").and_then(Value::as_i64).unwrap_or(0);
        match state {
            1 => {
                // `result` may be either a JSON array or a JSON-encoded string of `[{"file": "..."}]`.
                let parsed_results: Value = match item.get("result") {
                    Some(Value::String(s)) => serde_json::from_str(s).unwrap_or(Value::Null),
                    Some(v) => v.clone(),
                    None => Value::Null,
                };
                let urls: Vec<String> = parsed_results
                    .as_array()
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|e| {
                                e.get("file").and_then(Value::as_str).map(str::to_string)
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                if urls.is_empty() {
                    return Err(Error::other(format!(
                        "ACE-Step succeeded but returned no audio file paths: {ptxt}"
                    )));
                }
                break urls;
            }
            2 => {
                let err_msg = item
                    .get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("ACE-Step generation failed");
                return Err(Error::Upstream {
                    status: 500,
                    body: err_msg.to_string(),
                });
            }
            _ => {
                if tokio::time::Instant::now() >= deadline {
                    return Err(Error::other(
                        "ACE-Step job timed out waiting for completion",
                    ));
                }
                tokio::time::sleep(poll_interval).await;
            }
        }
    };

    let mut takes = Vec::with_capacity(file_urls.len());
    for (idx, rel) in file_urls.into_iter().enumerate() {
        let dl_url = if rel.starts_with("http://") || rel.starts_with("https://") {
            rel
        } else if rel.starts_with('/') {
            format!("{base_url}{rel}")
        } else {
            format!("{base_url}/v1/audio?path={rel}")
        };
        let dl = client.get(&dl_url).headers(headers.clone()).send().await?;
        if !dl.status().is_success() {
            return Err(Error::Upstream {
                status: dl.status().as_u16(),
                body: format!("ACE-Step audio download failed at {dl_url}"),
            });
        }
        let ct = dl
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();
        let bytes = dl.bytes().await?.to_vec();
        let ext = detect_audio_ext(&bytes, &ct);
        takes.push(GeneratedTake {
            bytes,
            ext,
            seed: Some(base_seed.wrapping_add(idx as u64)),
        });
    }
    Ok(takes)
}

/// Poll an `acestep.cpp` (`./ace-server`) async job via `GET /job?id=...` until `done`,
/// then fetch `GET /job?id=...&result=1` and return `(content_type, raw_bytes)`.
async fn poll_acestep_cpp_job(
    client: &Client,
    headers: &HeaderMap,
    base_url: &str,
    job_id: &str,
    poll_interval: Duration,
    deadline: tokio::time::Instant,
) -> Result<(String, Vec<u8>)> {
    let status_url = format!("{base_url}/job?id={job_id}");
    loop {
        let resp = client
            .get(&status_url)
            .headers(headers.clone())
            .send()
            .await?;
        let code = resp.status();
        let txt = resp.text().await.unwrap_or_default();
        if !code.is_success() {
            return Err(Error::Upstream {
                status: code.as_u16(),
                body: format!("acestep.cpp /job status error: {txt}"),
            });
        }
        let doc: Value = serde_json::from_str(&txt)
            .map_err(|e| Error::other(format!("acestep.cpp /job JSON: {e}")))?;
        let st = doc
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("running")
            .to_ascii_lowercase();
        match st.as_str() {
            "done" | "completed" | "succeeded" => break,
            "failed" | "error" | "cancelled" => {
                let err = doc
                    .get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("acestep.cpp job failed");
                return Err(Error::Upstream {
                    status: 500,
                    body: format!("acestep.cpp job {job_id} {st}: {err}"),
                });
            }
            _ => {
                if tokio::time::Instant::now() >= deadline {
                    return Err(Error::other(format!(
                        "acestep.cpp job {job_id} timed out waiting for completion"
                    )));
                }
                tokio::time::sleep(poll_interval).await;
            }
        }
    }

    let result_url = format!("{base_url}/job?id={job_id}&result=1");
    let rr = client
        .get(&result_url)
        .headers(headers.clone())
        .send()
        .await?;
    let rcode = rr.status();
    let ct = rr
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let bytes = rr.bytes().await?.to_vec();
    if !rcode.is_success() {
        return Err(Error::Upstream {
            status: rcode.as_u16(),
            body: format!(
                "acestep.cpp /job?result=1 error: {}",
                String::from_utf8_lossy(&bytes)
                    .chars()
                    .take(400)
                    .collect::<String>()
            ),
        });
    }
    Ok((ct, bytes))
}

async fn run_acestep_cpp(
    client: &Client,
    headers: &HeaderMap,
    base_url: &str,
    cfg: &Config,
    req: &MusicGenerateRequest,
    n: u32,
    base_seed: u64,
) -> Result<Vec<GeneratedTake>> {
    if req.reference_audio.is_some() || req.repaint_start_s.is_some() || req.repaint_end_s.is_some()
    {
        return Err(Error::invalid_mode(
            "acestep.cpp backend supports text/lyrics-to-music only; use the Python ACE-Step api_server.py backend ([acestep] backend = \"python\") for reference_audio cover or repaint conditioning",
        ));
    }
    let mut takes = Vec::with_capacity(n as usize);
    let lm_url = format!("{base_url}/lm");
    let synth_url = format!("{base_url}/synth");
    let poll_interval = Duration::from_millis(cfg.poll.interval_ms.clamp(100, 2000));
    let deadline = tokio::time::Instant::now() + Duration::from_secs(cfg.acestep.timeout_s.max(60));
    let wanted_fmt = match normalize_audio_format(req.output_format.as_deref(), "wav") {
        "mp3" => "mp3",
        _ => "wav16",
    };

    for i in 0..n {
        let seed_u64 = base_seed.wrapping_add(u64::from(i)) & ((1u64 << 31) - 1);
        let lm_payload =
            build_acestep_cpp_lm_payload(req, cfg.acestep.default_steps, seed_u64 as i64);
        let mut synth_payload: Value = if req.thinking.unwrap_or(true) {
            let lr = client
                .post(&lm_url)
                .headers(headers.clone())
                .json(&lm_payload)
                .send()
                .await
                .map_err(|e| Error::other(format!("acestep.cpp /lm failed: {e}")))?;
            if !lr.status().is_success() {
                let code = lr.status().as_u16();
                let txt = lr.text().await.unwrap_or_default();
                return Err(Error::Upstream {
                    status: code,
                    body: format!("acestep.cpp /lm error: {txt}"),
                });
            }
            let mut lm_out: Value = lr
                .json()
                .await
                .map_err(|e| Error::other(format!("acestep.cpp /lm JSON: {e}")))?;
            // Real `ace-server` returns async `{"id": "..."}` — poll `/job?id=...&result=1`.
            if let Some(lm_id) = lm_out
                .get("id")
                .and_then(Value::as_str)
                .filter(|_| lm_out.get("audio_codes").is_none() && lm_out.get("caption").is_none())
            {
                let (_, res_bytes) =
                    poll_acestep_cpp_job(client, headers, base_url, lm_id, poll_interval, deadline)
                        .await?;
                lm_out = serde_json::from_slice(&res_bytes)
                    .map_err(|e| Error::other(format!("acestep.cpp /lm result JSON: {e}")))?;
            }
            match lm_out {
                Value::Array(mut arr) if !arr.is_empty() => arr.remove(0),
                other => other,
            }
        } else {
            lm_payload
        };

        if let Some(obj) = synth_payload.as_object_mut() {
            obj.insert("output_format".to_string(), json!(wanted_fmt));
        }

        let sr = client
            .post(&synth_url)
            .headers(headers.clone())
            .json(&synth_payload)
            .send()
            .await
            .map_err(|e| Error::other(format!("acestep.cpp /synth failed: {e}")))?;
        let status = sr.status();
        let mut ct = sr
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string();
        let mut raw = sr.bytes().await?.to_vec();
        if !status.is_success() {
            return Err(Error::Upstream {
                status: status.as_u16(),
                body: format!(
                    "acestep.cpp /synth error: {}",
                    String::from_utf8_lossy(&raw)
                        .chars()
                        .take(400)
                        .collect::<String>()
                ),
            });
        }
        // Real `ace-server` `/synth` returns async JSON `{"id": "..."}`; poll for audio bytes.
        if ct.to_ascii_lowercase().contains("application/json") {
            if let Ok(doc) = serde_json::from_slice::<Value>(&raw) {
                if let Some(synth_id) = doc.get("id").and_then(Value::as_str) {
                    let (res_ct, res_bytes) = poll_acestep_cpp_job(
                        client,
                        headers,
                        base_url,
                        synth_id,
                        poll_interval,
                        deadline,
                    )
                    .await?;
                    ct = res_ct;
                    raw = res_bytes;
                }
            }
        }
        let extracted = extract_audio_parts(&raw, &ct);
        if extracted.is_empty() {
            return Err(Error::other("acestep.cpp /synth returned no audio bytes"));
        }
        for (bytes, ext) in extracted {
            takes.push(GeneratedTake {
                bytes,
                ext,
                seed: Some(seed_u64),
            });
        }
    }
    Ok(takes)
}

#[allow(clippy::too_many_arguments)]
async fn run_stable_audio_3(
    cfg: &Config,
    model_slug: &str,
    prompt: &str,
    negative_prompt: Option<&str>,
    duration_s: f64,
    steps: u32,
    cfg_scale: f32,
    n: u32,
    base_seed: u64,
    audio_ref: Option<&MediaRef>,
    init_noise_level: Option<f32>,
    inpaint_start_s: Option<f64>,
    inpaint_end_s: Option<f64>,
) -> Result<Vec<GeneratedTake>> {
    let base_url = cfg.resolve_stable_audio_url();
    let token = cfg.resolve_stable_audio_token();
    let timeout_s = cfg.stable_audio.timeout_s.max(30);
    let client = build_http_client(timeout_s)?;
    let headers = auth_headers(token.as_deref())?;
    let url = format!("{base_url}/v1/audio/generate");
    let seed_i64 = (base_seed & ((1u64 << 31) - 1)) as i64;
    let payload = build_sa3_payload(
        model_slug,
        prompt,
        negative_prompt,
        duration_s,
        steps,
        cfg_scale,
        seed_i64,
        n,
        init_noise_level,
        inpaint_start_s,
        inpaint_end_s,
    );

    let resp = if let Some(media) = audio_ref {
        let (bytes, filename, mime) = read_local_or_url_audio(&client, media).await?;
        let field_name = if inpaint_start_s.is_some() || inpaint_end_s.is_some() {
            "inpaint_audio"
        } else {
            "init_audio"
        };
        let part = Part::bytes(bytes)
            .file_name(filename)
            .mime_str(&mime)
            .map_err(|e| Error::other(format!("invalid audio MIME {mime}: {e}")))?;
        let form = Form::new()
            .text("payload", payload.to_string())
            .part(field_name, part);
        client
            .post(&url)
            .headers(headers)
            .multipart(form)
            .send()
            .await
    } else {
        client
            .post(&url)
            .headers(headers)
            .json(&payload)
            .send()
            .await
    }
    .map_err(|e| {
        Error::other(format!(
            "could not reach Stable Audio 3 server at {url} ({e}) — start `sa3_server.py` on port 8816 or set IMAGINARIUM_STABLE_AUDIO_URL"
        ))
    })?;

    let status = resp.status();
    let ct = resp
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let raw = resp.bytes().await?.to_vec();
    if !status.is_success() {
        return Err(Error::Upstream {
            status: status.as_u16(),
            body: format!(
                "Stable Audio 3 failed: {}",
                String::from_utf8_lossy(&raw)
                    .chars()
                    .take(400)
                    .collect::<String>()
            ),
        });
    }
    let parts = extract_audio_parts(&raw, &ct);
    if parts.is_empty() {
        return Err(Error::other("Stable Audio 3 returned empty audio response"));
    }
    Ok(parts
        .into_iter()
        .enumerate()
        .map(|(i, (bytes, ext))| GeneratedTake {
            bytes,
            ext,
            seed: Some(base_seed.wrapping_add(i as u64)),
        })
        .collect())
}

#[allow(clippy::too_many_arguments)]
fn persist_audio_job(
    mode: JobMode,
    model: ModelId,
    prompt_summary: &str,
    takes: Vec<GeneratedTake>,
    est_dur: f64,
    mut extra_meta: Value,
    library: &Library,
    store: Option<&JobStore>,
) -> Result<JobResult> {
    if takes.is_empty() {
        return Err(Error::other("audio generation produced zero takes"));
    }
    let job_id = JobId::new();
    let now = Utc::now();
    let dir = library.ensure_job_dir(&job_id)?;
    let est = estimate_open_audio(model, est_dur, takes.len() as u32);

    let mut assets = Vec::with_capacity(takes.len());
    let mut takes_meta = Vec::with_capacity(takes.len());

    for (idx, take) in takes.into_iter().enumerate() {
        let filename = format!("{idx:02}.{}", take.ext);
        let out_path = dir.join(&filename);
        std::fs::write(&out_path, &take.bytes)?;
        let dur_s = probe_audio_duration_fallback(&out_path, &take.bytes);
        takes_meta.push(json!({
            "index": idx,
            "file": filename,
            "seed": take.seed,
            "duration_s": dur_s,
            "bytes": take.bytes.len(),
        }));
        assets.push(Asset {
            id: AssetId::new(),
            kind: AssetKind::Audio,
            local_path: Some(out_path.display().to_string()),
            content_url: Some(Library::content_url(&job_id, idx)),
            upstream_url: None,
            file_id: None,
            public_url: None,
            mime_type: Some(library::mime_for_ext(take.ext).to_string()),
        });
    }

    if let Some(obj) = extra_meta.as_object_mut() {
        obj.insert("job_id".into(), json!(job_id.as_str()));
        obj.insert("mode".into(), json!(mode.as_str()));
        obj.insert("model".into(), json!(model.as_str()));
        obj.insert("takes".into(), Value::Array(takes_meta));
        obj.insert("created_at".into(), json!(now.to_rfc3339()));
    }
    let _ = library.write_meta(&dir, &extra_meta);
    let _ = library.write_prompt(&dir, prompt_summary);

    let result = JobResult {
        ok: true,
        job_id,
        upstream_request_id: None,
        status: JobStatus::Done,
        mode,
        model: model.as_str().into(),
        assets,
        usage: Some(UsageInfo {
            estimated_usd: Some(est.estimated_usd),
            upstream_ticks: None,
        }),
        error: None,
        error_type: None,
        created_at: now,
        completed_at: Some(Utc::now()),
        prompt: Some(prompt_summary.to_string()),
    };
    if let Some(db) = store {
        db.upsert_result(&result)?;
    }
    info!(
        job_id = %result.job_id,
        model = %result.model,
        takes = result.assets.len(),
        "open-weight audio generation completed"
    );
    Ok(result)
}

fn build_http_client(timeout_s: u64) -> Result<Client> {
    Ok(Client::builder()
        .user_agent(USER_AGENT_VALUE)
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(timeout_s))
        .build()?)
}

fn auth_headers(token: Option<&str>) -> Result<HeaderMap> {
    let mut h = HeaderMap::new();
    h.insert(USER_AGENT, HeaderValue::from_static(USER_AGENT_VALUE));
    if let Some(tok) = token {
        let val = HeaderValue::from_str(&format!("Bearer {tok}")).map_err(|_| {
            Error::config("open-audio bearer token contains illegal HTTP header characters")
        })?;
        h.insert(AUTHORIZATION, val);
    }
    Ok(h)
}

fn normalize_audio_format(fmt: Option<&str>, default: &'static str) -> &'static str {
    match fmt.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        Some("mp3") => "mp3",
        Some("flac") => "flac",
        Some("wav") => "wav",
        _ => default,
    }
}

fn detect_audio_ext(bytes: &[u8], content_type: &str) -> &'static str {
    if bytes.starts_with(b"RIFF") {
        "wav"
    } else if bytes.starts_with(b"fLaC") {
        "flac"
    } else if bytes.starts_with(b"ID3")
        || (bytes.len() >= 2 && bytes[0] == 0xFF && (bytes[1] & 0xE0) == 0xE0)
        || content_type.contains("mpeg")
        || content_type.contains("mp3")
    {
        "mp3"
    } else if content_type.contains("flac") {
        "flac"
    } else {
        "wav"
    }
}

/// Extract one or more audio blobs from either a single audio HTTP response OR a
/// `multipart/mixed` response (used by `acestep.cpp` `/synth` and batched `Stable Audio 3`).
pub fn extract_audio_parts(raw: &[u8], content_type: &str) -> Vec<(Vec<u8>, &'static str)> {
    let ct_lower = content_type.to_ascii_lowercase();
    if let Some(boundary) = parse_multipart_boundary(content_type) {
        let delim = format!("--{boundary}");
        let delim_bytes = delim.as_bytes();
        let mut out = Vec::new();
        let mut pos = 0usize;
        while let Some(found) = find_subslice(&raw[pos..], delim_bytes) {
            let part_start = pos + found + delim_bytes.len();
            if part_start + 2 <= raw.len() && &raw[part_start..part_start + 2] == b"--" {
                break;
            }
            let next_pos = find_subslice(&raw[part_start..], delim_bytes)
                .map(|rel| part_start + rel)
                .unwrap_or(raw.len());
            let mut slice = &raw[part_start..next_pos];
            if let Some(stripped) = slice.strip_prefix(b"\r\n") {
                slice = stripped;
            } else if let Some(stripped) = slice.strip_prefix(b"\n") {
                slice = stripped;
            }
            let (hdr_bytes, mut body) = if let Some(sep) = find_subslice(slice, b"\r\n\r\n") {
                (&slice[..sep], &slice[sep + 4..])
            } else if let Some(sep) = find_subslice(slice, b"\n\n") {
                (&slice[..sep], &slice[sep + 2..])
            } else {
                pos = next_pos;
                continue;
            };
            if let Some(stripped) = body.strip_suffix(b"\r\n") {
                body = stripped;
            } else if let Some(stripped) = body.strip_suffix(b"\n") {
                body = stripped;
            }
            let hdr_str = String::from_utf8_lossy(hdr_bytes).to_ascii_lowercase();
            // Skip `.vae` latent or JSON metadata parts in `multipart/mixed` responses.
            let is_audio_part = hdr_str.contains("audio/")
                || body.starts_with(b"RIFF")
                || body.starts_with(b"ID3")
                || body.starts_with(b"fLaC");
            if is_audio_part && !body.is_empty() {
                let ext = detect_audio_ext(body, &hdr_str);
                out.push((body.to_vec(), ext));
            }
            pos = next_pos;
        }
        return out;
    }

    if raw.is_empty() {
        return Vec::new();
    }
    vec![(raw.to_vec(), detect_audio_ext(raw, &ct_lower))]
}

fn parse_multipart_boundary(content_type: &str) -> Option<String> {
    let lower = content_type.to_ascii_lowercase();
    if !lower.contains("multipart/") {
        return None;
    }
    for param in content_type.split(';').skip(1) {
        let trimmed = param.trim();
        if let Some((k, v)) = trimmed.split_once('=') {
            if k.trim().eq_ignore_ascii_case("boundary") {
                let b = v.trim().trim_matches('"').trim();
                if !b.is_empty() {
                    return Some(b.to_string());
                }
            }
        }
    }
    None
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

async fn read_local_or_url_audio(
    _client: &Client,
    media: &MediaRef,
) -> Result<(Vec<u8>, String, String)> {
    match media {
        MediaRef::Path { path } => {
            let p = Path::new(path);
            let data = std::fs::read(p)
                .map_err(|e| Error::other(format!("read reference audio {}: {e}", p.display())))?;
            let name = p
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("reference.wav")
                .to_string();
            let ext = detect_audio_ext(&data, "");
            Ok((data, name, library::mime_for_ext(ext).to_string()))
        }
        MediaRef::Url { url } => {
            let (data, ct) = library::fetch_safe_external_media_url(
                url,
                "audio/wav",
                library::IMPORT_MAX_BYTES,
            )
            .await?;
            let ext = detect_audio_ext(&data, &ct);
            Ok((
                data,
                format!("reference.{ext}"),
                library::mime_for_ext(ext).to_string(),
            ))
        }
        MediaRef::FileId { file_id } => Err(Error::invalid_mode(format!(
            "xAI file_id ({file_id}) cannot be sent to open-weight audio servers; pass library:{{job_id}} or local file path"
        ))),
    }
}

fn probe_audio_duration_fallback(path: &Path, bytes: &[u8]) -> Option<f64> {
    if bytes.len() >= 44 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE" {
        let mut pos = 12usize;
        let mut byte_rate = 0u32;
        while pos + 8 <= bytes.len() {
            let id = &bytes[pos..pos + 4];
            let size = u32::from_le_bytes(bytes[pos + 4..pos + 8].try_into().ok()?) as usize;
            let start = pos + 8;
            let end = start.saturating_add(size).min(bytes.len());
            if id == b"fmt " && end - start >= 16 {
                byte_rate = u32::from_le_bytes(bytes[start + 8..start + 12].try_into().ok()?);
            } else if id == b"data" && byte_rate > 0 {
                return Some((end - start) as f64 / f64::from(byte_rate));
            }
            pos = start.saturating_add(size + (size & 1));
        }
    }
    crate::craft_video::probe_media(path)
        .ok()
        .map(|p| p.duration_s)
        .filter(|&d| d > 0.0)
}

fn random_seed_u64() -> u64 {
    let nanos = Utc::now().timestamp_nanos_opt().unwrap_or(7) as u64;
    (nanos ^ (nanos >> 17)) & ((1u64 << 31) - 1)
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

    fn make_pcm_wav(sample_rate: u32, duration_s: f64) -> Vec<u8> {
        let samples = (f64::from(sample_rate) * duration_s).round() as u32;
        let data_bytes = samples * 2;
        let riff_size = 36 + data_bytes;
        let mut buf = Vec::with_capacity((44 + data_bytes) as usize);
        buf.extend_from_slice(b"RIFF");
        buf.extend_from_slice(&riff_size.to_le_bytes());
        buf.extend_from_slice(b"WAVEfmt ");
        buf.extend_from_slice(&16u32.to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes());
        buf.extend_from_slice(&sample_rate.to_le_bytes());
        buf.extend_from_slice(&(sample_rate * 2).to_le_bytes());
        buf.extend_from_slice(&2u16.to_le_bytes());
        buf.extend_from_slice(&16u16.to_le_bytes());
        buf.extend_from_slice(b"data");
        buf.extend_from_slice(&data_bytes.to_le_bytes());
        buf.resize(44 + data_bytes as usize, 0);
        buf
    }

    async fn spawn_mock_http<F>(handler: F) -> String
    where
        F: Fn(String, String) -> (String, String, Vec<u8>) + Send + Sync + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handler = Arc::new(handler);
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let h = Arc::clone(&handler);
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
                            if buf.len() >= he + content_len.unwrap_or(0) {
                                break;
                            }
                        }
                    }
                    let raw = String::from_utf8_lossy(&buf).to_string();
                    let first_line = raw.lines().next().unwrap_or("").to_string();
                    let body_str = header_end
                        .map(|he| String::from_utf8_lossy(&buf[he..]).to_string())
                        .unwrap_or_default();
                    let (status, ctype, resp_body) = h(first_line, body_str);
                    let header = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        resp_body.len()
                    );
                    let _ = sock.write_all(header.as_bytes()).await;
                    let _ = sock.write_all(&resp_body).await;
                });
            }
        });
        format!("http://{addr}")
    }

    #[test]
    fn linters_catch_music3_and_sa3_gotchas() {
        let w = lint_music3_prompt("dark indie pop", Some("[Verse] Hello world"));
        assert_eq!(w.len(), 2);
        assert!(w.iter().any(|m| m.contains("Global Metadata")));
        assert!(w.iter().any(|m| m.contains("same line")));

        let clean =
            "### Global Metadata\nIndie pop\n### Vocal Details\nBreathy\n### Arrangement\nIntro";
        assert!(lint_music3_prompt(clean, Some("[Verse]\nHello world")).is_empty());

        let w_sfx = lint_sa3_prompt(ModelId::StableAudio3SmallSfx, "heavy wooden door slam");
        assert_eq!(w_sfx.len(), 1);
        assert!(lint_sa3_prompt(
            ModelId::StableAudio3SmallSfx,
            "TrackType: SFX, heavy wooden door slam"
        )
        .is_empty());
    }

    #[tokio::test]
    async fn music3_sglang_omni_multi_take_seed_sweep_and_contract() {
        let seen_bodies: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let seen_c = Arc::clone(&seen_bodies);
        let wav = make_pcm_wav(8000, 1.5);
        let base = spawn_mock_http(move |first, body| {
            if first.starts_with("POST /v1/audio/speech") {
                let v: Value = serde_json::from_str(&body).unwrap();
                seen_c.lock().unwrap().push(v);
                ("200 OK".into(), "audio/wav".into(), wav.clone())
            } else {
                (
                    "404 Not Found".into(),
                    "text/plain".into(),
                    b"nope".to_vec(),
                )
            }
        })
        .await;

        let tmp = tempfile::tempdir().unwrap();
        let mut cfg = Config::default();
        cfg.minimax_music.base_url = base;
        let lib = Library::new(tmp.path().join("lib"));
        let store = JobStore::open(&tmp.path().join("jobs.db")).unwrap();

        let res = music_generate(
            &cfg,
            MusicGenerateRequest {
                model: ModelId::MinimaxMusic3,
                style: "### Global Metadata\nDark Nordic indie pop\n### Vocal Details\nBreathy female\n### Arrangement\nSparse piano".into(),
                lyrics: Some("[Verse]\nCopper wire in the rain".into()),
                instrumental: false,
                duration_s: Some(120.0),
                bpm: None,
                key_scale: None,
                time_signature: None,
                vocal_language: None,
                n: 2,
                seed: Some(42),
                steps: None,
                thinking: None,
                reference_audio: None,
                continue_job: None,
                init_noise_level: None,
                repaint_start_s: None,
                repaint_end_s: None,
                output_format: None,
            },
            &lib,
            Some(&store),
        )
        .await
        .unwrap();

        assert_eq!(res.status, JobStatus::Done);
        assert_eq!(res.mode, JobMode::MusicGenerate);
        assert_eq!(res.assets.len(), 2);
        let payloads = seen_bodies.lock().unwrap();
        assert_eq!(payloads.len(), 2);
        let mut seeds: Vec<u64> = payloads
            .iter()
            .map(|p| p["seed"].as_u64().unwrap())
            .collect();
        seeds.sort();
        assert_eq!(seeds, vec![42, 43]);
        for p in payloads.iter() {
            assert_eq!(p["max_new_tokens"], 3000); // 120s * 25 Hz
            assert_eq!(p["stream"], false);
            assert!(p.get("temperature").is_none());
            assert!(p.get("voice").is_none());
            assert!(p.get("speed").is_none());
        }
    }

    #[tokio::test]
    async fn acestep_python_release_poll_and_download() {
        let polls = Arc::new(AtomicUsize::new(0));
        let p_c = Arc::clone(&polls);
        let wav = make_pcm_wav(8000, 1.0);
        let base = spawn_mock_http(move |first, _body| {
            if first.starts_with("GET /props") {
                ("404 Not Found".into(), "text/plain".into(), b"no".to_vec())
            } else if first.starts_with("POST /release_task") {
                (
                    "200 OK".into(),
                    "application/json".into(),
                    json!({"data": {"task_id": "ace-job-99"}, "code": 200})
                        .to_string()
                        .into_bytes(),
                )
            } else if first.starts_with("POST /query_result") {
                let c = p_c.fetch_add(1, Ordering::SeqCst);
                let st = if c == 0 { 0 } else { 1 };
                let res_str = json!([{"file": "/v1/audio?path=track0.wav"}]).to_string();
                (
                    "200 OK".into(),
                    "application/json".into(),
                    json!({"data": [{"task_id": "ace-job-99", "status": st, "result": res_str}]})
                        .to_string()
                        .into_bytes(),
                )
            } else if first.starts_with("GET /v1/audio") {
                ("200 OK".into(), "audio/wav".into(), wav.clone())
            } else {
                ("404 Not Found".into(), "text/plain".into(), b"404".to_vec())
            }
        })
        .await;

        let tmp = tempfile::tempdir().unwrap();
        let mut cfg = Config::default();
        cfg.acestep.base_url = base;
        cfg.poll.interval_ms = 100;
        let lib = Library::new(tmp.path().join("lib"));

        let res = music_generate(
            &cfg,
            MusicGenerateRequest {
                model: ModelId::AceStep15Xl,
                style: "atmospheric synthwave with warm analog pads".into(),
                lyrics: None,
                instrumental: true,
                duration_s: Some(30.0),
                bpm: Some(112),
                key_scale: Some("Am".into()),
                time_signature: Some("4/4".into()),
                vocal_language: Some("en".into()),
                n: 1,
                seed: Some(7),
                steps: Some(8),
                thinking: Some(true),
                reference_audio: None,
                continue_job: None,
                init_noise_level: None,
                repaint_start_s: None,
                repaint_end_s: None,
                output_format: Some("wav".into()),
            },
            &lib,
            None,
        )
        .await
        .unwrap();

        assert_eq!(res.status, JobStatus::Done);
        assert_eq!(res.assets.len(), 1);
    }

    #[test]
    fn acemusic_flash_payload_and_instrumental_section_tags() {
        let mut cfg = Config::default();
        cfg.ace_music_flash.default_music_temperature = Some(1.15);

        let inst_lyrics = "[Intro - Filtered Acid Pulse]\naccidental sung line\n\n[Breakdown - Sub-Bass Only]\n\n[Drop 2 - Chopped Breakcore Glitches]";
        assert_eq!(
            format_acemusic_flash_lyrics(Some(inst_lyrics), true),
            "[Intro - Filtered Acid Pulse]\n\n[Breakdown - Sub-Bass Only]\n\n[Drop 2 - Chopped Breakcore Glitches]"
        );
        assert_eq!(format_acemusic_flash_lyrics(None, true), "");

        let req = MusicGenerateRequest {
            model: ModelId::AceMusicV1Flash,
            style: "Dark industrial electro-techno instrumental, 128 BPM".into(),
            lyrics: Some(inst_lyrics.into()),
            instrumental: true,
            duration_s: Some(150.0),
            bpm: Some(128),
            key_scale: Some("F minor".into()),
            time_signature: Some("4/4".into()),
            vocal_language: None,
            n: 2,
            seed: Some(101),
            steps: None,
            thinking: Some(true),
            reference_audio: None,
            continue_job: None,
            init_noise_level: None,
            repaint_start_s: None,
            repaint_end_s: None,
            output_format: Some("wav".into()),
        };
        let payload = build_acemusic_flash_payload(&req, &cfg, 101, 2);
        assert_eq!(payload["bpm"], 128);
        assert_eq!(payload["keyscale"], "F minor");
        assert_eq!(payload["timesignature"], 4);
        assert_eq!(payload["duration"], 150.0);
        assert_eq!(payload["abc"], true);
        assert_eq!(payload["batch"], 2);
        assert_eq!(payload["streaming"], false);
        assert!(payload["lyrics"]
            .as_str()
            .unwrap()
            .contains("[Drop 2 - Chopped Breakcore Glitches]"));
        assert!(!payload["lyrics"]
            .as_str()
            .unwrap()
            .contains("accidental sung line"));
        assert!(
            (payload["sampling"]["music"]["temperature"]
                .as_f64()
                .unwrap()
                - 1.15)
                .abs()
                < 1e-5
        );
    }

    #[tokio::test]
    async fn acemusic_flash_e2e_batch_mock_http() {
        let wav = make_pcm_wav(48000, 0.25);
        let poll_count = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let poll_count_cl = poll_count.clone();
        let base = spawn_mock_http(move |first, body| {
            if first.starts_with("POST /api/sessions") {
                let v: Value = serde_json::from_str(&body).unwrap();
                assert_eq!(v["batch"], 2);
                assert_eq!(v["bpm"], 134);
                (
                    "200 OK".into(),
                    "application/json".into(),
                    json!({
                        "id": "sess-1",
                        "status": "running",
                        "batch": ["sess-1", "sess-2"]
                    })
                    .to_string()
                    .into_bytes(),
                )
            } else if first.starts_with("GET /api/sessions/sess-1/wav")
                || first.starts_with("GET /api/sessions/sess-2/wav")
            {
                ("200 OK".into(), "audio/wav".into(), wav.clone())
            } else if first.starts_with("GET /api/sessions/sess-1") {
                let c = poll_count_cl.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let st = if c == 0 { "running" } else { "complete" };
                (
                    "200 OK".into(),
                    "application/json".into(),
                    json!({"id": "sess-1", "status": st})
                        .to_string()
                        .into_bytes(),
                )
            } else if first.starts_with("GET /api/sessions/sess-2") {
                (
                    "200 OK".into(),
                    "application/json".into(),
                    json!({"id": "sess-2", "status": "complete"})
                        .to_string()
                        .into_bytes(),
                )
            } else {
                ("404 Not Found".into(), "text/plain".into(), b"404".to_vec())
            }
        })
        .await;

        let tmp = tempfile::tempdir().unwrap();
        let mut cfg = Config::default();
        cfg.ace_music_flash.base_url = base;
        cfg.poll.interval_ms = 100;
        let lib = Library::new(tmp.path().join("lib"));

        let res = music_generate(
            &cfg,
            MusicGenerateRequest {
                model: ModelId::AceMusicV1Flash,
                style: "Nocturnal UK future garage and glitch IDM, 134 BPM".into(),
                lyrics: Some("[Intro - Rain Static]\n\n[Drop - Swung 2-Step]".into()),
                instrumental: true,
                duration_s: Some(150.0),
                bpm: Some(134),
                key_scale: Some("C minor".into()),
                time_signature: Some("4/4".into()),
                vocal_language: None,
                n: 2,
                seed: Some(202),
                steps: None,
                thinking: Some(true),
                reference_audio: None,
                continue_job: None,
                init_noise_level: None,
                repaint_start_s: None,
                repaint_end_s: None,
                output_format: Some("wav".into()),
            },
            &lib,
            None,
        )
        .await
        .unwrap();

        assert_eq!(res.status, JobStatus::Done);
        assert_eq!(res.model, "ace-music-v1-flash");
        assert_eq!(res.assets.len(), 2);
        assert!(res.assets[0]
            .local_path
            .as_deref()
            .unwrap()
            .ends_with("00.wav"));
        assert!(res.assets[1]
            .local_path
            .as_deref()
            .unwrap()
            .ends_with("01.wav"));
    }

    #[tokio::test]
    async fn acestep_cpp_auto_detect_lm_and_multipart_synth() {
        let wav = make_pcm_wav(8000, 1.0);
        let mut multipart = Vec::new();
        multipart.extend_from_slice(b"--acebound\r\nContent-Type: audio/wav\r\n\r\n");
        multipart.extend_from_slice(&wav);
        multipart.extend_from_slice(
            b"\r\n--acebound\r\nContent-Type: application/octet-stream\r\n\r\nLATENT_BYTES\r\n--acebound--\r\n",
        );

        let base = spawn_mock_http(move |first, _body| {
            if first.starts_with("GET /props") {
                (
                    "200 OK".into(),
                    "application/json".into(),
                    json!({"models": ["acestep-v15-turbo-Q8_0.gguf"]})
                        .to_string()
                        .into_bytes(),
                )
            } else if first.starts_with("POST /lm") {
                (
                    "200 OK".into(),
                    "application/json".into(),
                    json!({"id": "lm-job-1"}).to_string().into_bytes(),
                )
            } else if first.starts_with("GET /job?id=lm-job-1&result=1") {
                (
                    "200 OK".into(),
                    "application/json".into(),
                    json!([{"caption": "synthwave", "audio_codes": "1,2,3"}])
                        .to_string()
                        .into_bytes(),
                )
            } else if first.starts_with("GET /job?id=lm-job-1") {
                (
                    "200 OK".into(),
                    "application/json".into(),
                    json!({"status": "done"}).to_string().into_bytes(),
                )
            } else if first.starts_with("POST /synth") {
                (
                    "200 OK".into(),
                    "application/json".into(),
                    json!({"id": "synth-job-1"}).to_string().into_bytes(),
                )
            } else if first.starts_with("GET /job?id=synth-job-1&result=1") {
                (
                    "200 OK".into(),
                    "multipart/mixed; boundary=acebound".into(),
                    multipart.clone(),
                )
            } else if first.starts_with("GET /job?id=synth-job-1") {
                (
                    "200 OK".into(),
                    "application/json".into(),
                    json!({"status": "done"}).to_string().into_bytes(),
                )
            } else {
                ("404 Not Found".into(), "text/plain".into(), b"404".to_vec())
            }
        })
        .await;

        let tmp = tempfile::tempdir().unwrap();
        let mut cfg = Config::default();
        cfg.acestep.base_url = base;
        let lib = Library::new(tmp.path().join("lib"));

        let res = music_generate(
            &cfg,
            MusicGenerateRequest {
                model: ModelId::AceStep15,
                style: "lo-fi beats".into(),
                lyrics: None,
                instrumental: true,
                duration_s: Some(20.0),
                bpm: None,
                key_scale: None,
                time_signature: None,
                vocal_language: None,
                n: 1,
                seed: Some(11),
                steps: None,
                thinking: Some(true),
                reference_audio: None,
                continue_job: None,
                init_noise_level: None,
                repaint_start_s: None,
                repaint_end_s: None,
                output_format: None,
            },
            &lib,
            None,
        )
        .await
        .unwrap();

        assert_eq!(res.status, JobStatus::Done);
        assert_eq!(res.assets.len(), 1);
        let saved = std::fs::read(res.assets[0].local_path.as_ref().unwrap()).unwrap();
        assert!(saved.starts_with(b"RIFF"));
    }

    #[tokio::test]
    async fn stable_audio_3_sfx_multipart_batch_extracts_all_takes() {
        let wav1 = make_pcm_wav(8000, 0.5);
        let wav2 = make_pcm_wav(8000, 0.75);
        let mut multipart = Vec::new();
        multipart.extend_from_slice(b"--sa3b\r\nContent-Type: audio/wav\r\n\r\n");
        multipart.extend_from_slice(&wav1);
        multipart.extend_from_slice(b"\r\n--sa3b\r\nContent-Type: audio/wav\r\n\r\n");
        multipart.extend_from_slice(&wav2);
        multipart.extend_from_slice(b"\r\n--sa3b--\r\n");

        let base = spawn_mock_http(move |first, body| {
            if first.starts_with("POST /v1/audio/generate") {
                let v: Value = serde_json::from_str(&body).unwrap();
                assert_eq!(v["model"], "small-sfx");
                assert_eq!(v["batch_size"], 2);
                (
                    "200 OK".into(),
                    "multipart/mixed; boundary=sa3b".into(),
                    multipart.clone(),
                )
            } else {
                ("404 Not Found".into(), "text/plain".into(), b"404".to_vec())
            }
        })
        .await;

        let tmp = tempfile::tempdir().unwrap();
        let mut cfg = Config::default();
        cfg.stable_audio.base_url = base;
        let lib = Library::new(tmp.path().join("lib"));

        let res = sfx_generate(
            &cfg,
            SfxGenerateRequest {
                model: ModelId::StableAudio3SmallSfx,
                prompt: "TrackType: SFX, heavy steel vault door slamming shut with low sub boom"
                    .into(),
                negative_prompt: None,
                duration_s: 4.0,
                steps: Some(8),
                cfg_scale: Some(1.0),
                n: 2,
                seed: Some(99),
                init_audio: None,
                init_noise_level: None,
                inpaint_start_s: None,
                inpaint_end_s: None,
            },
            &lib,
            None,
        )
        .await
        .unwrap();

        assert_eq!(res.status, JobStatus::Done);
        assert_eq!(res.mode, JobMode::SfxGenerate);
        assert_eq!(res.assets.len(), 2);
    }
}
