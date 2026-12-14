//! Imaginarium Audio Forge — Sample Forge & Mic Capture (Phase 3).
//!
//! Commercially clean (MIT / Apache-2.0 — zero GPL `aubio`, zero GPL Rubber Band,
//! zero LGPL `pesto` weights) sample laboratory:
//! - Non-destructive `SampleOp` recipe chain (Trim, StripSilence, Normalize, Fade,
//!   Reverse, `signalsmith-stretch` time/pitch/formant warp, `pitch-core` AutoTuneToScale,
//!   autocorrelation seamless loop finder, HighPass/LowPass)
//! - Pure-Rust `realfft` STFT spectral-flux transient slicer with zero-crossing snap
//! - Pure-DSP `pitch-core` (`SWIPE'` / `Praat-AC`) root-note & hum-to-MIDI converter
//! - Internal resampling (`bounce_tracks_to_sample`) for recursive sound design

pub mod bounce;
pub mod loop_finder;
pub mod ops;
pub mod pitch;
pub mod slicer;
pub mod types;

use audio_analyze::measure_loudness_and_stereo;

pub use bounce::bounce_tracks_to_sample;
pub use loop_finder::find_and_bake_seamless_loop;
pub use ops::{apply_sample_recipe, apply_stretch_and_pitch};
pub use pitch::{detect_pitch_contour, estimate_root_pitch, hum_to_midi_pattern};
pub use slicer::{auto_slice_sample, estimate_bpm_from_slices};
pub use types::*;

