//! Native Rust Gemini `FFLF` / `Img2Vid` Multi-Image & Mixed-Clip Auto-Prompt Batcher.
//!
//! Clean-room MIT Rust port adapted from `ComfyUI-MiniMaxH3-Experiment/conditioning/{gemini_batch,prompt_selector,flf_chain,video_flow}.py`
//! and `prompt_selector_prompts.json` (`Copyright (c) 2026 kentskooking`, MIT License):
//! - Stage-A multimodal Gemini pair generation (`outgoing[i] -> incoming[j]`, bounded concurrency 6,
//!   retry backoff, `"thought": true` filtering, `JobStore` spend ledger, WAL SQLite per-pair SHA-256 cache).
//! - Stage-B post-cache assembly (`lora_trigger` prefixing like `"AnimateDiff, "` / `"Anim2D, "`,
//!   `shared_audio_prompt` suffixing, and optional `H3-Context-IR` `FL2VA`/`I2VA` 3-section wrapping).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use reqwest::header::{HeaderMap, HeaderValue, CONTENT_TYPE, USER_AGENT};
use reqwest::redirect::Policy;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio::sync::Semaphore;

use crate::config::Config;
use crate::craft_video::{extract_frame, probe_media, FramePosition};
use crate::error::{Error, Result};
use crate::jobs::JobStore;
use crate::library::{parse_library_ref, resolve_job_asset, Library};
use crate::minimax_omni::MinimaxOmniClient;
use crate::types::MediaRef;
use crate::video_forge::h3_timeline::{floor_h3_frames, H3_FPS};

const RAW_PROMPT_PRESETS_JSON: &str = include_str!("prompt_selector_prompts.json");
const USER_AGENT_VALUE: &str = concat!("Imaginarium-RS/", env!("CARGO_PKG_VERSION"));
const GEMINI_BATCH_CONCURRENCY: usize = 6;
pub const DEFAULT_GEMINI_AUTOPROMPT_MODEL: &str = "gemini-3.8-flash";
const DEFAULT_GEMINI_SEED: u64 = 1_255_905_778;
const DEFAULT_MAX_OUTPUT_TOKENS: u32 = 32_768;

/// Built-in H3 system prompt presets (`prompt_selector_prompts.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum H3SystemPromptPreset {
    /// Two-image `Start -> End` frame-to-frame transition prompt expansion (`"FFLF System Prompt"`).
    Fflf,
    /// Single-image open-ended action extrapolation (`"Img2Vid System Prompt"`).
    Img2Vid,
    /// Custom user-supplied system prompt text.
    Custom(String),
}

impl H3SystemPromptPreset {
    pub fn parse(raw: &str) -> Result<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "fflf" | "flf" | "fflf system prompt" => Ok(Self::Fflf),
            "img2vid" | "i2v" | "img2vid system prompt" => Ok(Self::Img2Vid),
            _ => Ok(Self::Custom(raw.to_string())),
        }
    }

    pub fn resolve_text(&self) -> Result<String> {
        let doc: Value = serde_json::from_str(RAW_PROMPT_PRESETS_JSON).map_err(|e| {
            Error::other(format!("parse embedded prompt_selector_prompts.json: {e}"))
        })?;
        match self {
            Self::Fflf => doc
                .get("FFLF System Prompt")
                .and_then(Value::as_str)
                .map(str::to_string)
                .ok_or_else(|| Error::other("missing FFLF System Prompt in embedded JSON")),
            Self::Img2Vid => doc
                .get("Img2Vid System Prompt")
                .and_then(Value::as_str)
                .map(str::to_string)
                .ok_or_else(|| Error::other("missing Img2Vid System Prompt in embedded JSON")),
            Self::Custom(text) => {
                let t = text.trim();
                if t.is_empty() {
                    Err(Error::invalid_mode(
                        "custom H3 system prompt cannot be empty",
                    ))
                } else {
                    Ok(t.to_string())
                }
            }
        }
    }
}

