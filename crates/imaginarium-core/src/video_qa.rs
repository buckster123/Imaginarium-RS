//! 3-Tier Video Quality & Motion Gate (`imaginarium video qa`).
//!
//! - **Tier 0 (Pure Rust + FFmpeg, Local, ~100 ms, $0.00):**
//!   - Coarse `16×9` block-matching optical flow comparing a candidate clip against
//!     an optional reference clip (e.g. a local Blender `motion_guide`) — 100%
//!     texture/lighting invariant (`camera_flow_cosine`, `spatial_motion_corr`,
//!     combined `motion_similarity`).
//!   - Temporal stability & cadence analysis (`stability_score`, static-freeze
//!     detection, black/white corruption flashes, and MAD-based temporal jump
//!     spike timestamps `glitch_timestamps_s`).
//! - **Tier 1 (Optional V-JEPA 2 PyTorch GPU Sidecar on Vast.ai `:8817`, ~50 ms):**
//!   - Configured via `[video_qa] jepa_url` or `IMAGINARIUM_JEPA_URL`.
//!   - Runs official MIT `facebook/vjepa2-vitl-fpc64-256` Predictor physics
//!     "surprise" scoring + temporal-delta latent motion consistency, degrading
//!     gracefully if the sidecar is absent or unreachable.
//! - **Tier 2 (Optional VLM Semantic Judge via existing `google.rs`, ~$0.001):**
//!   - Extracts a 2×2 4-frame contact strip JPEG locally and escalates to Gemini
//!     Flash ONLY when explicitly requested (`escalate_vlm`) or on borderline
//!     Tier 0/1 clips when `escalate_vlm_model` is configured.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use base64::Engine as _;
use reqwest::header::{AUTHORIZATION, USER_AGENT};
use reqwest::multipart::{Form, Part};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tracing::{info, warn};

use crate::audio_semantic::resolve_audio_analysis_model;
use crate::config::Config;
use crate::craft_video::{ffmpeg_available, probe_media, resolve_job_media};
use crate::error::{Error, Result};
use crate::jobs::JobStore;

const USER_AGENT_VALUE: &str = concat!("Imaginarium-RS/", env!("CARGO_PKG_VERSION"));

/// Tier 0 decode dimensions (`16×9` grid of `16×16` macroblocks).
const QA_W: usize = 256;
const QA_H: usize = 144;
const BLOCK_SIZE: usize = 16;
const GRID_X: usize = QA_W / BLOCK_SIZE; // 16
const GRID_Y: usize = QA_H / BLOCK_SIZE; // 9
const QA_FPS: f32 = 6.0;
const QA_MAX_FRAMES: usize = 96; // up to 16s at 6 fps
const SEARCH_RADIUS: isize = 6;

/// Recommended action returned to autonomous agents and CLI callers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QaAction {
    Accept,
    Retry,
    EscalateToVlm,
}

/// Request payload for the 3-tier video quality & motion gate.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct VideoQaRequest {
    /// Target video (`library:{job_id}` or local filesystem path on CLI/MCP).
    pub video: String,
    /// Optional reference clip (e.g. Blender `motion_guide`) for trajectory matching.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference_video: Option<String>,
    /// Optional original prompt text (used only when Tier 2 VLM escalation runs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    /// Frames sampled by Tier 1 V-JEPA 2 sidecar (`16`, `32`, or `64`; default `32`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sample_frames: Option<u32>,
    /// Override minimum `motion_similarity` (when `reference_video` is provided).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_motion_similarity: Option<f32>,
    /// Override minimum Tier 0 `stability_score`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_stability_score: Option<f32>,
    /// Override minimum Tier 1 `physics_score`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_physics_score: Option<f32>,
    /// Optional Tier 2 VLM escalation model (`"gemini-3.8-flash"`, `"gemini-4-neon"`, etc.).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub escalate_vlm: Option<String>,
    /// Force Tier 2 VLM even when Tier 0/1 clearly pass (default `false` = borderline/fail only).
    #[serde(default)]
    pub always_run_vlm: bool,
}

/// Structured agent-ready QA report returned by CLI, HTTP, and MCP.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoQaReport {
    pub passed: bool,
    pub recommendation: QaAction,
    pub tiers_executed: Vec<String>,
    pub inference_ms: u64,
    pub duration_s: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub motion_similarity: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub camera_flow_cosine: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spatial_motion_corr: Option<f32>,
    pub stability_score: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub physics_score: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub surprise_raw: Option<f32>,
    pub glitch_timestamps_s: Vec<f32>,
    pub defect_flags: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vlm_summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub estimated_usd: Option<f64>,
    pub summary: String,
}

/// Runtime capability summary exposed via `GET /v1/models`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoQaCapability {
    pub enabled: bool,
    pub tier0_local_flow: bool,
    pub tier1_vjepa2_configured: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tier1_vjepa2_url: Option<String>,
    pub tier2_vlm_available: bool,
}

pub fn detect_video_qa_capability(cfg: &Config) -> VideoQaCapability {
    let jepa_url = cfg.resolve_jepa_url();
    VideoQaCapability {
        enabled: cfg.video_qa.enabled,
        tier0_local_flow: cfg.video_qa.enabled && ffmpeg_available(),
        tier1_vjepa2_configured: jepa_url.is_some(),
        tier1_vjepa2_url: jepa_url,
        tier2_vlm_available: cfg.resolve_google_api_key().is_ok(),
    }
}

