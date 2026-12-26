//! Stage-2 Gemini Native-Audio Musical Director & 3-Stage Hybrid Fusion runner.
//!
//! Feeds a full song (MP3/WAV/AAC/FLAC/OGG, or auto-transcoded 128 kbps MP3 for
//! video/oversize files) directly into Google Gemini's native multimodal audio
//! endpoint using the existing `[google] api_key`, enforcing strict `"MM:SS.t"`
//! timecodes so timestamps stay rock-solid across 4–10 minute tracks, then fuses
//! the semantic musical telemetry with Stage-1 pure-Rust DSP downbeats & stereo
//! Center/Side vocal-pause valleys.

use std::path::Path;
use std::time::Duration;

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tracing::info;

use crate::audio_analysis::{
    analyze_audio_file, format_timecode_mmss, fuse_semantic_analysis, AudioAnalysis,
    AudioAnalysisOptions, RawSemanticResponse, DEFAULT_LIPSYNC_MAX_SHOT_S,
};
use crate::config::Config;
use crate::error::{Error, Result};
use crate::jobs::JobStore;
use crate::types::UsageInfo;

/// Default flagship native-audio musical director model (benchmarked live on
/// CASTOR Single #5: catches instrumental turnarounds, subtle whispered outros,
/// and expressive facial/acting cues at ~$0.05/song).
pub const DEFAULT_AUDIO_ANALYSIS_MODEL: &str = "gemini-4-neon";

/// Inline raw-audio ceiling before auto-transcoding to compact MP3
/// (`12 MiB` raw = `16 MiB` base64, safely inside Gemini's `20 MB` REST body cap).
const MAX_INLINE_AUDIO_BYTES: u64 = 12 * 1024 * 1024;

/// Maximum optional lyrics text length accepted by Stage 2.
const MAX_LYRICS_CHARS: usize = 16_000;

/// Options for Stage-2 Gemini Native-Audio Musical Director + Stage-3 fusion.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SemanticAudioOptions {
    /// Optional Gemini model override (default: `gemini-4-neon`; also accepts
    /// `gemini-3.8-flash`, `gemini-4-argon`, `gemini-4-carbon`, `gemini-3.1-pro-preview`, etc.).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Optional reference lyrics text for verbatim line spelling & stanza locking.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lyrics: Option<String>,
    /// Optional visual/aesthetic direction hint (e.g. `"dark Nordic noir — prefer dip_black"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style_context: Option<String>,
    /// Maximum unbroken lip-sync block length in seconds (default 24.0s, clamped 6..=60s).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lipsync_max_shot_s: Option<f64>,
}

/// Validate and resolve a Gemini audio-analysis model slug or ergonomic alias.
/// Strict allowlist prevents URL path injection into `:generateContent`.
pub fn resolve_audio_analysis_model(raw: Option<&str>) -> Result<&'static str> {
    let s = raw.unwrap_or("").trim().to_ascii_lowercase();
    match s.as_str() {
        "" | "default" | "neon" | "4-neon" | "gemini-4-neon" => Ok("gemini-4-neon"),
        "argon" | "4-argon" | "gemini-4-argon" => Ok("gemini-4-argon"),
        "carbon" | "4-carbon" | "gemini-4-carbon" => Ok("gemini-4-carbon"),
        "hydrogen" | "4-hydrogen" | "gemini-4-hydrogen" => Ok("gemini-4-hydrogen"),
        "flash" | "3.8-flash" | "gemini-3.8-flash" => Ok("gemini-3.8-flash"),
        "3.7-flash" | "gemini-3.7-flash" => Ok("gemini-3.7-flash"),
        "3.6-flash" | "gemini-3.6-flash" => Ok("gemini-3.6-flash"),
        "3.5-flash" | "gemini-3.5-flash" => Ok("gemini-3.5-flash"),
        "pro" | "3.1-pro" | "gemini-3.1-pro-preview" => Ok("gemini-3.1-pro-preview"),
        "2.5-flash" | "gemini-2.5-flash" => Ok("gemini-2.5-flash"),
        "2.5-pro" | "gemini-2.5-pro" => Ok("gemini-2.5-pro"),
        other => Err(Error::invalid_mode(format!(
            "unsupported semantic audio analysis model {other:?} (use gemini-4-neon, gemini-3.8-flash, gemini-4-argon, gemini-4-carbon, gemini-3.1-pro-preview, or gemini-2.5-flash)"
        ))),
    }
}

