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
