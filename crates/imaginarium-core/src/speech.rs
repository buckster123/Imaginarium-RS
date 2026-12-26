//! Multi-provider Speech / Text-to-Speech (TTS) synthesis.
//!
//! Live-verified backends:
//! - **Google Gemini 3.8 Flash / Flash-Lite TTS** (`POST /v1beta/models/{model}:generateContent`
//!   with `responseModalities: ["AUDIO"]` + `speechConfig.voiceConfig.prebuiltVoiceConfig`) —
//!   supports natural-language acting direction (`style`) and 30 prebuilt voices (`Kore`, `Aoede`,
//!   `Zephyr`, `Leda`, `Despina`, `Charon`, …).
//! - **xAI Grok Voice TTS** (`POST /v1/tts` with `{text, voice_id, language, output_format}`) —
//!   supports built-in voices (`eve`, `ara`, `rex`, `sal`, `leo`) + custom voice IDs + inline stage
//!   tags (`[pause]`, `[whisper]`, `[sigh]`, `[laugh]`).
//! - **Local TTS sidecar** (`IMAGINARIUM_LOCAL_TTS_URL`, default `http://127.0.0.1:8770/synth` for
//!   ApexOS `apex-tts` Kokoro-82M, or OpenAI-compatible `/v1/audio/speech` for Kyutai `Pocket-TTS` /
//!   `Kokoro-FastAPI`).

use std::time::Duration;

use base64::Engine as _;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::config::Config;
use crate::error::{Error, Result};
use crate::estimate::estimate_speech;
use crate::jobs::JobStore;
use crate::library::{self, Library};
use crate::models::{ModelId, ProviderId};
use crate::types::{Asset, AssetId, AssetKind, JobMode, JobResult, JobStatus, UsageInfo};

/// Maximum text length per single TTS request (chars).
pub const MAX_SPEECH_CHARS: usize = 8_000;

/// Request payload for multi-provider speech generation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpeechGenerateRequest {
    pub text: String,
    pub model: ModelId,
    /// Voice persona name/ID (Google: `Kore`/`Aoede`/`Zephyr`/…; xAI: `eve`/`ara`/`rex`/`sal`/`leo`/custom; Local: `af_sky`/`af_heart`/…).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice: Option<String>,
    /// Optional natural-language acting/delivery direction (Google Gemini TTS: e.g. "Speak softly, breathy late-night radio voice").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    /// BCP-47 language code (xAI default: `"en"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// Output container/codec (`"wav"` default, or `"mp3"` on xAI/OpenAI-local).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_format: Option<String>,
}

/// Build the Google Gemini 3.8 `generateContent` JSON payload for TTS.
///
/// Gemini 3.8 TTS treats `parts[0].text` strictly as a verbatim transcript
/// (supporting inline angle-bracket tags like `<short pause>`, `<breath>`,
/// `<sigh>`). Turn-level delivery direction MUST go in `speechMetadata.style`
/// rather than being prefixed onto `text` (otherwise the model reads the
/// direction out loud).
pub fn build_google_tts_payload(req: &SpeechGenerateRequest) -> Value {
    let voice = req
        .voice
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Kore");
    let mut part = json!({ "text": req.text.trim() });
    if let Some(style) = req
        .style
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        part["speechMetadata"] = json!({ "style": style });
    }
    json!({
        "contents": [{ "role": "user", "parts": [part] }],
        "generationConfig": {
            "responseModalities": ["AUDIO"],
            "speechConfig": {
                "voiceConfig": {
                    "prebuiltVoiceConfig": {
                        "voiceName": voice
                    }
                }
            }
        }
    })
}

/// Build the xAI `POST /v1/tts` JSON payload.
pub fn build_xai_tts_payload(req: &SpeechGenerateRequest) -> Value {
    let voice = req
        .voice
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("eve");
    let language = req
        .language
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("en");
    let codec = match req
        .output_format
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .as_deref()
    {
        Some("mp3") => "mp3",
        _ => "wav",
    };
    json!({
        "text": req.text.trim(),
        "voice_id": voice,
        "language": language,
        "output_format": {
            "codec": codec,
            "sample_rate": 24000
        }
    })
}

/// Build a local TTS payload — auto-detects OpenAI-compatible `/v1/audio/speech`
/// (Kyutai Pocket-TTS / Kokoro-FastAPI / OpenedAI-Speech) vs ApexOS `apex-tts` `/synth`.
pub fn build_local_tts_payload(
    req: &SpeechGenerateRequest,
    url: &str,
    default_voice: &str,
) -> Value {
    let voice = req
        .voice
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(default_voice);
    let trimmed_url = url.trim_end_matches('/');
    if trimmed_url.ends_with("/audio/speech") {
        let fmt = match req
            .output_format
            .as_deref()
            .map(|s| s.trim().to_ascii_lowercase())
            .as_deref()
        {
            Some("mp3") => "mp3",
            _ => "wav",
        };
        json!({
            "model": "tts-1",
            "input": req.text.trim(),
            "voice": voice,
            "response_format": fmt
        })
    } else {
        json!({
            "text": req.text.trim(),
            "voice": voice
        })
    }
}

