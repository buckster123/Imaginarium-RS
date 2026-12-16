//! Pure-Rust STFT spectral-flux transient slicer (zero GPL `aubio`).
//!
//! 1024-sample Hann window, 256-sample hop (5.33 ms resolution at 48 kHz),
//! high-frequency weighted half-wave rectified spectral flux, adaptive local-median
//! peak threshold scaled by `sensitivity`, `min_slice_ms` spacing, and backward
//! zero-crossing snap on every slice boundary.

use audio_core::SlicePad;
use realfft::RealFftPlanner;

use crate::types::SampleBuffer;

const SLICER_FFT: usize = 1024;
const SLICER_HOP: usize = 256;

/// Detect transient frame offsets and build click-free `SlicePad` regions.
///
/// - `sensitivity`: `0.0..=1.0` (`0.5` default; higher detects softer ghost hits).
/// - `min_slice_ms`: minimum spacing between consecutive slices (e.g. `60.0 ms`).
/// - `choke_group`: optional choke group assigned to all generated slices (e.g. `Some(1)` for drum breaks).
pub fn auto_slice_sample(
    buf: &SampleBuffer,
    sensitivity: f32,
    min_slice_ms: f32,
    choke_group: Option<u8>,
) -> Vec<SlicePad> {
    let n = buf.len_frames();
    if n < SLICER_FFT {
        return if n > 0 {
            vec![SlicePad {
                start_frame: 0,
                end_frame: n,
                pitch_st: 0.0,
                gain_db: 0.0,
                pan: 0.0,
                reverse: false,
                choke_group,
                cutoff_hz: 0.0,
                attack_s: 0.002,
                decay_s: 0.0,
                stretch_ratio: 1.0,
            }]
        } else {
            Vec::new()
        };
    }

    let sr = buf.sample_rate.max(8_000);
    let mono = buf.to_mono();
    let bins = SLICER_FFT / 2 + 1;

    let mut window = vec![0.0f32; SLICER_FFT];
    for (i, w) in window.iter_mut().enumerate() {
        *w = 0.5 * (1.0 - (2.0 * std::f32::consts::PI * i as f32 / SLICER_FFT as f32).cos());
    }

    let mut planner = RealFftPlanner::<f32>::new();
    let r2c = planner.plan_fft_forward(SLICER_FFT);
    let mut scratch = r2c.make_scratch_vec();
    let mut input = r2c.make_input_vec();
    let mut spectrum = r2c.make_output_vec();

    let num_frames = (mono.len() - SLICER_FFT) / SLICER_HOP + 1;
    let mut prev_mag = vec![0.0f32; bins];
    let mut flux = Vec::with_capacity(num_frames);

    for f in 0..num_frames {
        let start = f * SLICER_HOP;
        for i in 0..SLICER_FFT {
            input[i] = mono[start + i] * window[i];
        }
        let _ = r2c.process_with_scratch(&mut input, &mut spectrum, &mut scratch);

        let mut acc = 0.0f64;
        for (b, c) in spectrum.iter().enumerate() {
            let mag = (c.re * c.re + c.im * c.im).sqrt();
            let diff = mag - prev_mag[b];
            if diff > 0.0 {
                // High-frequency weighting catches kick clicks, snares, hats, plosives
                let w = 1.0 + 0.75 * (b as f64 / bins as f64);
                acc += f64::from(diff) * w;
            }
            prev_mag[b] = mag;
        }
        flux.push(acc as f32);
    }

    let max_flux = flux.iter().copied().fold(0.0f32, f32::max);
    if max_flux < 1e-4 {
        return vec![SlicePad {
            start_frame: 0,
            end_frame: n,
            pitch_st: 0.0,
            gain_db: 0.0,
            pan: 0.0,
            reverse: false,
            choke_group,
            cutoff_hz: 0.0,
            attack_s: 0.002,
            decay_s: 0.0,
            stretch_ratio: 1.0,
        }];
    }

    let sens = sensitivity.clamp(0.05, 0.98);
    // Higher sensitivity -> lower threshold multiplier & lower noise floor
    let mult = 2.6 - 1.5 * sens; // 2.52 (low sens) .. 1.13 (high sens)
    let floor_thresh = max_flux * (0.24 - 0.19 * sens).max(0.03);
    let min_gap_frames = (((min_slice_ms.max(20.0) * 0.001) * sr as f32) / SLICER_HOP as f32)
        .round()
        .max(1.0) as usize;

    let mut boundaries: Vec<usize> = Vec::new();
    let mut last_idx: Option<usize> = None;
    let mut scratch_med = Vec::with_capacity(17);

    // Check if audio starts loudly right at frame 0 (first STFT frame has large flux)
    if flux[0] > floor_thresh * 0.8 {
        boundaries.push(0);
        last_idx = Some(0);
    }

    for i in 1..flux.len().saturating_sub(1) {
        let cur = flux[i];
        if cur <= floor_thresh || cur < flux[i - 1] || cur < flux[i + 1] {
            continue;
        }
        let lo = i.saturating_sub(8);
        let hi = (i + 9).min(flux.len());
        scratch_med.clear();
        scratch_med.extend_from_slice(&flux[lo..hi]);
        scratch_med.sort_by(|a, b| a.total_cmp(b));
        let median = scratch_med[scratch_med.len() / 2];
        let thresh = (median * mult + floor_thresh * 0.4).max(floor_thresh);
        if cur > thresh {
            if let Some(prev) = last_idx {
                if i.saturating_sub(prev) < min_gap_frames {
                    continue;
                }
            }
            last_idx = Some(i);
            let raw_sample = i * SLICER_HOP;
            let snapped = buf.snap_zero_crossing_backward(raw_sample, 256);
            if boundaries.last().map(|&b| snapped > b + 64).unwrap_or(true) {
                boundaries.push(snapped);
            }
        }
    }

    if boundaries.is_empty() {
        boundaries.push(0);
    }

    let mut slices = Vec::with_capacity(boundaries.len());
    for i in 0..boundaries.len() {
        let start_frame = boundaries[i];
        let end_frame = boundaries.get(i + 1).copied().unwrap_or(n);
        if end_frame > start_frame + 32 {
            slices.push(SlicePad {
                start_frame,
                end_frame,
                pitch_st: 0.0,
                gain_db: 0.0,
                pan: 0.0,
                reverse: false,
                choke_group,
                cutoff_hz: 0.0,
                attack_s: 0.002,
                decay_s: 0.0,
                stretch_ratio: 1.0,
            });
        }
    }
    slices
}