/// Approximate USD estimate for a Gemini native-audio analysis call.
pub fn estimate_semantic_audio_usd(model: &str, duration_s: f64) -> f64 {
    let audio_tokens = duration_s.max(1.0) * 30.0;
    let input_tokens = audio_tokens + 2_000.0;
    let output_tokens = 8_000.0;
    let (in_per_m, out_per_m) = if model.contains("flash") {
        (0.75, 2.50)
    } else {
        // gemini-4-neon / argon / pro tier
        (2.50, 10.00)
    };
    let est = (input_tokens * in_per_m + output_tokens * out_per_m) / 1_000_000.0;
    (est * 10_000.0).round() / 10_000.0
}

fn estimate_from_usage_metadata(model: &str, meta: Option<&Value>, duration_s: f64) -> UsageInfo {
    let (in_per_m, out_per_m) = if model.contains("flash") {
        (0.75, 2.50)
    } else {
        (2.50, 10.00)
    };
    let usd = if let Some(m) = meta {
        let prompt_tok = m
            .get("promptTokenCount")
            .and_then(|v| v.as_f64())
            .unwrap_or(duration_s * 30.0 + 1_500.0);
        let cand_tok = m
            .get("candidatesTokenCount")
            .and_then(|v| v.as_f64())
            .unwrap_or(7_500.0);
        let thought_tok = m
            .get("thoughtsTokenCount")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        let raw = (prompt_tok * in_per_m + (cand_tok + thought_tok) * out_per_m) / 1_000_000.0;
        (raw * 10_000.0).round() / 10_000.0
    } else {
        estimate_semantic_audio_usd(model, duration_s)
    };
    UsageInfo {
        estimated_usd: Some(usd),
        upstream_ticks: None,
    }
}

/// Build the strict `"MM:SS.t"` music-video director prompt for Gemini Native Audio.
pub fn build_musical_director_prompt(
    duration_s: f64,
    lyrics: Option<&str>,
    style_context: Option<&str>,
) -> String {
    let dur_tc = format_timecode_mmss(duration_s);
    let lyrics_block = lyrics
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|l| {
            format!(
                "\nReference lyrics (use for verbatim spelling; still accurately capture any repeats, ad-libs, whispers, or omitted lines actually heard in the audio):\n---\n{l}\n---\n"
            )
        })
        .unwrap_or_default();

    let style_block = style_context
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("\nVisual/editing style context: {s}\n"))
        .unwrap_or_default();

    format!(
        r#"Listen carefully to the ENTIRE attached audio track (exact duration {dur_tc} = {duration_s:.1}s) and produce a precision music-video director's analysis.{lyrics_block}{style_block}
CRITICAL TIMECODE RULE:
Every timestamp MUST be a string in strict "MM:SS.t" clock format (minutes:seconds.tenths), from "00:00.0" up to "{dur_tc}".
Examples: 21.0 seconds = "00:21.0", 101.2 seconds = "01:41.2", 192.5 seconds = "03:12.5".
NEVER drop the colon. NEVER exceed "{dur_tc}". Always separate instrumental turnarounds/interludes into their own sections with has_vocals: false.

Transition selection guidance:
- Use "dip_black" (0.18–0.35s) for dark, moody, nocturnal, or intimate cuts.
- Use "flash_white" (0.18–0.30s) for explosive bass drops, bright light bursts, or climax entries.
- Use "fade" only for dreamy instrumental B-roll handoffs (avoid noisy stipple "dissolve").
- Use "cut" only for sharp intentional rhythmic snap-cuts.

Return ONLY valid JSON matching this exact schema:
{{
  "musical_profile": {{
    "key": "e.g. F# minor",
    "genre_tags": ["..."],
    "vocal_timbre": "concise description of vocal texture and dynamic range",
    "overall_arc": "1-2 sentence emotional arc of the song"
  }},
  "sections": [
    {{
      "label": "intro|verse_1|pre_chorus_1|chorus_1|turnaround|verse_2|pre_chorus_2|chorus_2|bridge|final_chorus|outro",
      "start_tc": "00:00.0",
      "end_tc": "00:20.4",
      "has_vocals": false,
      "vocal_delivery": "instrumental|whispered|breathy|intimate|sultry|soaring|belted|raw_vibrato|spoken",
      "emotional_tone": "concise emotional mood",
      "intensity_0_10": 3,
      "facial_expression_cue": "specific expressive face/brow/eye/head acting cue (avoid stiff neutral faces on intense passages)",
      "recommended_shot_type": "lipsync_cu|lipsync_med|ref2va_orbit|broll_narrative|v2v_visualizer",
      "recommended_transition_in": "dip_black|flash_white|fade|cut",
      "recommended_transition_dur_s": 0.25
    }}
  ],
  "vocal_phrases": [
    {{
      "section": "verse_1",
      "text": "exact complete sung line or natural phrase",
      "start_tc": "00:20.4",
      "end_tc": "00:24.8",
      "pause_after_s": 0.4,
      "safe_cut_after": true,
      "delivery": "breathy",
      "facial_cue": "specific expressive face/eye/breath cue for this line"
    }}
  ],
  "emotional_peaks": [
    {{
      "tc": "01:00.7",
      "label": "short peak name",
      "description": "what happens musically and vocally at this exact moment"
    }}
  ]
}}"#
    )
}