/// Wrap raw 16-bit signed little-endian PCM bytes in a standard 44-byte RIFF/WAVE header.
pub fn pcm16_to_wav(pcm: &[u8], sample_rate: u32, channels: u16) -> Vec<u8> {
    let bits_per_sample: u16 = 16;
    let byte_rate = sample_rate * u32::from(channels) * u32::from(bits_per_sample / 8);
    let block_align = channels * (bits_per_sample / 8);
    let data_len = pcm.len() as u32;
    let riff_len = 36u32.saturating_add(data_len);
    let mut out = Vec::with_capacity(44 + pcm.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_len.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&bits_per_sample.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    out.extend_from_slice(pcm);
    out
}

fn parse_pcm_rate(mime: &str) -> u32 {
    for part in mime.split(';') {
        if let Some(v) = part.trim().strip_prefix("rate=") {
            if let Ok(r) = v.trim().parse::<u32>() {
                if (8_000..=192_000).contains(&r) {
                    return r;
                }
            }
        }
    }
    24_000
}

/// Extract audio bytes + extension from a Google `generateContent` JSON response.
pub fn extract_google_audio(doc: &Value) -> Result<(Vec<u8>, &'static str)> {
    let parts = doc
        .get("candidates")
        .and_then(|c| c.as_array())
        .and_then(|arr| arr.first())
        .and_then(|c| c.get("content"))
        .and_then(|c| c.get("parts"))
        .and_then(|p| p.as_array())
        .ok_or_else(|| Error::other("Google TTS response missing candidates[0].content.parts"))?;

    for p in parts {
        if let Some(inline) = p.get("inlineData").or_else(|| p.get("inline_data")) {
            let b64 = inline
                .get("data")
                .and_then(|v| v.as_str())
                .ok_or_else(|| Error::other("Google TTS inlineData missing data"))?;
            let mime = inline
                .get("mimeType")
                .or_else(|| inline.get("mime_type"))
                .and_then(|v| v.as_str())
                .unwrap_or("audio/wav");
            let raw = base64::engine::general_purpose::STANDARD
                .decode(b64.trim())
                .map_err(|e| Error::other(format!("Google TTS base64 decode: {e}")))?;
            if raw.is_empty() {
                return Err(Error::other("Google TTS returned empty audio"));
            }
            if mime.to_ascii_lowercase().contains("l16")
                || mime.to_ascii_lowercase().contains("pcm")
            {
                let rate = parse_pcm_rate(mime);
                return Ok((pcm16_to_wav(&raw, rate, 1), "wav"));
            }
            let ext = if raw.starts_with(b"RIFF") {
                "wav"
            } else if raw.starts_with(b"ID3")
                || (raw.len() >= 2 && raw[0] == 0xFF && (raw[1] & 0xE0) == 0xE0)
                || mime.contains("mpeg")
                || mime.contains("mp3")
            {
                "mp3"
            } else {
                "wav"
            };
            return Ok((raw, ext));
        }
    }
    Err(Error::other(
        "Google TTS response contained no inline audio part",
    ))
}

/// Synthesize speech through the selected provider and persist it in the local library.
pub async fn speech_generate(
    cfg: &Config,
    req: SpeechGenerateRequest,
    library: &Library,
    store: Option<&JobStore>,
) -> Result<JobResult> {
    if !req.model.is_speech() {
        return Err(Error::invalid_mode(format!(
            "model {} is not a speech/TTS model (use gemini-tts, gemini-tts-lite, grok-tts, or local-tts)",
            req.model.as_str()
        )));
    }
    cfg.limits.check_model_license(req.model)?;
    let text = req.text.trim();
    if text.is_empty() {
        return Err(Error::invalid_mode("speech text must not be empty"));
    }
    if text.chars().count() > MAX_SPEECH_CHARS {
        return Err(Error::invalid_mode(format!(
            "speech text exceeds {MAX_SPEECH_CHARS} characters"
        )));
    }

    let est = estimate_speech(req.model, text.chars().count());
    // Resolve required credentials prior to reserving spend so missing keys fail without DB side effects.
    let resolved_key = match req.model.provider() {
        ProviderId::Google => Some(cfg.resolve_google_api_key()?),
        ProviderId::Xai => Some(cfg.resolve_api_key()?),
        ProviderId::Local => None,
        _ => {
            return Err(Error::invalid_mode(format!(
                "{} is not a speech/TTS model",
                req.model.as_str()
            )));
        }
    };

    let mut job = crate::jobs::pending_job(
        JobMode::SpeechGenerate,
        req.model.as_str(),
        Some(text.to_string()),
    );
    job.status = JobStatus::Running;
    crate::jobs::check_or_reserve_spend(store, &cfg.limits, &mut job, est.estimated_usd)?;

    let fail_speech_job = |mut job: JobResult, err: Error| -> Result<JobResult> {
        job.ok = false;
        job.status = JobStatus::Failed;
        job.error = Some(err.to_string());
        job.error_type = Some(match &err {
            Error::UpstreamTransport(_) => "transport".into(),
            Error::InvalidMode(_) => "invalid_mode".into(),
            _ => "upstream".into(),
        });
        job.completed_at = Some(Utc::now());
        if let Some(db) = store {
            let _ = db.upsert_result(&job);
        }
        Err(err)
    };

    let http = match reqwest::Client::builder()
        .timeout(Duration::from_secs(120))
        .user_agent(format!("imaginarium-rs/{}", crate::VERSION))
        .build()
    {
        Ok(c) => c,
        Err(e) => return fail_speech_job(job, Error::other(format!("http client: {e}"))),
    };

    let synth_res: Result<(Vec<u8>, &'static str)> = async {
        match req.model.provider() {
            ProviderId::Google => {
                let key = resolved_key.unwrap_or_default();
                let url = format!(
                    "{}/models/{}:generateContent",
                    cfg.google_base_url(),
                    req.model.as_str()
                );
                let payload = build_google_tts_payload(&req);
                let resp = http
                    .post(&url)
                    .header("x-goog-api-key", key)
                    .json(&payload)
                    .send()
                    .await
                    .map_err(|e| Error::other(format!("Google TTS request: {e}")))?;
                let status = resp.status();
                let body = resp
                    .text()
                    .await
                    .map_err(|e| Error::other(format!("Google TTS body: {e}")))?;
                if !status.is_success() {
                    return Err(Error::Upstream {
                        status: status.as_u16(),
                        body: body.chars().take(600).collect(),
                    });
                }
                let doc: Value = serde_json::from_str(&body)
                    .map_err(|e| Error::other(format!("Google TTS JSON: {e}")))?;
                extract_google_audio(&doc)
            }
            ProviderId::Xai => {
                let key = resolved_key.unwrap_or_default();
                let url = format!("{}/tts", cfg.base_url());
                let payload = build_xai_tts_payload(&req);
                let resp = http
                    .post(&url)
                    .bearer_auth(key)
                    .json(&payload)
                    .send()
                    .await
                    .map_err(|e| Error::other(format!("xAI TTS request: {e}")))?;
                let status = resp.status();
                let ct = resp
                    .headers()
                    .get(reqwest::header::CONTENT_TYPE)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let raw = resp
                    .bytes()
                    .await
                    .map_err(|e| Error::other(format!("xAI TTS bytes: {e}")))?;
                if !status.is_success() {
                    let err_txt = String::from_utf8_lossy(&raw).chars().take(600).collect();
                    return Err(Error::Upstream {
                        status: status.as_u16(),
                        body: err_txt,
                    });
                }
                if raw.is_empty() {
                    return Err(Error::other("xAI TTS returned empty audio"));
                }
                let ext = if raw.starts_with(b"RIFF") {
                    "wav"
                } else if ct.contains("mpeg") || ct.contains("mp3") || raw.starts_with(b"ID3") {
                    "mp3"
                } else {
                    "wav"
                };
                Ok((raw.to_vec(), ext))
            }
            ProviderId::Local => {
                let url = cfg.resolve_local_tts_url();
                let payload = build_local_tts_payload(&req, &url, &cfg.local_tts.default_voice);
                let resp = http
                    .post(&url)
                    .json(&payload)
                    .send()
                    .await
                    .map_err(|e| {
                        Error::other(format!(
                            "local TTS unreachable at {url} ({e}) — start apex-tts/Pocket-TTS or set IMAGINARIUM_LOCAL_TTS_URL"
                        ))
                    })?;
                let status = resp.status();
                let ct = resp
                    .headers()
                    .get(reqwest::header::CONTENT_TYPE)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let raw = resp
                    .bytes()
                    .await
                    .map_err(|e| Error::other(format!("local TTS bytes: {e}")))?;
                if !status.is_success() {
                    let err_txt = String::from_utf8_lossy(&raw).chars().take(400).collect();
                    return Err(Error::Upstream {
                        status: status.as_u16(),
                        body: err_txt,
                    });
                }
                if raw.is_empty() {
                    return Err(Error::other("local TTS returned empty audio"));
                }
                let ext = if raw.starts_with(b"RIFF") {
                    "wav"
                } else if ct.contains("mpeg") || ct.contains("mp3") || raw.starts_with(b"ID3") {
                    "mp3"
                } else {
                    "wav"
                };
                Ok((raw.to_vec(), ext))
            }
            _ => Err(Error::invalid_mode(format!(
                "{} is not a speech/TTS model",
                req.model.as_str()
            ))),
        }
    }
    .await;

    let (bytes, ext) = match synth_res {
        Ok(pair) => {
            if pair.0.is_empty() {
                return fail_speech_job(job, Error::other("TTS provider returned 0-byte audio"));
            }
            pair
        }
        Err(e) => return fail_speech_job(job, e),
    };

    let job_id = job.job_id.clone();
    let now = job.created_at;
    let dir = match library.ensure_job_dir(&job_id) {
        Ok(d) => d,
        Err(e) => return fail_speech_job(job, e),
    };
    let filename = format!("00.{ext}");
    let out_path = dir.join(&filename);
    if let Err(e) = std::fs::write(&out_path, &bytes) {
        return fail_speech_job(job, Error::from(e));
    }

    let duration_s = crate::craft_video::probe_media(&out_path)
        .ok()
        .map(|p| p.duration_s)
        .filter(|&d| d > 0.0);

    let meta = json!({
        "job_id": job_id.as_str(),
        "mode": JobMode::SpeechGenerate.as_str(),
        "model": req.model.as_str(),
        "voice": req.voice,
        "style": req.style,
        "language": req.language,
        "text": text,
        "duration_s": duration_s,
        "bytes": bytes.len(),
        "created_at": now.to_rfc3339(),
    });
    let _ = library.write_meta(&dir, &meta);
    let _ = library.write_prompt(&dir, text);

    let asset = Asset {
        id: AssetId::new(),
        kind: AssetKind::Audio,
        local_path: Some(out_path.display().to_string()),
        content_url: Some(Library::content_url(&job_id, 0)),
        upstream_url: None,
        file_id: None,
        public_url: None,
        mime_type: Some(library::mime_for_ext(ext).to_string()),
    };

    job.ok = true;
    job.status = JobStatus::Done;
    job.assets = vec![asset];
    job.usage = Some(UsageInfo {
        estimated_usd: Some(est.estimated_usd),
        upstream_ticks: None,
    });
    job.completed_at = Some(Utc::now());
    if let Some(db) = store {
        db.upsert_result(&job)?;
    }

    Ok(job)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn google_tts_payload_includes_style_and_voice() {
        let req = SpeechGenerateRequest {
            text: "The copper line is humming. <short pause> Can you hear me?".into(),
            model: ModelId::Gemini38FlashTts,
            voice: Some("Aoede".into()),
            style: Some("whispered, intimate midnight radio".into()),
            language: None,
            output_format: None,
        };
        let p = build_google_tts_payload(&req);
        assert_eq!(
            p["contents"][0]["parts"][0]["text"],
            "The copper line is humming. <short pause> Can you hear me?"
        );
        assert_eq!(
            p["contents"][0]["parts"][0]["speechMetadata"]["style"],
            "whispered, intimate midnight radio"
        );
        assert_eq!(p["generationConfig"]["responseModalities"][0], "AUDIO");
        assert_eq!(
            p["generationConfig"]["speechConfig"]["voiceConfig"]["prebuiltVoiceConfig"]
                ["voiceName"],
            "Aoede"
        );
    }

    #[test]
    fn xai_and_local_tts_payloads_match_live_wire_contracts() {
        let xai_req = SpeechGenerateRequest {
            text: "Signal locked.".into(),
            model: ModelId::GrokTts,
            voice: Some("eve".into()),
            style: None,
            language: Some("en".into()),
            output_format: Some("mp3".into()),
        };
        let xp = build_xai_tts_payload(&xai_req);
        assert_eq!(xp["voice_id"], "eve");
        assert_eq!(xp["language"], "en");
        assert_eq!(xp["output_format"]["codec"], "mp3");

        let loc_req = SpeechGenerateRequest {
            text: "Hello local.".into(),
            model: ModelId::LocalTts,
            voice: Some("af_sky".into()),
            style: None,
            language: None,
            output_format: Some("wav".into()),
        };
        let apex = build_local_tts_payload(&loc_req, "http://127.0.0.1:8770/synth", "af_sky");
        assert_eq!(apex["text"], "Hello local.");
        assert_eq!(apex["voice"], "af_sky");

        let oai =
            build_local_tts_payload(&loc_req, "http://127.0.0.1:8000/v1/audio/speech", "af_sky");
        assert_eq!(oai["input"], "Hello local.");
        assert_eq!(oai["response_format"], "wav");
    }

    #[test]
    fn pcm16_wraps_valid_wav_header() {
        let wav = pcm16_to_wav(&[0u8; 480], 24_000, 1);
        assert_eq!(&wav[..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(wav.len(), 44 + 480);
    }
}