/// Resolve a `library:{job_id}` reference or local file path (CLI/MCP path).
pub fn resolve_local_or_library_video(raw: &str, library_root: &Path) -> Result<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(Error::invalid_mode("video reference is empty"));
    }
    if let Some(rest) = trimmed.strip_prefix("library:") {
        let clean = rest.split('#').next().unwrap_or(rest).trim();
        if !crate::library::is_safe_asset_id(clean) {
            return Err(Error::forbidden(format!("invalid library job_id: {clean}")));
        }
        return resolve_job_media(library_root, clean)
            .ok_or_else(|| Error::other(format!("no local media found for library:{clean}")));
    }
    let p = PathBuf::from(trimmed);
    if p.is_file() {
        return Ok(p);
    }
    if crate::library::is_safe_asset_id(trimmed) {
        if let Some(found) = resolve_job_media(library_root, trimmed) {
            return Ok(found);
        }
    }
    Err(Error::other(format!("video file not found: {trimmed}")))
}

/// Execute the 3-tier video quality & motion gate against resolved local files.
pub async fn run_video_qa(
    cfg: &Config,
    video_path: &Path,
    ref_path: Option<&Path>,
    req: &VideoQaRequest,
    store: Option<&JobStore>,
) -> Result<VideoQaReport> {
    if !cfg.video_qa.enabled {
        return Err(Error::invalid_mode("video_qa is disabled in config"));
    }
    if !ffmpeg_available() {
        return Err(Error::other(
            "ffmpeg not found on PATH — install ffmpeg for Tier 0 video QA",
        ));
    }

    let t0 = Instant::now();
    let v_owned = video_path.to_path_buf();
    let r_owned = ref_path.map(Path::to_path_buf);

    // ── Tier 0: Pure-Rust FFmpeg block optical flow + temporal stability ────
    let tier0 = tokio::task::spawn_blocking(move || run_tier0_sync(&v_owned, r_owned.as_deref()))
        .await
        .map_err(|e| Error::other(format!("tier0 video QA task failed: {e}")))??;

    let mut tiers_executed = vec!["tier0-flow".to_string()];
    let mut motion_similarity = tier0.motion_similarity;
    let camera_flow_cosine = tier0.camera_flow_cosine;
    let spatial_motion_corr = tier0.spatial_motion_corr;
    let stability_score = tier0.stability_score;
    let mut physics_score: Option<f32> = None;
    let mut surprise_raw: Option<f32> = None;
    let mut glitch_timestamps_s = tier0.glitch_timestamps_s;
    let mut defect_flags = tier0.defect_flags;
    let mut vlm_summary: Option<String> = None;
    let mut estimated_usd: Option<f64> = Some(0.0);

    // ── Tier 1: Optional V-JEPA 2 PyTorch GPU Sidecar ───────────────────────
    if let Some(jepa_url) = cfg.resolve_jepa_url() {
        let sample_frames = req.sample_frames.unwrap_or(32).clamp(16, 64);
        match call_vjepa2_sidecar(cfg, &jepa_url, video_path, ref_path, sample_frames).await {
            Ok(t1) => {
                tiers_executed.push("tier1-vjepa2".to_string());
                physics_score = Some(t1.physics_score);
                surprise_raw = t1.surprise_raw;
                if let Some(delta_sim) = t1.delta_motion_similarity {
                    motion_similarity = Some(match motion_similarity {
                        Some(flow_sim) => round3(0.65 * flow_sim + 0.35 * delta_sim),
                        None => round3(delta_sim),
                    });
                }
                for ts in t1.glitch_timestamps_s {
                    if !glitch_timestamps_s.iter().any(|&x| (x - ts).abs() < 0.35) {
                        glitch_timestamps_s.push(round2(ts));
                    }
                }
                for flag in t1.defect_flags {
                    if !defect_flags.contains(&flag) {
                        defect_flags.push(flag);
                    }
                }
            }
            Err(e) => {
                warn!(jepa_url = %jepa_url, error = %e, "Tier 1 V-JEPA 2 sidecar unavailable; continuing with Tier 0");
                defect_flags.push("tier1_unavailable".to_string());
            }
        }
    }

    let min_motion = req
        .min_motion_similarity
        .unwrap_or(cfg.video_qa.default_min_motion_similarity);
    let min_stability = req
        .min_stability_score
        .unwrap_or(cfg.video_qa.default_min_stability_score);
    let min_physics = req
        .min_physics_score
        .unwrap_or(cfg.video_qa.default_min_physics_score);

    let motion_ok = motion_similarity.map(|s| s >= min_motion).unwrap_or(true);
    let stability_ok = stability_score >= min_stability;
    let physics_ok = physics_score.map(|s| s >= min_physics).unwrap_or(true);

    if !motion_ok && !defect_flags.iter().any(|f| f == "motion_drift") {
        defect_flags.push("motion_drift".to_string());
    }
    if !physics_ok && !defect_flags.iter().any(|f| f == "low_physics_score") {
        defect_flags.push("low_physics_score".to_string());
    }

    let is_borderline = motion_similarity
        .map(|s| (min_motion - 0.08..=min_motion + 0.05).contains(&s))
        .unwrap_or(false)
        || (min_stability - 0.08..=min_stability + 0.05).contains(&stability_score)
        || physics_score
            .map(|s| (min_physics - 0.08..=min_physics + 0.05).contains(&s))
            .unwrap_or(false);

    let mut passed = motion_ok && stability_ok && physics_ok;

    // ── Tier 2: Optional VLM Semantic Judge (borderline/fail or explicit) ───
    let requested_vlm = req
        .escalate_vlm
        .as_deref()
        .or(cfg.video_qa.escalate_vlm_model.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let explicit_vlm_requested = req.always_run_vlm || req.escalate_vlm.is_some();
    let should_run_vlm =
        requested_vlm.is_some() && (req.always_run_vlm || !passed || is_borderline);
    if let (true, Some(vlm_model_raw)) = (should_run_vlm, requested_vlm) {
        let model_slug = resolve_audio_analysis_model(Some(vlm_model_raw))?;
        let est_cost = 0.002f64;
        let aux_spend_id = if let Some(s) = store {
            Some(s.reserve_auxiliary_spend("video_qa_vlm", model_slug, est_cost, &cfg.limits)?)
        } else {
            cfg.limits.check(est_cost, 0.0)?;
            None
        };
        match call_tier2_vlm_judge(
            cfg,
            video_path,
            tier0.duration_s,
            model_slug,
            req.prompt.as_deref(),
        )
        .await
        {
            Ok(vlm) => {
                tiers_executed.push(format!("tier2-vlm:{model_slug}"));
                estimated_usd = Some(est_cost);
                vlm_summary = Some(vlm.summary.clone());
                for issue in vlm.issues {
                    let tag = format!("vlm:{issue}");
                    if !defect_flags.contains(&tag) {
                        defect_flags.push(tag);
                    }
                }
                if !vlm.semantic_ok {
                    passed = false;
                }
            }
            Err(e) => {
                if let (Some(s), Some(id)) = (store, aux_spend_id.as_deref()) {
                    let _ = s.settle_auxiliary_spend(id, None);
                }
                warn!(model = model_slug, error = %e, "Tier 2 VLM judge failed");
                defect_flags.push("tier2_vlm_error".to_string());
                if explicit_vlm_requested || is_borderline {
                    passed = false;
                }
            }
        }
    }

    glitch_timestamps_s.sort_by(|a, b| a.total_cmp(b));

    let recommendation = if passed {
        QaAction::Accept
    } else if is_borderline && requested_vlm.is_none() {
        QaAction::EscalateToVlm
    } else {
        QaAction::Retry
    };

    let summary = build_summary(
        passed,
        recommendation,
        stability_score,
        motion_similarity,
        physics_score,
        &defect_flags,
        vlm_summary.as_deref(),
    );

    info!(
        passed = passed,
        tiers = ?tiers_executed,
        stability = stability_score,
        motion = ?motion_similarity,
        physics = ?physics_score,
        ms = t0.elapsed().as_millis() as u64,
        "video_qa complete"
    );

    Ok(VideoQaReport {
        passed,
        recommendation,
        tiers_executed,
        inference_ms: t0.elapsed().as_millis() as u64,
        duration_s: tier0.duration_s,
        motion_similarity,
        camera_flow_cosine,
        spatial_motion_corr,
        stability_score,
        physics_score,
        surprise_raw,
        glitch_timestamps_s,
        defect_flags,
        vlm_summary,
        estimated_usd,
        summary,
    })
}

fn build_summary(
    passed: bool,
    action: QaAction,
    stability: f32,
    motion: Option<f32>,
    physics: Option<f32>,
    flags: &[String],
    vlm_summary: Option<&str>,
) -> String {
    let mut parts = vec![format!(
        "{} ({:?}): stability={stability:.2}",
        if passed { "PASS" } else { "FAIL" },
        action
    )];
    if let Some(m) = motion {
        parts.push(format!("motion_sim={m:.2}"));
    }
    if let Some(p) = physics {
        parts.push(format!("physics={p:.2}"));
    }
    if !flags.is_empty() {
        parts.push(format!("flags=[{}]", flags.join(", ")));
    }
    if let Some(vs) = vlm_summary {
        parts.push(format!("vlm=\"{vs}\""));
    }
    parts.join(" · ")
}

// ---------------------------------------------------------------------------
// Tier 0: Pure-Rust FFmpeg grayscale decode, block optical flow & stability
// ---------------------------------------------------------------------------

struct Tier0Result {
    duration_s: f64,
    stability_score: f32,
    motion_similarity: Option<f32>,
    camera_flow_cosine: Option<f32>,
    spatial_motion_corr: Option<f32>,
    glitch_timestamps_s: Vec<f32>,
    defect_flags: Vec<String>,
}

fn adaptive_qa_fps(duration_s: f64) -> f32 {
    let window_s = QA_MAX_FRAMES as f64 / f64::from(QA_FPS);
    if duration_s.is_finite() && duration_s > window_s {
        ((QA_MAX_FRAMES as f64 / duration_s) as f32).clamp(0.5, QA_FPS)
    } else {
        QA_FPS
    }
}

fn run_tier0_sync(video_path: &Path, ref_path: Option<&Path>) -> Result<Tier0Result> {
    let probe = probe_media(video_path)?;
    if !probe.has_video {
        return Err(Error::other(format!(
            "video QA target has no video stream: {}",
            video_path.display()
        )));
    }
    let cand_fps = adaptive_qa_fps(probe.duration_s);
    let cand_frames = decode_gray_frames(video_path, QA_W, QA_H, cand_fps, QA_MAX_FRAMES)?;
    if cand_frames.len() < 2 {
        return Err(Error::other(format!(
            "could not decode >=2 frames from {}",
            video_path.display()
        )));
    }

    let (stability_score, glitch_timestamps_s, mut defect_flags) =
        analyze_tier0_stability(&cand_frames, cand_fps);

    let (motion_similarity, camera_flow_cosine, spatial_motion_corr) = if let Some(rp) = ref_path {
        let ref_fps = probe_media(rp)
            .map(|p| adaptive_qa_fps(p.duration_s))
            .unwrap_or(cand_fps);
        let ref_frames = decode_gray_frames(rp, QA_W, QA_H, ref_fps, QA_MAX_FRAMES)?;
        if ref_frames.len() < 2 {
            return Err(Error::other(format!(
                "could not decode >=2 frames from reference_video {}",
                rp.display()
            )));
        }
        let cand_field = compute_motion_field(&cand_frames, QA_W, QA_H);
        let ref_field = compute_motion_field(&ref_frames, QA_W, QA_H);
        let cmp = compare_motion_fields(&ref_field, &cand_field);
        if cmp.reference_static {
            defect_flags.push("reference_static".to_string());
        }
        (
            cmp.motion_similarity,
            cmp.camera_flow_cosine,
            cmp.spatial_motion_corr,
        )
    } else {
        (None, None, None)
    };

    Ok(Tier0Result {
        duration_s: probe.duration_s,
        stability_score,
        motion_similarity,
        camera_flow_cosine,
        spatial_motion_corr,
        glitch_timestamps_s,
        defect_flags,
    })
}

/// Decode a video into letterboxed `w × h` 8-bit grayscale frames at `fps` via ffmpeg.
fn decode_gray_frames(
    path: &Path,
    w: usize,
    h: usize,
    fps: f32,
    max_frames: usize,
) -> Result<Vec<Vec<u8>>> {
    let vf = format!(
        "fps={fps:.2},scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:black,format=gray"
    );
    let output = crate::subprocess::run_ffmpeg_bounded(
        [
            "-nostdin",
            "-hide_banner",
            "-loglevel",
            "error",
            "-i",
            &path.display().to_string(),
            "-vf",
            &vf,
            "-frames:v",
            &max_frames.to_string(),
            "-f",
            "rawvideo",
            "-pix_fmt",
            "gray",
            "pipe:1",
        ],
        Duration::from_secs(90),
        crate::subprocess::DEFAULT_MAX_STDOUT_BYTES,
    )?;

    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        return Err(Error::other(format!(
            "video_qa ffmpeg decode failed for {}: {}",
            path.display(),
            err.trim()
        )));
    }
    let frame_len = w * h;
    let raw = output.stdout;
    let n = raw.len() / frame_len;
    let mut frames = Vec::with_capacity(n);
    for i in 0..n {
        frames.push(raw[i * frame_len..(i + 1) * frame_len].to_vec());
    }
    Ok(frames)
}

