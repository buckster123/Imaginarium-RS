//! Cost estimator (approximate; not a billing API).

use serde::{Deserialize, Serialize};

use crate::models::{self, ModelId};

/// Official Video 1.5 output rates (xAI model card, 2026-12).
pub const VIDEO15_USD_480P: f64 = 0.08;
pub const VIDEO15_USD_720P: f64 = 0.14;
pub const VIDEO15_USD_1080P: f64 = 0.25;

/// Official Video 1.5 Lite output rates (xAI model card, 2026-12; 1080p upscaled from 720p).
pub const VIDEO15_LITE_USD_480P: f64 = 0.02;
pub const VIDEO15_LITE_USD_720P: f64 = 0.03;
pub const VIDEO15_LITE_USD_1080P: f64 = 0.14;

/// Legacy `grok-imagine-video` (flat-ish; 720p is the top end).
pub const VIDEO_USD_480P: f64 = 0.05;
pub const VIDEO_USD_720P: f64 = 0.07;

/// Approximate Google Gemini Omni 1.2 Flash rates by resolution.
pub const OMNI_USD_360P: f64 = 0.05;
pub const OMNI_USD_720P: f64 = 0.10;
pub const OMNI_USD_1080P: f64 = 0.16;
pub const OMNI_USD_4K: f64 = 0.25;

/// Official Google Nano Banana 3 output rates by resolution (Dec 2026 pay-as-you-go).
pub const NB3_USD_1K: f64 = 0.0336;
pub const NB3_USD_2K: f64 = 0.0672;
pub const NB3_USD_4K: f64 = 0.1344;
pub const NB3_USD_8K: f64 = 0.3402;

/// Studio / config default when the caller omitted resolution.
pub const DEFAULT_VIDEO_RES: &str = "720p";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CostEstimate {
    pub model: String,
    pub unit: String,
    pub units: f64,
    pub estimated_usd: f64,
    pub note: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolution: Option<String>,
}

pub fn estimate_image(model: ModelId, n: u32) -> CostEstimate {
    estimate_image_with_resolution(model, n, None)
}

pub fn estimate_image_with_resolution(
    model: ModelId,
    n: u32,
    resolution: Option<&str>,
) -> CostEstimate {
    let info = models::get(model);
    let units = f64::from(n.max(1));
    let res_norm = resolution
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());
    let (per_unit, res_out, note) = if model == ModelId::GeminiNanoBanana3 {
        let (r, p) = match res_norm.as_deref() {
            Some("8k") => ("8k", NB3_USD_8K),
            Some("4k") => ("4k", NB3_USD_4K),
            Some("2k") | Some("1.5k") => ("2k", NB3_USD_2K),
            _ => ("1k", NB3_USD_1K),
        };
        (
            p,
            Some(r.to_string()),
            format!(
                "approx ${p:.4}/image at {r} (Nano Banana 3 paid tier; layer decomposition bills per layer)"
            ),
        )
    } else {
        (
            info.approx_usd_unit,
            res_norm,
            "approx output cost only; input image fees may apply".into(),
        )
    };
    CostEstimate {
        model: model.as_str().into(),
        unit: info.unit.into(),
        units,
        estimated_usd: per_unit * units,
        note,
        resolution: res_out,
    }
}

/// `resolution` is `480p` / `720p` / `1080p`. Omitted → [`DEFAULT_VIDEO_RES`]
/// (720p — matches config + studio default; do not quote the 480p floor).
pub fn estimate_video(model: ModelId, duration_s: u32, resolution: Option<&str>) -> CostEstimate {
    let info = models::get(model);
    let units = f64::from(duration_s.max(1));
    let (res, assumed) = normalize_video_res(resolution);
    let per_sec = video_usd_per_sec(model, res);
    let assumed_note = if assumed {
        "; resolution omitted, assumed 720p"
    } else {
        ""
    };
    CostEstimate {
        model: model.as_str().into(),
        unit: info.unit.into(),
        units,
        estimated_usd: per_sec * units,
        note: format!("approx ${per_sec:.2}/s at {res}{assumed_note}; input fees extra"),
        resolution: Some(res.into()),
    }
}