/// Strict allowlist validator for Gemini auto-prompt model slugs (prevents URL path injection).
pub fn resolve_gemini_autoprompt_model(raw: Option<&str>) -> Result<&'static str> {
    let s = raw.unwrap_or("").trim().to_ascii_lowercase();
    match s.as_str() {
        "" | "default" | "flash" | "3.8-flash" | "gemini-3.8-flash" => {
            Ok(DEFAULT_GEMINI_AUTOPROMPT_MODEL)
        }
        "3.7-flash" | "gemini-3.7-flash" => Ok("gemini-3.7-flash"),
        "3.5-flash" | "gemini-3.5-flash" => Ok("gemini-3.5-flash"),
        "3.1-pro" | "pro" | "gemini-3.1-pro-preview" => Ok("gemini-3.1-pro-preview"),
        "3.1-flash-lite" | "flash-lite" | "gemini-3.1-flash-lite-preview" => {
            Ok("gemini-3.1-flash-lite-preview")
        }
        "neon" | "4-neon" | "gemini-4-neon" => Ok("gemini-4-neon"),
        "argon" | "4-argon" | "gemini-4-argon" => Ok("gemini-4-argon"),
        "carbon" | "4-carbon" | "gemini-4-carbon" => Ok("gemini-4-carbon"),
        "2.5-flash" | "gemini-2.5-flash" => Ok("gemini-2.5-flash"),
        other => Err(Error::invalid_mode(format!(
            "unsupported Gemini autoprompt model '{other}' (use gemini-3.8-flash, gemini-3.7-flash, gemini-3.5-flash, gemini-3.1-pro-preview, gemini-3.1-flash-lite-preview, or gemini-4-neon)"
        ))),
    }
}

/// Request payload for [`run_h3_gemini_autoprompt_batch`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct H3GeminiBatchRequest {
    /// Ordered media anchors (`1..=100` still images and/or video clips as `library:{job_id}` or local paths).
    /// - `1` anchor runs single-image `Img2Vid`.
    /// - `>= 2` anchors run `N - 1` `FFLF` transitions (`N` when `loop_all == true`, closing `N -> 1`).
    pub anchors: Vec<MediaRef>,
    /// Close `anchor[N-1] -> anchor[0]` when `anchors.len() >= 2`.
    #[serde(default)]
    pub loop_all: bool,
    /// Optional explicit preset (`None` auto-selects `Img2Vid` for 1 anchor, `Fflf` for `>= 2`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<H3SystemPromptPreset>,
    /// Shared director's note applied to all pairs when `use_shared_guidance == true`.
    #[serde(default)]
    pub use_shared_guidance: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared_guidance: Option<String>,
    /// Per-transition director notes (`0..anchors.len()-1`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pair_guidances: Vec<String>,
    /// Optional director note specifically for the `N -> 1` loop-closing transition.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loop_guidance: Option<String>,
    /// Stage-B LoRA trigger word prefixed post-cache (e.g. `"AnimateDiff, "` or `"Anim2D, "`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lora_trigger: Option<String>,
    /// Stage-B shared soundtrack / soundscape description appended post-cache.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared_audio_prompt: Option<String>,
    /// Optional clip duration (`seconds`) to wrap Stage-B output in official 3-section `H3-Context-IR` `FL2VA`/`I2VA` headers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wrap_h3_fl2va_duration_s: Option<f64>,
    /// Gemini model slug (`default = "gemini-3.8-flash"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Thinking level (`"DEFAULT" | "MINIMAL" | "LOW" | "MEDIUM" | "HIGH"`, default `"LOW"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking_level: Option<String>,
    /// Deterministic Gemini seed (`0` omits seed; default `1255905778`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<u64>,
    /// Bypass SQLite cache lookup and force fresh Gemini generation.
    #[serde(default)]
    pub force_refresh: bool,
}

/// Generated transition/clip prompt for one slot in [`H3GeminiBatchReport`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct H3GeminiPairPrompt {
    pub pair_index: usize,
    pub from_anchor: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_anchor: Option<usize>,
    pub is_closing_loop: bool,
    pub cache_hit: bool,
    pub cache_key: String,
    /// Raw single-paragraph output returned by Gemini (Stage A).
    pub raw_gemini_paragraph: String,
    /// Final H3-ready prompt after Stage-B `lora_trigger`, `shared_audio_prompt`, and optional `H3-Context-IR` header wrapping.
    pub final_h3_prompt: String,
    pub total_tokens: u64,
}

