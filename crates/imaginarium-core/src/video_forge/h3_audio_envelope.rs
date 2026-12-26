//! Pure-Rust Audio-Reactive `(1, 4, 4, 4, 4)` H3 Envelope Extractor & `960×360` PNG Diagnostic Chart.
//!
//! Clean-room MIT Rust port adapted from `ComfyUI-MiniMaxH3-Experiment/sampling/audio_lora.py`
//! (`Copyright (c) 2026 kentskooking`, MIT License), powered by `realfft`, `hound`, and `png`.

use std::f32::consts::PI;
use std::io::Cursor;
use std::path::Path;

use realfft::RealFftPlanner;
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::video_forge::h3_timeline::{
    decode_audio_interleaved_i16, floor_h3_frames, video_latent_steps, H3_FPS, H3_FRAME_PER_TOKEN,
};

/// Audio feature extraction modes (`sampling/audio_lora.py`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum H3AudioEnvelopeMode {
    /// Positive log-spectral flux in `30..=180 Hz` (kick & sub-bass transients; default).
    #[default]
    OnsetBass,
    /// Positive log-spectral flux in `30..=8000 Hz` (full kit & percussive transients).
    OnsetFull,
    /// Band RMS magnitude in `30..=180 Hz` (sustained bassline weight).
    BassEnergy,
    /// Unwindowed time-domain RMS amplitude.
    RmsEnergy,
    /// Double-normalized `0.65 * onset_bass + 0.35 * rms_energy`.
    Hybrid,
}

impl H3AudioEnvelopeMode {
    pub fn parse(raw: &str) -> Result<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "onset_bass" | "onset-bass" | "bass_onset" | "default" => Ok(Self::OnsetBass),
            "onset_full" | "onset-full" | "full_onset" => Ok(Self::OnsetFull),
            "bass_energy" | "bass-energy" => Ok(Self::BassEnergy),
            "rms_energy" | "rms-energy" | "rms" => Ok(Self::RmsEnergy),
            "hybrid" => Ok(Self::Hybrid),
            other => Err(Error::invalid_mode(format!(
                "unknown H3 audio envelope mode '{other}' (expected onset_bass, onset_full, bass_energy, rms_energy, or hybrid)"
            ))),
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::OnsetBass => "onset_bass",
            Self::OnsetFull => "onset_full",
            Self::BassEnergy => "bass_energy",
            Self::RmsEnergy => "rms_energy",
            Self::Hybrid => "hybrid",
        }
    }
}

fn default_num_frames() -> usize {
    124
}

/// Parameters for [`extract_h3_audio_envelope`] / [`extract_h3_audio_envelope_from_file`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct H3AudioEnvelopeSpec {
    #[serde(default)]
    pub mode: H3AudioEnvelopeMode,
    /// Offset into the source audio in seconds corresponding to video frame `0` (default `0.0`).
    #[serde(default)]
    pub start_seconds: f64,
    /// Video frame count at `24 fps` (snapped or arbitrary `>= 5`, default `124`).
    #[serde(default = "default_num_frames")]
    pub num_frames: usize,
    /// Anticipation lead shift in `24 fps` frames (`0..=12`, default `0`).
    #[serde(default)]
    pub attack_frames: usize,
    /// Exponential peak-hold release frames to `-20 dB` (`0..=24`, default `4`).
    #[serde(default = "default_decay_frames")]
    pub decay_frames: usize,
    /// Power-curve shaping exponent (`>= 0.05`, default `1.5`).
    #[serde(default = "default_gamma")]
    pub gamma: f32,
    /// Quiet-floor output strength (default `0.35`).
    #[serde(default = "default_base_strength")]
    pub base_strength: f32,
    /// Beat-peak output strength (default `1.25`).
    #[serde(default = "default_peak_strength")]
    pub peak_strength: f32,
}

fn default_decay_frames() -> usize {
    4
}
fn default_gamma() -> f32 {
    1.5
}
fn default_base_strength() -> f32 {
    0.35
}
fn default_peak_strength() -> f32 {
    1.25
}

impl Default for H3AudioEnvelopeSpec {
    fn default() -> Self {
        Self {
            mode: H3AudioEnvelopeMode::OnsetBass,
            start_seconds: 0.0,
            num_frames: 124,
            attack_frames: 0,
            decay_frames: 4,
            gamma: 1.5,
            base_strength: 0.35,
            peak_strength: 1.25,
        }
    }
}