fn normalize_video_res(resolution: Option<&str>) -> (&'static str, bool) {
    match resolution.map(str::trim).filter(|s| !s.is_empty()) {
        None => (DEFAULT_VIDEO_RES, true),
        Some(s) => match s.to_ascii_lowercase().as_str() {
            "360p" | "360" => ("360p", false),
            "480p" | "480" => ("480p", false),
            "720p" | "720" => ("720p", false),
            "1080p" | "1080" => ("1080p", false),
            "4k" => ("4k", false),
            _ => (DEFAULT_VIDEO_RES, true),
        },
    }
}

pub fn video_usd_per_sec(model: ModelId, resolution: &str) -> f64 {
    match model {
        ModelId::Video15 => match resolution {
            "1080p" => VIDEO15_USD_1080P,
            "720p" => VIDEO15_USD_720P,
            _ => VIDEO15_USD_480P,
        },
        ModelId::Video15Lite => match resolution {
            "1080p" => VIDEO15_LITE_USD_1080P,
            "720p" => VIDEO15_LITE_USD_720P,
            _ => VIDEO15_LITE_USD_480P,
        },
        ModelId::GeminiOmni12Flash => match resolution {
            "360p" => OMNI_USD_360P,
            "1080p" => OMNI_USD_1080P,
            "4k" => OMNI_USD_4K,
            _ => OMNI_USD_720P,
        },
        ModelId::Video => match resolution {
            "720p" | "1080p" => VIDEO_USD_720P,
            _ => VIDEO_USD_480P,
        },
        other => models::get(other).approx_usd_unit,
    }
}

/// Speech / TTS cost estimate based on character count.
pub fn estimate_speech(model: ModelId, char_count: usize) -> CostEstimate {
    let info = models::get(model);
    let units = (char_count.max(1) as f64) / 1000.0;
    let estimated_usd = info.approx_usd_unit * units;
    let note = if info.approx_usd_unit <= 0.0 {
        "local TTS — $0 upstream spend".into()
    } else {
        format!(
            "approx ${:.3} per 1k chars ({char_count} chars)",
            info.approx_usd_unit
        )
    };
    CostEstimate {
        model: model.as_str().into(),
        unit: info.unit.into(),
        units,
        estimated_usd,
        note,
        resolution: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video15_1080p_is_not_the_480p_floor() {
        let cheap = estimate_video(ModelId::Video15, 8, Some("480p"));
        let mid = estimate_video(ModelId::Video15, 8, Some("720p"));
        let hi = estimate_video(ModelId::Video15, 8, Some("1080p"));
        assert!((cheap.estimated_usd - 8.0 * VIDEO15_USD_480P).abs() < 1e-9);
        assert!((mid.estimated_usd - 8.0 * VIDEO15_USD_720P).abs() < 1e-9);
        assert!((hi.estimated_usd - 8.0 * VIDEO15_USD_1080P).abs() < 1e-9);
        assert!(hi.estimated_usd > mid.estimated_usd);
        assert!(mid.estimated_usd > cheap.estimated_usd);
        assert_eq!(hi.resolution.as_deref(), Some("1080p"));
    }

    #[test]
    fn omitted_resolution_assumes_720p() {
        let e = estimate_video(ModelId::Video15, 10, None);
        assert!((e.estimated_usd - 10.0 * VIDEO15_USD_720P).abs() < 1e-9);
        assert!(e.note.contains("assumed 720p"));
    }

    #[test]
    fn legacy_720p_is_above_480p() {
        let lo = estimate_video(ModelId::Video, 6, Some("480p"));
        let hi = estimate_video(ModelId::Video, 6, Some("720p"));
        assert!((lo.estimated_usd - 6.0 * VIDEO_USD_480P).abs() < 1e-9);
        assert!((hi.estimated_usd - 6.0 * VIDEO_USD_720P).abs() < 1e-9);
    }

    #[test]
    fn video15_lite_rates_match_catalog() {
        let lo = estimate_video(ModelId::Video15Lite, 10, Some("480p"));
        let mid = estimate_video(ModelId::Video15Lite, 10, Some("720p"));
        let hi = estimate_video(ModelId::Video15Lite, 10, Some("1080p"));
        let omitted = estimate_video(ModelId::Video15Lite, 10, None);
        assert!((lo.estimated_usd - 0.20).abs() < 1e-9);
        assert!((mid.estimated_usd - 0.30).abs() < 1e-9);
        assert!((hi.estimated_usd - 1.40).abs() < 1e-9);
        assert!((omitted.estimated_usd - mid.estimated_usd).abs() < 1e-9);
    }
}