/// Pure-Rust temporal stability analyzer over grayscale frames.
pub fn analyze_tier0_stability(frames: &[Vec<u8>], fps: f32) -> (f32, Vec<f32>, Vec<String>) {
    let n = frames.len();
    if n < 2 {
        return (1.0, Vec::new(), Vec::new());
    }
    let mut flags = Vec::new();
    let mut glitches = Vec::new();

    // 1. Mid-clip black/white corruption frame check (skip first/last 2 frames for fades)
    let mut flash_count = 0usize;
    if n >= 6 {
        for (i, f) in frames.iter().enumerate().take(n - 2).skip(2) {
            let mean = f.iter().map(|&p| p as f64).sum::<f64>() / (f.len().max(1) as f64);
            if !(4.0..=251.0).contains(&mean) {
                flash_count += 1;
                glitches.push(round2(i as f32 / fps));
            }
        }
        if flash_count > 0 {
            flags.push("luma_flash_corruption".to_string());
        }
    }

    // 2. Frame-to-frame normalized L1 delta curve
    let mut deltas = Vec::with_capacity(n - 1);
    for i in 0..(n - 1) {
        let a = &frames[i];
        let b = &frames[i + 1];
        let len = a.len().min(b.len()).max(1);
        let mut sum = 0u64;
        for j in 0..len {
            sum += a[j].abs_diff(b[j]) as u64;
        }
        deltas.push((sum as f32) / (len as f32 * 255.0));
    }

    // Static freeze ratio
    let static_steps = deltas.iter().filter(|&&d| d < 0.0025).count();
    let freeze_ratio = static_steps as f32 / deltas.len() as f32;
    if n >= 6 && freeze_ratio > 0.45 {
        flags.push("static_freeze".to_string());
    }

    // Robust MAD-based jump / teleport spike detection
    let mut sorted = deltas.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let med = sorted[sorted.len() / 2];
    let mut abs_devs: Vec<f32> = deltas.iter().map(|&d| (d - med).abs()).collect();
    abs_devs.sort_by(|a, b| a.total_cmp(b));
    let mad = abs_devs[abs_devs.len() / 2].max(0.004);
    let spike_thresh = (med + 6.0 * mad).max(0.18);

    let mut spike_count = 0usize;
    for (i, &d) in deltas.iter().enumerate() {
        if d > spike_thresh {
            spike_count += 1;
            let ts = round2((i + 1) as f32 / fps);
            if !glitches.iter().any(|&x| (x - ts).abs() < 0.25) {
                glitches.push(ts);
            }
        }
    }
    if spike_count > 0 {
        flags.push("temporal_jump".to_string());
    }

    let mut score = 1.0f32;
    if freeze_ratio > 0.45 {
        score -= (freeze_ratio - 0.45) * 1.1;
    }
    score -= (spike_count as f32) * 0.14;
    score -= (flash_count as f32) * 0.18;
    (round3(score.clamp(0.0, 1.0)), glitches, flags)
}

