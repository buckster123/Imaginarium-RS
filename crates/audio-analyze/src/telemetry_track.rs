//! Universal Mk1 -> Mk2 Audio Telemetry Track Extractor.
//!
//! Produces a frame-exact `Vec<LiveTelemetryFrame>` (at 24/30/60 fps) with:
//! - Normalized 7-band perceptual energy (`master_bands_7`) from `realfft` STFT
//! - Per-frame stereo peak dBFS (`master_peak_db`)
//! - Per-stem RMS envelopes (`track_envelopes`) when stems are present
//! - Non-causal `LookaheadCue` (`beats_to_next_section`, `next_section_energy_delta`,
//!   and `upcoming_onsets_ms` within `[0, 250 ms]`) powering Mk2 Chrono-Visuals!
//!
//! Works identically for BOTH pure-Rust Audio Forge projects AND any standalone
//! WAV audio file in the Imaginarium Library (Suno, MiniMax-Music3, ACE Music, etc.).

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::Result;
use audio_core::{
    render_project_with_buffers, AudioProject, LiveTelemetryFrame, LookaheadCue, RenderOptions,
    RenderOutput,
};

use crate::spectral::{analyze_spectrum, HOP_SIZE};

fn lin_to_db(x: f32) -> f32 {
    if x <= 1e-6 {
        -96.0
    } else {
        (20.0 * x.log10()).clamp(-96.0, 0.0)
    }
}

fn db_to_norm(db: f32) -> f32 {
    // Map [-68 dBFS .. -6 dBFS] cleanly onto [0.0 .. 1.0] for vivid visual dynamic range
    ((db + 68.0) / 62.0).clamp(0.0, 1.0)
}

/// Stereo PCM stem map keyed by `track_id`.
pub type StemPcmMap = BTreeMap<String, (Vec<f32>, Vec<f32>)>;