/// Complete batch report from [`run_h3_gemini_autoprompt_batch`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct H3GeminiBatchReport {
    pub model: String,
    pub cache_hits: usize,
    pub cache_misses: usize,
    pub total_tokens_billed: u64,
    pub estimated_usd: f64,
    pub prompts: Vec<H3GeminiPairPrompt>,
}

/// Compose the Stage-A instruction string sent to Gemini (`system_prompt` + optional `USER INPUT:`).
pub fn compose_gemini_pair_instruction(system_prompt: &str, guidance: &str) -> String {
    let sys = system_prompt.trim_end();
    let g = guidance.trim();
    if g.is_empty() {
        sys.to_string()
    } else {
        format!("{sys}\n\nUSER INPUT:\n{g}")
    }
}

/// Compute the deterministic per-pair SHA-256 SQLite cache key.
///
/// Intentionally excludes Stage-B `lora_trigger`, `shared_audio_prompt`, and clip window lengths
/// so retiming windows or swapping LoRA triggers hits cache at `$0.00`.
pub fn compute_gemini_pair_cache_key(
    model_id: &str,
    thinking_level: &str,
    max_output_tokens: u32,
    seed: u64,
    pair_instruction: &str,
    image_1_bytes: &[u8],
    image_2_bytes: Option<&[u8]>,
) -> String {
    let mut h = Sha256::new();
    h.update(b"imaginarium:h3_gemini_pair:v1\0");
    h.update(model_id.as_bytes());
    h.update(b"\0");
    h.update(thinking_level.trim().to_ascii_uppercase().as_bytes());
    h.update(b"\0");
    h.update(max_output_tokens.to_le_bytes());
    h.update(seed.to_le_bytes());
    h.update(pair_instruction.as_bytes());
    h.update(b"\0");
    h.update(Sha256::digest(image_1_bytes));
    if let Some(img2) = image_2_bytes {
        h.update([1u8]);
        h.update(Sha256::digest(img2));
    } else {
        h.update([0u8]);
    }
    hex::encode(h.finalize())
}

/// Apply Stage-B post-cache H3 wrappers (`lora_trigger`, `shared_audio_prompt`, and optional
/// 3-section `base-en.txt` `FL2VA`/`I2VA` alignment header).
pub fn apply_stage_b_h3_wrappers(
    raw_paragraph: &str,
    lora_trigger: Option<&str>,
    shared_audio_prompt: Option<&str>,
    wrap_fl2va_duration_s: Option<f64>,
    has_first: bool,
    has_last: bool,
) -> String {
    let mut visual_body = raw_paragraph.trim().to_string();
    if let Some(trig_raw) = lora_trigger {
        let trig = if trig_raw.trim().is_empty() {
            ""
        } else {
            trig_raw.trim_start()
        };
        if !trig.is_empty() {
            visual_body = if visual_body.is_empty() {
                trig.to_string()
            } else if trig.ends_with(char::is_whitespace) {
                format!("{trig}{visual_body}")
            } else {
                format!("{trig} {visual_body}")
            };
        }
    }

    let audio_clean = shared_audio_prompt.map(str::trim).filter(|s| !s.is_empty());

    if let Some(dur_s) = wrap_fl2va_duration_s.filter(|d| d.is_finite() && *d > 0.0) {
        let header = MinimaxOmniClient::format_h3_fl2va_header(has_first, has_last, dur_s, 1);
        let soundscape =
            audio_clean.unwrap_or("Natural environmental ambience matching the scene.");
        let mut sections = String::new();
        if let Some(hdr) = header {
            sections.push_str(&hdr);
            sections.push_str("\n\n");
        }
        sections.push_str("integrated_multimodal_description: [Shot 1] ");
        sections.push_str(&visual_body);
        sections.push_str("\n\noverall_soundscape: ");
        sections.push_str(soundscape);
        sections.push_str("\n\nnon_diegetic_music: N/A");
        return sections;
    }

    if let Some(aud) = audio_clean {
        if visual_body.is_empty() {
            aud.to_string()
        } else {
            format!("{visual_body}\n\n{aud}")
        }
    } else {
        visual_body
    }
}