fn detect_inline_audio_mime(path: &Path) -> Option<&'static str> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())?;
    match ext.as_str() {
        "mp3" => Some("audio/mpeg"),
        "wav" => Some("audio/wav"),
        "ogg" => Some("audio/ogg"),
        "flac" => Some("audio/flac"),
        "m4a" | "aac" => Some("audio/aac"),
        _ => None,
    }
}

/// Read audio bytes directly when small & native audio, or transcode to compact
/// 128 kbps MP3 (falling back to 64 kbps mono on very long tracks) via `ffmpeg`
/// when input is video or >12 MiB (`16 MiB` base64 < `20 MB` Gemini inline cap).
fn prepare_audio_for_gemini(path: &Path) -> Result<(Vec<u8>, &'static str)> {
    let meta = std::fs::metadata(path)?;
    if let Some(mime) = detect_inline_audio_mime(path) {
        if meta.len() <= MAX_INLINE_AUDIO_BYTES {
            return Ok((std::fs::read(path)?, mime));
        }
    }
    for (bitrate, channels) in [("128k", "2"), ("64k", "1")] {
        let tmp = std::env::temp_dir().join(format!(
            "imaginarium-gemini-audio-{}.mp3",
            crate::types::JobId::new()
        ));
        let out = crate::subprocess::run_ffmpeg_bounded(
            [
                "-nostdin",
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-i",
                &path.display().to_string(),
                "-vn",
                "-ac",
                channels,
                "-c:a",
                "libmp3lame",
                "-b:a",
                bitrate,
                &tmp.display().to_string(),
            ],
            Duration::from_secs(120),
            crate::subprocess::DEFAULT_MAX_STDOUT_BYTES,
        )?;
        if !out.status.success() {
            let _ = std::fs::remove_file(&tmp);
            return Err(Error::other(format!(
                "ffmpeg audio transcode failed: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            )));
        }
        let bytes = std::fs::read(&tmp)?;
        let _ = std::fs::remove_file(&tmp);
        if bytes.is_empty() {
            return Err(Error::other("transcoded audio for Gemini is empty"));
        }
        if (bytes.len() as u64) <= MAX_INLINE_AUDIO_BYTES || bitrate == "64k" {
            return Ok((bytes, "audio/mpeg"));
        }
    }
    Err(Error::other("failed to prepare inline audio for Gemini"))
}

/// Strip optional ```json ... ``` fences if a model wraps JSON text.
fn strip_json_fences(raw: &str) -> &str {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("```") {
        let rest = rest
            .strip_prefix("json")
            .or_else(|| rest.strip_prefix("JSON"))
            .unwrap_or(rest)
            .trim_start_matches(['\r', '\n']);
        if let Some(inner) = rest.strip_suffix("```") {
            return inner.trim();
        }
    }
    trimmed
}

/// Stage-2 Gemini Native-Audio call returning parsed [`RawSemanticResponse`] and [`UsageInfo`].
pub async fn analyze_audio_semantic(
    cfg: &Config,
    path: &Path,
    duration_s: f64,
    opts: &SemanticAudioOptions,
    store: Option<&JobStore>,
) -> Result<(String, RawSemanticResponse, UsageInfo)> {
    let model = resolve_audio_analysis_model(opts.model.as_deref())?;
    if let Some(l) = &opts.lyrics {
        if l.chars().count() > MAX_LYRICS_CHARS {
            return Err(Error::invalid_mode(format!(
                "lyrics exceed maximum length of {MAX_LYRICS_CHARS} characters"
            )));
        }
    }

    let est_usd = estimate_semantic_audio_usd(model, duration_s);
    let key = cfg.resolve_google_api_key()?;
    let aux_spend_id = if est_usd > 0.0 {
        if let Some(s) = store {
            Some(s.reserve_auxiliary_spend("audio_semantic", model, est_usd, &cfg.limits)?)
        } else {
            cfg.limits.check(est_usd, 0.0)?;
            None
        }
    } else {
        None
    };

    let path_owned = path.to_path_buf();
    let (bytes, mime) =
        match tokio::task::spawn_blocking(move || prepare_audio_for_gemini(&path_owned))
            .await
            .map_err(|e| Error::other(format!("prepare audio task: {e}")))
            .and_then(|r| r)
        {
            Ok(v) => v,
            Err(e) => {
                if let (Some(s), Some(id)) = (store, aux_spend_id.as_deref()) {
                    let _ = s.settle_auxiliary_spend(id, None);
                }
                return Err(e);
            }
        };

    let prompt = build_musical_director_prompt(
        duration_s,
        opts.lyrics.as_deref(),
        opts.style_context.as_deref(),
    );

    let mut gen_cfg = json!({
        "responseMimeType": "application/json",
        "temperature": 0.1,
    });
    if model.contains("3.8-flash") {
        gen_cfg["thinkingConfig"] = json!({ "thinkingBudget": 1024 });
    }

    let payload = json!({
        "contents": [{
            "role": "user",
            "parts": [
                {
                    "inline_data": {
                        "mime_type": mime,
                        "data": base64::engine::general_purpose::STANDARD.encode(&bytes),
                    }
                },
                { "text": prompt }
            ]
        }],
        "generationConfig": gen_cfg,
    });

    let url = format!("{}/models/{model}:generateContent", cfg.google_base_url());
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(180))
        .user_agent(format!("imaginarium-rs/{}", crate::VERSION))
        .build()
        .map_err(|e| Error::other(format!("http client: {e}")))?;

    info!(
        model = model,
        audio_bytes = bytes.len(),
        duration_s = duration_s,
        "running Stage-2 Gemini native-audio musical analysis"
    );

    let resp = match http
        .post(&url)
        .header("x-goog-api-key", key)
        .json(&payload)
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            if let (Some(s), Some(id)) = (store, aux_spend_id.as_deref()) {
                let _ = s.settle_auxiliary_spend(id, None);
            }
            return Err(Error::other(format!("Google audio analysis request: {e}")));
        }
    };

    let status = resp.status();
    let text = resp
        .text()
        .await
        .map_err(|e| Error::other(format!("read Google audio analysis response: {e}")))?;

    if !status.is_success() {
        if let (Some(s), Some(id)) = (store, aux_spend_id.as_deref()) {
            let _ = s.settle_auxiliary_spend(id, None);
        }
        return Err(Error::Upstream {
            status: status.as_u16(),
            body: text.chars().take(600).collect::<String>(),
        });
    }

    let doc: Value = serde_json::from_str(&text)
        .map_err(|e| Error::other(format!("parse Google audio analysis envelope: {e}")))?;

    let cand_text = extract_non_thought_candidate_text(&doc).ok_or_else(|| {
        Error::other(format!(
            "Google audio analysis response missing non-thought candidates[0].content.parts[].text: {}",
            text.chars().take(300).collect::<String>()
        ))
    })?;

    let cleaned = strip_json_fences(cand_text);
    let parsed: RawSemanticResponse = serde_json::from_str(cleaned).map_err(|e| {
        Error::other(format!(
            "parse Gemini semantic music JSON: {e} (preview: {})",
            cleaned.chars().take(300).collect::<String>()
        ))
    })?;

    let usage = estimate_from_usage_metadata(model, doc.get("usageMetadata"), duration_s);
    if let (Some(s), Some(id)) = (store, aux_spend_id.as_deref()) {
        let _ = s.settle_auxiliary_spend(id, usage.estimated_usd);
    }
    Ok((model.to_string(), parsed, usage))
}

