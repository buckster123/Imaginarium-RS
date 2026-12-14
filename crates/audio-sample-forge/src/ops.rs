//! Non-destructive `SampleOp` recipe chain evaluator.
//!
//! Runs deterministic, commercial-clean DSP operations over a 48 kHz stereo
//! `SampleBuffer`: Trim, StripSilence, Normalize (LUFS or Peak), Fade, Reverse,
//! StretchAndPitch (`signalsmith-stretch`), AutoTuneToScale (`pitch-core` +
//! `signalsmith-stretch`), BuildSeamlessLoop, HighPass, and LowPass.

use audio_analyze::measure_loudness_and_stereo;
use signalsmith_stretch::Stretch;

use crate::loop_finder::find_and_bake_seamless_loop;
use crate::pitch::{detect_pitch_contour, estimate_root_pitch};
use crate::types::{hz_to_midi, CurveType, SampleBuffer, SampleOp};

/// Evaluate an ordered non-destructive `SampleOp` chain on `raw`, returning the
/// cooked 48 kHz stereo `SampleBuffer` plus optional `(loop_start_frame, loop_end_frame)`.
pub fn apply_sample_recipe(
    raw: &SampleBuffer,
    ops: &[SampleOp],
) -> anyhow::Result<(SampleBuffer, Option<(usize, usize)>)> {
    let mut cur = raw.clone();
    let mut loop_pts: Option<(usize, usize)> = None;

    for op in ops {
        match op {
            SampleOp::Trim {
                start_ms,
                end_ms,
                snap_zero_crossing,
            } => {
                cur = apply_trim(&cur, *start_ms, *end_ms, *snap_zero_crossing);
                loop_pts = None;
            }
            SampleOp::StripSilence {
                threshold_db,
                pad_ms,
            } => {
                cur = apply_strip_silence(&cur, *threshold_db, *pad_ms);
                loop_pts = None;
            }
            SampleOp::Normalize {
                target_lufs,
                target_peak_db,
            } => {
                cur = apply_normalize(&cur, *target_lufs, *target_peak_db)?;
            }
            SampleOp::Fade {
                fade_in_ms,
                fade_out_ms,
                curve,
            } => {
                apply_fade_in_place(&mut cur, *fade_in_ms, *fade_out_ms, *curve);
            }
            SampleOp::Reverse => {
                cur.left.reverse();
                cur.right.reverse();
                loop_pts = None;
            }
            SampleOp::StretchAndPitch {
                time_ratio,
                semitones,
                preserve_formants,
            } => {
                cur = apply_stretch_and_pitch(&cur, *time_ratio, *semitones, *preserve_formants)?;
                loop_pts = None;
            }
            SampleOp::AutoTuneToScale {
                root_midi,
                scale,
                strength,
            } => {
                let contour = detect_pitch_contour(&cur);
                if let Some((hz, _)) = estimate_root_pitch(&contour) {
                    let cur_midi = hz_to_midi(hz);
                    let target_midi = scale.snap_midi(cur_midi, *root_midi);
                    let delta_st = (target_midi - cur_midi) * strength.clamp(0.0, 1.0);
                    if delta_st.abs() >= 0.05 {
                        cur = apply_stretch_and_pitch(&cur, 1.0, delta_st, true)?;
                    }
                }
            }
            SampleOp::BuildSeamlessLoop {
                min_loop_ms,
                crossfade_ms,
            } => {
                let (cooked, pts) = find_and_bake_seamless_loop(&cur, *min_loop_ms, *crossfade_ms);
                cur = cooked;
                loop_pts = Some(pts);
            }
            SampleOp::HighPass { cutoff_hz } => {
                apply_biquad_in_place(&mut cur, *cutoff_hz, true);
            }
            SampleOp::LowPass { cutoff_hz } => {
                apply_biquad_in_place(&mut cur, *cutoff_hz, false);
            }
        }
    }

    Ok((cur, loop_pts))
}

fn apply_trim(
    buf: &SampleBuffer,
    start_ms: f32,
    end_ms: f32,
    snap_zero_crossing: bool,
) -> SampleBuffer {
    let n = buf.len_frames();
    if n == 0 {
        return buf.clone();
    }
    let sr = buf.sample_rate as f32;
    let mut s = ((start_ms.max(0.0) * 0.001) * sr).round() as usize;
    let mut e = if end_ms <= 0.0 {
        n
    } else {
        ((end_ms * 0.001) * sr).round() as usize
    };
    s = s.min(n.saturating_sub(1));
    e = e.clamp(s + 1, n);
    if snap_zero_crossing {
        s = buf.snap_zero_crossing_backward(s, 256);
        e = buf
            .snap_zero_crossing_backward(e.min(n - 1), 256)
            .max(s + 1);
    }
    SampleBuffer {
        left: buf.left[s..e].to_vec(),
        right: buf.right[s..e].to_vec(),
        sample_rate: buf.sample_rate,
    }
}