struct AnchorEndpoints {
    outgoing_bytes: Vec<u8>,
    outgoing_mime: String,
    incoming_bytes: Vec<u8>,
    incoming_mime: String,
}

fn resolve_local_media_path(media: &MediaRef, library_root: &Path) -> Result<PathBuf> {
    match media {
        MediaRef::Path { path } => {
            if let Some((job_id, idx)) = parse_library_ref(path) {
                return resolve_job_asset(library_root, &job_id, idx).ok_or_else(|| {
                    Error::JobNotFound(format!("library asset not found for '{path}'"))
                });
            }
            let p = PathBuf::from(path);
            if !p.is_file() {
                return Err(Error::invalid_mode(format!(
                    "anchor media file not found: {}",
                    p.display()
                )));
            }
            Ok(p)
        }
        MediaRef::Url { url } => {
            if let Some((job_id, idx)) = parse_library_ref(url) {
                return resolve_job_asset(library_root, &job_id, idx).ok_or_else(|| {
                    Error::JobNotFound(format!("library asset not found for '{url}'"))
                });
            }
            Err(Error::invalid_mode(
                "H3 Gemini autoprompt batcher requires local or library:{job_id} media anchors (import external URLs via `library import` first)",
            ))
        }
        MediaRef::FileId { file_id } => Err(Error::invalid_mode(format!(
            "xAI file_id '{file_id}' cannot be inspected locally; pass library:{{job_id}}"
        ))),
    }
}

pub(crate) struct TempWorkDir(PathBuf);

