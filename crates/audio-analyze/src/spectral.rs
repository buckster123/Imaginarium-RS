//! Pure-Rust STFT spectral analysis via `realfft`:
//! - 7-band energy profile (`SevenBandsDb` + normalized `[f32; 7]`)
//! - Per-frame 7-band energy traces (powers simultaneous stem clash detection)
//! - Spectral centroid (Hz)
//! - Half-wave rectified spectral flux onset detection + per-bar onset histogram
//! - Full magnitude spectrogram frames (reused by `spectrogram.rs`)

use realfft::RealFftPlanner;

use crate::loudness::round2;
use crate::types::SevenBandsDb;

pub const FFT_SIZE: usize = 2048;
pub const HOP_SIZE: usize = 512;

/// Intermediate STFT outputs reused by diagnostics and spectrogram rendering.
#[derive(Debug, Clone)]
pub struct SpectralAnalysis {
    pub sample_rate: u32,
    pub fft_size: usize,
    pub hop_size: usize,
    pub bands_db: SevenBandsDb,
    pub bands_7_norm: [f32; 7],
    pub spectral_centroid_hz: f32,
    pub onset_times_s: Vec<f64>,
    pub active_ratio: f32,
    /// Per-STFT-frame 7-band energy in dBFS (shape: `[num_frames][7]`).
    pub frame_bands_db: Vec<[f32; 7]>,
    /// Per-STFT-frame magnitude spectrum in linear scale (length `FFT_SIZE / 2 + 1`).
    pub frame_mags: Vec<Vec<f32>>,
}

/// Run Hann-windowed STFT over stereo `f32` PCM (mono-summed `0.5 * (L + R)`).
pub fn analyze_spectrum(left: &[f32], right: &[f32], sample_rate: u32) -> SpectralAnalysis {
    let n = left.len().min(right.len());
    let sr = sample_rate.max(8_000);
    let bins = FFT_SIZE / 2 + 1;

    if n == 0 {
        return SpectralAnalysis {
            sample_rate: sr,
            fft_size: FFT_SIZE,
            hop_size: HOP_SIZE,
            bands_db: SevenBandsDb::from_array([-96.0; 7]),
            bands_7_norm: [0.0; 7],
            spectral_centroid_hz: 0.0,
            onset_times_s: Vec::new(),
            active_ratio: 0.0,
            frame_bands_db: Vec::new(),
            frame_mags: Vec::new(),
        };
    }

    // Build mono sum
    let mut mono = vec![0.0f32; n.max(FFT_SIZE)];
    for i in 0..n {
        let l = if left[i].is_finite() { left[i] } else { 0.0 };
        let r = if right[i].is_finite() { right[i] } else { 0.0 };
        mono[i] = 0.5 * (l + r);
    }

    // Precompute Hann window & coherent gain normalization
    let mut window = vec![0.0f32; FFT_SIZE];
    let mut win_sum = 0.0f64;
    for (i, w) in window.iter_mut().enumerate() {
        let v = 0.5 * (1.0 - (2.0 * std::f32::consts::PI * i as f32 / FFT_SIZE as f32).cos());
        *w = v;
        win_sum += f64::from(v);
    }
    let norm_scale = (2.0 / win_sum.max(1.0)) as f32;

    // Precompute bin -> 7-band index mapping
    let bin_freq = |b: usize| (b as f32) * (sr as f32) / (FFT_SIZE as f32);
    let mut bin_band = vec![None::<usize>; bins];
    for (b, slot) in bin_band.iter_mut().enumerate() {
        let f = bin_freq(b);
        for (bi, &(lo, hi)) in SevenBandsDb::EDGES_HZ.iter().enumerate() {
            if f >= lo && f < hi {
                *slot = Some(bi);
                break;
            }
        }
    }

    let mut planner = RealFftPlanner::<f32>::new();
    let r2c = planner.plan_fft_forward(FFT_SIZE);
    let mut scratch = r2c.make_scratch_vec();
    let mut input = r2c.make_input_vec();
    let mut spectrum = r2c.make_output_vec();

    let num_frames = if mono.len() <= FFT_SIZE {
        1
    } else {
        (mono.len() - FFT_SIZE) / HOP_SIZE + 1
    };

    let mut frame_bands_db = Vec::with_capacity(num_frames);
    let mut frame_mags = Vec::with_capacity(num_frames);
    let mut total_band_power = [0.0f64; 7];
    let mut centroid_num = 0.0f64;
    let mut centroid_den = 0.0f64;
    let mut active_frames = 0usize;

    // For onset detection (half-wave rectified high-frequency weighted spectral flux)
    let mut prev_mag = vec![0.0f32; bins];
    let mut flux = Vec::with_capacity(num_frames);

    for f_idx in 0..num_frames {
        let start = f_idx * HOP_SIZE;
        for i in 0..FFT_SIZE {
            input[i] = mono[start + i] * window[i];
        }
        let _ = r2c.process_with_scratch(&mut input, &mut spectrum, &mut scratch);

        let mut mags = Vec::with_capacity(bins);
        let mut frame_band_pow = [0.0f64; 7];
        let mut frame_total_pow = 0.0f64;
        let mut frame_flux = 0.0f64;

        for (b, c) in spectrum.iter().enumerate() {
            let mag = (c.re * c.re + c.im * c.im).sqrt() * norm_scale;
            mags.push(mag);
            let p = f64::from(mag) * f64::from(mag);
            frame_total_pow += p;
            if let Some(bi) = bin_band[b] {
                frame_band_pow[bi] += p;
                total_band_power[bi] += p;
            }
            if b > 0 {
                let hz = f64::from(bin_freq(b));
                centroid_num += hz * p;
                centroid_den += p;
            }
            let diff = mag - prev_mag[b];
            if diff > 0.0 {
                // Slight high-frequency emphasis catches kick clicks, snares, hats
                let hf_w = 1.0 + 0.5 * (b as f64 / bins as f64);
                frame_flux += f64::from(diff) * hf_w;
            }
            prev_mag[b] = mag;
        }

        if frame_total_pow > 1e-5 {
            // above roughly -50 dBFS
            active_frames += 1;
        }

        let mut f_db = [-96.0f32; 7];
        for bi in 0..7 {
            f_db[bi] = power_to_db(frame_band_pow[bi]);
        }
        frame_bands_db.push(f_db);
        frame_mags.push(mags);
        flux.push(frame_flux as f32);
    }

    let denom_frames = num_frames.max(1) as f64;
    let mut avg_bands_db = [-96.0f32; 7];
    for bi in 0..7 {
        avg_bands_db[bi] = round2(power_to_db(total_band_power[bi] / denom_frames));
    }
    let bands_db = SevenBandsDb::from_array(avg_bands_db);
    let bands_7_norm = bands_db.to_normalized_7();
    let spectral_centroid_hz = if centroid_den > 1e-12 {
        round2((centroid_num / centroid_den) as f32)
    } else {
        0.0
    };

    let onset_times_s = pick_onsets(&flux, sr, HOP_SIZE, 0.065);
    let active_ratio =
        ((active_frames as f32 / num_frames.max(1) as f32) * 1000.0).round() / 1000.0;

    SpectralAnalysis {
        sample_rate: sr,
        fft_size: FFT_SIZE,
        hop_size: HOP_SIZE,
        bands_db,
        bands_7_norm,
        spectral_centroid_hz,
        onset_times_s,
        active_ratio,
        frame_bands_db,
        frame_mags,
    }
}

