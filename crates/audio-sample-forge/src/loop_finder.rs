//! Autocorrelation seamless loop finder & equal-power crossfade baker.
//!
//! Finds the best phase-aligned loop boundary (`>= min_loop_ms`) inside the
//! sustain body of a sample and bakes a smooth quarter-wave equal-power
//! crossfade into the loop tail so `SamplerMode::SustainedLoop` plays with zero clicks.

use crate::types::SampleBuffer;

/// Locate seamless loop points `(loop_start_frame, loop_end_frame)` and bake an
/// equal-power crossfade across the loop junction.
pub fn find_and_bake_seamless_loop(
    buf: &SampleBuffer,
    min_loop_ms: f32,
    crossfade_ms: f32,
) -> (SampleBuffer, (usize, usize)) {
    let n = buf.len_frames();
    let sr = buf.sample_rate.max(1);
    if n < 256 {
        return (buf.clone(), (0, n));
    }

    let min_loop_frames = ((min_loop_ms.max(20.0) * 0.001) * sr as f32).round() as usize;
    let xfade_frames = ((crossfade_ms.clamp(2.0, 200.0) * 0.001) * sr as f32).round() as usize;

    // Anchor loop start past initial transient (~20% into sample, leaving room for xfade pre-roll)
    let raw_start = (n / 5).max(xfade_frames + 16).min(n.saturating_sub(64));
    let loop_start = buf
        .snap_zero_crossing_backward(raw_start, 256)
        .max(xfade_frames);

    let max_end = n.saturating_sub(16);
    let min_end = (loop_start + min_loop_frames.max(xfade_frames * 2 + 64)).min(max_end);
    if min_end >= max_end {
        let fallback_start = n / 6;
        let fallback_end = (n * 5 / 6).max(fallback_start + 32).min(n);
        return (buf.clone(), (fallback_start, fallback_end));
    }

    // Search candidate loop_end points near 75%..95% of sample length using normalized
    // cross-correlation of a 256-sample template starting at `loop_start`.
    let mono = buf.to_mono();
    let tmpl_len = 256.min(max_end.saturating_sub(loop_start) / 2).max(32);
    let search_lo = min_end
        .max((n * 3) / 5)
        .min(max_end.saturating_sub(tmpl_len));
    let search_hi = max_end.saturating_sub(tmpl_len);

    let mut tmpl_energy = 0.0f64;
    for k in 0..tmpl_len {
        let v = f64::from(mono[loop_start + k]);
        tmpl_energy += v * v;
    }

    let mut best_end = search_hi.max(search_lo);
    let mut best_score = f64::NEG_INFINITY;
    let step = ((search_hi.saturating_sub(search_lo)) / 1200).max(1);

    if tmpl_energy > 1e-10 && search_hi > search_lo {
        let mut cand = search_lo;
        while cand <= search_hi {
            let mut dot = 0.0f64;
            let mut c_energy = 0.0f64;
            for k in 0..tmpl_len {
                let a = f64::from(mono[loop_start + k]);
                let b = f64::from(mono[cand + k]);
                dot += a * b;
                c_energy += b * b;
            }
            let denom = (tmpl_energy * c_energy).sqrt();
            if denom > 1e-10 {
                let corr = dot / denom;
                if corr > best_score {
                    best_score = corr;
                    best_end = cand;
                }
            }
            cand += step;
        }
        // Fine local refinement around best_end (±step*2)
        let fine_lo = best_end.saturating_sub(step * 2).max(search_lo);
        let fine_hi = (best_end + step * 2).min(search_hi);
        for cand in fine_lo..=fine_hi {
            let mut dot = 0.0f64;
            let mut c_energy = 0.0f64;
            for k in 0..tmpl_len {
                let a = f64::from(mono[loop_start + k]);
                let b = f64::from(mono[cand + k]);
                dot += a * b;
                c_energy += b * b;
            }
            let denom = (tmpl_energy * c_energy).sqrt();
            if denom > 1e-10 {
                let corr = dot / denom;
                if corr > best_score {
                    best_score = corr;
                    best_end = cand;
                }
            }
        }
    }

    let loop_end = best_end.max(loop_start + 64).min(n);

    // Bake equal-power crossfade into `[loop_end - xf .. loop_end)` blending from
    // pre-loop `[loop_start - xf .. loop_start)` so wrapping `loop_end -> loop_start` is seamless!
    let mut out = buf.clone();
    let xf = xfade_frames
        .min(loop_start)
        .min((loop_end - loop_start) / 3);
    if xf >= 4 {
        for k in 0..xf {
            let t = (k as f32) / (xf as f32);
            let angle = t * std::f32::consts::FRAC_PI_2;
            let g_out = angle.cos(); // 1 -> 0
            let g_in = angle.sin(); // 0 -> 1
            let dst = loop_end - xf + k;
            let src = loop_start - xf + k;
            out.left[dst] = buf.left[dst] * g_out + buf.left[src] * g_in;
            out.right[dst] = buf.right[dst] * g_out + buf.right[src] * g_in;
        }
    }

    (out, (loop_start, loop_end))
}