/// Coarse block-matching motion field per frame transition.
#[derive(Debug, Clone)]
pub struct MotionField {
    /// Global camera flow `(gx, gy)` per transition (median of valid blocks).
    pub camera_vectors: Vec<(f32, f32)>,
    /// Per-block motion magnitude `GRID_X * GRID_Y` per transition.
    pub block_magnitudes: Vec<Vec<f32>>,
}

/// Compute coarse `16×9` block-matching motion vectors across consecutive grayscale frames.
pub fn compute_motion_field(frames: &[Vec<u8>], w: usize, h: usize) -> MotionField {
    let gx_n = w / BLOCK_SIZE;
    let gy_n = h / BLOCK_SIZE;
    let mut camera_vectors = Vec::with_capacity(frames.len().saturating_sub(1));
    let mut block_magnitudes = Vec::with_capacity(frames.len().saturating_sub(1));

    for t in 0..frames.len().saturating_sub(1) {
        let prev = &frames[t];
        let next = &frames[t + 1];
        let mut xs: Vec<f32> = Vec::with_capacity(gx_n * gy_n);
        let mut ys: Vec<f32> = Vec::with_capacity(gx_n * gy_n);
        let mut mags = vec![0.0f32; gx_n * gy_n];

        for by in 0..gy_n {
            for bx in 0..gx_n {
                let x0 = bx * BLOCK_SIZE;
                let y0 = by * BLOCK_SIZE;
                // Skip flat / letterbox blocks (variance check on 4×4 subgrid)
                if block_variance(prev, w, x0, y0) < 25.0 {
                    continue;
                }
                let (dx, dy) = match_block(prev, next, w, h, x0, y0, SEARCH_RADIUS);
                let mag = (dx * dx + dy * dy).sqrt();
                mags[by * gx_n + bx] = mag;
                xs.push(dx);
                ys.push(dy);
            }
        }
        let cam = if xs.is_empty() {
            (0.0, 0.0)
        } else {
            xs.sort_by(|a, b| a.total_cmp(b));
            ys.sort_by(|a, b| a.total_cmp(b));
            (xs[xs.len() / 2], ys[ys.len() / 2])
        };
        camera_vectors.push(cam);
        block_magnitudes.push(mags);
    }

    MotionField {
        camera_vectors,
        block_magnitudes,
    }
}