/// Extracted `24 fps` + `(1,4,4,4,4)` latent-grid audio envelope and beat-hit indices.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct H3AudioEnvelopeReport {
    pub mode: H3AudioEnvelopeMode,
    pub sample_rate: u32,
    pub num_frames: usize,
    pub latent_frames: usize,
    /// Normalized `[0.0, 1.0]` envelope at `24 fps` (`len = num_frames`).
    pub envelope_24fps: Vec<f32>,
    /// Max-pooled `[0.0, 1.0]` envelope on H3's `(1,4,4,4,4)` latent grid (`len = latent_frames`).
    pub envelope_latent: Vec<f32>,
    /// Mapped `[base_strength, peak_strength]` values per H3 latent step (`len = latent_frames`).
    pub strength_latent: Vec<f32>,
    /// Up to 8 strong beat-peak `24 fps` frame indices (`>= 0.5` normalized, spaced `>= 17` frames apart)
    /// usable directly as beat-pinned H3 `timeline_guides`!
    pub suggested_guide_frames: Vec<usize>,
    pub strength_min: f32,
    pub strength_mean: f32,
    pub strength_max: f32,
    pub strong_beat_latent_frames: usize,
    pub summary: String,
}

/// Extract an H3 audio envelope from an audio/video file on disk, optionally rendering the
/// `960×360` dual-panel diagnostic PNG chart bytes.
pub fn extract_h3_audio_envelope_from_file(
    audio_path: &Path,
    spec: &H3AudioEnvelopeSpec,
    render_chart: bool,
) -> Result<(H3AudioEnvelopeReport, Option<Vec<u8>>)> {
    if !audio_path.is_file() {
        return Err(Error::invalid_mode(format!(
            "audio file does not exist: {}",
            audio_path.display()
        )));
    }
    let decoded = decode_audio_interleaved_i16(audio_path)?;
    let ch = usize::from(decoded.channels.max(1));
    let frame_count = decoded.samples.len() / ch;
    let mut mono = Vec::with_capacity(frame_count);
    if ch == 1 {
        for &s in &decoded.samples {
            mono.push(f32::from(s) / 32768.0);
        }
    } else {
        // Match `audio_lora.py`: average first two channels `0.5 * (L + R)`
        for idx in 0..frame_count {
            let l = f32::from(decoded.samples[idx * ch]) / 32768.0;
            let r = f32::from(decoded.samples[idx * ch + 1]) / 32768.0;
            mono.push(0.5 * (l + r));
        }
    }

    let label = audio_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("audio");
    extract_h3_audio_envelope_with_label(&mono, decoded.sample_rate, spec, label, render_chart)
}

/// Pure-DSP H3 audio envelope extractor over mono `f32` samples (`[-1.0, 1.0]`).
pub fn extract_h3_audio_envelope(
    mono: &[f32],
    sample_rate: u32,
    spec: &H3AudioEnvelopeSpec,
) -> Result<H3AudioEnvelopeReport> {
    let (rep, _) = extract_h3_audio_envelope_with_label(mono, sample_rate, spec, "pcm", false)?;
    Ok(rep)
}