/// Extract frame-exact `Vec<LiveTelemetryFrame>` at `fps` from stereo PCM buffers
/// (+ optional per-track stem PCM buffers and synth probes).
#[allow(clippy::too_many_arguments)]
pub fn extract_telemetry_from_buffers(
    project_id: impl Into<String>,
    bpm: f64,
    start_beat: f64,
    left: &[f32],
    right: &[f32],
    sample_rate: u32,
    stems_pcm: Option<&StemPcmMap>,
    synth_probes: Option<&BTreeMap<String, Vec<f32>>>,
    fps: u32,
) -> Vec<LiveTelemetryFrame> {
    let project_id = project_id.into();
    let sr = sample_rate.max(8_000);
    let fps = fps.clamp(12, 120);
    let n_samples = left.len().min(right.len());
    if n_samples == 0 {
        return Vec::new();
    }

    let duration_s = n_samples as f64 / sr as f64;
    let total_vframes = ((duration_s * fps as f64).round() as usize).max(1);
    let bpm = if bpm.is_finite() && bpm >= 30.0 {
        bpm
    } else {
        120.0
    };
    let beats_per_sec = bpm / 60.0;

    let spec = analyze_spectrum(left, right, sr);
    let stft_step_s = HOP_SIZE as f64 / sr as f64;

    // Precompute per-stem p98 normalization peaks so quieter acoustic stems (like marimba)
    // still drive vivid 0..1 visual modulation cleanly.
    let mut stem_norm_peaks: BTreeMap<String, f32> = BTreeMap::new();
    let samples_per_vframe = (sr as f64 / fps as f64).max(1.0);
    if let Some(stems) = stems_pcm {
        for (tid, (sl, sr_b)) in stems {
            let m = sl.len().min(sr_b.len());
            let mut vals = Vec::with_capacity(total_vframes);
            for vf in 0..total_vframes {
                let s0 = ((vf as f64) * samples_per_vframe) as usize;
                let s1 = (((vf + 1) as f64) * samples_per_vframe) as usize;
                let e = s1.min(m);
                if s0 < e {
                    let mut acc = 0.0f64;
                    for i in s0..e {
                        acc += f64::from(sl[i] * sl[i] + sr_b[i] * sr_b[i]) * 0.5;
                    }
                    let r = (acc / (e - s0) as f64).sqrt() as f32;
                    if r > 1e-5 {
                        vals.push(r);
                    }
                }
            }
            let peak = if vals.is_empty() {
                1.0
            } else {
                vals.sort_by(|a, b| a.total_cmp(b));
                let idx = ((vals.len() as f32) * 0.98) as usize;
                vals[idx.min(vals.len() - 1)].max(1e-4)
            };
            stem_norm_peaks.insert(tid.clone(), peak);
        }
    }

    // Precompute per-band adaptive dynamic range (p15..p99 dB) so BOTH quiet ambient tracks
    // AND brick-walled -5 LUFS dubstep masters pump cleanly across the full 0.0..1.0 visual range!
    let mut band_floor_db = [-62.0f32; 7];
    let mut band_ceil_db = [-6.0f32; 7];
    if !spec.frame_bands_db.is_empty() {
        for b in 0..7 {
            let mut vals: Vec<f32> = spec
                .frame_bands_db
                .iter()
                .map(|row| row[b])
                .filter(|v| v.is_finite() && *v > -90.0)
                .collect();
            if vals.len() >= 8 {
                vals.sort_by(|a, b| a.total_cmp(b));
                let p15 = vals[((vals.len() as f32) * 0.15) as usize];
                let p98 = vals[((vals.len() as f32) * 0.98) as usize];
                let span = (p98 - p15).max(8.0);
                band_floor_db[b] = (p98 - span).clamp(-76.0, -14.0);
                band_ceil_db[b] = p98.clamp(band_floor_db[b] + 8.0, -1.0);
            }
        }
    }

    // First pass: per-frame master peaks, 7 bands, per-track envelopes, and broad RMS energy.
    let mut frames = Vec::with_capacity(total_vframes);
    let mut frame_energy = Vec::with_capacity(total_vframes);
    let mut prev_bands = [0.0f32; 7];
    let mut prev_raw_bands = [0.0f32; 7];
    let mut prev_stem_env: BTreeMap<String, f32> = BTreeMap::new();

    for vf in 0..total_vframes {
        let t_s = vf as f64 / fps as f64;
        let beat_pos = start_beat + t_s * beats_per_sec;
        let s0 = ((vf as f64) * samples_per_vframe) as usize;
        let s1 = ((((vf + 1) as f64) * samples_per_vframe) as usize).min(n_samples);

        let mut pk_l = 0.0f32;
        let mut pk_r = 0.0f32;
        let mut rms_acc = 0.0f64;
        if s0 < s1 {
            for i in s0..s1 {
                let l = left[i].abs();
                let r = right[i].abs();
                pk_l = pk_l.max(l);
                pk_r = pk_r.max(r);
                rms_acc += f64::from(l * l + r * r) * 0.5;
            }
        }
        let rms = if s0 < s1 {
            (rms_acc / (s1 - s0) as f64).sqrt() as f32
        } else {
            0.0
        };
        frame_energy.push(rms);

        // Map video frame timestamp -> nearest STFT frame 7-band energy with adaptive dynamic
        // contrast + transient punch so kicks/drops/snares visibly SLAM even on loud masters!
        let stft_idx =
            ((t_s / stft_step_s).round() as usize).min(spec.frame_bands_db.len().saturating_sub(1));
        let mut bands_7 = [0.0f32; 7];
        if let Some(raw_db) = spec.frame_bands_db.get(stft_idx) {
            for b in 0..7 {
                let abs_norm = db_to_norm(raw_db[b]);
                let adap_norm = ((raw_db[b] - band_floor_db[b])
                    / (band_ceil_db[b] - band_floor_db[b]).max(6.0))
                .clamp(0.0, 1.0);
                // Blend adaptive contrast (75%) with absolute level (25%) and shape with punch curve
                let blended = (0.75 * adap_norm + 0.25 * abs_norm).clamp(0.0, 1.0);
                let transient = (blended - prev_raw_bands[b]).max(0.0) * 1.45;
                prev_raw_bands[b] = blended;
                let target = (blended.powf(1.35) + transient).clamp(0.0, 1.0);
                let alpha = if target > prev_bands[b] { 0.84 } else { 0.26 };
                prev_bands[b] = prev_bands[b] + (target - prev_bands[b]) * alpha;
                bands_7[b] = prev_bands[b];
            }
        }

        let mut track_envelopes = BTreeMap::new();
        if let Some(stems) = stems_pcm {
            for (tid, (sl, sr_b)) in stems {
                let m = sl.len().min(sr_b.len());
                let e = s1.min(m);
                let raw_r = if s0 < e {
                    let mut acc = 0.0f64;
                    for i in s0..e {
                        acc += f64::from(sl[i] * sl[i] + sr_b[i] * sr_b[i]) * 0.5;
                    }
                    (acc / (e - s0) as f64).sqrt() as f32
                } else {
                    0.0
                };
                let norm_peak = stem_norm_peaks.get(tid).copied().unwrap_or(1.0);
                let target = (raw_r / norm_peak).clamp(0.0, 1.0);
                let prev = prev_stem_env.get(tid).copied().unwrap_or(0.0);
                let alpha = if target > prev { 0.72 } else { 0.28 };
                let smoothed = prev + (target - prev) * alpha;
                prev_stem_env.insert(tid.clone(), smoothed);
                track_envelopes.insert(tid.clone(), smoothed);
            }
        }

        frames.push(LiveTelemetryFrame {
            project_id: project_id.clone(),
            beat_pos,
            bpm,
            master_peak_db: [lin_to_db(pk_l), lin_to_db(pk_r)],
            master_bands_7: bands_7,
            track_envelopes,
            synth_probes: synth_probes.cloned().unwrap_or_default(),
            lookahead: None,
        });
    }

    // Second pass (non-causal): populate LookaheadCue for Chrono-Visuals!
    // Uses 16-beat (4-bar) phrase boundaries and compares upcoming 2-bar vs current 2-bar energy.
    let phrase_beats = 16.0f64;
    let win_frames = ((2.0 * 4.0 / beats_per_sec) * fps as f64).round().max(4.0) as usize;
    let energy_peak = frame_energy.iter().copied().fold(1e-4f32, f32::max);

    for (vf, frame) in frames.iter_mut().enumerate() {
        let t_s = vf as f64 / fps as f64;
        let rem = phrase_beats - (frame.beat_pos.rem_euclid(phrase_beats));
        let beats_to_next_section = if rem < 1e-4 { phrase_beats } else { rem };

        let cur_end = (vf + win_frames / 2).min(total_vframes);
        let cur_start = vf.saturating_sub(win_frames / 2);
        let cur_e = mean_slice(&frame_energy[cur_start..cur_end]) / energy_peak;

        let next_vf = (vf
            + ((beats_to_next_section / beats_per_sec) * fps as f64).round() as usize)
            .min(total_vframes.saturating_sub(1));
        let next_end = (next_vf + win_frames).min(total_vframes);
        let next_e = mean_slice(&frame_energy[next_vf..next_end]) / energy_peak;
        let energy_delta = (next_e - cur_e).clamp(-1.0, 1.0);

        let mut upcoming_onsets_ms = Vec::new();
        for &ot in &spec.onset_times_s {
            let dt_ms = (ot - t_s) * 1000.0;
            if (0.0..=250.0).contains(&dt_ms) {
                upcoming_onsets_ms.push((dt_ms as f32 * 10.0).round() / 10.0);
                if upcoming_onsets_ms.len() >= 4 {
                    break;
                }
            }
        }

        frame.lookahead = Some(LookaheadCue {
            beats_to_next_section: (beats_to_next_section * 1000.0).round() / 1000.0,
            next_section_energy_delta: (energy_delta * 1000.0).round() / 1000.0,
            upcoming_onsets_ms,
        });
    }

    frames
}