fn block_variance(frame: &[u8], w: usize, x0: usize, y0: usize) -> f32 {
    let mut sum = 0.0f32;
    let mut sum_sq = 0.0f32;
    let mut count = 0.0f32;
    for dy in (0..BLOCK_SIZE).step_by(4) {
        let row = (y0 + dy) * w + x0;
        for dx in (0..BLOCK_SIZE).step_by(4) {
            let v = frame[row + dx] as f32;
            sum += v;
            sum_sq += v * v;
            count += 1.0;
        }
    }
    let mean = sum / count;
    (sum_sq / count) - mean * mean
}

/// Two-stage (step-2 coarse → step-1 refine) SAD block matcher.
fn match_block(
    prev: &[u8],
    next: &[u8],
    w: usize,
    h: usize,
    x0: usize,
    y0: usize,
    radius: isize,
) -> (f32, f32) {
    let mut best_dx = 0isize;
    let mut best_dy = 0isize;
    let dims = (w, h);
    let origin = (x0, y0);
    let mut best_sad = block_sad(prev, next, dims, origin, (0, 0));

    // Coarse pass (step 2)
    let mut dy = -radius;
    while dy <= radius {
        let mut dx = -radius;
        while dx <= radius {
            let sad = block_sad(prev, next, dims, origin, (dx, dy));
            if sad < best_sad {
                best_sad = sad;
                best_dx = dx;
                best_dy = dy;
            }
            dx += 2;
        }
        dy += 2;
    }

    // 1-px local refinement around coarse winner
    let (cx, cy) = (best_dx, best_dy);
    for rdy in -1..=1 {
        for rdx in -1..=1 {
            let dx = (cx + rdx).clamp(-radius, radius);
            let dy = (cy + rdy).clamp(-radius, radius);
            let sad = block_sad(prev, next, dims, origin, (dx, dy));
            if sad < best_sad {
                best_sad = sad;
                best_dx = dx;
                best_dy = dy;
            }
        }
    }

    (best_dx as f32, best_dy as f32)
}

#[inline]
fn block_sad(
    prev: &[u8],
    next: &[u8],
    (w, h): (usize, usize),
    (x0, y0): (usize, usize),
    (dx, dy): (isize, isize),
) -> u32 {
    let nx0 = x0 as isize + dx;
    let ny0 = y0 as isize + dy;
    if nx0 < 0 || ny0 < 0 || (nx0 as usize) + BLOCK_SIZE > w || (ny0 as usize) + BLOCK_SIZE > h {
        return u32::MAX;
    }
    let nx0 = nx0 as usize;
    let ny0 = ny0 as usize;
    let mut sad = 0u32;
    // Subsample every 2nd pixel inside the 16×16 block (64 samples → ~4× faster, identical direction)
    for y in (0..BLOCK_SIZE).step_by(2) {
        let prow = (y0 + y) * w + x0;
        let nrow = (ny0 + y) * w + nx0;
        for x in (0..BLOCK_SIZE).step_by(2) {
            sad += prev[prow + x].abs_diff(next[nrow + x]) as u32;
        }
    }
    sad
}

#[derive(Debug, Clone)]
pub struct MotionCompareResult {
    pub reference_static: bool,
    pub motion_similarity: Option<f32>,
    pub camera_flow_cosine: Option<f32>,
    pub spatial_motion_corr: Option<f32>,
}