fn extract_h3_audio_envelope_with_label(
    mono: &[f32],
    sample_rate: u32,
    spec: &H3AudioEnvelopeSpec,
    source_label: &str,
    render_chart: bool,
) -> Result<(H3AudioEnvelopeReport, Option<Vec<u8>>)> {
    if sample_rate < 4_000 {
        return Err(Error::invalid_mode(format!(
            "audio sample_rate ({sample_rate}) must be >= 4000 Hz"
        )));
    }
    let f_count = spec.num_frames.max(5);
    let start_s = if spec.start_seconds.is_finite() && spec.start_seconds > 0.0 {
        spec.start_seconds
    } else {
        0.0
    };
    let start_sample = (start_s * f64::from(sample_rate)).round() as usize;
    if start_s > 0.0 && start_sample >= mono.len() {
        return Err(Error::invalid_mode(format!(
            "start_seconds ({start_s:.2}s) is at or past end of audio ({:.2}s)",
            mono.len() as f64 / f64::from(sample_rate)
        )));
    }

    // FFT size (~85 ms window, power of 2, min 1024)
    let raw_target = (f64::from(sample_rate) / 12.0).max(256.0);
    let n_fft = ((raw_target.ceil() as usize).next_power_of_two()).max(1024);
    let half = n_fft / 2;

    // Periodic Hann window (matching `torch.hann_window(n_fft, periodic=True)`)
    let hann: Vec<f32> = (0..n_fft)
        .map(|n| 0.5 * (1.0 - (2.0 * PI * (n as f32) / (n_fft as f32)).cos()))
        .collect();

    let mut planner = RealFftPlanner::<f32>::new();
    let r2c = planner.plan_fft_forward(n_fft);
    let mut fft_in = r2c.make_input_vec();
    let mut fft_out = r2c.make_output_vec();

    let n_eval = f_count + 1; // index 0 = frame -1 lookbehind
    let n_bins = half + 1;
    let mut specs: Vec<Vec<f32>> = Vec::with_capacity(n_eval);
    let mut rms_time_eval: Vec<f32> = Vec::with_capacity(n_eval);

    for eval_idx in 0..n_eval {
        let frame_idx = (eval_idx as isize) - 1;
        let center = (start_sample as isize)
            + (((frame_idx as f64 + 0.5) * f64::from(sample_rate) / H3_FPS).round() as isize);
        let s0 = center - (half as isize);
        let mut sum_sq = 0.0_f64;

        for k in 0..n_fft {
            let pos = s0 + (k as isize);
            let sample = if pos >= 0 && (pos as usize) < mono.len() {
                mono[pos as usize]
            } else {
                0.0
            };
            sum_sq += f64::from(sample) * f64::from(sample);
            fft_in[k] = sample * hann[k];
        }
        rms_time_eval.push((sum_sq / (n_fft as f64)).sqrt() as f32);

        r2c.process(&mut fft_in, &mut fft_out)
            .map_err(|e| Error::other(format!("realfft forward failed: {e}")))?;
        let mags: Vec<f32> = fft_out.iter().map(|c| c.norm()).collect();
        specs.push(mags);
    }

    let bass_bins: Vec<usize> = (0..n_bins)
        .filter(|&b| {
            let hz = (b as f64) * f64::from(sample_rate) / (n_fft as f64);
            (30.0..=180.0).contains(&hz)
        })
        .collect();
    let full_bins: Vec<usize> = (0..n_bins)
        .filter(|&b| {
            let hz = (b as f64) * f64::from(sample_rate) / (n_fft as f64);
            (30.0..=8000.0).contains(&hz)
        })
        .collect();

    let onset_flux = |bins: &[usize]| -> Vec<f32> {
        if bins.is_empty() {
            return vec![0.0; f_count];
        }
        let denom = bins.len() as f32;
        let mut flux = Vec::with_capacity(f_count);
        for t in 0..f_count {
            let prev = &specs[t];
            let curr = &specs[t + 1];
            let mut acc = 0.0_f32;
            for &b in bins {
                let s_prev = (1.0 + 10.0 * prev[b]).ln();
                let s_curr = (1.0 + 10.0 * curr[b]).ln();
                let diff = s_curr - s_prev;
                if diff > 0.0 {
                    acc += diff;
                }
            }
            flux.push(acc / denom);
        }
        flux
    };

    let rms_band = |bins: &[usize]| -> Vec<f32> {
        if bins.is_empty() {
            return vec![0.0; f_count];
        }
        let denom = bins.len() as f32;
        (0..f_count)
            .map(|t| {
                let curr = &specs[t + 1];
                let sum_sq: f32 = bins.iter().map(|&b| curr[b] * curr[b]).sum();
                (sum_sq / denom).sqrt()
            })
            .collect()
    };

    let mut raw: Vec<f32> = match spec.mode {
        H3AudioEnvelopeMode::OnsetBass => normalize_envelope_98p(&onset_flux(&bass_bins)),
        H3AudioEnvelopeMode::OnsetFull => normalize_envelope_98p(&onset_flux(&full_bins)),
        H3AudioEnvelopeMode::BassEnergy => normalize_envelope_98p(&rms_band(&bass_bins)),
        H3AudioEnvelopeMode::RmsEnergy => normalize_envelope_98p(&rms_time_eval[1..]),
        H3AudioEnvelopeMode::Hybrid => {
            let ob = normalize_envelope_98p(&onset_flux(&bass_bins));
            let rt = normalize_envelope_98p(&rms_time_eval[1..]);
            let mixed: Vec<f32> = ob
                .iter()
                .zip(rt.iter())
                .map(|(&a, &b)| 0.65 * a + 0.35 * b)
                .collect();
            normalize_envelope_98p(&mixed)
        }
    };

    // 1. Anticipation lead (`attack_frames`, 0..=12): left-shift envelope so motion anticipates beat
    let lead = spec.attack_frames.min(12);
    if lead >= f_count {
        raw.fill(0.0);
    } else if lead > 0 {
        raw.copy_within(lead..f_count, 0);
        raw[f_count - lead..].fill(0.0);
    }

    // 2. Causal exponential peak-hold release (`decay_frames` to -20 dB = 0.1)
    let decay = spec.decay_frames.min(24);
    if decay > 0 {
        let alpha = 10.0_f32.powf(-1.0 / (decay as f32));
        for t in 1..f_count {
            let held = raw[t - 1] * alpha;
            if held > raw[t] {
                raw[t] = held;
            }
        }
    }

    // 3. Gamma shaping
    let gamma = spec.gamma.max(0.05);
    let envelope_24fps: Vec<f32> = raw
        .into_iter()
        .map(|v| v.clamp(0.0, 1.0).powf(gamma))
        .collect();

    // 4. H3 `(1, 4, 4, 4, 4)` frame-to-latent MAX pooling (preserves 1-frame drum hits!)
    let snapped_f = floor_h3_frames(f_count);
    let latent_frames = video_latent_steps(snapped_f).max(2);
    let mut envelope_latent = Vec::with_capacity(latent_frames);
    let mut offset = 0usize;
    for k in 0..latent_frames {
        let span = H3_FRAME_PER_TOKEN[k % 5];
        if offset >= envelope_24fps.len() {
            envelope_latent.push(0.0);
        } else {
            let end = (offset + span).min(envelope_24fps.len());
            let peak = envelope_24fps[offset..end]
                .iter()
                .copied()
                .fold(0.0_f32, f32::max);
            envelope_latent.push(peak);
            offset = end;
        }
    }

    // 5. Linear strength mapping `[base_strength, peak_strength]`
    let span_strength = spec.peak_strength - spec.base_strength;
    let strength_latent: Vec<f32> = envelope_latent
        .iter()
        .map(|&e| spec.base_strength + span_strength * e)
        .collect();

    let strength_min = strength_latent
        .iter()
        .copied()
        .fold(f32::INFINITY, f32::min);
    let strength_max = strength_latent
        .iter()
        .copied()
        .fold(f32::NEG_INFINITY, f32::max);
    let strength_mean =
        strength_latent.iter().copied().sum::<f32>() / (strength_latent.len() as f32);
    let strong_beat_latent_frames = envelope_latent.iter().filter(|&&e| e >= 0.5).count();

    // 6. Pick up to 8 beat-peak 24 fps guide frames (`>= 0.5`, spaced `>= 17` frames apart, snapped to `17k + 5` friendly anchors)
    let suggested_guide_frames = pick_beat_guide_frames(&envelope_24fps, 17, 8);

    let summary = format!(
        "{source_label} | feature={} gamma={gamma:.2} decay={decay}f lead={lead}f | {f_count}f ({latent_frames} latent frames): strength min={strength_min:.2} mean={strength_mean:.2} max={strength_max:.2} ({strong_beat_latent_frames} strong beat frames >=0.5)",
        spec.mode.as_str()
    );

    let chart_png = if render_chart {
        let slice_samples =
            ((f_count as f64 * f64::from(sample_rate) / H3_FPS).round() as usize).max(1);
        let avail_end = (start_sample + slice_samples).min(mono.len());
        let mut mono_slice = vec![0.0_f32; slice_samples];
        if start_sample < avail_end {
            let len = avail_end - start_sample;
            mono_slice[..len].copy_from_slice(&mono[start_sample..avail_end]);
        }
        Some(render_audio_envelope_chart_png(
            &mono_slice,
            &envelope_24fps,
            &strength_latent,
            spec,
        )?)
    } else {
        None
    };

    Ok((
        H3AudioEnvelopeReport {
            mode: spec.mode,
            sample_rate,
            num_frames: f_count,
            latent_frames,
            envelope_24fps,
            envelope_latent,
            strength_latent,
            suggested_guide_frames,
            strength_min,
            strength_mean,
            strength_max,
            strong_beat_latent_frames,
            summary,
        },
        chart_png,
    ))
}