/// Extract the first non-`thought` text part from a Gemini `generateContent` response.
pub(crate) fn extract_non_thought_candidate_text(doc: &Value) -> Option<&str> {
    doc.get("candidates")
        .and_then(|c| c.as_array())
        .and_then(|arr| arr.first())
        .and_then(|c| c.get("content"))
        .and_then(|c| c.get("parts"))
        .and_then(|p| p.as_array())
        .and_then(|parts| {
            parts.iter().find_map(|p| {
                if p.get("thought").and_then(Value::as_bool).unwrap_or(false) {
                    return None;
                }
                p.get("text")
                    .and_then(Value::as_str)
                    .filter(|t| !t.trim().is_empty())
            })
        })
}

/// Complete **3-Stage Hybrid Musical Engine**:
/// 1. Stage 1 — Local pure-Rust DSP (BPM, beats, downbeats, RMS energy, stereo Center/Side vocal-pause VAD).
/// 2. Stage 2 (when `semantic_opts.is_some()`) — Gemini Native-Audio Musical Director (`gemini-4-neon` default).
/// 3. Stage 3 (when `semantic_opts.is_some()`) — Deterministic `MM:SS.t` snapping onto DSP pause valleys + unbroken `LipsyncBlock` planning.
pub async fn analyze_audio_hybrid(
    cfg: &Config,
    path: &Path,
    dsp_opts: &AudioAnalysisOptions,
    semantic_opts: Option<&SemanticAudioOptions>,
    store: Option<&JobStore>,
) -> Result<AudioAnalysis> {
    let path_dsp = path.to_path_buf();
    let opts_dsp = dsp_opts.clone();
    let mut analysis =
        tokio::task::spawn_blocking(move || analyze_audio_file(&path_dsp, &opts_dsp))
            .await
            .map_err(|e| Error::other(format!("audio DSP task failed: {e}")))??;

    if let Some(sem) = semantic_opts {
        let (model_name, raw, usage) =
            analyze_audio_semantic(cfg, path, analysis.duration_s, sem, store).await?;
        let max_ls = sem.lipsync_max_shot_s.unwrap_or(DEFAULT_LIPSYNC_MAX_SHOT_S);
        fuse_semantic_analysis(&mut analysis, &model_name, raw, max_ls, Some(usage));
    }

    Ok(analysis)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_model_aliases_and_rejects_injection() {
        assert_eq!(resolve_audio_analysis_model(None).unwrap(), "gemini-4-neon");
        assert_eq!(
            resolve_audio_analysis_model(Some("neon")).unwrap(),
            "gemini-4-neon"
        );
        assert_eq!(
            resolve_audio_analysis_model(Some("3.8-flash")).unwrap(),
            "gemini-3.8-flash"
        );
        assert_eq!(
            resolve_audio_analysis_model(Some("pro")).unwrap(),
            "gemini-3.1-pro-preview"
        );
        assert!(resolve_audio_analysis_model(Some("../evil")).is_err());
        assert!(resolve_audio_analysis_model(Some("gpt-4o")).is_err());

        let doc = serde_json::json!({
            "candidates": [{
                "content": {
                    "parts": [
                        { "thought": true, "text": "Let me analyze the chorus structure..." },
                        { "text": "{\"genre\":\"synthwave\"}" }
                    ]
                }
            }]
        });
        assert_eq!(
            extract_non_thought_candidate_text(&doc),
            Some("{\"genre\":\"synthwave\"}")
        );
    }

    #[test]
    fn strips_markdown_json_fences_cleanly() {
        let fenced = "```json\n{\"musical_profile\":{}}\n```";
        assert_eq!(strip_json_fences(fenced), "{\"musical_profile\":{}}");
        assert_eq!(strip_json_fences("  {\"ok\":true}  "), "{\"ok\":true}");
    }

    #[test]
    fn prompt_embeds_exact_mmss_and_optional_lyrics() {
        let p = build_musical_director_prompt(
            277.74,
            Some("Two in the morning"),
            Some("dark Nordic noir"),
        );
        assert!(p.contains("04:37.7"));
        assert!(p.contains("Two in the morning"));
        assert!(p.contains("dark Nordic noir"));
        assert!(p.contains("dip_black"));
    }

    #[test]
    fn cost_estimate_reasonable_for_5min_song() {
        let flash = estimate_semantic_audio_usd("gemini-3.8-flash", 280.0);
        let neon = estimate_semantic_audio_usd("gemini-4-neon", 280.0);
        assert!(flash > 0.01 && flash < 0.05, "flash={flash}");
        assert!(neon > 0.04 && neon < 0.15, "neon={neon}");
    }
}