/// Estimate tempo (BPM in `70..180`) from detected transient slice intervals (or loop duration).
pub fn estimate_bpm_from_slices(
    slices: &[SlicePad],
    sample_rate: u32,
    total_frames: usize,
) -> Option<f64> {
    let sr = f64::from(sample_rate.max(1));
    if slices.len() >= 3 {
        let mut iois: Vec<f64> = slices
            .windows(2)
            .map(|w| (w[1].start_frame.saturating_sub(w[0].start_frame)) as f64 / sr)
            .filter(|dt| (0.08..=2.0).contains(dt))
            .collect();
        if !iois.is_empty() {
            iois.sort_by(|a, b| a.total_cmp(b));
            let med_dt = iois[iois.len() / 2];
            if med_dt > 1e-4 {
                let mut bpm = 60.0 / med_dt;
                while bpm < 75.0 {
                    bpm *= 2.0;
                }
                while bpm > 175.0 {
                    bpm *= 0.5;
                }
                return Some((bpm * 10.0).round() / 10.0);
            }
        }
    }
    // Fallback: assume power-of-two bar loop (1, 2, or 4 bars of 4/4)
    let dur = total_frames as f64 / sr;
    if (0.8..=16.0).contains(&dur) {
        for beats in [4.0f64, 8.0, 16.0, 2.0] {
            let bpm = (beats * 60.0) / dur;
            if (85.0..=165.0).contains(&bpm) {
                return Some((bpm * 10.0).round() / 10.0);
            }
        }
    }
    None
}

