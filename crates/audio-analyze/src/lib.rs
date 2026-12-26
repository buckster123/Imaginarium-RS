//! Imaginarium Audio Forge — MIR Perception & Sub-50ms Patch Audition (Phase 2).
//!
//! Pure-Rust, commercially clean (MIT / Apache-2.0) acoustic perception engine:
//! - ITU-R BS.1770-4 loudness (Integrated / Short-Term / Momentary / LRA) & 4x True Peak (`ebur128-stream`)
//! - 7-band STFT spectrum, spectral centroid & half-wave spectral-flux onsets (`realfft`)
//! - Stem-vs-stem simultaneous frequency-masking clash detector & mix engineer diagnostics
//! - Compact log-frequency spectrogram PNG renderer (`png`)
//! - Sub-50ms headless single-track `audition_track_patch` loop

pub mod audition;
pub mod compare;
pub mod diagnostics;
pub mod loudness;
pub mod spectral;
pub mod spectrogram;
pub mod telemetry_track;
pub mod types;

use std::collections::BTreeMap;
use std::io::Cursor;
use std::path::Path;

use anyhow::Context;
use audio_core::{
    render_project_with_buffers, AudioProject, RenderBuffers, RenderOptions, RenderOutput,
};

pub use audition::audition_track_patch;
pub use compare::{
    compare_master_analyses, CalibrationMetadata, RecommendedCalibration,
    ReferenceComparisonReport, TransferDeltas,
};
pub use diagnostics::run_diagnostics;
pub use loudness::measure_loudness_and_stereo;
pub use spectral::{
    analyze_spectrum, bin_onsets_per_bar, compute_tuning_error_cents, SpectralAnalysis,
};
pub use spectrogram::{render_spectrogram_png, DEFAULT_SPEC_HEIGHT, DEFAULT_SPEC_WIDTH};
pub use telemetry_track::{
    extract_telemetry_from_buffers, extract_telemetry_from_wav, render_project_telemetry_track,
};
pub use types::*;

/// Analyze raw stereo `f32` PCM buffers into `MasterAnalysis` + reusable `SpectralAnalysis`.
pub fn analyze_stereo_buffer(
    left: &[f32],
    right: &[f32],
    sample_rate: u32,
) -> anyhow::Result<(MasterAnalysis, SpectralAnalysis)> {
    let ls = measure_loudness_and_stereo(left, right, sample_rate)?;
    let spec = analyze_spectrum(left, right, sample_rate);
    let dominant_band = spec.bands_db.dominant_band().to_string();

    let master = MasterAnalysis {
        integrated_lufs: ls.integrated_lufs,
        short_term_max_lufs: ls.short_term_max_lufs,
        momentary_max_lufs: ls.momentary_max_lufs,
        loudness_range_lu: ls.loudness_range_lu,
        true_peak_dbtp: ls.true_peak_dbtp,
        peak_dbfs: ls.peak_dbfs,
        rms_dbfs: ls.rms_dbfs,
        crest_factor_db: ls.crest_factor_db,
        clipping_samples: ls.clipping_samples,
        dc_offset: ls.dc_offset,
        stereo_correlation: ls.stereo_correlation,
        low_end_correlation: ls.low_end_correlation,
        stereo_width: ls.stereo_width,
        bands_db: spec.bands_db,
        bands_7_norm: spec.bands_7_norm,
        spectral_centroid_hz: spec.spectral_centroid_hz,
        onset_count: spec.onset_times_s.len(),
        dominant_band,
        detected_pitch_hz: spec.detected_pitch_hz,
        tuning_error_cents: None,
        harmonicity: spec.harmonicity,
        spectral_flatness: spec.spectral_flatness,
    };
    Ok((master, spec))
}

