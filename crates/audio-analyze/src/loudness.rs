//! ITU-R BS.1770-4 loudness (LUFS / LRA / 4x True Peak) via `ebur128-stream`
//! plus sample peak, RMS, crest factor, clipping, DC offset, and full-band /
//! low-end (`< 120 Hz`) stereo phase correlation.

use ebur128_stream::{AnalyzerBuilder, Channel, Mode};

/// Raw loudness & stereo field measurements computed over stereo `f32` PCM.
#[derive(Debug, Clone, Copy)]
pub struct LoudnessAndStereo {
    pub integrated_lufs: f32,
    pub short_term_max_lufs: Option<f32>,
    pub momentary_max_lufs: Option<f32>,
    pub loudness_range_lu: f32,
    pub true_peak_dbtp: f32,
    pub peak_dbfs: f32,
    pub rms_dbfs: f32,
    pub crest_factor_db: f32,
    pub clipping_samples: usize,
    pub dc_offset: f32,
    pub stereo_correlation: f32,
    pub low_end_correlation: f32,
    pub stereo_width: f32,
}

/// Measure BS.1770-4 loudness, 4x oversampled true peak, clipping, DC offset,
/// and stereo correlation (full-band and `< 120 Hz` low-end).
pub fn measure_loudness_and_stereo(
    left: &[f32],
    right: &[f32],
    sample_rate: u32,
) -> anyhow::Result<LoudnessAndStereo> {
    let n = left.len().min(right.len());
    if n == 0 {
        return Ok(LoudnessAndStereo {
            integrated_lufs: -70.0,
            short_term_max_lufs: None,
            momentary_max_lufs: None,
            loudness_range_lu: 0.0,
            true_peak_dbtp: -96.0,
            peak_dbfs: -96.0,
            rms_dbfs: -96.0,
            crest_factor_db: 0.0,
            clipping_samples: 0,
            dc_offset: 0.0,
            stereo_correlation: 1.0,
            low_end_correlation: 1.0,
            stereo_width: 0.0,
        });
    }

    // Sanitize any non-finite values defensively before feeding ebur128-stream.
    let mut clean_l = Vec::with_capacity(n);
    let mut clean_r = Vec::with_capacity(n);
    let mut peak = 0.0f32;
    let mut sq_sum = 0.0f64;
    let mut sum_l = 0.0f64;
    let mut sum_r = 0.0f64;
    let mut clipping_samples = 0usize;

    // Full-band stereo correlation accumulators
    let mut corr_num = 0.0f64;
    let mut corr_ll = 0.0f64;
    let mut corr_rr = 0.0f64;
    let mut mid_sq = 0.0f64;
    let mut side_sq = 0.0f64;

    // Simple 2-pole cascade 120 Hz low-pass filter on L & R to measure low-end phase correlation
    let lp_alpha =
        (2.0 * std::f64::consts::PI * 120.0 / f64::from(sample_rate.max(8_000))).clamp(1e-4, 0.95);
    let mut lp_l1 = 0.0f64;
    let mut lp_l2 = 0.0f64;
    let mut lp_r1 = 0.0f64;
    let mut lp_r2 = 0.0f64;
    let mut low_num = 0.0f64;
    let mut low_ll = 0.0f64;
    let mut low_rr = 0.0f64;

    for i in 0..n {
        let l = if left[i].is_finite() { left[i] } else { 0.0 };
        let r = if right[i].is_finite() { right[i] } else { 0.0 };
        clean_l.push(l);
        clean_r.push(r);

        let al = l.abs();
        let ar = r.abs();
        peak = peak.max(al).max(ar);
        if al >= 0.999 || ar >= 0.999 {
            clipping_samples += 1;
        }

        let lf = f64::from(l);
        let rf = f64::from(r);
        sum_l += lf;
        sum_r += rf;
        sq_sum += 0.5 * (lf * lf + rf * rf);

        corr_num += lf * rf;
        corr_ll += lf * lf;
        corr_rr += rf * rf;

        let mid = 0.5 * (lf + rf);
        let side = 0.5 * (lf - rf);
        mid_sq += mid * mid;
        side_sq += side * side;

        lp_l1 += lp_alpha * (lf - lp_l1);
        lp_l2 += lp_alpha * (lp_l1 - lp_l2);
        lp_r1 += lp_alpha * (rf - lp_r1);
        lp_r2 += lp_alpha * (lp_r1 - lp_r2);
        low_num += lp_l2 * lp_r2;
        low_ll += lp_l2 * lp_l2;
        low_rr += lp_r2 * lp_r2;
    }

    let mut analyzer = AnalyzerBuilder::new()
        .sample_rate(sample_rate)
        .channels(&[Channel::Left, Channel::Right])
        .modes(Mode::All)
        .build()
        .map_err(|e| anyhow::anyhow!("ebur128-stream init failed: {e}"))?;
    analyzer
        .push_planar::<f32>(&[&clean_l, &clean_r])
        .map_err(|e| anyhow::anyhow!("ebur128-stream push_planar failed: {e}"))?;
    let report = analyzer.finalize();

    let rms = (sq_sum / n as f64).sqrt() as f32;
    let peak_dbfs = lin_to_db(peak);
    let rms_dbfs = lin_to_db(rms);
    let crest_factor_db = if peak > 1e-6 && rms > 1e-6 {
        round2(peak_dbfs - rms_dbfs)
    } else {
        0.0
    };

    let integrated_lufs = report
        .integrated_lufs()
        .or_else(|| report.momentary_max_lufs())
        .map(|v| round2(v as f32))
        .unwrap_or(rms_dbfs.max(-70.0));
    let short_term_max_lufs = report.short_term_max_lufs().map(|v| round2(v as f32));
    let momentary_max_lufs = report.momentary_max_lufs().map(|v| round2(v as f32));
    let loudness_range_lu = report
        .loudness_range_lu()
        .map(|v| round2(v as f32))
        .unwrap_or(0.0);
    let true_peak_dbtp = report
        .true_peak_dbtp()
        .map(|v| round2(v as f32))
        .unwrap_or(peak_dbfs);

    let dc_offset = ((sum_l / n as f64).abs().max((sum_r / n as f64).abs())) as f32;
    let stereo_correlation = compute_correlation(corr_num, corr_ll, corr_rr);
    let low_end_correlation = compute_correlation(low_num, low_ll, low_rr);
    let total_ms = mid_sq + side_sq;
    let stereo_width = if total_ms > 1e-12 {
        round3((side_sq / total_ms).sqrt() as f32)
    } else {
        0.0
    };

    Ok(LoudnessAndStereo {
        integrated_lufs,
        short_term_max_lufs,
        momentary_max_lufs,
        loudness_range_lu,
        true_peak_dbtp,
        peak_dbfs: round2(peak_dbfs),
        rms_dbfs: round2(rms_dbfs),
        crest_factor_db,
        clipping_samples,
        dc_offset: round4(dc_offset),
        stereo_correlation: round3(stereo_correlation),
        low_end_correlation: round3(low_end_correlation),
        stereo_width,
    })
}

fn compute_correlation(num: f64, ll: f64, rr: f64) -> f32 {
    let denom = (ll * rr).sqrt();
    if denom <= 1e-12 {
        1.0
    } else {
        (num / denom).clamp(-1.0, 1.0) as f32
    }
}

#[inline]
pub fn lin_to_db(x: f32) -> f32 {
    if x <= 1e-6 {
        -96.0
    } else {
        20.0 * x.log10()
    }
}

#[inline]
pub fn round2(x: f32) -> f32 {
    (x * 100.0).round() / 100.0
}

#[inline]
pub fn round3(x: f32) -> f32 {
    (x * 1000.0).round() / 1000.0
}

#[inline]
pub fn round4(x: f32) -> f32 {
    (x * 10000.0).round() / 10000.0
}