fn apply_strip_silence(buf: &SampleBuffer, threshold_db: f32, pad_ms: f32) -> SampleBuffer {
    let n = buf.len_frames();
    if n == 0 {
        return buf.clone();
    }
    let sr = buf.sample_rate.max(1);
    let win = ((sr as f32) * 0.005).round().max(16.0) as usize; // 5 ms window
    let thresh_lin = 10.0f32.powf(threshold_db.clamp(-90.0, -3.0) / 20.0);
    let pad = ((pad_ms.max(0.0) * 0.001) * sr as f32).round() as usize;

    let mut first_active: Option<usize> = None;
    let mut last_active: Option<usize> = None;

    let mut pos = 0usize;
    while pos < n {
        let end = (pos + win).min(n);
        let mut peak = 0.0f32;
        for i in pos..end {
            peak = peak.max(buf.left[i].abs()).max(buf.right[i].abs());
        }
        if peak >= thresh_lin {
            if first_active.is_none() {
                first_active = Some(pos);
            }
            last_active = Some(end);
        }
        pos = end;
    }

    let (Some(fa), Some(la)) = (first_active, last_active) else {
        return buf.clone();
    };
    let s = buf.snap_zero_crossing_backward(fa.saturating_sub(pad), 256);
    let e = (la + pad).min(n).max(s + 1);
    SampleBuffer {
        left: buf.left[s..e].to_vec(),
        right: buf.right[s..e].to_vec(),
        sample_rate: buf.sample_rate,
    }
}

fn apply_normalize(
    buf: &SampleBuffer,
    target_lufs: Option<f32>,
    target_peak_db: Option<f32>,
) -> anyhow::Result<SampleBuffer> {
    let n = buf.len_frames();
    if n == 0 {
        return Ok(buf.clone());
    }
    let mut peak = 0.0f32;
    for i in 0..n {
        peak = peak.max(buf.left[i].abs()).max(buf.right[i].abs());
    }
    if peak <= 1e-6 {
        return Ok(buf.clone());
    }

    let mut gain_db = if let Some(lufs_target) = target_lufs {
        let ls = measure_loudness_and_stereo(&buf.left, &buf.right, buf.sample_rate)?;
        if ls.integrated_lufs > -68.0 {
            lufs_target.clamp(-36.0, -3.0) - ls.integrated_lufs
        } else {
            -1.0 - (20.0 * peak.log10())
        }
    } else {
        let target_pk = target_peak_db.unwrap_or(-1.0).clamp(-24.0, -0.1);
        target_pk - (20.0 * peak.log10())
    };

    // Never allow sample peaks to clip above -0.1 dBFS (~0.9885)
    let max_safe_gain_db = -0.1 - (20.0 * peak.log10());
    if gain_db > max_safe_gain_db {
        gain_db = max_safe_gain_db;
    }
    let gain = 10.0f32.powf(gain_db / 20.0);

    let mut out = buf.clone();
    for i in 0..n {
        out.left[i] = (out.left[i] * gain).clamp(-0.99, 0.99);
        out.right[i] = (out.right[i] * gain).clamp(-0.99, 0.99);
    }
    Ok(out)
}

fn apply_fade_in_place(
    buf: &mut SampleBuffer,
    fade_in_ms: f32,
    fade_out_ms: f32,
    curve: CurveType,
) {
    let n = buf.len_frames();
    if n == 0 {
        return;
    }
    let sr = buf.sample_rate as f32;
    let in_len = ((fade_in_ms.max(0.0) * 0.001) * sr).round() as usize;
    let out_len = ((fade_out_ms.max(0.0) * 0.001) * sr).round() as usize;

    let in_n = in_len.min(n);
    for i in 0..in_n {
        let t = i as f32 / in_n.max(1) as f32;
        let g = eval_curve(t, curve);
        buf.left[i] *= g;
        buf.right[i] *= g;
    }

    let out_n = out_len.min(n);
    for i in 0..out_n {
        let t = 1.0 - (i as f32 / out_n.max(1) as f32);
        let g = eval_curve(t, curve);
        let idx = n - out_n + i;
        buf.left[idx] *= g;
        buf.right[idx] *= g;
    }
}