fn normalize_envelope_98p(x: &[f32]) -> Vec<f32> {
    if x.is_empty() {
        return Vec::new();
    }
    let peak = x.iter().copied().fold(0.0_f32, f32::max);
    if !peak.is_finite() || peak <= 1e-8 {
        return vec![0.0; x.len()];
    }
    let ref_val = if x.len() >= 25 {
        let mut sorted: Vec<f32> = x
            .iter()
            .copied()
            .map(|v| if v.is_finite() { v } else { 0.0 })
            .collect();
        sorted.sort_by(|a, b| a.total_cmp(b));
        let p = 0.98 * ((sorted.len() - 1) as f32);
        let i0 = (p.floor() as usize).min(sorted.len() - 1);
        let i1 = (i0 + 1).min(sorted.len() - 1);
        let frac = p - (i0 as f32);
        sorted[i0] + frac * (sorted[i1] - sorted[i0])
    } else {
        peak
    };
    let scale = ref_val.max(peak * 0.6).max(1e-8);
    x.iter().map(|&v| (v / scale).clamp(0.0, 1.0)).collect()
}

fn pick_beat_guide_frames(env_24: &[f32], min_spacing: usize, max_guides: usize) -> Vec<usize> {
    let mut candidates: Vec<(usize, f32)> = Vec::new();
    for i in 1..env_24.len().saturating_sub(1) {
        let v = env_24[i];
        if v >= 0.5 && v >= env_24[i - 1] && v >= env_24[i + 1] {
            candidates.push((i, v));
        }
    }
    candidates.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut chosen: Vec<usize> = Vec::new();
    for (idx, _) in candidates {
        if chosen.len() >= max_guides {
            break;
        }
        if chosen.iter().all(|&c| c.abs_diff(idx) >= min_spacing) {
            chosen.push(idx);
        }
    }
    chosen.sort_unstable();
    chosen
}