impl TempWorkDir {
    pub(crate) fn new(prefix: &str) -> Result<Self> {
        let p = std::env::temp_dir().join(format!("{prefix}-{}", ulid::Ulid::new()));
        std::fs::create_dir_all(&p)?;
        Ok(Self(p))
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempWorkDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn extract_video_frame_png_bytes(video_path: &Path, timestamp_s: f64) -> Result<Vec<u8>> {
    let tmp = TempWorkDir::new("imaginarium-vf-frame")?;
    let lib = Library::new(tmp.path().join("lib"));
    let store = JobStore::open(&tmp.path().join("jobs.db"))?;
    let pos = if timestamp_s <= 0.001 {
        FramePosition::First
    } else {
        FramePosition::Timestamp(timestamp_s)
    };
    let job = extract_frame(&lib, &store, video_path, pos, None, None)?;
    let frame_path = job
        .assets
        .first()
        .and_then(|a| a.local_path.as_deref())
        .ok_or_else(|| Error::other("extract_frame returned no local asset"))?;
    std::fs::read(frame_path).map_err(Error::from)
}

fn resolve_anchor_endpoints(media: &MediaRef, library_root: &Path) -> Result<AnchorEndpoints> {
    let path = resolve_local_media_path(media, library_root)?;
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    if matches!(ext.as_str(), "mp4" | "webm" | "mov" | "mkv" | "m4v") {
        let probe = probe_media(&path)?;
        let raw_frames = ((probe.duration_s * H3_FPS).round() as usize).max(1);
        let incoming_png = extract_video_frame_png_bytes(&path, 0.0)?;
        let outgoing_png = if raw_frames >= 5 {
            // Exact final H3-VAE-encoded frame (`snapped - 1` on `5 + 17k` grid)!
            let snapped = floor_h3_frames(raw_frames);
            let out_t = ((snapped - 1) as f64) / H3_FPS;
            extract_video_frame_png_bytes(&path, out_t)?
        } else {
            incoming_png.clone()
        };
        return Ok(AnchorEndpoints {
            outgoing_bytes: outgoing_png,
            outgoing_mime: "image/png".into(),
            incoming_bytes: incoming_png,
            incoming_mime: "image/png".into(),
        });
    }

    let bytes = std::fs::read(&path)?;
    let mime = match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        _ => "image/png",
    }
    .to_string();
    Ok(AnchorEndpoints {
        outgoing_bytes: bytes.clone(),
        outgoing_mime: mime.clone(),
        incoming_bytes: bytes,
        incoming_mime: mime,
    })
}

fn estimate_tokens_usd(model: &str, total_tokens: u64) -> f64 {
    let per_m = if model.contains("flash-lite") {
        0.40
    } else if model.contains("flash") {
        1.50
    } else {
        6.00
    };
    let usd = (total_tokens as f64 * per_m) / 1_000_000.0;
    (usd * 100_000.0).round() / 100_000.0
}

/// Execute a multi-image or mixed-clip Gemini `FFLF` / `Img2Vid` auto-prompt batch with
/// per-pair WAL SQLite caching and `JobStore` spend-ledger accounting.
pub async fn run_h3_gemini_autoprompt_batch(
    cfg: &Config,
    store: &JobStore,
    library: &Library,
    req: &H3GeminiBatchRequest,
) -> Result<H3GeminiBatchReport> {
    if req.anchors.is_empty() || req.anchors.len() > 100 {
        return Err(Error::invalid_mode(format!(
            "H3 Gemini autoprompt batch requires 1..=100 media anchors (got {})",
            req.anchors.len()
        )));
    }
    let model_id = resolve_gemini_autoprompt_model(req.model.as_deref())?;
    let is_single_i2v = req.anchors.len() == 1;
    let preset = req.preset.clone().unwrap_or(if is_single_i2v {
        H3SystemPromptPreset::Img2Vid
    } else {
        H3SystemPromptPreset::Fflf
    });
    let system_prompt = preset.resolve_text()?;
    let thinking_level = req
        .thinking_level
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("LOW")
        .to_ascii_uppercase();
    let seed = req.seed.unwrap_or(DEFAULT_GEMINI_SEED);
    let max_output_tokens = DEFAULT_MAX_OUTPUT_TOKENS;

    let mut endpoints = Vec::with_capacity(req.anchors.len());
    for anchor in &req.anchors {
        endpoints.push(resolve_anchor_endpoints(anchor, &library.root)?);
    }

    struct PlannedPair {
        pair_index: usize,
        from_anchor: usize,
        to_anchor: Option<usize>,
        is_closing_loop: bool,
        instruction: String,
        img1_bytes: Vec<u8>,
        img1_mime: String,
        img2: Option<(Vec<u8>, String)>,
        cache_key: String,
        cached: Option<(String, u64)>,
    }

    let pair_count = if is_single_i2v {
        1
    } else if req.loop_all {
        req.anchors.len()
    } else {
        req.anchors.len() - 1
    };

    let mut planned = Vec::with_capacity(pair_count);
    let mut miss_count = 0usize;

    for idx in 0..pair_count {
        let is_closing_loop = !is_single_i2v && req.loop_all && (idx + 1 == pair_count);
        let to_anchor = if is_single_i2v {
            None
        } else {
            Some((idx + 1) % req.anchors.len())
        };
        let guidance = if req.use_shared_guidance {
            req.shared_guidance.as_deref().unwrap_or("")
        } else if is_closing_loop {
            req.loop_guidance
                .as_deref()
                .or_else(|| req.pair_guidances.get(idx).map(String::as_str))
                .unwrap_or("")
        } else {
            req.pair_guidances
                .get(idx)
                .map(String::as_str)
                .unwrap_or("")
        };
        let instruction = compose_gemini_pair_instruction(&system_prompt, guidance);
        let img1_bytes = endpoints[idx].outgoing_bytes.clone();
        let img1_mime = endpoints[idx].outgoing_mime.clone();
        let img2 = to_anchor.map(|j| {
            (
                endpoints[j].incoming_bytes.clone(),
                endpoints[j].incoming_mime.clone(),
            )
        });
        let cache_key = compute_gemini_pair_cache_key(
            model_id,
            &thinking_level,
            max_output_tokens,
            seed,
            &instruction,
            &img1_bytes,
            img2.as_ref().map(|(b, _)| b.as_slice()),
        );
        let cached = if req.force_refresh {
            None
        } else {
            store.get_h3_prompt_cache(&cache_key)?
        };
        if cached.is_none() {
            miss_count += 1;
        }
        planned.push(PlannedPair {
            pair_index: idx,
            from_anchor: idx,
            to_anchor,
            is_closing_loop,
            instruction,
            img1_bytes,
            img1_mime,
            img2,
            cache_key,
            cached,
        });
    }

    // Reserve spend & resolve API key ONLY if at least 1 pair missed cache!
    let mut total_tokens_billed = 0u64;
    let mut cache_hits = 0usize;
    let mut cache_misses = 0usize;

    let http_and_key = if miss_count > 0 {
        let api_key = cfg.resolve_google_api_key()?;
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-goog-api-key",
            HeaderValue::from_str(&api_key)
                .map_err(|_| Error::config("Google API key contains invalid HTTP header bytes"))?,
        );
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        headers.insert(USER_AGENT, HeaderValue::from_static(USER_AGENT_VALUE));
        let http = reqwest::Client::builder()
            .redirect(Policy::none())
            .connect_timeout(Duration::from_secs(20))
            .timeout(Duration::from_secs(180))
            .default_headers(headers)
            .build()?;
        let url = format!(
            "{}/models/{model_id}:generateContent",
            cfg.google_base_url().trim_end_matches('/')
        );
        Some((http, url))
    } else {
        None
    };