#[inline]
fn eval_curve(t: f32, curve: CurveType) -> f32 {
    let t = t.clamp(0.0, 1.0);
    match curve {
        CurveType::Linear => t,
        CurveType::Exp => t * t,
        CurveType::Log => t.sqrt(),
        CurveType::EqualPower => (t * std::f32::consts::FRAC_PI_2).sin(),
    }
}

/// Independent time-stretch and pitch-shift with optional formant preservation
/// powered by MIT `signalsmith-stretch`.
pub fn apply_stretch_and_pitch(
    buf: &SampleBuffer,
    time_ratio: f32,
    semitones: f32,
    preserve_formants: bool,
) -> anyhow::Result<SampleBuffer> {
    let n = buf.len_frames();
    if n < 32 {
        return Ok(buf.clone());
    }
    let ratio = time_ratio.clamp(0.25, 4.0);
    let st = semitones.clamp(-24.0, 24.0);
    if (ratio - 1.0).abs() < 1e-4 && st.abs() < 1e-4 {
        return Ok(buf.clone());
    }

    let mut stretch = Stretch::preset_default(2, buf.sample_rate);
    stretch.set_transpose_factor_semitones(st, None);
    if preserve_formants && st.abs() > 1e-3 {
        // compensate_pitch = true keeps vocal/instrument formants stationary while shifting pitch!
        stretch.set_formant_factor(1.0, true);
    }

    let mut interleaved_in = Vec::with_capacity(n * 2);
    for i in 0..n {
        interleaved_in.push(buf.left[i]);
        interleaved_in.push(buf.right[i]);
    }
    let out_frames = ((n as f64) * f64::from(ratio)).round().max(32.0) as usize;
    let mut interleaved_out = vec![0.0f32; out_frames * 2];

    let ok = stretch.exact(&interleaved_in, &mut interleaved_out);
    if !ok {
        // Fallback streaming process if exact returns false on ultra-short buffers
        stretch.reset();
        stretch.process(&interleaved_in, &mut interleaved_out);
    }

    let mut left = Vec::with_capacity(out_frames);
    let mut right = Vec::with_capacity(out_frames);
    for i in 0..out_frames {
        let l = interleaved_out[i * 2];
        let r = interleaved_out[i * 2 + 1];
        left.push(if l.is_finite() {
            l.clamp(-1.0, 1.0)
        } else {
            0.0
        });
        right.push(if r.is_finite() {
            r.clamp(-1.0, 1.0)
        } else {
            0.0
        });
    }

    Ok(SampleBuffer {
        left,
        right,
        sample_rate: buf.sample_rate,
    })
}

/// 2nd-order Butterworth RBJ biquad filter (zero-dep, f64 internal state).
fn apply_biquad_in_place(buf: &mut SampleBuffer, cutoff_hz: f32, highpass: bool) {
    let sr = f64::from(buf.sample_rate.max(8_000));
    let fc = f64::from(cutoff_hz).clamp(20.0, sr * 0.45);
    let w0 = 2.0 * std::f64::consts::PI * fc / sr;
    let cos_w0 = w0.cos();
    let alpha = w0.sin() / std::f64::consts::SQRT_2; // Q = 0.7071 Butterworth

    let (b0, b1, b2) = if highpass {
        ((1.0 + cos_w0) * 0.5, -(1.0 + cos_w0), (1.0 + cos_w0) * 0.5)
    } else {
        ((1.0 - cos_w0) * 0.5, 1.0 - cos_w0, (1.0 - cos_w0) * 0.5)
    };
    let a0 = 1.0 + alpha;
    let a1 = -2.0 * cos_w0;
    let a2 = 1.0 - alpha;

    let (b0, b1, b2, a1, a2) = (b0 / a0, b1 / a0, b2 / a0, a1 / a0, a2 / a0);

    for ch in [&mut buf.left, &mut buf.right] {
        let (mut z1, mut z2) = (0.0f64, 0.0f64);
        for s in ch.iter_mut() {
            let x = f64::from(*s);
            let y = b0 * x + z1;
            z1 = b1 * x - a1 * y + z2;
            z2 = b2 * x - a2 * y;
            *s = (y as f32).clamp(-1.0, 1.0);
        }
    }
}