fn mean_slice(s: &[f32]) -> f32 {
    if s.is_empty() {
        0.0
    } else {
        s.iter().sum::<f32>() / s.len() as f32
    }
}

/// Extract frame-exact `Vec<LiveTelemetryFrame>` from any standalone WAV file on disk
/// (Suno, MiniMax-Music3, ACE Music v1 Flash, ACE-Step, or Audio Forge export).
pub fn extract_telemetry_from_wav(
    wav_path: impl AsRef<Path>,
    fps: u32,
    bpm_hint: f64,
) -> Result<Vec<LiveTelemetryFrame>> {
    let bytes = std::fs::read(wav_path.as_ref())?;
    let (left, right, sr) = crate::decode_wav_stereo(&bytes)?;
    let label = wav_path
        .as_ref()
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("audio")
        .to_string();
    Ok(extract_telemetry_from_buffers(
        label, bpm_hint, 0.0, &left, &right, sr, None, None, fps,
    ))
}

/// Deterministically render an Audio Forge project range AND extract its exact per-frame
/// `Vec<LiveTelemetryFrame>` (including per-stem envelopes, 7-band FFT, synth probes, and LookaheadCue).
pub fn render_project_telemetry_track(
    project: &AudioProject,
    start_beat: f64,
    end_beat: f64,
    samples_dir: &Path,
    fps: u32,
) -> Result<(RenderOutput, Vec<LiveTelemetryFrame>)> {
    let opts = RenderOptions {
        start_beat,
        end_beat,
        render_stems: false,
    };
    let (out, bufs) = render_project_with_buffers(project, &opts, samples_dir, true)?;
    let frames = extract_telemetry_from_buffers(
        project.id.clone(),
        project.bpm_at(start_beat),
        start_beat,
        &bufs.master_l,
        &bufs.master_r,
        bufs.sample_rate,
        Some(&bufs.stems_pcm),
        Some(&out.telemetry.synth_probes),
        fps,
    );
    Ok((out, frames))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn telemetry_track_captures_bands_and_lookahead_energy_surge() {
        let sr = 24_000u32;
        // 4 seconds @ 120 BPM = 8 beats: quiet first 2s, loud 60 Hz sub-bass drop in last 2s!
        let n = (sr * 4) as usize;
        let mut left = vec![0.0f32; n];
        let mut right = vec![0.0f32; n];
        for i in 0..n {
            let t = i as f32 / sr as f32;
            let amp = if t < 2.0 { 0.04 } else { 0.80 };
            let s = amp * (2.0 * std::f32::consts::PI * 55.0 * t).sin();
            left[i] = s;
            right[i] = s;
        }
        let frames = extract_telemetry_from_buffers(
            "test_drop",
            120.0,
            0.0,
            &left,
            &right,
            sr,
            None,
            None,
            24,
        );
        assert_eq!(frames.len(), 96); // 4s * 24fps
                                      // Sub-bass band (index 0) must be dramatically higher after the 2s drop than before!
        let pre_sub = frames[20].master_bands_7[0];
        let post_sub = frames[72].master_bands_7[0];
        assert!(
            post_sub > pre_sub + 0.25,
            "expected post-drop sub ({post_sub}) >> pre-drop sub ({pre_sub})"
        );
        assert!(frames[20].lookahead.is_some());
    }
}