/// Render the `960×360` dual-panel RGB PNG diagnostic chart (`Audio Waveform + 24fps Envelope` on top,
/// `Latent-Frame Strength Curve` on bottom).
pub fn render_audio_envelope_chart_png(
    mono_slice: &[f32],
    env_24: &[f32],
    strength_lat: &[f32],
    spec: &H3AudioEnvelopeSpec,
) -> Result<Vec<u8>> {
    const W: usize = 960;
    const H: usize = 360;
    const PAD_L: usize = 56;
    const PAD_R: usize = 20;
    const PAD_T: usize = 30;
    const PANEL_W: usize = W - PAD_L - PAD_R; // 884
    const PANEL_H: usize = 142;
    const TOP_Y0: usize = PAD_T; // 30
    const BOT_Y0: usize = 190;

    let mut rgb = vec![0u8; W * H * 3];
    fill_rect(&mut rgb, W, H, 0, 0, W, H, [18, 20, 26]);
    fill_rect(
        &mut rgb,
        W,
        H,
        PAD_L,
        TOP_Y0,
        PANEL_W,
        PANEL_H,
        [26, 29, 38],
    );
    stroke_rect(
        &mut rgb,
        W,
        H,
        PAD_L,
        TOP_Y0,
        PANEL_W,
        PANEL_H,
        [55, 62, 78],
    );
    fill_rect(
        &mut rgb,
        W,
        H,
        PAD_L,
        BOT_Y0,
        PANEL_W,
        PANEL_H,
        [26, 29, 38],
    );
    stroke_rect(
        &mut rgb,
        W,
        H,
        PAD_L,
        BOT_Y0,
        PANEL_W,
        PANEL_H,
        [55, 62, 78],
    );

    // Top Panel: peak-normalized mono waveform vertical bars + cyan 24fps envelope polyline
    if !mono_slice.is_empty() {
        let peak = mono_slice
            .iter()
            .copied()
            .map(f32::abs)
            .fold(1e-6_f32, f32::max);
        let cy = TOP_Y0 as f32 + 0.5 * (PANEL_H as f32);
        let amp = 0.42 * (PANEL_H as f32);
        for x_off in 0..PANEL_W {
            let s0 = (x_off * mono_slice.len()) / PANEL_W;
            let s1 = (((x_off + 1) * mono_slice.len()) / PANEL_W)
                .max(s0 + 1)
                .min(mono_slice.len());
            let mut lo = 0.0_f32;
            let mut hi = 0.0_f32;
            for &v in &mono_slice[s0..s1] {
                let n = (v / peak).clamp(-1.0, 1.0);
                lo = lo.min(n);
                hi = hi.max(n);
            }
            let y_top = (cy - hi * amp)
                .round()
                .clamp(TOP_Y0 as f32, (TOP_Y0 + PANEL_H - 1) as f32)
                as usize;
            let y_bot = (cy - lo * amp)
                .round()
                .clamp(TOP_Y0 as f32, (TOP_Y0 + PANEL_H - 1) as f32)
                as usize;
            let x = PAD_L + x_off;
            for y in y_top.min(y_bot)..=y_top.max(y_bot) {
                set_px(&mut rgb, W, H, x, y, [78, 92, 118]);
            }
        }
    }

    if env_24.len() >= 2 {
        let n = env_24.len();
        for i in 0..(n - 1) {
            let x0 = PAD_L + (i * (PANEL_W - 1)) / (n - 1);
            let x1 = PAD_L + ((i + 1) * (PANEL_W - 1)) / (n - 1);
            let y0 = TOP_Y0 + PANEL_H
                - 4
                - ((env_24[i].clamp(0.0, 1.0) * (PANEL_H - 8) as f32).round() as usize);
            let y1 = TOP_Y0 + PANEL_H
                - 4
                - ((env_24[i + 1].clamp(0.0, 1.0) * (PANEL_H - 8) as f32).round() as usize);
            draw_thick_line(
                &mut rgb,
                W,
                H,
                x0 as isize,
                y0 as isize,
                x1 as isize,
                y1 as isize,
                [80, 220, 255],
            );
        }
    }

    // Bottom Panel: auto-ranged strength_latent gold polyline + base/peak guide lines
    let mut s_lo = 0.0_f32.min(spec.base_strength).min(spec.peak_strength);
    let mut s_hi = 1.0_f32.max(spec.base_strength).max(spec.peak_strength);
    for &s in strength_lat {
        s_lo = s_lo.min(s);
        s_hi = s_hi.max(s);
    }
    if (s_hi - s_lo).abs() < 1e-5 {
        s_hi = s_lo + 1.0;
    }
    let map_bot_y = |val: f32| -> usize {
        let frac = ((val - s_lo) / (s_hi - s_lo)).clamp(0.0, 1.0);
        BOT_Y0 + PANEL_H - 6 - ((frac * (PANEL_H - 12) as f32).round() as usize)
    };

    for &guide_val in &[spec.base_strength, spec.peak_strength] {
        let gy = map_bot_y(guide_val);
        for x in (PAD_L + 1)..(PAD_L + PANEL_W - 1) {
            if x % 4 < 2 {
                set_px(&mut rgb, W, H, x, gy, [72, 80, 98]);
            }
        }
        draw_text_5x7(
            &mut rgb,
            W,
            H,
            6,
            gy.saturating_sub(3),
            &format!("{guide_val:.2}"),
            [155, 165, 185],
        );
    }

    if strength_lat.len() >= 2 {
        let n = strength_lat.len();
        for i in 0..(n - 1) {
            let x0 = PAD_L + (i * (PANEL_W - 1)) / (n - 1);
            let x1 = PAD_L + ((i + 1) * (PANEL_W - 1)) / (n - 1);
            let y0 = map_bot_y(strength_lat[i]);
            let y1 = map_bot_y(strength_lat[i + 1]);
            draw_thick_line(
                &mut rgb,
                W,
                H,
                x0 as isize,
                y0 as isize,
                x1 as isize,
                y1 as isize,
                [255, 178, 72],
            );
        }
    }

    draw_text_5x7(
        &mut rgb,
        W,
        H,
        PAD_L,
        10,
        &format!(
            "AUDIO WAVEFORM + 24FPS ENVELOPE ({})",
            spec.mode.as_str().to_ascii_uppercase()
        ),
        [220, 228, 240],
    );
    draw_text_5x7(
        &mut rgb,
        W,
        H,
        PAD_L,
        BOT_Y0 - 12,
        &format!(
            "H3 LATENT STRENGTH [BASE {:.2} -> PEAK {:.2}]",
            spec.base_strength, spec.peak_strength
        ),
        [255, 200, 110],
    );

    encode_rgb_png(&rgb, W as u32, H as u32)
}