    let sem = Arc::new(Semaphore::new(GEMINI_BATCH_CONCURRENCY));
    let mut tasks = Vec::with_capacity(planned.len());

    for p in planned {
        if let Some((text, _toks)) = p.cached {
            cache_hits += 1;
            tasks.push(tokio::spawn(async move {
                Ok::<(usize, usize, Option<usize>, bool, bool, String, String, u64), Error>((
                    p.pair_index,
                    p.from_anchor,
                    p.to_anchor,
                    p.is_closing_loop,
                    true,
                    p.cache_key,
                    text,
                    0,
                ))
            }));
            continue;
        }

        cache_misses += 1;
        let (http, url) = http_and_key
            .as_ref()
            .expect("http client initialized for cache miss")
            .clone();
        let sem_clone = Arc::clone(&sem);
        let thinking = thinking_level.clone();

        tasks.push(tokio::spawn(async move {
            let _permit = sem_clone
                .acquire_owned()
                .await
                .map_err(|_| Error::other("Gemini batch semaphore closed"))?;
            let mut parts = vec![
                json!({ "text": p.instruction }),
                json!({
                    "inlineData": {
                        "mimeType": p.img1_mime,
                        "data": base64::engine::general_purpose::STANDARD.encode(&p.img1_bytes),
                    }
                }),
            ];
            if let Some((b2, m2)) = &p.img2 {
                parts.push(json!({
                    "inlineData": {
                        "mimeType": m2,
                        "data": base64::engine::general_purpose::STANDARD.encode(b2),
                    }
                }));
            }

            let mut gen_cfg = serde_json::Map::new();
            gen_cfg.insert("maxOutputTokens".into(), json!(max_output_tokens));
            if seed > 0 {
                gen_cfg.insert("seed".into(), json!(seed));
            }
            if thinking != "DEFAULT" {
                gen_cfg.insert(
                    "thinkingConfig".into(),
                    json!({ "thinkingLevel": thinking }),
                );
            }

            let body = json!({
                "contents": [{ "role": "user", "parts": parts }],
                "generationConfig": Value::Object(gen_cfg),
            });

            let (paragraph, tokens) = call_gemini_with_retry(&http, &url, &body).await?;
            Ok((
                p.pair_index,
                p.from_anchor,
                p.to_anchor,
                p.is_closing_loop,
                false,
                p.cache_key,
                paragraph,
                tokens,
            ))
        }));
    }

    let est_reserve_usd = if cache_misses > 0 {
        estimate_tokens_usd(model_id, (cache_misses as u64) * 3_500)
    } else {
        0.0
    };
    let ledger_id = if est_reserve_usd > 0.0 {
        Some(store.reserve_auxiliary_spend(
            "h3_gemini_autoprompt",
            model_id,
            est_reserve_usd,
            &cfg.limits,
        )?)
    } else {
        None
    };