/// Pure-Rust WSOLA (Waveform Similarity Overlap-Add) time-stretcher preserving pitch & punch.
///
/// `stretch_ratio`: `> 1.0` slows down (longer output, e.g. `1.2` = 20% slower);
/// `< 1.0` speeds up (shorter output, e.g. `0.8` = 20% faster). Clamped to `0.4..=2.5`.
pub fn wsola_time_stretch(buf: &SampleBuffer, stretch_ratio: f32) -> SampleBuffer {
    let n = buf.len_frames();
    let ratio = stretch_ratio.clamp(0.4, 2.5);
    if n < 2048 || (ratio - 1.0).abs() < 0.005 {
        return buf.clone();
    }

    let sr = buf.sample_rate.max(8_000);
    // ~24 ms Hann grain window, 50% overlap (synthesis hop = win/2), ±6 ms correlation search
    let win_len = (((0.024 * sr as f32).round() as usize) & !1).clamp(256, 2048);
    let syn_hop = win_len / 2;
    let search_rad = ((0.006 * sr as f32).round() as usize).clamp(32, syn_hop);

    let out_len = ((n as f32 * ratio).round() as usize).max(win_len);
    let mut out_l = vec![0.0f32; out_len];
    let mut out_r = vec![0.0f32; out_len];
    let mut norm = vec![0.0f32; out_len];

    let mut hann = vec![0.0f32; win_len];
    for (i, w) in hann.iter_mut().enumerate() {
        *w = 0.5 * (1.0 - (std::f32::consts::TAU * i as f32 / win_len as f32).cos());
    }

    // Seed first frame directly at offset 0 so initial transient stays crisp!
    let mut prev_ana_end = win_len.min(n);
    for i in 0..win_len.min(out_len).min(n) {
        let w = hann[i];
        out_l[i] += buf.left[i] * w;
        out_r[i] += buf.right[i] * w;
        norm[i] += w;
    }

    let mut syn_pos = syn_hop;
    while syn_pos + win_len <= out_len {
        let ideal_ana = ((syn_pos as f32) / ratio).round() as usize;
        if ideal_ana + win_len >= n {
            break;
        }
        // Natural continuation reference from previous analysis frame
        let nat_start = prev_ana_end.saturating_sub(syn_hop);
        let lo = ideal_ana.saturating_sub(search_rad);
        let hi = (ideal_ana + search_rad).min(n.saturating_sub(win_len));

        let mut best_pos = ideal_ana.clamp(lo, hi);
        if nat_start + syn_hop <= n {
            let mut best_corr = f32::NEG_INFINITY;
            // Coarse step by 2 samples for fast O(N) correlation
            let mut cand = lo;
            while cand <= hi {
                let mut dot = 0.0f32;
                let mut e_cand = 1e-6f32;
                let mut k = 0usize;
                while k < syn_hop {
                    let a = buf.left[nat_start + k] + buf.right[nat_start + k];
                    let b = buf.left[cand + k] + buf.right[cand + k];
                    dot += a * b;
                    e_cand += b * b;
                    k += 2;
                }
                let score = dot / e_cand.sqrt();
                if score > best_corr {
                    best_corr = score;
                    best_pos = cand;
                }
                cand += 2;
            }
        }

        for i in 0..win_len {
            let w = hann[i];
            out_l[syn_pos + i] += buf.left[best_pos + i] * w;
            out_r[syn_pos + i] += buf.right[best_pos + i] * w;
            norm[syn_pos + i] += w;
        }
        prev_ana_end = best_pos + win_len;
        syn_pos += syn_hop;
    }

    for i in 0..out_len {
        if norm[i] > 1e-4 {
            out_l[i] /= norm[i];
            out_r[i] /= norm[i];
        }
    }
    SampleBuffer {
        left: out_l,
        right: out_r,
        sample_rate: sr,
    }
}

/// BPM-sync a drum break / loop via WSOLA time-stretching (`src_bpm -> target_bpm`)
/// and auto-slice its transients with optional per-slice filter/envelope defaults.
pub fn slice_and_bpm_sync(
    buf: &SampleBuffer,
    src_bpm: Option<f64>,
    target_bpm: f64,
    sensitivity: f32,
    min_slice_ms: f32,
    choke_group: Option<u8>,
) -> (SampleBuffer, Vec<SlicePad>, f32) {
    let initial_slices = auto_slice_sample(buf, sensitivity, min_slice_ms, choke_group);
    let detected_bpm = src_bpm
        .or_else(|| estimate_bpm_from_slices(&initial_slices, buf.sample_rate, buf.len_frames()))
        .unwrap_or(target_bpm.max(40.0));
    let stretch_ratio = (detected_bpm / target_bpm.clamp(40.0, 260.0)).clamp(0.4, 2.5) as f32;
    let synced = wsola_time_stretch(buf, stretch_ratio);
    let mut slices = auto_slice_sample(&synced, sensitivity, min_slice_ms, choke_group);
    for s in &mut slices {
        s.stretch_ratio = stretch_ratio;
    }
    (synced, slices, stretch_ratio)
}