pub(crate) fn encode_rgb_png(rgb: &[u8], w: u32, h: u32) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity((w as usize) * (h as usize) / 2);
    {
        let mut cursor = Cursor::new(&mut out);
        let mut enc = png::Encoder::new(&mut cursor, w, h);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Fast);
        let mut writer = enc
            .write_header()
            .map_err(|e| Error::other(format!("png header: {e}")))?;
        writer
            .write_image_data(rgb)
            .map_err(|e| Error::other(format!("png write data: {e}")))?;
    }
    Ok(out)
}

#[inline]
pub(crate) fn set_px(rgb: &mut [u8], w: usize, h: usize, x: usize, y: usize, c: [u8; 3]) {
    if x < w && y < h {
        let idx = (y * w + x) * 3;
        rgb[idx] = c[0];
        rgb[idx + 1] = c[1];
        rgb[idx + 2] = c[2];
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn fill_rect(
    rgb: &mut [u8],
    w: usize,
    h: usize,
    x0: usize,
    y0: usize,
    rw: usize,
    rh: usize,
    c: [u8; 3],
) {
    let x_end = (x0 + rw).min(w);
    let y_end = (y0 + rh).min(h);
    for y in y0..y_end {
        for x in x0..x_end {
            set_px(rgb, w, h, x, y, c);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn stroke_rect(
    rgb: &mut [u8],
    w: usize,
    h: usize,
    x0: usize,
    y0: usize,
    rw: usize,
    rh: usize,
    c: [u8; 3],
) {
    if rw == 0 || rh == 0 {
        return;
    }
    for x in x0..(x0 + rw).min(w) {
        set_px(rgb, w, h, x, y0, c);
        set_px(rgb, w, h, x, (y0 + rh - 1).min(h - 1), c);
    }
    for y in y0..(y0 + rh).min(h) {
        set_px(rgb, w, h, x0, y, c);
        set_px(rgb, w, h, (x0 + rw - 1).min(w - 1), y, c);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_thick_line(
    rgb: &mut [u8],
    w: usize,
    h: usize,
    mut x0: isize,
    mut y0: isize,
    x1: isize,
    y1: isize,
    c: [u8; 3],
) {
    let dx = (x1 - x0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let dy = -(y1 - y0).abs();
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    loop {
        if x0 >= 0 && y0 >= 0 {
            set_px(rgb, w, h, x0 as usize, y0 as usize, c);
            set_px(rgb, w, h, x0 as usize, (y0 as usize).saturating_add(1), c);
        }
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x0 += sx;
        }
        if e2 <= dx {
            err += dx;
            y0 += sy;
        }
    }
}

/// Compact deterministic 5×7 uppercase/digit/symbol bitmap font for chart & preview headers.
pub(crate) fn draw_text_5x7(
    rgb: &mut [u8],
    w: usize,
    h: usize,
    mut x: usize,
    y: usize,
    text: &str,
    color: [u8; 3],
) {
    for ch in text.chars() {
        let glyph = glyph_5x7(ch.to_ascii_uppercase());
        for (row, &bits) in glyph.iter().enumerate() {
            for col in 0..5 {
                if (bits & (1 << (4 - col))) != 0 {
                    set_px(rgb, w, h, x + col, y + row, color);
                }
            }
        }
        x += 6;
        if x >= w {
            break;
        }
    }
}

const fn glyph_5x7(c: char) -> [u8; 7] {
    match c {
        'A' => [0x0e, 0x11, 0x11, 0x1f, 0x11, 0x11, 0x11],
        'B' => [0x1e, 0x11, 0x11, 0x1e, 0x11, 0x11, 0x1e],
        'C' => [0x0e, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0e],
        'D' => [0x1c, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1c],
        'E' => [0x1f, 0x10, 0x10, 0x1e, 0x10, 0x10, 0x1f],
        'F' => [0x1f, 0x10, 0x10, 0x1e, 0x10, 0x10, 0x10],
        'G' => [0x0e, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0f],
        'H' => [0x11, 0x11, 0x11, 0x1f, 0x11, 0x11, 0x11],
        'I' => [0x0e, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0e],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x12, 0x12, 0x0c],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1f],
        'M' => [0x11, 0x1b, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0e, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0e],
        'P' => [0x1e, 0x11, 0x11, 0x1e, 0x10, 0x10, 0x10],
        'Q' => [0x0e, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0d],
        'R' => [0x1e, 0x11, 0x11, 0x1e, 0x14, 0x12, 0x11],
        'S' => [0x0f, 0x10, 0x10, 0x0e, 0x01, 0x01, 0x1e],
        'T' => [0x1f, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0e],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0a, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1b, 0x11],
        'X' => [0x11, 0x11, 0x0a, 0x04, 0x0a, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0a, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1f, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1f],
        '0' => [0x0e, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0e],
        '1' => [0x04, 0x0c, 0x04, 0x04, 0x04, 0x04, 0x0e],
        '2' => [0x0e, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1f],
        '3' => [0x1f, 0x02, 0x04, 0x06, 0x01, 0x11, 0x0e],
        '4' => [0x02, 0x06, 0x0a, 0x12, 0x1f, 0x02, 0x02],
        '5' => [0x1f, 0x10, 0x1e, 0x01, 0x01, 0x11, 0x0e],
        '6' => [0x06, 0x08, 0x10, 0x1e, 0x11, 0x11, 0x0e],
        '7' => [0x1f, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0e, 0x11, 0x11, 0x0e, 0x11, 0x11, 0x0e],
        '9' => [0x0e, 0x11, 0x11, 0x0f, 0x01, 0x02, 0x0c],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0c, 0x0c],
        ',' => [0x00, 0x00, 0x00, 0x00, 0x04, 0x04, 0x08],
        ':' => [0x00, 0x0c, 0x0c, 0x00, 0x0c, 0x0c, 0x00],
        '-' => [0x00, 0x00, 0x00, 0x1f, 0x00, 0x00, 0x00],
        '_' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1f],
        '+' => [0x00, 0x04, 0x04, 0x1f, 0x04, 0x04, 0x00],
        '>' => [0x10, 0x08, 0x04, 0x02, 0x04, 0x08, 0x10],
        '=' => [0x00, 0x00, 0x1f, 0x00, 0x1f, 0x00, 0x00],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        '[' => [0x0e, 0x08, 0x08, 0x08, 0x08, 0x08, 0x0e],
        ']' => [0x0e, 0x02, 0x02, 0x02, 0x02, 0x02, 0x0e],
        '/' => [0x01, 0x02, 0x02, 0x04, 0x08, 0x08, 0x10],
        '|' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        _ => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bass_kick_bursts_trigger_max_pooled_latent_peaks_and_valid_png_chart() {
        let sr = 32_000u32;
        let dur_s = 6.0;
        let total = (sr as f64 * dur_s) as usize;
        let mut mono = vec![0.0_f32; total];

        // Inject 80 Hz kick drum bursts at t = 1.0s, 2.5s, 4.0s
        for &hit_s in &[1.0_f64, 2.5, 4.0] {
            let s0 = (hit_s * sr as f64) as usize;
            let len = (0.12 * sr as f64) as usize;
            for i in 0..len {
                if s0 + i < total {
                    let env = 1.0 - (i as f32 / len as f32);
                    let phase = 2.0 * PI * 80.0 * (i as f32 / sr as f32);
                    mono[s0 + i] = env * phase.sin();
                }
            }
        }

        let spec = H3AudioEnvelopeSpec {
            mode: H3AudioEnvelopeMode::OnsetBass,
            start_seconds: 0.0,
            num_frames: 124,
            attack_frames: 0,
            decay_frames: 4,
            gamma: 1.5,
            base_strength: 0.35,
            peak_strength: 1.25,
        };
        let (rep, chart) =
            extract_h3_audio_envelope_with_label(&mono, sr, &spec, "synth_kick.wav", true)
                .expect("extract envelope");

        assert_eq!(rep.num_frames, 124);
        assert_eq!(rep.latent_frames, 37);
        assert!(rep.strong_beat_latent_frames >= 3);
        assert!((rep.strength_max - 1.25).abs() < 0.05);
        assert!((rep.strength_min - 0.35).abs() < 0.05);
        assert!(!rep.suggested_guide_frames.is_empty());

        let png_bytes = chart.expect("chart bytes");
        assert_eq!(&png_bytes[0..8], b"\x89PNG\r\n\x1a\n");
    }
}