    let mut raw_results = Vec::with_capacity(tasks.len());
    for handle in tasks {
        match handle.await {
            Ok(Ok(tuple)) => raw_results.push(tuple),
            Ok(Err(e)) => {
                if let Some(ref lid) = ledger_id {
                    let _ = store.settle_auxiliary_spend(lid, None);
                }
                return Err(e);
            }
            Err(join_err) => {
                if let Some(ref lid) = ledger_id {
                    let _ = store.settle_auxiliary_spend(lid, None);
                }
                return Err(Error::other(format!(
                    "Gemini autoprompt task join failed: {join_err}"
                )));
            }
        }
    }

    raw_results.sort_by_key(|r| r.0);

    let mut prompts = Vec::with_capacity(raw_results.len());
    for (
        pair_index,
        from_anchor,
        to_anchor,
        is_closing_loop,
        cache_hit,
        cache_key,
        raw_para,
        toks,
    ) in raw_results
    {
        if !cache_hit {
            total_tokens_billed += toks;
            let _ = store.put_h3_prompt_cache(&cache_key, model_id, &raw_para, toks);
        }
        let final_h3_prompt = apply_stage_b_h3_wrappers(
            &raw_para,
            req.lora_trigger.as_deref(),
            req.shared_audio_prompt.as_deref(),
            req.wrap_h3_fl2va_duration_s,
            true,
            to_anchor.is_some(),
        );
        prompts.push(H3GeminiPairPrompt {
            pair_index,
            from_anchor,
            to_anchor,
            is_closing_loop,
            cache_hit,
            cache_key,
            raw_gemini_paragraph: raw_para,
            final_h3_prompt,
            total_tokens: toks,
        });
    }

    let final_usd = estimate_tokens_usd(model_id, total_tokens_billed);
    if let Some(ref lid) = ledger_id {
        let _ = store.settle_auxiliary_spend(lid, Some(final_usd));
    }

    Ok(H3GeminiBatchReport {
        model: model_id.to_string(),
        cache_hits,
        cache_misses,
        total_tokens_billed,
        estimated_usd: final_usd,
        prompts,
    })
}