/// Compare reference (e.g. Blender `motion_guide`) and candidate motion fields.
pub fn compare_motion_fields(ref_f: &MotionField, cand_f: &MotionField) -> MotionCompareResult {
    let steps = ref_f.camera_vectors.len().min(cand_f.camera_vectors.len());
    if steps == 0 {
        return MotionCompareResult {
            reference_static: true,
            motion_similarity: None,
            camera_flow_cosine: None,
            spatial_motion_corr: None,
        };
    }

    // Measure total reference motion energy (camera + spatial foreground)
    let mean_cam_ref: f32 = ref_f.camera_vectors[..steps]
        .iter()
        .map(|(x, y)| (x * x + y * y).sqrt())
        .sum::<f32>()
        / steps as f32;
    let mean_spatial_ref: f32 = ref_f.block_magnitudes[..steps]
        .iter()
        .flat_map(|m| m.iter())
        .sum::<f32>()
        / (steps * GRID_X * GRID_Y).max(1) as f32;

    if mean_cam_ref < 0.25 && mean_spatial_ref < 0.18 {
        return MotionCompareResult {
            reference_static: true,
            motion_similarity: None,
            camera_flow_cosine: None,
            spatial_motion_corr: None,
        };
    }

    // 1. Magnitude-aware global camera trajectory similarity:
    //    pure cosine ignores magnitude (a near-static clip drifting 0.05px in the right
    //    direction would otherwise score 0.80 against a fast 360 orbit!). Multiply directional
    //    agreement by a smooth Dice-like speed ratio `2*r*c / (r^2 + c^2)`.
    let cam_score = if mean_cam_ref >= 0.30 {
        let mut dot = 0.0f64;
        let mut nr = 0.0f64;
        let mut nc = 0.0f64;
        for t in 0..steps {
            let (rx, ry) = ref_f.camera_vectors[t];
            let (cx, cy) = cand_f.camera_vectors[t];
            dot += f64::from(rx) * f64::from(cx) + f64::from(ry) * f64::from(cy);
            nr += f64::from(rx) * f64::from(rx) + f64::from(ry) * f64::from(ry);
            nc += f64::from(cx) * f64::from(cx) + f64::from(cy) * f64::from(cy);
        }
        let denom = (nr * nc).sqrt();
        let raw_cos = if denom > 1e-6 {
            (dot / denom).clamp(-1.0, 1.0)
        } else {
            0.0
        };
        let dir_sim = (raw_cos + 1.0) * 0.5;
        let rms_r = (nr / steps as f64).sqrt();
        let rms_c = (nc / steps as f64).sqrt();
        // Allow up to ~2x speed tolerance smoothly, penalize near-static drift sharply
        let mag_ratio = if rms_r + rms_c > 1e-6 {
            (2.0 * rms_r * rms_c) / (rms_r * rms_r + rms_c * rms_c)
        } else {
            0.0
        };
        Some(round3((dir_sim * mag_ratio.sqrt()) as f32))
    } else {
        None
    };

    // 2. Spatiotemporal motion-energy zero-mean Pearson correlation (mapped [-1, 1] -> [0, 1])
    //    Zero-mean prevents non-negative vectors from having an artificial ~0.60 baseline!
    let ref_zones = pool_zones(&ref_f.block_magnitudes[..steps]);
    let cand_zones = pool_zones(&cand_f.block_magnitudes[..steps]);
    let spatial_score = round3(pearson_01(&ref_zones, &cand_zones));

    let combined = match cam_score {
        Some(cs) => round3(0.60 * cs + 0.40 * spatial_score),
        None => spatial_score,
    };

    MotionCompareResult {
        reference_static: false,
        motion_similarity: Some(combined),
        camera_flow_cosine: cam_score,
        spatial_motion_corr: Some(spatial_score),
    }
}

fn pool_zones(mags: &[Vec<f32>]) -> Vec<f32> {
    // 4×3 spatial zones per frame step (each zone = 4×3 macroblocks)
    let mut out = Vec::with_capacity(mags.len() * 12);
    for grid in mags {
        for zy in 0..3 {
            for zx in 0..4 {
                let mut sum = 0.0f32;
                for by in (zy * 3)..((zy + 1) * 3).min(GRID_Y) {
                    for bx in (zx * 4)..((zx + 1) * 4).min(GRID_X) {
                        sum += grid.get(by * GRID_X + bx).copied().unwrap_or(0.0);
                    }
                }
                out.push(sum);
            }
        }
    }
    out
}

fn pearson_01(a: &[f32], b: &[f32]) -> f32 {
    let n = a.len().min(b.len());
    if n < 2 {
        return 0.5;
    }
    let mean_a = a[..n].iter().map(|&v| f64::from(v)).sum::<f64>() / n as f64;
    let mean_b = b[..n].iter().map(|&v| f64::from(v)).sum::<f64>() / n as f64;
    let mut dot = 0.0f64;
    let mut na = 0.0f64;
    let mut nb = 0.0f64;
    for i in 0..n {
        let da = f64::from(a[i]) - mean_a;
        let db = f64::from(b[i]) - mean_b;
        dot += da * db;
        na += da * da;
        nb += db * db;
    }
    let denom = (na * nb).sqrt();
    if denom > 1e-6 {
        let r = (dot / denom).clamp(-1.0, 1.0);
        ((r + 1.0) * 0.5) as f32
    } else {
        0.5
    }
}

// ---------------------------------------------------------------------------
// Tier 1: Optional V-JEPA 2 PyTorch GPU Sidecar HTTP Client
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct SidecarScoreResponse {
    physics_score: f32,
    #[serde(default)]
    surprise_raw: Option<f32>,
    #[serde(default)]
    delta_motion_similarity: Option<f32>,
    #[serde(default)]
    glitch_timestamps_s: Vec<f32>,
    #[serde(default)]
    defect_flags: Vec<String>,
}