/// Inspect any 48 kHz `SampleBuffer` for peak/RMS/LUFS, fundamental pitch + root MIDI,
/// hummed note summary, transient slices, estimated BPM, and optional loop points.
pub fn inspect_sample(
    sample_id: &str,
    buf: &SampleBuffer,
    loop_points: Option<(usize, usize)>,
) -> anyhow::Result<SampleInspectReport> {
    let ls = measure_loudness_and_stereo(&buf.left, &buf.right, buf.sample_rate)?;
    let slices = auto_slice_sample(buf, 0.5, 60.0, Some(1));
    let estimated_bpm = estimate_bpm_from_slices(&slices, buf.sample_rate, buf.len_frames());

    let contour = detect_pitch_contour(buf);
    let pitch_est = estimate_root_pitch(&contour);
    let detected_pitch_hz = pitch_est.map(|(hz, _)| hz);
    let recommended_root_midi = pitch_est.map(|(_, m)| m).unwrap_or(60);

    // Quick melody summary (compact deduped note list for agent notification)
    let hum = hum_to_midi_pattern(buf, "inspect_tmp", &HumToMidiOptions::default());
    let mut detected_notes: Vec<String> = Vec::new();
    for name in hum.note_names {
        if detected_notes.last() != Some(&name) {
            detected_notes.push(name);
        }
        if detected_notes.len() >= 16 {
            break;
        }
    }

    Ok(SampleInspectReport {
        sample_id: sample_id.to_string(),
        duration_s: (buf.duration_s() * 1000.0).round() / 1000.0,
        sample_rate: buf.sample_rate,
        frames: buf.len_frames(),
        peak_dbfs: ls.peak_dbfs,
        rms_dbfs: ls.rms_dbfs,
        integrated_lufs: ls.integrated_lufs,
        detected_pitch_hz,
        recommended_root_midi,
        detected_notes,
        estimated_bpm,
        transient_count: slices.len(),
        suggested_slices: slices,
        loop_points,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use audio_core::{
        Actor, Adsr, AudioCommand, AudioForgeStore, BasicSynthWaveform, NoteEvent, Pattern,
        SampleAsset, SamplerMode, SoundSource, CANONICAL_SAMPLE_RATE,
    };

    /// Synthesize a realistic 3-note hummed vocal melody (F#3 -> A3 -> B3) with leading/trailing
    /// silence and soft room noise to exercise the full Phase 3 Exit Gate!
    fn synth_hum_take() -> SampleBuffer {
        let sr = CANONICAL_SAMPLE_RATE as usize;
        let total = (sr as f64 * 2.1) as usize;
        let mut l = vec![0.0f32; total];
        let mut r = vec![0.0f32; total];

        // Leading 250ms silence, then 3 pitched notes (F#3=185.0 Hz, A3=220.0 Hz, B3=246.94 Hz)
        let notes = [
            (0.25f64, 0.72f64, 185.0f64),  // F#3 (MIDI 54)
            (0.75f64, 1.22f64, 220.0f64),  // A3  (MIDI 57)
            (1.25f64, 1.72f64, 246.94f64), // B3  (MIDI 59)
        ];
        for i in 0..total {
            let t = i as f64 / sr as f64;
            let mut val = 0.0f64;
            for &(s, e, hz) in &notes {
                if t >= s && t < e {
                    let local = t - s;
                    let dur = e - s;
                    let env = (local / 0.025).min(1.0) * ((dur - local) / 0.03).clamp(0.0, 1.0);
                    let ph = 2.0 * std::f64::consts::PI * hz * local;
                    // Fundamental + 2nd & 3rd harmonics like a real human hum
                    val +=
                        env * (0.65 * ph.sin() + 0.25 * (2.0 * ph).sin() + 0.10 * (3.0 * ph).sin());
                }
            }
            l[i] = (val * 0.55) as f32;
            r[i] = (val * 0.55) as f32;
        }
        SampleBuffer::new_48k(l, r)
    }

    /// Synthesize a crisp 4-hit percussive drum break at 120 BPM (2.0 seconds = 4 beats).
    fn synth_drum_break_120bpm() -> SampleBuffer {
        let sr = CANONICAL_SAMPLE_RATE as usize;
        let total = sr * 2; // 4 beats at 120 BPM
        let mut l = vec![0.0f32; total];
        let mut r = vec![0.0f32; total];
        let mut seed: u64 = 0x1234_5678_9abc_def0;
        let mut next_noise = || -> f32 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            (((seed >> 33) as f32) / (u32::MAX as f32 * 0.5)) - 1.0
        };

        for beat in 0..4usize {
            let start = beat * (sr / 2);
            let is_kick = beat % 2 == 0;
            for k in 0..(sr / 5) {
                if start + k >= total {
                    break;
                }
                let t = k as f32 / sr as f32;
                let s = if is_kick {
                    let env = (-t * 22.0).exp();
                    let freq = 52.0 + 140.0 * (-t * 45.0).exp();
                    (2.0 * std::f32::consts::PI * freq * t).sin() * env * 0.85
                } else {
                    let env = (-t * 32.0).exp();
                    next_noise() * env * 0.72
                };
                l[start + k] += s;
                r[start + k] += s;
            }
        }
        SampleBuffer::new_48k(l, r)
    }

    #[test]
    fn phase3_exit_gate_hum_trim_midi_stretch_slice_and_bounce_to_chromatic_sampler() {
        // 1. Raw hum take -> StripSilence + HighPass + Normalize -> Pitch-to-MIDI (F#3 -> A3 -> B3)!
        let raw_hum = synth_hum_take();
        let (trimmed, _) = apply_sample_recipe(
            &raw_hum,
            &[
                SampleOp::StripSilence {
                    threshold_db: -42.0,
                    pad_ms: 10.0,
                },
                SampleOp::HighPass { cutoff_hz: 70.0 },
                SampleOp::Normalize {
                    target_lufs: None,
                    target_peak_db: Some(-1.0),
                },
            ],
        )
        .unwrap();
        assert!(
            trimmed.duration_s() < raw_hum.duration_s() - 0.3,
            "StripSilence should trim leading/trailing dead air: raw={:.2}s trimmed={:.2}s",
            raw_hum.duration_s(),
            trimmed.duration_s()
        );

        let hum_res = hum_to_midi_pattern(
            &trimmed,
            "hum_melody",
            &HumToMidiOptions {
                bpm: 120.0,
                quantize_subdivision: 4,
                min_note_ms: 100.0,
                min_confidence: 0.2,
                preserve_microtiming: false,
                scale_root_midi: None,
                scale_kind: None,
            },
        );
        let midis: Vec<u8> = hum_res.pattern.events.iter().map(|e| e.note).collect();
        assert!(
            midis.contains(&54) && midis.contains(&57) && midis.contains(&59),
            "expected hum-to-MIDI to detect F#3(54), A3(57), B3(59); got {:?} ({:?})",
            midis,
            hum_res.note_names
        );

        // 2. Drum break at 120 BPM -> signalsmith-stretch warp to 128 BPM -> STFT transient slicer!
        let brk = synth_drum_break_120bpm();
        let ratio_120_to_128 = 120.0 / 128.0; // shorter duration = faster tempo
        let (warped, _) = apply_sample_recipe(
            &brk,
            &[SampleOp::StretchAndPitch {
                time_ratio: ratio_120_to_128,
                semitones: 0.0,
                preserve_formants: true,
            }],
        )
        .unwrap();
        assert!(
            (warped.duration_s() - 1.875).abs() < 0.03,
            "expected 128 BPM 4-beat break duration ~1.875s, got {:.3}s",
            warped.duration_s()
        );
        let slices = auto_slice_sample(&warped, 0.5, 100.0, Some(1));
        assert!(
            slices.len() >= 4,
            "expected >= 4 drum slices from 4-beat break, got {}",
            slices.len()
        );

        // 3. Seamless loop builder on sustained harmonic tone
        let (looped, loop_pts) = apply_sample_recipe(
            &trimmed,
            &[SampleOp::BuildSeamlessLoop {
                min_loop_ms: 180.0,
                crossfade_ms: 20.0,
            }],
        )
        .unwrap();
        let (ls, le) = loop_pts.expect("BuildSeamlessLoop must return loop points");
        assert!(le > ls + 1000 && le <= looped.len_frames());

        // 4. Bounce a synth track to a new SampleAsset, then play it chromatically via Sampler!
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("audio-sample-forge-gate-{stamp}"));
        let store = AudioForgeStore::open(&dir).unwrap();
        let proj = store
            .create_project(
                "Sample Forge Bounce Gate",
                128.0,
                Some("F# minor".into()),
                Some(42),
            )
            .unwrap();
        let proj_dir = store.project_dir(&proj.id).unwrap();

        store
            .apply_commands(
                &proj.id,
                Actor::Agent,
                vec![
                    AudioCommand::CreateTrack {
                        track_id: "src_synth".into(),
                        name: "Source Synth".into(),
                        source: SoundSource::BasicSynth {
                            waveform: BasicSynthWaveform::WarmSaw,
                            adsr: Adsr::default(),
                            cutoff: 0.7,
                            params: Default::default(),
                        },
                        bus_id: None,
                    },
                    AudioCommand::UpsertPattern {
                        pattern: Pattern {
                            id: "p_one".into(),
                            length_beats: 4.0,
                            steps_per_beat: 4,
                            events: vec![NoteEvent {
                                beat: 0.0,
                                duration_beats: 2.0,
                                note: 54, // F#3
                                velocity: 0.9,
                                probability: 1.0,
                                ratchet: 1,
                                expression: None,
                            }],
                            automation: Default::default(),
                        },
                    },
                    AudioCommand::PlaceClip {
                        track_id: "src_synth".into(),
                        pattern_id: "p_one".into(),
                        start_beat: 0.0,
                        repeats: 1,
                    },
                ],
            )
            .unwrap();

        let loaded = store.load_project(&proj.id).unwrap();
        let bounced =
            bounce_tracks_to_sample(&loaded, &["src_synth".into()], 0.0, 2.0, &proj_dir).unwrap();
        let insp = inspect_sample("bounced_lead", &bounced, None).unwrap();
        assert!(insp.peak_dbfs > -24.0);
        // Save bounced sample & mount onto a chromatic Sampler track playing hum_melody!
        let rel = "samples/bounced_lead.wav";
        std::fs::write(proj_dir.join(rel), bounced.to_wav_24bit().unwrap()).unwrap();
        store
            .apply_commands(
                &proj.id,
                Actor::Agent,
                vec![
                    AudioCommand::RegisterSample {
                        asset: SampleAsset {
                            id: "bounced_lead".into(),
                            file_path: rel.into(),
                            raw_file_path: Some(rel.into()),
                            library_ref: None,
                            sample_rate: bounced.sample_rate,
                            channels: 2,
                            duration_s: bounced.duration_s(),
                            root_note: insp.recommended_root_midi,
                            detected_pitch_hz: insp.detected_pitch_hz,
                            estimated_bpm: insp.estimated_bpm,
                            loop_start_frame: None,
                            loop_end_frame: None,
                            recipe: Vec::new(),
                            note: Some("bounced from src_synth".into()),
                        },
                    },
                    AudioCommand::CreateTrack {
                        track_id: "chromatic_sampler".into(),
                        name: "Chromatic Bounced Sampler".into(),
                        source: SoundSource::Sampler {
                            sample_id: "bounced_lead".into(),
                            root_note: insp.recommended_root_midi,
                            mode: SamplerMode::OneShot,
                            adsr: Adsr::default(),
                        },
                        bus_id: None,
                    },
                    AudioCommand::UpsertPattern {
                        pattern: hum_res.pattern,
                    },
                    AudioCommand::PlaceClip {
                        track_id: "chromatic_sampler".into(),
                        pattern_id: "hum_melody".into(),
                        start_beat: 0.0,
                        repeats: 1,
                    },
                    AudioCommand::SetMixer {
                        track_id: "src_synth".into(),
                        bus_id: None,
                        gain_db: None,
                        pan: None,
                        mute: Some(true),
                        solo: None,
                    },
                ],
            )
            .unwrap();

        let final_proj = store.load_project(&proj.id).unwrap();
        let out = audio_core::render_project(
            &final_proj,
            &audio_core::RenderOptions {
                start_beat: 0.0,
                end_beat: 8.0,
                render_stems: false,
            },
            &proj_dir,
        )
        .unwrap();
        assert!(out.telemetry.master_peak_db[0] > -24.0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