async fn call_gemini_with_retry(
    http: &reqwest::Client,
    url: &str,
    body: &Value,
) -> Result<(String, u64)> {
    const MAX_ATTEMPTS: u32 = 5;
    let mut last_err = String::new();

    for attempt in 1..=MAX_ATTEMPTS {
        let send_res = http.post(url).json(body).send().await;
        match send_res {
            Ok(resp) => {
                let status = resp.status();
                let retry_after = resp
                    .headers()
                    .get("retry-after")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|s| s.trim().parse::<f64>().ok());
                let text = resp.text().await.unwrap_or_default();

                if status.is_success() {
                    let doc: Value = serde_json::from_str(&text).map_err(|e| {
                        Error::other(format!("parse Gemini generateContent JSON: {e}"))
                    })?;
                    if let Some(reason) = doc
                        .pointer("/promptFeedback/blockReason")
                        .and_then(Value::as_str)
                    {
                        return Err(Error::Upstream {
                            status: 400,
                            body: format!("Gemini blocked prompt pair: {reason}"),
                        });
                    }
                    let parts = doc
                        .pointer("/candidates/0/content/parts")
                        .and_then(Value::as_array)
                        .ok_or_else(|| {
                            Error::other("Gemini response contained no candidate content parts")
                        })?;
                    let mut chunks = Vec::new();
                    for part in parts {
                        if part.get("thought").and_then(Value::as_bool) == Some(true) {
                            continue;
                        }
                        if let Some(t) = part.get("text").and_then(Value::as_str) {
                            let trimmed = t.trim();
                            if !trimmed.is_empty() {
                                chunks.push(trimmed);
                            }
                        }
                    }
                    let joined = chunks.join(" ");
                    if joined.trim().is_empty() {
                        return Err(Error::other(
                            "Gemini returned an empty non-thought text response",
                        ));
                    }
                    let total_tokens = doc
                        .pointer("/usageMetadata/totalTokenCount")
                        .and_then(Value::as_u64)
                        .unwrap_or_else(|| {
                            let p = doc
                                .pointer("/usageMetadata/promptTokenCount")
                                .and_then(Value::as_u64)
                                .unwrap_or(0);
                            let c = doc
                                .pointer("/usageMetadata/candidatesTokenCount")
                                .and_then(Value::as_u64)
                                .unwrap_or(0);
                            let th = doc
                                .pointer("/usageMetadata/thoughtsTokenCount")
                                .and_then(Value::as_u64)
                                .unwrap_or(0);
                            p + c + th
                        });
                    return Ok((joined, total_tokens));
                }

                let code = status.as_u16();
                let is_retryable = matches!(code, 408 | 429 | 500 | 502 | 503 | 504);
                if !is_retryable || attempt == MAX_ATTEMPTS {
                    return Err(Error::Upstream {
                        status: code,
                        body: format!(
                            "Gemini autoprompt HTTP {code}: {}",
                            text.chars().take(400).collect::<String>()
                        ),
                    });
                }
                last_err = format!("HTTP {code}");
                let base_delay = (4.0 * 2.0_f64.powi((attempt - 1) as i32)).min(60.0);
                let delay_s = retry_after
                    .map(|ra| base_delay.max(ra.min(120.0)))
                    .unwrap_or(base_delay);
                tokio::time::sleep(Duration::from_secs_f64(delay_s)).await;
            }
            Err(e) => {
                if attempt == MAX_ATTEMPTS {
                    return Err(Error::from(e));
                }
                last_err = e.to_string();
                let delay_s = (4.0 * 2.0_f64.powi((attempt - 1) as i32)).min(30.0);
                tokio::time::sleep(Duration::from_secs_f64(delay_s)).await;
            }
        }
    }

    Err(Error::other(format!(
        "Gemini autoprompt exhausted retries ({last_err})"
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_presets_stage_b_wrappers_and_cache_key_isolation() {
        let fflf = H3SystemPromptPreset::Fflf.resolve_text().unwrap();
        let i2v = H3SystemPromptPreset::Img2Vid.resolve_text().unwrap();
        assert!(fflf.contains("Frame-to-Frame Video Prompt Expansion"));
        assert!(i2v.contains("Never explicitly mention time, seconds, or duration"));

        let k1 = compute_gemini_pair_cache_key(
            "gemini-3.8-flash",
            "LOW",
            32768,
            1255905778,
            "instruction A",
            b"IMG1",
            Some(b"IMG2"),
        );
        let k2 = compute_gemini_pair_cache_key(
            "gemini-3.8-flash",
            "LOW",
            32768,
            1255905778,
            "instruction A",
            b"IMG1",
            Some(b"IMG2"),
        );
        let k_diff_img = compute_gemini_pair_cache_key(
            "gemini-3.8-flash",
            "LOW",
            32768,
            1255905778,
            "instruction A",
            b"IMG1",
            Some(b"IMG2_EDITED"),
        );
        assert_eq!(k1, k2);
        assert_ne!(k1, k_diff_img);

        let wrapped = apply_stage_b_h3_wrappers(
            "The camera pushes forward through wet copper arches.",
            Some("AnimateDiff, "),
            Some("Steady rain and distant thunder."),
            None,
            true,
            true,
        );
        assert_eq!(
            wrapped,
            "AnimateDiff, The camera pushes forward through wet copper arches.\n\nSteady rain and distant thunder."
        );

        let wrapped_ir = apply_stage_b_h3_wrappers(
            "The camera orbits left around the obsidian monolith.",
            None,
            Some("Low wind hum."),
            Some(5.0),
            true,
            true,
        );
        assert!(wrapped_ir.contains("0.00-second mark"));
        assert!(wrapped_ir.contains("5.00-second mark"));
        assert!(wrapped_ir.contains("integrated_multimodal_description: [Shot 1]"));
        assert!(wrapped_ir.contains("non_diegetic_music: N/A"));
    }

    #[test]
    fn sqlite_prompt_cache_persists_and_hits_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let store = JobStore::open(&dir.path().join("imaginarium.db")).unwrap();
        assert!(store.get_h3_prompt_cache("key_abc").unwrap().is_none());
        store
            .put_h3_prompt_cache(
                "key_abc",
                "gemini-3.8-flash",
                "The lens drives forward into the glowing CRT screen.",
                1420,
            )
            .unwrap();
        let (text, toks) = store.get_h3_prompt_cache("key_abc").unwrap().unwrap();
        assert!(text.contains("glowing CRT screen"));
        assert_eq!(toks, 1420);
    }
}
