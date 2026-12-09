//! Pure-Rust audio beat, energy, and section analysis over `ffmpeg` PCM decode.
//!
//! Zero Python or external DSP crate dependencies: decodes any audio/video file
//! to mono 22.05 kHz `f32le` PCM via `ffmpeg`, computes a multi-band spectral-flux
//! onset envelope with a radix-2 FFT, estimates BPM + beat grid + 4/4 downbeats,
//! detects structural sections via checkerboard self-similarity novelty, and emits
//! beat-locked shot windows sized for 1–15s AI video generators (with interior
//! timestamps directly usable as Video 1.5 `keyframes`).

use std::f32::consts::PI;
use std::path::Path;
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

const ANALYSIS_SAMPLE_RATE: u32 = 22_050;
const FFT_SIZE: usize = 512;
const HOP_SIZE: usize = 256;
/// Hard ceiling on decoded PCM length (~20 minutes @ 22.05 kHz mono f32 ≈ 105 MB).
const MAX_ANALYSIS_SECONDS: f64 = 20.0 * 60.0;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioAnalysisOptions {
    /// Minimum suggested shot window in seconds (default 5.0, min 1.0).
    #[serde(default = "default_min_shot_s")]
    pub min_shot_s: f64,
    /// Maximum suggested shot window in seconds (default 12.0, clamped 1.0..=15.0).
    #[serde(default = "default_max_shot_s")]
    pub max_shot_s: f64,
    /// Include every beat timestamp in `beats_s` (default false for compact responses).
    #[serde(default)]
    pub include_beats: bool,
}

fn default_min_shot_s() -> f64 {
    5.0
}

fn default_max_shot_s() -> f64 {
    12.0
}