/// Analyze stereo `RenderBuffers` (master + optional per-track stems) into a full
/// `RenderAnalysisReport` and optional deterministic spectrogram PNG bytes.
pub fn analyze_render_buffers(
    project: &AudioProject,
    opts: &RenderOptions,
    buffers: &RenderBuffers,
    include_spectrogram: bool,
) -> anyhow::Result<(RenderAnalysisReport, Option<Vec<u8>>)> {
    let sr = buffers.sample_rate;
    let duration_sec = buffers.master_l.len() as f64 / f64::from(sr.max(1));
    let bpm = project.bpm_at(opts.start_beat);
    let beats_per_bar = project.time_sig.0;

    let (master, master_spec) = analyze_stereo_buffer(&buffers.master_l, &buffers.master_r, sr)?;

    let mut stems = Vec::with_capacity(buffers.stems_pcm.len());
    let mut stem_spectra: BTreeMap<String, SpectralAnalysis> = BTreeMap::new();

    for (tid, (sl, sr_buf)) in &buffers.stems_pcm {
        let (st_master, st_spec) = analyze_stereo_buffer(sl, sr_buf, sr)?;
        let onsets_per_bar =
            bin_onsets_per_bar(&st_spec.onset_times_s, bpm, beats_per_bar, duration_sec);
        stems.push(StemAnalysis {
            track_id: tid.clone(),
            integrated_lufs: st_master.integrated_lufs,
            true_peak_dbtp: st_master.true_peak_dbtp,
            rms_dbfs: st_master.rms_dbfs,
            dominant_band: st_master.dominant_band,
            bands_db: st_master.bands_db,
            stereo_correlation: st_master.stereo_correlation,
            low_end_correlation: st_master.low_end_correlation,
            spectral_centroid_hz: st_master.spectral_centroid_hz,
            onset_count: st_master.onset_count,
            onsets_per_bar,
            active_ratio: st_spec.active_ratio,
            detected_pitch_hz: st_spec.detected_pitch_hz,
            harmonicity: st_spec.harmonicity,
            spectral_flatness: st_spec.spectral_flatness,
        });
        stem_spectra.insert(tid.clone(), st_spec);
    }

    let diagnostics = run_diagnostics(&master, &stems, &stem_spectra, bpm);
    let spec_png = if include_spectrogram {
        Some(render_spectrogram_png(
            &master_spec,
            DEFAULT_SPEC_WIDTH,
            DEFAULT_SPEC_HEIGHT,
        )?)
    } else {
        None
    };

    let report = RenderAnalysisReport {
        project_id: Some(project.id.clone()),
        render_ref: None,
        spectrogram_ref: None,
        duration_sec,
        sample_rate: sr,
        master,
        stems,
        diagnostics,
    };
    Ok((report, spec_png))
}

/// Convenience one-pass render + MIR perception + `telemetry.master_bands_7` population.
pub fn render_and_analyze_project(
    project: &AudioProject,
    opts: &RenderOptions,
    project_dir: &Path,
    include_stems_analysis: bool,
    include_spectrogram: bool,
) -> anyhow::Result<(RenderOutput, RenderAnalysisReport, Option<Vec<u8>>)> {
    let (mut render_out, buffers) =
        render_project_with_buffers(project, opts, project_dir, include_stems_analysis)?;
    let (report, spec_png) = analyze_render_buffers(project, opts, &buffers, include_spectrogram)?;
    // Wire live 7-band spectrum directly into Mk1->Mk2 LiveTelemetryFrame!
    render_out.telemetry.master_bands_7 = report.master.bands_7_norm;
    Ok((render_out, report, spec_png))
}