/// Adaptive local-median spectral flux peak picker (zero GPL, pure Rust).
fn pick_onsets(flux: &[f32], sample_rate: u32, hop_size: usize, min_gap_s: f64) -> Vec<f64> {
    if flux.len() < 3 {
        return Vec::new();
    }
    let max_flux = flux.iter().copied().fold(0.0f32, f32::max);
    if max_flux < 1e-4 {
        return Vec::new();
    }
    let floor_thresh = max_flux * 0.14;
    let min_gap_frames = ((min_gap_s * f64::from(sample_rate)) / hop_size as f64)
        .round()
        .max(1.0) as usize;

    let mut onsets = Vec::new();
    let mut last_onset: Option<usize> = None;
    let mut scratch = Vec::with_capacity(17);

    for i in 1..(flux.len() - 1) {
        let cur = flux[i];
        if cur <= floor_thresh || cur < flux[i - 1] || cur < flux[i + 1] {
            continue;
        }
        let lo = i.saturating_sub(8);
        let hi = (i + 9).min(flux.len());
        scratch.clear();
        scratch.extend_from_slice(&flux[lo..hi]);
        scratch.sort_by(|a, b| a.total_cmp(b));
        let median = scratch[scratch.len() / 2];
        let thresh = (median * 1.85 + floor_thresh * 0.6).max(floor_thresh);
        if cur > thresh {
            if let Some(prev) = last_onset {
                if i.saturating_sub(prev) < min_gap_frames {
                    continue;
                }
            }
            last_onset = Some(i);
            let t_s = (i * hop_size) as f64 / f64::from(sample_rate);
            onsets.push(t_s);
        }
    }
    onsets
}

/// Bin onset timestamps into per-bar counts given `bpm`, `beats_per_bar`, and `duration_s`.
pub fn bin_onsets_per_bar(
    onset_times_s: &[f64],
    bpm: f64,
    beats_per_bar: u8,
    duration_s: f64,
) -> Vec<usize> {
    let bpb = f64::from(beats_per_bar.max(1));
    let bar_sec = (60.0 / bpm.clamp(30.0, 300.0)) * bpb;
    if bar_sec <= 1e-6 || duration_s <= 1e-6 {
        return Vec::new();
    }
    let num_bars = ((duration_s / bar_sec).ceil() as usize).clamp(1, 256);
    let mut counts = vec![0usize; num_bars];
    for &t in onset_times_s {
        let bar = ((t / bar_sec).floor() as usize).min(num_bars - 1);
        counts[bar] += 1;
    }
    counts
}

#[inline]
fn power_to_db(p: f64) -> f32 {
    if p <= 1e-12 {
        -96.0
    } else {
        (10.0 * p.log10()).clamp(-96.0, 12.0) as f32
    }
}