impl Default for AudioAnalysisOptions {
    fn default() -> Self {
        Self {
            min_shot_s: default_min_shot_s(),
            max_shot_s: default_max_shot_s(),
            include_beats: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioSection {
    pub index: usize,
    pub label: String,
    pub start_s: f64,
    pub end_s: f64,
    pub duration_s: f64,
    pub avg_energy: f64,
    pub peak_energy: f64,
    pub energy_tier: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SuggestedShot {
    pub index: usize,
    pub start_s: f64,
    pub end_s: f64,
    pub duration_s: f64,
    /// Ceiling integer seconds (1..=15) to request from Video 1.5 / 1.5-lite / Veo
    /// before trimming to exact `duration_s` in `craft_video`.
    pub recommended_gen_duration_s: u32,
    pub section_index: usize,
    pub section_label: String,
    pub energy_tier: String,
    pub avg_energy: f64,
    /// Up to 4 interior beat/bar timestamps relative to `start_s`, strictly inside
    /// `(0, duration_s)` and >= 1/3s apart — valid directly as Video 1.5 `keyframes`.
    pub recommended_keyframe_timestamps_s: Vec<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioAnalysis {
    pub duration_s: f64,
    pub bpm: f64,
    pub bpm_confidence: f64,
    pub beat_period_s: f64,
    pub beat_count: usize,
    pub downbeats_s: Vec<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub beats_s: Option<Vec<f64>>,
    /// Normalized RMS energy (0.0..=1.0) per second of audio.
    pub energy_per_sec: Vec<f64>,
    pub sections: Vec<AudioSection>,
    pub suggested_shots: Vec<SuggestedShot>,
}

/// Decode an audio (or video-with-audio) file using `ffmpeg` and run full beat,
/// energy, section, and shot-cut analysis.
pub fn analyze_audio_file(path: &Path, opts: &AudioAnalysisOptions) -> Result<AudioAnalysis> {
    if !path.is_file() {
        return Err(Error::other(format!(
            "audio file not found: {}",
            path.display()
        )));
    }
    if !crate::craft_video::ffmpeg_available() {
        return Err(Error::other(
            "ffmpeg not found on PATH — install ffmpeg for audio analysis",
        ));
    }

    let pcm = decode_mono_f32(path, ANALYSIS_SAMPLE_RATE)?;
    analyze_pcm(&pcm, ANALYSIS_SAMPLE_RATE, opts)
}

/// Output format for [`slice_audio_to_library`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AudioSliceFormat {
    #[default]
    Wav,
    Mp3,
}

impl AudioSliceFormat {
    pub fn ext(self) -> &'static str {
        match self {
            Self::Wav => "wav",
            Self::Mp3 => "mp3",
        }
    }

    pub fn parse(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "" | "wav" | "pcm" => Ok(Self::Wav),
            "mp3" => Ok(Self::Mp3),
            other => Err(Error::invalid_mode(format!(
                "audio slice format must be wav or mp3 (got {other})"
            ))),
        }
    }
}

/// Request to slice a time window `[start_s, start_s + duration_s]` from an audio
/// (or video-with-audio) file into a fresh `library:{job_id}` audio clip ready for
/// MiniMax H3 Lip-Sync / `Ref2VA` conditioning.
#[derive(Debug, Clone)]
pub struct AudioSliceRequest {
    pub start_s: f64,
    pub duration_s: f64,
    pub format: AudioSliceFormat,
    /// Optional short note saved in library metadata.
    pub note: Option<String>,
    /// Optional provenance `source_job_id` when slicing an existing `library:{job_id}`.
    pub source_job_id: Option<String>,
}

/// Extract `[start_s, start_s + duration_s]` via `ffmpeg` (sample-accurate trim,
/// stereo 44.1 kHz PCM WAV or 192 kbps MP3) and import straight into `Library`.
pub fn slice_audio_to_library(
    src_path: &Path,
    req: &AudioSliceRequest,
    library: &crate::library::Library,
    jobs: &crate::jobs::JobStore,
) -> Result<crate::types::JobResult> {
    if !src_path.is_file() {
        return Err(Error::other(format!(
            "audio source file not found: {}",
            src_path.display()
        )));
    }
    if !req.start_s.is_finite() || req.start_s < 0.0 {
        return Err(Error::invalid_mode(format!(
            "start_s must be finite and >= 0 (got {})",
            req.start_s
        )));
    }
    if !req.duration_s.is_finite() || req.duration_s <= 0.0 || req.duration_s > 900.0 {
        return Err(Error::invalid_mode(format!(
            "duration_s must be within (0, 900] seconds (got {})",
            req.duration_s
        )));
    }
    if !crate::craft_video::ffmpeg_available() {
        return Err(Error::other(
            "ffmpeg not found on PATH — install ffmpeg for audio slicing",
        ));
    }

    let tmp_name = format!(
        "imaginarium-slice-{}.{}",
        ulid::Ulid::new(),
        req.format.ext()
    );
    let tmp_path = std::env::temp_dir().join(tmp_name);

    let mut cmd = Command::new("ffmpeg");
    cmd.args([
        "-nostdin",
        "-y",
        "-v",
        "error",
        "-ss",
        &format!("{:.3}", req.start_s),
        "-i",
        &src_path.display().to_string(),
        "-t",
        &format!("{:.3}", req.duration_s),
        "-vn",
        "-ac",
        "2",
        "-ar",
        "44100",
    ]);
    match req.format {
        AudioSliceFormat::Wav => {
            cmd.args(["-c:a", "pcm_s16le"]);
        }
        AudioSliceFormat::Mp3 => {
            cmd.args(["-c:a", "libmp3lame", "-b:a", "192k"]);
        }
    }
    cmd.arg(&tmp_path);

    let out = cmd
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| Error::other(format!("failed to launch ffmpeg: {e}")))?;
    if !out.status.success() {
        let _ = std::fs::remove_file(&tmp_path);
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(Error::other(format!(
            "ffmpeg audio slice failed: {}",
            stderr.trim()
        )));
    }

    let bytes = std::fs::read(&tmp_path)?;
    let _ = std::fs::remove_file(&tmp_path);
    if bytes.is_empty() {
        return Err(Error::other(
            "ffmpeg audio slice produced an empty file (check start_s against track length)",
        ));
    }

    let end_s = req.start_s + req.duration_s;
    let default_note = format!(
        "audio slice {:.2}s–{:.2}s ({:.2}s)",
        req.start_s, end_s, req.duration_s
    );
    let note = req.note.as_deref().unwrap_or(&default_note);
    let provenance = serde_json::json!({
        "tool": "audio_slice",
        "start_s": req.start_s,
        "duration_s": req.duration_s,
        "end_s": end_s,
        "format": req.format.ext(),
        "source_file": src_path.file_name().and_then(|n| n.to_str()),
    });
    let hint = format!("slice.{}", req.format.ext());
    library.import_bytes(
        jobs,
        &bytes,
        &hint,
        Some(note),
        req.source_job_id.as_deref(),
        Some(&provenance),
    )
}

fn decode_mono_f32(path: &Path, sample_rate: u32) -> Result<Vec<f32>> {
    let output = Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-v",
            "error",
            "-i",
            &path.display().to_string(),
            "-vn",
            "-ac",
            "1",
            "-ar",
            &sample_rate.to_string(),
            "-t",
            &format!("{MAX_ANALYSIS_SECONDS:.0}"),
            "-f",
            "f32le",
            "pipe:1",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| Error::other(format!("spawn ffmpeg for audio decode: {e}")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(Error::other(format!(
            "ffmpeg audio decode failed on {}: {}",
            path.display(),
            stderr.chars().take(400).collect::<String>()
        )));
    }

    let raw = output.stdout;
    if raw.len() < 4 * FFT_SIZE {
        return Err(Error::other(format!(
            "decoded audio too short ({} bytes) in {}",
            raw.len(),
            path.display()
        )));
    }

    let mut samples = Vec::with_capacity(raw.len() / 4);
    for chunk in raw.chunks_exact(4) {
        samples.push(f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
    }
    Ok(samples)
}

/// Pure-Rust DSP entry point (unit-testable with synthetic signals).
pub fn analyze_pcm(
    samples: &[f32],
    sample_rate: u32,
    opts: &AudioAnalysisOptions,
) -> Result<AudioAnalysis> {
    if sample_rate == 0 || samples.len() < FFT_SIZE {
        return Err(Error::other("audio buffer too short for analysis"));
    }

    let min_shot_s = opts.min_shot_s.clamp(1.0, 15.0);
    let max_shot_s = opts.max_shot_s.clamp(min_shot_s, 15.0);
    let duration_s = samples.len() as f64 / f64::from(sample_rate);
    let frame_rate = f64::from(sample_rate) / HOP_SIZE as f64;

    // 1. Hann window + STFT magnitudes + multi-band spectral flux.
    let n_frames = (samples.len() - FFT_SIZE) / HOP_SIZE + 1;
    let window: Vec<f32> = (0..FFT_SIZE)
        .map(|i| 0.5 * (1.0 - (2.0 * PI * i as f32 / (FFT_SIZE - 1) as f32).cos()))
        .collect();

    let bins = FFT_SIZE / 2 + 1;
    let mut prev_log_mag = vec![0.0f32; bins];
    let mut raw_flux = vec![0.0f64; n_frames];
    let mut raw_bass_flux = vec![0.0f64; n_frames];

    // 8 log-spaced frequency bands per second for structural self-similarity.
    let n_secs = (duration_s.ceil() as usize).max(1);
    let mut sec_bands = vec![[0.0f64; 8]; n_secs];
    let mut sec_counts = vec![0usize; n_secs];
    let band_edges: [(usize, usize); 8] = [
        (1, 3),     // ~43-129 Hz (sub/kick)
        (3, 6),     // ~129-258 Hz (bass)
        (6, 12),    // ~258-516 Hz (low-mid)
        (12, 24),   // ~516-1033 Hz (mid)
        (24, 48),   // ~1-2 kHz (vocals/presence)
        (48, 96),   // ~2-4.1 kHz (upper-mid)
        (96, 160),  // ~4.1-6.9 kHz (brilliance)
        (160, 256), // ~6.9-11 kHz (air/hats)
    ];

    let mut re = vec![0.0f32; FFT_SIZE];
    let mut im = vec![0.0f32; FFT_SIZE];

    for frame in 0..n_frames {
        let start = frame * HOP_SIZE;
        for i in 0..FFT_SIZE {
            re[i] = samples[start + i] * window[i];
            im[i] = 0.0;
        }
        fft_radix2(&mut re, &mut im);

        let mut flux = 0.0f64;
        let mut bass_flux = 0.0f64;
        let sec_idx = ((start as f64 / f64::from(sample_rate)) as usize).min(n_secs - 1);
        sec_counts[sec_idx] += 1;

        for (b_idx, &(lo, hi)) in band_edges.iter().enumerate() {
            let mut sum = 0.0f64;
            for k in lo..hi.min(bins) {
                let mag = (re[k] * re[k] + im[k] * im[k]).sqrt();
                sum += f64::from((1.0 + 10.0 * mag).ln());
            }
            sec_bands[sec_idx][b_idx] += sum / (hi - lo).max(1) as f64;
        }

        for k in 1..bins {
            let mag = (re[k] * re[k] + im[k] * im[k]).sqrt();
            let lm = (1.0 + 10.0 * mag).ln();
            let diff = (lm - prev_log_mag[k]).max(0.0);
            prev_log_mag[k] = lm;
            let weight = if k <= 5 {
                2.2
            } else if k <= 95 {
                1.0
            } else {
                0.5
            };
            flux += f64::from(diff) * weight;
            if k <= 5 {
                bass_flux += f64::from(diff);
            }
        }
        raw_flux[frame] = flux;
        raw_bass_flux[frame] = bass_flux;
    }

    for s in 0..n_secs {
        let c = sec_counts[s].max(1) as f64;
        for b in &mut sec_bands[s] {
            *b /= c;
        }
    }

    let onset = adaptive_onset(&raw_flux, 7);
    let bass_onset = adaptive_onset(&raw_bass_flux, 7);

    // 2. Per-second RMS energy curve normalized to [0, 1].
    let energy_per_sec = compute_energy_per_sec(samples, sample_rate, n_secs);

    // 3. Tempo estimation via perceptually-weighted autocorrelation.
    let (bpm, bpm_confidence, period_frames) = estimate_tempo(&onset, frame_rate);
    let beat_period_s = period_frames / frame_rate;

    // 4. Beat grid + local onset snap + 4/4 downbeat phase.
    let beats_s = track_beats(&onset, period_frames, frame_rate, duration_s);
    let downbeats_s = pick_downbeats(&beats_s, &onset, &bass_onset, frame_rate);

    // 5. Structural sections via self-similarity checkerboard novelty.
    let sections = detect_sections(&sec_bands, &energy_per_sec, &downbeats_s, duration_s);

    // 6. Beat-locked shot planner sized for 1..=15s clips.
    let suggested_shots = plan_shots(
        &sections,
        &beats_s,
        &downbeats_s,
        &energy_per_sec,
        min_shot_s,
        max_shot_s,
    );

    Ok(AudioAnalysis {
        duration_s: round3(duration_s),
        bpm: (bpm * 10.0).round() / 10.0,
        bpm_confidence: round3(bpm_confidence),
        beat_period_s: round3(beat_period_s),
        beat_count: beats_s.len(),
        downbeats_s: downbeats_s.into_iter().map(round3).collect(),
        beats_s: opts
            .include_beats
            .then(|| beats_s.into_iter().map(round3).collect()),
        energy_per_sec: energy_per_sec.into_iter().map(round3).collect(),
        sections,
        suggested_shots,
    })
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

/// In-place iterative radix-2 Cooley-Tukey FFT (`re.len()` must be a power of 2).
fn fft_radix2(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    debug_assert!(n.is_power_of_two() && im.len() == n);

    // Bit-reversal permutation.
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }

    let mut len = 2usize;
    while len <= n {
        let half = len >> 1;
        let angle = -2.0 * PI / len as f32;
        let wlen_re = angle.cos();
        let wlen_im = angle.sin();
        let mut i = 0;
        while i < n {
            let mut w_re = 1.0f32;
            let mut w_im = 0.0f32;
            for k in 0..half {
                let u_re = re[i + k];
                let u_im = im[i + k];
                let v_re = re[i + k + half] * w_re - im[i + k + half] * w_im;
                let v_im = re[i + k + half] * w_im + im[i + k + half] * w_re;
                re[i + k] = u_re + v_re;
                im[i + k] = u_im + v_im;
                re[i + k + half] = u_re - v_re;
                im[i + k + half] = u_im - v_im;
                let next_re = w_re * wlen_re - w_im * wlen_im;
                w_im = w_re * wlen_im + w_im * wlen_re;
                w_re = next_re;
            }
            i += len;
        }
        len <<= 1;
    }
}

fn adaptive_onset(flux: &[f64], half_win: usize) -> Vec<f64> {
    let n = flux.len();
    if n == 0 {
        return Vec::new();
    }
    let mut prefix = vec![0.0f64; n + 1];
    for i in 0..n {
        prefix[i + 1] = prefix[i] + flux[i];
    }
    let mut out = vec![0.0f64; n];
    let mut max_v = 0.0f64;
    for i in 0..n {
        let lo = i.saturating_sub(half_win);
        let hi = (i + half_win + 1).min(n);
        let mean = (prefix[hi] - prefix[lo]) / (hi - lo).max(1) as f64;
        let v = (flux[i] - mean).max(0.0);
        out[i] = v;
        if v > max_v {
            max_v = v;
        }
    }
    if max_v > 1e-12 {
        for v in &mut out {
            *v /= max_v;
        }
    }
    out
}

fn compute_energy_per_sec(samples: &[f32], sample_rate: u32, n_secs: usize) -> Vec<f64> {
    let sp = sample_rate as usize;
    let mut raw = Vec::with_capacity(n_secs);
    for s in 0..n_secs {
        let lo = (s * sp).min(samples.len());
        let hi = ((s + 1) * sp).min(samples.len());
        if hi <= lo {
            raw.push(0.0);
            continue;
        }
        let sum_sq: f64 = samples[lo..hi]
            .iter()
            .map(|&x| {
                let d = f64::from(x);
                d * d
            })
            .sum();
        raw.push((sum_sq / (hi - lo) as f64).sqrt());
    }
    let mut sorted = raw.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let norm = sorted
        .get(((sorted.len() as f64 * 0.98) as usize).min(sorted.len().saturating_sub(1)))
        .copied()
        .unwrap_or(1.0)
        .max(1e-9);
    raw.into_iter()
        .map(|v| (v / norm).clamp(0.0, 1.0))
        .collect()
}

fn estimate_tempo(onset: &[f64], frame_rate: f64) -> (f64, f64, f64) {
    let n = onset.len();
    let min_bpm = 60.0f64;
    let max_bpm = 180.0f64;
    let lag_min = ((60.0 * frame_rate / max_bpm).floor() as usize).max(4);
    let lag_max = ((60.0 * frame_rate / min_bpm).ceil() as usize).min(n / 2);

    if lag_max <= lag_min + 2 {
        let fallback_period = 60.0 * frame_rate / 120.0;
        return (120.0, 0.0, fallback_period);
    }

    let max_ac_lag = (lag_max * 2).min(n.saturating_sub(1));
    let mut ac = vec![0.0f64; max_ac_lag + 1];
    for (lag, slot) in ac.iter_mut().enumerate().skip(lag_min) {
        let count = n - lag;
        if count == 0 {
            continue;
        }
        let mut s = 0.0f64;
        for i in 0..count {
            s += onset[i] * onset[i + lag];
        }
        *slot = s / count as f64;
    }

    // Score lags with harmonic reinforcement + perceptual prior centered around 118 BPM.
    let mut scores = vec![0.0f64; lag_max + 1];
    let mut best_lag = lag_min;
    let mut best_score = -1.0f64;
    let mut all_scores = Vec::with_capacity(lag_max - lag_min + 1);

    for lag in lag_min..=lag_max {
        let bpm = 60.0 * frame_rate / lag as f64;
        let prior = (-0.5 * ((bpm - 118.0) / 38.0).powi(2)).exp();
        let harm2 = ac.get(lag * 2).copied().unwrap_or(0.0);
        let score = (ac[lag] + 0.45 * harm2) * (0.4 + 0.6 * prior);
        scores[lag] = score;
        all_scores.push(score);
        if score > best_score {
            best_score = score;
            best_lag = lag;
        }
    }

    // Parabolic sub-frame refinement on raw autocorrelation around best_lag.
    let refined_lag = if best_lag > lag_min && best_lag < lag_max {
        let y0 = ac[best_lag - 1];
        let y1 = ac[best_lag];
        let y2 = ac[best_lag + 1];
        let denom = y0 - 2.0 * y1 + y2;
        if denom.abs() > 1e-12 {
            let delta = (0.5 * (y0 - y2) / denom).clamp(-0.5, 0.5);
            best_lag as f64 + delta
        } else {
            best_lag as f64
        }
    } else {
        best_lag as f64
    };

    let bpm = (60.0 * frame_rate / refined_lag).clamp(min_bpm, max_bpm);
    all_scores.sort_by(|a, b| a.total_cmp(b));
    let median = all_scores
        .get(all_scores.len() / 2)
        .copied()
        .unwrap_or(0.0)
        .max(1e-12);
    let ratio = best_score / median;
    let confidence = if best_score <= 1e-12 {
        0.0
    } else {
        ((ratio - 1.0) / 3.0).clamp(0.0, 1.0)
    };

    (bpm, confidence, refined_lag)
}

fn track_beats(onset: &[f64], period_frames: f64, frame_rate: f64, duration_s: f64) -> Vec<f64> {
    if onset.is_empty() || period_frames < 1.0 {
        return Vec::new();
    }
    let p_int = (period_frames.round() as usize).max(1);
    let mut best_phase = 0usize;
    let mut best_sum = -1.0f64;

    for phase in 0..p_int {
        let mut sum = 0.0f64;
        let mut k = 0usize;
        loop {
            let idx = (phase as f64 + k as f64 * period_frames).round() as usize;
            if idx >= onset.len() {
                break;
            }
            // Small ±1 frame kernel smooths discretization jitter.
            let lo = idx.saturating_sub(1);
            let hi = (idx + 1).min(onset.len() - 1);
            let local = onset[lo].max(onset[idx]).max(onset[hi]);
            sum += local;
            k += 1;
        }
        if sum > best_sum {
            best_sum = sum;
            best_phase = phase;
        }
    }

    // Refine each beat slightly (±3 frames ≈ ±35 ms) toward local onset peak.
    let snap_win = ((0.038 * frame_rate).round() as usize).clamp(1, 4);
    let mut beats = Vec::new();
    let mut k = 0usize;
    loop {
        let nominal = best_phase as f64 + k as f64 * period_frames;
        let idx = nominal.round() as usize;
        if idx >= onset.len() {
            break;
        }
        let lo = idx.saturating_sub(snap_win);
        let hi = (idx + snap_win).min(onset.len() - 1);
        let mut best_i = idx;
        let mut best_v = onset[idx];
        for (i, &v) in onset.iter().enumerate().take(hi + 1).skip(lo) {
            if v > best_v + 0.05 {
                best_v = v;
                best_i = i;
            }
        }
        let t = (best_i as f64 / frame_rate).min(duration_s);
        if beats.last().map(|&prev| t > prev + 0.1).unwrap_or(true) {
            beats.push(t);
        }
        k += 1;
    }
    beats
}

fn pick_downbeats(beats_s: &[f64], onset: &[f64], bass_onset: &[f64], frame_rate: f64) -> Vec<f64> {
    if beats_s.is_empty() {
        return Vec::new();
    }
    let mut phase_score = [0.0f64; 4];
    for (idx, &t) in beats_s.iter().enumerate() {
        let f = ((t * frame_rate).round() as usize).min(onset.len().saturating_sub(1));
        let lo = f.saturating_sub(1);
        let hi = (f + 1).min(onset.len().saturating_sub(1));
        let mut peak = 0.0f64;
        for i in lo..=hi {
            peak = peak.max(0.6 * bass_onset[i] + 0.4 * onset[i]);
        }
        phase_score[idx % 4] += peak;
    }
    let best_phase = phase_score
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .map(|(i, _)| i)
        .unwrap_or(0);

    beats_s
        .iter()
        .enumerate()
        .filter(|(i, _)| i % 4 == best_phase)
        .map(|(_, &t)| t)
        .collect()
}

fn detect_sections(
    sec_bands: &[[f64; 8]],
    energy_per_sec: &[f64],
    downbeats_s: &[f64],
    duration_s: f64,
) -> Vec<AudioSection> {
    let n = sec_bands.len();
    if n < 16 {
        let avg = mean_slice(energy_per_sec);
        let peak = max_slice(energy_per_sec);
        return vec![AudioSection {
            index: 0,
            label: "main".into(),
            start_s: 0.0,
            end_s: round3(duration_s),
            duration_s: round3(duration_s),
            avg_energy: round3(avg),
            peak_energy: round3(peak),
            energy_tier: energy_tier(avg).into(),
        }];
    }

    // Build normalized 9-D feature vectors (8 spectral bands + RMS energy).
    let mut feats: Vec<[f64; 9]> = Vec::with_capacity(n);
    for (i, bands) in sec_bands.iter().enumerate() {
        let mut v = [0.0f64; 9];
        v[..8].copy_from_slice(bands);
        v[8] = energy_per_sec.get(i).copied().unwrap_or(0.0) * 2.5;
        let norm = v.iter().map(|x| x * x).sum::<f64>().sqrt().max(1e-9);
        for x in &mut v {
            *x /= norm;
        }
        feats.push(v);
    }

    // Checkerboard novelty along self-similarity matrix diagonal (L = 6s).
    let half_l = 6usize.min(n / 4).max(3);
    let sigma = half_l as f64 / 2.0;
    let mut novelty = vec![0.0f64; n];
    let mut max_nov = 0.0f64;

    for (t, nov_slot) in novelty
        .iter_mut()
        .enumerate()
        .take(n.saturating_sub(half_l))
        .skip(half_l)
    {
        let mut score = 0.0f64;
        for di in -(half_l as isize)..(half_l as isize) {
            let i = (t as isize + di) as usize;
            let wi = (-0.5 * (di as f64 / sigma).powi(2)).exp();
            for dj in -(half_l as isize)..(half_l as isize) {
                let j = (t as isize + dj) as usize;
                let wj = (-0.5 * (dj as f64 / sigma).powi(2)).exp();
                let sign = if (di < 0 && dj < 0) || (di >= 0 && dj >= 0) {
                    1.0
                } else {
                    -1.0
                };
                let sim: f64 = feats[i]
                    .iter()
                    .zip(feats[j].iter())
                    .map(|(a, b)| a * b)
                    .sum();
                score += sign * wi * wj * sim;
            }
        }
        let v = score.max(0.0);
        *nov_slot = v;
        if v > max_nov {
            max_nov = v;
        }
    }

    // Pick local peaks separated by >= 10s above 28% of max novelty.
    let mut boundaries: Vec<f64> = vec![0.0];
    if max_nov > 1e-9 {
        let thresh = max_nov * 0.28;
        let mut candidates: Vec<(usize, f64)> = Vec::new();
        for t in 5..(n.saturating_sub(5)) {
            if novelty[t] >= thresh && novelty[t] >= novelty[t - 1] && novelty[t] >= novelty[t + 1]
            {
                candidates.push((t, novelty[t]));
            }
        }
        // Greedy peak selection by height, enforcing >= 10s separation.
        candidates.sort_by(|a, b| b.1.total_cmp(&a.1));
        let mut picked_secs: Vec<usize> = Vec::new();
        for (sec, _) in candidates {
            if picked_secs.iter().all(|&p| p.abs_diff(sec) >= 10) {
                picked_secs.push(sec);
            }
        }
        picked_secs.sort_unstable();
        for sec in picked_secs {
            let raw_t = sec as f64;
            let snapped = snap_to_nearest(raw_t, downbeats_s, 2.5);
            if snapped > *boundaries.last().unwrap_or(&0.0) + 6.0 && snapped < duration_s - 5.0 {
                boundaries.push(snapped);
            }
        }
    }
    boundaries.push(duration_s);

    // Build sections and assign heuristic musical labels.
    let mut raw_sections: Vec<(f64, f64, f64, f64)> = Vec::new();
    for pair in boundaries.windows(2) {
        let start_s = pair[0];
        let end_s = pair[1];
        let lo = (start_s.floor() as usize).min(energy_per_sec.len().saturating_sub(1));
        let hi = (end_s.ceil() as usize).clamp(lo + 1, energy_per_sec.len());
        let slice = &energy_per_sec[lo..hi];
        raw_sections.push((start_s, end_s, mean_slice(slice), max_slice(slice)));
    }

    let overall_avg = mean_slice(energy_per_sec);
    let total = raw_sections.len();
    let mut seen_chorus = false;
    let mut out = Vec::with_capacity(total);

    for (idx, (start_s, end_s, avg, peak)) in raw_sections.iter().copied().enumerate() {
        let tier = energy_tier(avg);
        let next_avg = raw_sections.get(idx + 1).map(|s| s.2);
        let label = if idx == 0 && total > 2 && avg < overall_avg * 0.92 {
            "intro"
        } else if idx == total - 1 && total > 2 && avg < overall_avg * 0.95 {
            "outro"
        } else if tier == "high" || avg >= overall_avg * 1.12 {
            seen_chorus = true;
            "chorus"
        } else if next_avg.map(|na| na > avg + 0.14).unwrap_or(false) && idx > 0 {
            "build"
        } else if seen_chorus && tier == "low" && idx < total - 1 {
            "bridge"
        } else {
            "verse"
        };
        out.push(AudioSection {
            index: idx,
            label: label.into(),
            start_s: round3(start_s),
            end_s: round3(end_s),
            duration_s: round3(end_s - start_s),
            avg_energy: round3(avg),
            peak_energy: round3(peak),
            energy_tier: tier.into(),
        });
    }
    out
}

fn plan_shots(
    sections: &[AudioSection],
    beats_s: &[f64],
    downbeats_s: &[f64],
    energy_per_sec: &[f64],
    min_shot_s: f64,
    max_shot_s: f64,
) -> Vec<SuggestedShot> {
    let mut shots = Vec::new();
    for sec in sections {
        let mut cursor = sec.start_s;
        let sec_end = sec.end_s;
        // High-energy chorus/drop sections favor tighter cuts; calm sections let shots breathe.
        let target_s = match sec.energy_tier.as_str() {
            "high" => (min_shot_s + (max_shot_s - min_shot_s) * 0.30).clamp(min_shot_s, max_shot_s),
            "medium" => {
                (min_shot_s + (max_shot_s - min_shot_s) * 0.55).clamp(min_shot_s, max_shot_s)
            }
            _ => (min_shot_s + (max_shot_s - min_shot_s) * 0.80).clamp(min_shot_s, max_shot_s),
        };

        while cursor < sec_end - 0.2 {
            let remaining = sec_end - cursor;
            let next_end = if remaining <= max_shot_s {
                sec_end
            } else {
                // Avoid leaving a tiny stub (< min_shot_s) at the end of the section.
                let ideal = if remaining < min_shot_s * 2.0 {
                    cursor + remaining / 2.0
                } else {
                    cursor + target_s
                };
                let max_cut = (cursor + max_shot_s).min(sec_end - (min_shot_s * 0.6).min(2.0));
                let min_cut = (cursor + min_shot_s).min(max_cut);

                // Prefer a downbeat inside [min_cut, max_cut], else a beat, else ideal.
                best_grid_point(downbeats_s, min_cut, max_cut, ideal)
                    .or_else(|| best_grid_point(beats_s, min_cut, max_cut, ideal))
                    .unwrap_or_else(|| ideal.clamp(min_cut, max_cut))
            };

            let dur = (next_end - cursor).max(0.25);
            let lo = (cursor.floor() as usize).min(energy_per_sec.len().saturating_sub(1));
            let hi = (next_end.ceil() as usize).clamp(lo + 1, energy_per_sec.len());
            let avg = mean_slice(&energy_per_sec[lo..hi]);
            let gen_dur = (dur.ceil() as u32).clamp(1, 15);
            let kfs = pick_shot_keyframes(cursor, dur, beats_s, downbeats_s);

            shots.push(SuggestedShot {
                index: shots.len(),
                start_s: round3(cursor),
                end_s: round3(next_end),
                duration_s: round3(dur),
                recommended_gen_duration_s: gen_dur,
                section_index: sec.index,
                section_label: sec.label.clone(),
                energy_tier: energy_tier(avg).into(),
                avg_energy: round3(avg),
                recommended_keyframe_timestamps_s: kfs,
            });
            cursor = next_end;
        }
    }
    shots
}

/// Select up to 4 interior beat/downbeat timestamps strictly inside `(0.4, dur - 0.4)`
/// and at least 0.5s apart (guaranteed distinct on Video 1.5's 1/3s grid).
fn pick_shot_keyframes(
    shot_start: f64,
    shot_dur: f64,
    beats_s: &[f64],
    downbeats_s: &[f64],
) -> Vec<f64> {
    if shot_dur < 1.5 {
        return Vec::new();
    }
    let margin = 0.45f64;
    let hi_lim = shot_dur - margin;
    if hi_lim <= margin {
        return Vec::new();
    }

    let collect_local = |grid: &[f64]| -> Vec<f64> {
        grid.iter()
            .filter_map(|&t| {
                let rel = t - shot_start;
                (rel >= margin && rel <= hi_lim).then_some(rel)
            })
            .collect()
    };

    let mut candidates = collect_local(downbeats_s);
    if candidates.is_empty() {
        candidates = collect_local(beats_s);
    }
    if candidates.is_empty() {
        return Vec::new();
    }

    // Evenly subsample up to 4 anchors, enforcing >= 0.5s spacing (and distinct 1/3s slots).
    let mut picked: Vec<f64> = Vec::new();
    let max_k = crate::models::MAX_VIDEO_KEYFRAMES as usize;
    if candidates.len() <= max_k {
        for t in candidates {
            if can_push_kf(&picked, t) {
                picked.push(round3(t));
            }
        }
    } else {
        for slot in 0..max_k {
            let idx = (slot * (candidates.len() - 1)) / (max_k - 1);
            let t = candidates[idx];
            if can_push_kf(&picked, t) {
                picked.push(round3(t));
            }
        }
    }
    picked
}

fn can_push_kf(existing: &[f64], t: f64) -> bool {
    let slot = (t * 3.0).round() as i64;
    existing
        .iter()
        .all(|&prev| (t - prev).abs() >= 0.5 && ((prev * 3.0).round() as i64) != slot)
}

fn best_grid_point(grid: &[f64], lo: f64, hi: f64, target: f64) -> Option<f64> {
    grid.iter()
        .copied()
        .filter(|&t| t >= lo && t <= hi)
        .min_by(|a, b| (a - target).abs().total_cmp(&(b - target).abs()))
}

fn snap_to_nearest(target: f64, grid: &[f64], max_dist: f64) -> f64 {
    grid.iter()
        .copied()
        .min_by(|a, b| (a - target).abs().total_cmp(&(b - target).abs()))
        .filter(|&t| (t - target).abs() <= max_dist)
        .unwrap_or(target)
}

fn energy_tier(avg: f64) -> &'static str {
    if avg >= 0.68 {
        "high"
    } else if avg >= 0.36 {
        "medium"
    } else {
        "low"
    }
}

fn mean_slice(s: &[f64]) -> f64 {
    if s.is_empty() {
        return 0.0;
    }
    s.iter().sum::<f64>() / s.len() as f64
}

fn max_slice(s: &[f64]) -> f64 {
    s.iter().copied().fold(0.0f64, f64::max)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Synthesize a crisp percussive click track at `bpm` with section energy envelope.
    fn synth_track(bpm: f64, duration_s: f64, section_gains: &[(f64, f64, f32)]) -> Vec<f32> {
        let sr = ANALYSIS_SAMPLE_RATE as usize;
        let total = (duration_s * sr as f64).round() as usize;
        let mut buf = vec![0.0f32; total];
        let beat_s = 60.0 / bpm;

        let mut beat_idx = 0usize;
        loop {
            let t = beat_idx as f64 * beat_s;
            if t >= duration_s {
                break;
            }
            let gain = section_gains
                .iter()
                .find(|(a, b, _)| t >= *a && t < *b)
                .map(|(_, _, g)| *g)
                .unwrap_or(0.5);
            let is_downbeat = beat_idx % 4 == 0;
            let start = (t * sr as f64).round() as usize;
            let hit_len = (0.08 * sr as f64) as usize;
            for i in 0..hit_len {
                if start + i >= total {
                    break;
                }
                let dt = i as f32 / sr as f32;
                let env = (-dt * 40.0).exp();
                // Downbeats get a strong 90 Hz kick + high click; other beats get a mid snare tick.
                let sig = if is_downbeat {
                    1.3 * (2.0 * PI * 90.0 * dt).sin() + 0.5 * (2.0 * PI * 1400.0 * dt).sin()
                } else {
                    0.7 * (2.0 * PI * 800.0 * dt).sin()
                };
                buf[start + i] += gain * env * sig;
            }
            beat_idx += 1;
        }
        buf
    }

    #[test]
    fn detects_120_bpm_and_valid_keyframes() {
        let pcm = synth_track(
            120.0,
            40.0,
            &[(0.0, 12.0, 0.25), (12.0, 28.0, 0.95), (28.0, 40.0, 0.30)],
        );
        let opts = AudioAnalysisOptions {
            min_shot_s: 4.0,
            max_shot_s: 10.0,
            include_beats: true,
        };
        let res = analyze_pcm(&pcm, ANALYSIS_SAMPLE_RATE, &opts).unwrap();
        assert!(
            (res.bpm - 120.0).abs() <= 2.5,
            "expected ~120 BPM, got {}",
            res.bpm
        );
        assert!(
            res.bpm_confidence > 0.3,
            "confidence={}",
            res.bpm_confidence
        );
        assert!(res.beats_s.as_ref().unwrap().len() >= 70);
        assert!(res.downbeats_s.len() >= 16);
        assert_eq!(res.energy_per_sec.len(), 40);
        assert!(res.sections.len() >= 2);
        assert!(!res.suggested_shots.is_empty());

        // Every suggested shot must fit within 1..=15s and produce valid Video 1.5 keyframes!
        for shot in &res.suggested_shots {
            assert!((1..=15).contains(&shot.recommended_gen_duration_s));
            assert!(
                crate::models::validate_video(&crate::models::VideoValidation {
                    model: crate::models::ModelId::Video15,
                    has_image: true,
                    has_last_frame: false,
                    keyframe_timestamps: &shot.recommended_keyframe_timestamps_s,
                    reference_count: 0,
                    reference_video_count: 0,
                    audio_count: 0,
                    has_voice_id_audio: false,
                    has_media_audio: false,
                    aspect_ratio: Some("16:9"),
                    resolution: Some("720p"),
                    duration: Some(shot.recommended_gen_duration_s),
                })
                .is_ok(),
                "invalid keyframes for shot {}: {:?} (dur={})",
                shot.index,
                shot.recommended_keyframe_timestamps_s,
                shot.recommended_gen_duration_s
            );
        }
    }

    #[test]
    fn detects_96_bpm_ballad_without_double_time_confusion() {
        let pcm = synth_track(96.0, 32.0, &[(0.0, 32.0, 0.8)]);
        let res =
            analyze_pcm(&pcm, ANALYSIS_SAMPLE_RATE, &AudioAnalysisOptions::default()).unwrap();
        assert!(
            (res.bpm - 96.0).abs() <= 2.5,
            "expected ~96 BPM, got {}",
            res.bpm
        );
        assert!(res.beats_s.is_none());
    }
}