/// Analyze any standalone WAV file or WAV byte buffer (e.g. a `library:{job_id}` asset
/// from Audio Forge, Suno, MiniMax-Music3, or ACE Music Flash).
pub fn analyze_wav_bytes(
    wav_bytes: &[u8],
    include_spectrogram: bool,
) -> anyhow::Result<(RenderAnalysisReport, Option<Vec<u8>>)> {
    let (left, right, sr) = decode_wav_stereo(wav_bytes)?;
    let duration_sec = left.len() as f64 / f64::from(sr.max(1));
    let (master, spec) = analyze_stereo_buffer(&left, &right, sr)?;
    let diagnostics = run_diagnostics(&master, &[], &BTreeMap::new(), 120.0);
    let spec_png = if include_spectrogram {
        Some(render_spectrogram_png(
            &spec,
            DEFAULT_SPEC_WIDTH,
            DEFAULT_SPEC_HEIGHT,
        )?)
    } else {
        None
    };
    let report = RenderAnalysisReport {
        project_id: None,
        render_ref: None,
        spectrogram_ref: None,
        duration_sec,
        sample_rate: sr,
        master,
        stems: Vec::new(),
        diagnostics,
    };
    Ok((report, spec_png))
}

/// Decode 16/24/32-bit int or 32-bit float mono/stereo WAV bytes into planar stereo `f32`.
pub fn decode_wav_stereo(wav_bytes: &[u8]) -> anyhow::Result<(Vec<f32>, Vec<f32>, u32)> {
    let cursor = Cursor::new(wav_bytes);
    let mut reader = hound::WavReader::new(cursor).context("open WAV stream for analysis")?;
    let spec = reader.spec();
    let ch = spec.channels.max(1) as usize;

    let samples: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => reader
            .samples::<f32>()
            .map(|s| match s {
                Ok(v) if v.is_finite() => v,
                _ => 0.0,
            })
            .collect(),
        hound::SampleFormat::Int => {
            if !(8..=32).contains(&spec.bits_per_sample) {
                anyhow::bail!(
                    "unsupported PCM integer WAV bits_per_sample: {} (expected 8..=32)",
                    spec.bits_per_sample
                );
            }
            let shift = u32::from(spec.bits_per_sample.saturating_sub(1).clamp(1, 31));
            let max_val = ((1i64 << shift) - 1) as f32;
            reader
                .samples::<i32>()
                .map(|s| s.unwrap_or(0) as f32 / max_val)
                .collect()
        }
    };

    let frames = samples.len() / ch;
    let mut left = Vec::with_capacity(frames);
    let mut right = Vec::with_capacity(frames);
    for f in 0..frames {
        let base = f * ch;
        let l = samples[base];
        let r = if ch >= 2 { samples[base + 1] } else { l };
        left.push(l);
        right.push(r);
    }
    Ok((left, right, spec.sample_rate))
}

#[cfg(test)]
mod tests {
    use super::*;
    use audio_core::{
        Actor, Adsr, AudioCommand, AudioForgeStore, BasicSynthWaveform, NoteEvent, Pattern,
        SoundSource,
    };

    #[test]
    fn pure_sine_lufs_true_peak_and_7band_calibration() {
        // 1 kHz stereo sine at -12 dBFS (~0.2512 peak) for 2 seconds @ 48 kHz
        let sr = 48_000u32;
        let n = sr as usize * 2;
        let amp = 10.0f32.powf(-12.0 / 20.0);
        let mut l = Vec::with_capacity(n);
        let mut r = Vec::with_capacity(n);
        for i in 0..n {
            let t = i as f32 / sr as f32;
            let s = (2.0 * std::f32::consts::PI * 1000.0 * t).sin() * amp;
            l.push(s);
            r.push(s);
        }
        let (master, spec) = analyze_stereo_buffer(&l, &r, sr).unwrap();
        // 1 kHz stereo sine at -12 dBFS has True Peak ~ -12 dBTP, RMS ~ -15 dBFS,
        // Integrated LUFS ~ -12 LUFS (stereo sum +3 dB over mono -15 dBFS)
        assert!(
            (master.true_peak_dbtp - (-12.0)).abs() < 0.5,
            "true_peak_dbtp={}",
            master.true_peak_dbtp
        );
        assert!(
            (master.integrated_lufs - (-12.0)).abs() < 1.5,
            "integrated_lufs={}",
            master.integrated_lufs
        );
        assert_eq!(master.dominant_band, "mid_500_2k");
        assert!(master.stereo_correlation > 0.99);
        assert!(master.stereo_width < 0.01);
        assert!((master.spectral_centroid_hz - 1000.0).abs() < 40.0);

        // Spectrogram PNG header check
        let png = render_spectrogram_png(&spec, 256, 128).unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        assert!(png.len() > 500);
    }