async fn call_vjepa2_sidecar(
    cfg: &Config,
    base_url: &str,
    video_path: &Path,
    ref_path: Option<&Path>,
    sample_frames: u32,
) -> Result<SidecarScoreResponse> {
    let timeout_s = cfg.video_qa.jepa_timeout_s.max(5);
    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT_VALUE)
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(timeout_s))
        .build()?;

    let vid_bytes = tokio::fs::read(video_path)
        .await
        .map_err(|e| Error::other(format!("read video for Tier 1 QA: {e}")))?;
    let vid_name = video_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("candidate.mp4")
        .to_string();
    let mut form = Form::new()
        .text("sample_frames", sample_frames.to_string())
        .part(
            "video",
            Part::bytes(vid_bytes)
                .file_name(vid_name)
                .mime_str("video/mp4")
                .map_err(|e| Error::other(e.to_string()))?,
        );

    if let Some(rp) = ref_path {
        let ref_bytes = tokio::fs::read(rp)
            .await
            .map_err(|e| Error::other(format!("read reference_video for Tier 1 QA: {e}")))?;
        let ref_name = rp
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("reference.mp4")
            .to_string();
        form = form.part(
            "reference_video",
            Part::bytes(ref_bytes)
                .file_name(ref_name)
                .mime_str("video/mp4")
                .map_err(|e| Error::other(e.to_string()))?,
        );
    }

    let url = format!("{}/v1/score", base_url.trim_end_matches('/'));
    let mut req = client.post(&url).header(USER_AGENT, USER_AGENT_VALUE);
    if let Some(tok) = cfg.resolve_jepa_token() {
        req = req.header(AUTHORIZATION, format!("Bearer {tok}"));
    }
    let resp = req.multipart(form).send().await?;
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(Error::Upstream {
            status: status.as_u16(),
            body: format!("V-JEPA 2 sidecar POST {url} failed: {}", body.trim()),
        });
    }
    serde_json::from_str(&body)
        .map_err(|e| Error::other(format!("parse V-JEPA 2 sidecar JSON: {e}")))
}

// ---------------------------------------------------------------------------
// Tier 2: Optional VLM Semantic Judge (4-frame 2×2 JPEG contact strip)
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct VlmJudgePayload {
    semantic_ok: bool,
    #[serde(default)]
    issues: Vec<String>,
    summary: String,
}

