//! Mk1.2 Quantitative Seed-vs-Reference Acoustic X-Ray & Calibration Loop (`compare_reference_audio`).
//!
//! Compares any Audio Forge render (seed) against an AI-audio-model cover (Suno V5.5, Music3,
//! ACE-Music) or commercial studio reference track, computing exact 7-band transfer deltas,
//! dynamic LRA/width shifts, concrete `eq3`/`air_exciter` mastering calibration suggestions,
//! and structured JSONL provenance datapoints so Audio Forge continuously improves over time!

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::loudness::round2;
use crate::types::{MasterAnalysis, SevenBandsDb};

/// Provenance metadata recorded alongside every Seed-vs-Reference calibration datapoint.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CalibrationMetadata {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed_project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference_label: Option<String>,
    /// Target AI audio model or commercial reference (e.g. `"suno-v5.5"`, `"minimax-music3"`, `"acemusic-flash"`, `"commercial-ref"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_model: Option<String>,
    /// Audio influence / ref weight (`0.0..=1.0`) if generated via audio-to-audio cover.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_weight: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style_prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

/// Exact signed transfer deltas (`reference - seed`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransferDeltas {
    pub lufs_delta_db: f32,
    pub lra_delta_lu: f32,
    pub crest_delta_db: f32,
    pub centroid_delta_hz: f32,
    pub width_delta: f32,
    pub low_corr_delta: f32,
    pub flatness_ratio: f32,
    pub bands_delta_db: SevenBandsDb,
}

/// Auto-derived mastering strip parameters recommended to close the spectral/dynamic gap.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecommendedCalibration {
    pub eq3_low_db: f32,
    pub eq3_mid_db: f32,
    pub eq3_high_db: f32,
    pub air_exciter_amount: f32,
    pub room_air_db: f32,
    pub takeaways: Vec<String>,
}

/// Complete Seed-vs-Reference Acoustic X-Ray & Calibration Datapoint.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReferenceComparisonReport {
    pub recorded_at: DateTime<Utc>,
    pub metadata: CalibrationMetadata,
    pub seed: MasterAnalysis,
    pub reference: MasterAnalysis,
    pub deltas: TransferDeltas,
    pub recommended: RecommendedCalibration,
}

/// Compute exact 7-band + loudness + width + flatness deltas and actionable mastering calibration
/// between a `seed` (Audio Forge render) and `reference` (AI cover or commercial reference).
pub fn compare_master_analyses(
    seed: MasterAnalysis,
    reference: MasterAnalysis,
    metadata: CalibrationMetadata,
) -> ReferenceComparisonReport {
    let sb = seed.bands_db.as_array();
    let rb = reference.bands_db.as_array();
    let mut db_delta = [0.0f32; 7];
    for i in 0..7 {
        db_delta[i] = round2(rb[i] - sb[i]);
    }
    let bands_delta_db = SevenBandsDb::from_array(db_delta);
    let flatness_ratio = if seed.spectral_flatness > 1e-4 {
        round2(reference.spectral_flatness / seed.spectral_flatness)
    } else if reference.spectral_flatness > 1e-4 {
        4.0
    } else {
        1.0
    };

    let deltas = TransferDeltas {
        lufs_delta_db: round2(reference.integrated_lufs - seed.integrated_lufs),
        lra_delta_lu: round2(reference.loudness_range_lu - seed.loudness_range_lu),
        crest_delta_db: round2(reference.crest_factor_db - seed.crest_factor_db),
        centroid_delta_hz: round2(reference.spectral_centroid_hz - seed.spectral_centroid_hz),
        width_delta: round2(reference.stereo_width - seed.stereo_width),
        low_corr_delta: round2(reference.low_end_correlation - seed.low_end_correlation),
        flatness_ratio,
        bands_delta_db,
    };

    // Derive gentle, musical Baxandall eq3 + air_exciter starting points (clamped safely!)
    let eq3_low_db = round2(((db_delta[0] + db_delta[1]) * 0.45).clamp(-4.5, 4.5));
    let eq3_mid_db = round2((db_delta[3] * 0.65).clamp(-6.0, 4.0));
    let hi_gap = (db_delta[5] + db_delta[6]) * 0.5;
    let eq3_high_db = round2((hi_gap * 0.32).clamp(-3.0, 5.5));
    let air_exciter_amount = if hi_gap > 3.0 {
        round2(((hi_gap - 2.0) * 0.045).clamp(0.15, 0.65))
    } else {
        0.0
    };
    let room_air_db = if flatness_ratio > 2.0 && reference.bands_db.air_12k_20k > -46.0 {
        round2((reference.bands_db.air_12k_20k - 2.0).clamp(-54.0, -38.0))
    } else {
        -56.0
    };

    let mut takeaways = Vec::new();
    if db_delta[3] <= -2.5 {
        takeaways.push(format!(
            "Mid-range (500–2k Hz) is {:.1} dB leaner in reference -> apply eq3 mid_db={eq3_mid_db:+.1} dB to remove boxiness.",
            db_delta[3].abs()
        ));
    }
    if db_delta[5] >= 4.0 || db_delta[6] >= 5.0 {
        takeaways.push(format!(
            "Presence/Air (+{:.1}/+{:.1} dB) is dramatically silkier in reference -> apply air_exciter(amount={air_exciter_amount:.2}, room_air_db={room_air_db:.0}) + eq3 high_db={eq3_high_db:+.1}.",
            db_delta[5], db_delta[6]
        ));
    }
    if (db_delta[0] + db_delta[1]) * 0.5 >= 1.2 {
        takeaways.push(format!(
            "Sub/Bass (+{:.1}/+{:.1} dB) carries more weight in reference -> apply eq3 low_db={eq3_low_db:+.1} dB.",
            db_delta[0], db_delta[1]
        ));
    }
    if deltas.lra_delta_lu >= 1.5 {
        takeaways.push(format!(
            "Reference has +{:.1} LU wider dynamic arc -> carve 1–2 beat sub/drum tension breaths before major section lifts.",
            deltas.lra_delta_lu
        ));
    }
    if deltas.width_delta >= 0.05 {
        takeaways.push(format!(
            "Reference stereo stage is +{:.2} wider -> widen pad/reverb panning and stereo chorus spread.",
            deltas.width_delta
        ));
    }
    if takeaways.is_empty() {
        takeaways.push(
            "Seed and reference spectral/dynamic profiles are already tightly aligned!".into(),
        );
    }

    ReferenceComparisonReport {
        recorded_at: Utc::now(),
        metadata,
        seed,
        reference,
        deltas,
        recommended: RecommendedCalibration {
            eq3_low_db,
            eq3_mid_db,
            eq3_high_db,
            air_exciter_amount,
            room_air_db,
            takeaways,
        },
    }
}