    #[test]
    fn phase2_exit_gate_spots_planted_kick_bass_clash_and_hot_clip_then_verifies_fix() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("audio-analyze-gate-{stamp}"));
        let store = AudioForgeStore::open(&dir).unwrap();
        let proj = store
            .create_project("Clash Gate Test", 128.0, Some("C minor".into()), Some(42))
            .unwrap();
        let proj_dir = store.project_dir(&proj.id).unwrap();

        // Plant a deliberate kick + loud sub/saw bass hitting simultaneously on beats 0,1,2,3
        // in the exact same low-end register, PLUS hot master gain (+9 dB) to trip True Peak!
        store
            .apply_commands(
                &proj.id,
                Actor::Agent,
                vec![
                    AudioCommand::CreateTrack {
                        track_id: "kick".into(),
                        name: "Kick".into(),
                        source: SoundSource::BasicSynth {
                            waveform: BasicSynthWaveform::KickDrum,
                            adsr: Adsr::default(),
                            cutoff: 0.9,
                            params: Default::default(),
                        },
                        bus_id: None,
                    },
                    AudioCommand::CreateTrack {
                        track_id: "sub_bass".into(),
                        name: "Clashing Bass".into(),
                        source: SoundSource::BasicSynth {
                            waveform: BasicSynthWaveform::WarmSaw,
                            adsr: Adsr {
                                attack_s: 0.002,
                                decay_s: 0.22,
                                sustain: 0.85,
                                release_s: 0.08,
                            },
                            cutoff: 0.28, // concentrates energy right in 60–250 Hz!
                            params: Default::default(),
                        },
                        bus_id: None,
                    },
                    AudioCommand::UpsertPattern {
                        pattern: Pattern {
                            id: "p_kick".into(),
                            length_beats: 4.0,
                            steps_per_beat: 4,
                            events: (0..4)
                                .map(|b| NoteEvent {
                                    beat: f64::from(b),
                                    duration_beats: 0.5,
                                    note: 36,
                                    velocity: 0.95,
                                    probability: 1.0,
                                    ratchet: 1,
                                    expression: None,
                                })
                                .collect(),
                            automation: Default::default(),
                        },
                    },
                    AudioCommand::UpsertPattern {
                        pattern: Pattern {
                            id: "p_bass".into(),
                            length_beats: 4.0,
                            steps_per_beat: 4,
                            events: (0..4)
                                .map(|b| NoteEvent {
                                    beat: f64::from(b),
                                    duration_beats: 0.9,
                                    note: 36, // C2 = 65.4 Hz, colliding right with the kick!
                                    velocity: 0.95,
                                    probability: 1.0,
                                    ratchet: 1,
                                    expression: None,
                                })
                                .collect(),
                            automation: Default::default(),
                        },
                    },
                    AudioCommand::PlaceClip {
                        track_id: "kick".into(),
                        pattern_id: "p_kick".into(),
                        start_beat: 0.0,
                        repeats: 2,
                    },
                    AudioCommand::PlaceClip {
                        track_id: "sub_bass".into(),
                        pattern_id: "p_bass".into(),
                        start_beat: 0.0,
                        repeats: 2,
                    },
                    AudioCommand::SetParam {
                        target: "master.gain_db".into(),
                        value: 9.0, // deliberately hot!
                    },
                ],
            )
            .unwrap();

        let loaded = store.load_project(&proj.id).unwrap();
        let opts = RenderOptions {
            start_beat: 0.0,
            end_beat: 8.0,
            render_stems: false,
        };
        let (render_out, report, spec_png) =
            render_and_analyze_project(&loaded, &opts, &proj_dir, true, true).unwrap();

        assert!(spec_png.is_some());
        assert!(render_out.telemetry.master_bands_7.iter().any(|&v| v > 0.2));
        assert!(
            report
                .diagnostics
                .iter()
                .any(|d| d.code == "frequency_masking"
                    && d.tracks.contains(&"kick".to_string())
                    && d.tracks.contains(&"sub_bass".to_string())),
            "expected kick/sub_bass frequency_masking diagnostic, got: {:?}",
            report.diagnostics
        );
        assert!(
            report
                .diagnostics
                .iter()
                .any(|d| d.code == "clipping_or_true_peak_hot"),
            "expected hot true-peak diagnostic, got: {:?}",
            report.diagnostics
        );

        // Now fix both issues: lower master gain to -3 dB and shift bass off-beat + octave up!
        store
            .apply_commands(
                &proj.id,
                Actor::Agent,
                vec![
                    AudioCommand::SetParam {
                        target: "master.gain_db".into(),
                        value: -3.0,
                    },
                    AudioCommand::SetParam {
                        target: "track.sub_bass.gain_db".into(),
                        value: -6.0,
                    },
                    AudioCommand::UpsertPattern {
                        pattern: Pattern {
                            id: "p_bass".into(),
                            length_beats: 4.0,
                            steps_per_beat: 4,
                            events: (0..4)
                                .map(|b| NoteEvent {
                                    beat: f64::from(b) + 0.5, // off-beat syncopation!
                                    duration_beats: 0.35,
                                    note: 55, // G3 — clear of kick sub!
                                    velocity: 0.75,
                                    probability: 1.0,
                                    ratchet: 1,
                                    expression: None,
                                })
                                .collect(),
                            automation: Default::default(),
                        },
                    },
                ],
            )
            .unwrap();

        let fixed = store.load_project(&proj.id).unwrap();
        let (_, fixed_report, _) =
            render_and_analyze_project(&fixed, &opts, &proj_dir, true, false).unwrap();
        assert!(
            !fixed_report
                .diagnostics
                .iter()
                .any(|d| d.code == "clipping_or_true_peak_hot"),
            "hot true-peak should be cleared after fix: {:?}",
            fixed_report.diagnostics
        );
        assert!(
            !fixed_report
                .diagnostics
                .iter()
                .any(|d| d.code == "frequency_masking"),
            "kick/bass frequency_masking should be cleared after syncopation + octave shift: {:?}",
            fixed_report.diagnostics
        );

        // Sub-50ms single-track audition check!
        let aud = audition_track_patch(
            &fixed,
            "sub_bass",
            &AuditionRequest {
                phrase: AuditionPhrase::BassRiffC2,
                param_overrides: [("cutoff".to_string(), 0.85)].into_iter().collect(),
                seed: Some(42),
                include_wav: true,
                include_spectrogram: false,
            },
            &proj_dir,
        )
        .unwrap();
        assert!(aud.wav_bytes.is_some());
        assert!(aud.analysis.rms_dbfs > -40.0);
        assert!(aud.probes.contains_key("voice_env"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn analyze_wav_bytes_detects_inverted_low_end_stereo_spread() {
        let sr = 48_000u32;
        let n = sr as usize; // 1 second
        let mut l = Vec::with_capacity(n);
        let mut r = Vec::with_capacity(n);
        for i in 0..n {
            let t = i as f32 / sr as f32;
            let s = (2.0 * std::f32::consts::PI * 55.0 * t).sin() * 0.4;
            l.push(s);
            r.push(-s); // inverted stereo sub-bass!
        }
        let wav = audio_core::encode_wav_24bit(&l, &r, sr).unwrap();
        let (rep, png) = analyze_wav_bytes(&wav, true).unwrap();
        assert!(png.is_some());
        assert!(rep.master.low_end_correlation < -0.9);
        assert!(rep.master.stereo_correlation < -0.9);
        assert!(
            rep.diagnostics
                .iter()
                .any(|d| d.code == "phase_cancellation"),
            "expected phase_cancellation diagnostic: {:?}",
            rep.diagnostics
        );
    }
}