fn build_contact_strip_jpeg(video_path: &Path, duration_s: f64) -> Result<Vec<u8>> {
    let tmp = std::env::temp_dir().join(format!("imaginarium-qa-strip-{}.jpg", ulid::Ulid::new()));
    let safe_dur = duration_s.max(0.5);
    let ts = [0.15, 0.40, 0.65, 0.88];
    let mut args: Vec<String> = vec![
        "-nostdin".into(),
        "-y".into(),
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
    ];
    for frac in ts {
        args.push("-ss".into());
        args.push(format!("{:.3}", safe_dur * frac));
        args.push("-i".into());
        args.push(video_path.display().to_string());
    }
    args.extend([
        "-filter_complex".into(),
        "[0:v]scale=480:-1[a];[1:v]scale=480:-1[b];[2:v]scale=480:-1[c];[3:v]scale=480:-1[d];[a][b]hstack=inputs=2[top];[c][d]hstack=inputs=2[bot];[top][bot]vstack=inputs=2".into(),
        "-frames:v".into(),
        "1".into(),
        "-q:v".into(),
        "4".into(),
        tmp.display().to_string(),
    ]);
    let out = crate::subprocess::run_ffmpeg_bounded(
        &args,
        Duration::from_secs(60),
        crate::subprocess::DEFAULT_MAX_STDOUT_BYTES,
    )?;
    if !out.status.success() {
        let _ = std::fs::remove_file(&tmp);
        return Err(Error::other(format!(
            "Tier 2 contact strip ffmpeg render failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    let bytes =
        std::fs::read(&tmp).map_err(|e| Error::other(format!("read Tier 2 contact strip: {e}")))?;
    let _ = std::fs::remove_file(&tmp);
    Ok(bytes)
}

async fn call_tier2_vlm_judge(
    cfg: &Config,
    video_path: &Path,
    duration_s: f64,
    model_slug: &str,
    prompt_hint: Option<&str>,
) -> Result<VlmJudgePayload> {
    let api_key = cfg.resolve_google_api_key().map_err(|_| {
        Error::config("Tier 2 VLM escalation requires GEMINI_API_KEY / [google] api_key")
    })?;
    let vp = video_path.to_path_buf();
    let jpeg = tokio::task::spawn_blocking(move || build_contact_strip_jpeg(&vp, duration_s))
        .await
        .map_err(|e| Error::other(format!("strip task failed: {e}")))??;

    let b64 = base64::engine::general_purpose::STANDARD.encode(&jpeg);
    let instruction = format!(
        "You are a ruthless video QA director inspecting a 2x2 chronological contact sheet (15%, 40%, 65%, 88% through a generated clip). \
         Check for: (1) hallucinated impossible props (e.g. shoes/boots on a desk/DJ booth), (2) severe anatomy/face melting or identity swaps, \
         (3) major wardrobe/scene drift against the requested prompt.\n\
         Requested prompt: {}\n\
         Reply ONLY with compact JSON: {{\"semantic_ok\": true|false, \"issues\": [\"short_snake_tag\"], \"summary\": \"one concise sentence\"}}.",
        prompt_hint.unwrap_or("(not provided — inspect general visual & anatomical coherence)")
    );

    let body = json!({
        "contents": [{
            "parts": [
                { "text": instruction },
                { "inline_data": { "mime_type": "image/jpeg", "data": b64 } }
            ]
        }],
        "generationConfig": {
            "temperature": 0.1,
            "responseMimeType": "application/json"
        }
    });

    let base = cfg.google.base_url.trim_end_matches('/');
    let rev = cfg.google.api_revision.trim().trim_matches('/');
    let url = format!("{base}/{rev}/models/{model_slug}:generateContent");

    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT_VALUE)
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(60))
        .build()?;
    let resp = client
        .post(&url)
        .header("x-goog-api-key", api_key)
        .json(&body)
        .send()
        .await?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(Error::Upstream {
            status: status.as_u16(),
            body: format!("Gemini Tier 2 QA failed: {}", text.trim()),
        });
    }
    let doc: Value = serde_json::from_str(&text)
        .map_err(|e| Error::other(format!("parse Gemini Tier 2 response: {e}")))?;
    let raw_json = crate::audio_semantic::extract_non_thought_candidate_text(&doc)
        .ok_or_else(|| Error::other("Gemini Tier 2 returned no non-thought text part"))?;
    let cleaned = raw_json
        .trim()
        .trim_start_matches("```json")
        .trim_start_matches("```")
        .trim_end_matches("```")
        .trim();
    serde_json::from_str::<VlmJudgePayload>(cleaned)
        .map_err(|e| Error::other(format!("parse Gemini Tier 2 JSON payload: {e} ({cleaned})")))
}

fn round2(v: f32) -> f32 {
    (v * 100.0).round() / 100.0
}

fn round3(v: f32) -> f32 {
    (v * 1000.0).round() / 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_shifting_frames(
        w: usize,
        h: usize,
        n: usize,
        dx_per_frame: isize,
        dy_per_frame: isize,
        invert_palette: bool,
    ) -> Vec<Vec<u8>> {
        let mut frames = Vec::with_capacity(n);
        for t in 0..n {
            let mut buf = vec![0u8; w * h];
            let ox = t as isize * dx_per_frame;
            let oy = t as isize * dy_per_frame;
            for y in 0..h {
                for x in 0..w {
                    // Rich multi-frequency synthetic texture so block variance > 25 everywhere
                    let sx = (x as isize - ox).rem_euclid(w as isize) as usize;
                    let sy = (y as isize - oy).rem_euclid(h as isize) as usize;
                    let check = (((sx / 12) + (sy / 12)) % 2) as u8;
                    let grad = ((sx * 3 + sy * 5) % 120) as u8;
                    let mut val = if check == 0 {
                        40 + grad
                    } else {
                        130 + (grad / 2)
                    };
                    if invert_palette {
                        val = 255u8.saturating_sub(val);
                    }
                    buf[y * w + x] = val;
                }
            }
            frames.push(buf);
        }
        frames
    }

    #[test]
    fn tier0_optical_flow_matches_pan_direction_even_with_inverted_texture() {
        // Reference: rightward pan (+4 px/frame). Candidate 1: same pan (+4 px/frame)
        // with completely inverted luminance/texture (simulating Blender clay vs neon H3!).
        let ref_frames = make_shifting_frames(QA_W, QA_H, 10, 4, 0, false);
        let good_cand = make_shifting_frames(QA_W, QA_H, 10, 4, 0, true);
        let bad_cand = make_shifting_frames(QA_W, QA_H, 10, -4, 0, true);

        let ref_field = compute_motion_field(&ref_frames, QA_W, QA_H);
        let good_field = compute_motion_field(&good_cand, QA_W, QA_H);
        let bad_field = compute_motion_field(&bad_cand, QA_W, QA_H);

        let good_cmp = compare_motion_fields(&ref_field, &good_field);
        let bad_cmp = compare_motion_fields(&ref_field, &bad_field);

        assert!(!good_cmp.reference_static);
        assert!(
            good_cmp.camera_flow_cosine.unwrap() > 0.95,
            "expected aligned camera flow > 0.95, got {:?}",
            good_cmp.camera_flow_cosine
        );
        assert!(
            good_cmp.motion_similarity.unwrap() > 0.78,
            "expected aligned motion_sim > 0.78, got {:?}",
            good_cmp.motion_similarity
        );
        assert!(
            bad_cmp.camera_flow_cosine.unwrap() < 0.10,
            "expected opposite pan camera flow < 0.10, got {:?}",
            bad_cmp.camera_flow_cosine
        );
        assert!(good_cmp.motion_similarity.unwrap() > bad_cmp.motion_similarity.unwrap() + 0.45);

        // Near-static candidate against a fast pan must score very low (catches ignored guides!)
        let static_cand = vec![good_cand[0].clone(); 10];
        let static_cmp =
            compare_motion_fields(&ref_field, &compute_motion_field(&static_cand, QA_W, QA_H));
        assert!(
            static_cmp.camera_flow_cosine.unwrap() < 0.10,
            "expected static cand camera_flow < 0.10, got {:?}",
            static_cmp.camera_flow_cosine
        );
        assert!(
            static_cmp.motion_similarity.unwrap() < 0.30,
            "expected static cand motion_sim < 0.30, got {:?}",
            static_cmp.motion_similarity
        );
    }

    #[test]
    fn tier0_stability_catches_static_freeze_and_black_flash_glitches() {
        // 1. Frozen clip
        let base = make_shifting_frames(QA_W, QA_H, 1, 0, 0, false)
            .pop()
            .unwrap();
        let frozen = vec![base.clone(); 12];
        let (score_frozen, _, flags_frozen) = analyze_tier0_stability(&frozen, QA_FPS);
        assert!(flags_frozen.contains(&"static_freeze".to_string()));
        assert!(score_frozen < 0.55, "score_frozen={score_frozen}");

        // 2. Smooth clip with a single sudden black corruption frame in the middle
        let mut glitchy = make_shifting_frames(QA_W, QA_H, 12, 3, 0, false);
        glitchy[6].fill(0);
        let (score_glitch, glitches, flags_glitch) = analyze_tier0_stability(&glitchy, QA_FPS);
        assert!(flags_glitch.contains(&"luma_flash_corruption".to_string()));
        assert!(!glitches.is_empty());
        assert!(score_glitch < 0.85, "score_glitch={score_glitch}");
    }

    #[test]
    fn tier0_reports_reference_static_honestly_instead_of_false_fail() {
        let base = make_shifting_frames(QA_W, QA_H, 1, 0, 0, false)
            .pop()
            .unwrap();
        let static_ref = vec![base; 8];
        let moving_cand = make_shifting_frames(QA_W, QA_H, 8, 3, 0, false);
        let cmp = compare_motion_fields(
            &compute_motion_field(&static_ref, QA_W, QA_H),
            &compute_motion_field(&moving_cand, QA_W, QA_H),
        );
        assert!(cmp.reference_static);
        assert!(cmp.motion_similarity.is_none());
    }
}
