//! Sub-50ms headless single-track patch audition runner (`audition_track_patch`).
//!
//! Instantiates one track's `UniversalSynth` in isolation, applies optional
//! temporary parameter overrides, renders a short test phrase (default ~1.0 s),
//! runs full BS.1770 + 7-band FFT MIR perception, captures all synth internal
//! probes, and optionally encodes 24-bit WAV + spectrogram PNG.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Instant;

use audio_core::{
    build_track_synth, derive_event_seed, encode_wav_24bit, AudioProject, ControlValue, BLOCK_SIZE,
    CANONICAL_SAMPLE_RATE,
};
use sha2::{Digest, Sha256};

use crate::analyze_stereo_buffer;
use crate::spectrogram::{render_spectrogram_png, DEFAULT_SPEC_HEIGHT, DEFAULT_SPEC_WIDTH};
use crate::types::{AuditionNote, AuditionOutput, AuditionPhrase, AuditionRequest};

#[derive(Debug, Clone)]
enum AuditionEvent {
    NoteOn {
        sample: usize,
        note: u8,
        velocity: f32,
        seed: u64,
    },
    NoteOff {
        sample: usize,
        note: u8,
    },
}

impl AuditionEvent {
    fn sample(&self) -> usize {
        match self {
            Self::NoteOn { sample, .. } | Self::NoteOff { sample, .. } => *sample,
        }
    }
}

/// Run a blazing-fast headless single-track patch audition (target `< 50 ms`).
pub fn audition_track_patch(
    project: &AudioProject,
    track_id: &str,
    req: &AuditionRequest,
    project_dir: &Path,
) -> anyhow::Result<AuditionOutput> {
    let t0 = Instant::now();
    let track = project.tracks.get(track_id).ok_or_else(|| {
        anyhow::anyhow!("track '{track_id}' not found in project '{}'", project.id)
    })?;

    let mut synth = build_track_synth(project, track, project_dir)?;
    for (param_id, &val) in &req.param_overrides {
        let _ = synth.set_param(param_id, &ControlValue::Float { value: val });
    }

    let sr = CANONICAL_SAMPLE_RATE;
    let (notes, tail_s) = expand_phrase(&req.phrase);
    let max_note_end = notes
        .iter()
        .map(|n| n.onset_s + n.duration_s)
        .fold(0.5f64, f64::max);
    let duration_sec = (max_note_end + tail_s).clamp(0.25, 4.0);
    let total_frames = (duration_sec * f64::from(sr)).round() as usize;

    let base_seed = req.seed.unwrap_or(project.project_seed);
    let mut events = Vec::with_capacity(notes.len() * 2);
    for (i, n) in notes.iter().enumerate() {
        let on_s = (n.onset_s.max(0.0) * f64::from(sr)).round() as usize;
        let off_s = ((n.onset_s + n.duration_s.max(0.02)) * f64::from(sr)).round() as usize;
        let ev_seed = derive_event_seed(base_seed, 0, track_id, i as u64);
        events.push(AuditionEvent::NoteOn {
            sample: on_s,
            note: n.note,
            velocity: n.velocity.clamp(0.0, 1.0),
            seed: ev_seed,
        });
        events.push(AuditionEvent::NoteOff {
            sample: off_s.max(on_s + 1),
            note: n.note,
        });
    }
    events.sort_by_key(|e| e.sample());

    let mut out_l = vec![0.0f32; total_frames];
    let mut out_r = vec![0.0f32; total_frames];
    let mut blk_l = [0.0f32; BLOCK_SIZE];
    let mut blk_r = [0.0f32; BLOCK_SIZE];
    let mut pos = 0usize;
    let mut ev_idx = 0usize;

    // Track peak probe readings across blocks so percussive hits don't read 0 at tail end
    let manifest = synth.manifest();
    let mut peak_probes: BTreeMap<String, Vec<f32>> = BTreeMap::new();

    while pos < total_frames {
        let block_len = BLOCK_SIZE.min(total_frames - pos);
        let block_end = pos + block_len;
        blk_l[..block_len].fill(0.0);
        blk_r[..block_len].fill(0.0);

        let mut sub_start = 0usize;
        while ev_idx < events.len() && events[ev_idx].sample() < block_end {
            let ev_offset = events[ev_idx].sample().saturating_sub(pos).min(block_len);
            if ev_offset > sub_start {
                synth.process_block(
                    sr,
                    &mut blk_l[sub_start..ev_offset],
                    &mut blk_r[sub_start..ev_offset],
                );
                sub_start = ev_offset;
            }
            match &events[ev_idx] {
                AuditionEvent::NoteOn {
                    note,
                    velocity,
                    seed,
                    ..
                } => synth.note_on(*note, *velocity, *seed),
                AuditionEvent::NoteOff { note, .. } => synth.note_off(*note),
            }
            ev_idx += 1;
        }
        if sub_start < block_len {
            synth.process_block(
                sr,
                &mut blk_l[sub_start..block_len],
                &mut blk_r[sub_start..block_len],
            );
        }

        for k in 0..block_len {
            out_l[pos + k] = if blk_l[k].is_finite() { blk_l[k] } else { 0.0 };
            out_r[pos + k] = if blk_r[k].is_finite() { blk_r[k] } else { 0.0 };
        }

        for probe in &manifest.probes {
            if let Some(vals) = synth.read_probe(&probe.id) {
                let entry = peak_probes
                    .entry(probe.id.clone())
                    .or_insert_with(|| vec![0.0; vals.len()]);
                for (dst, &src) in entry.iter_mut().zip(vals.iter()) {
                    if src.abs() > dst.abs() {
                        *dst = src;
                    }
                }
            }
        }
        pos = block_end;
    }

    let (mut analysis, spec) = analyze_stereo_buffer(&out_l, &out_r, sr)?;
    // Mk1.1 Intonation MIR: compare detected pitch against the commanded root MIDI note on pitched phrases!
    if !matches!(req.phrase, AuditionPhrase::DrumHit { .. }) {
        if let (Some(det_hz), Some(first_note)) = (analysis.detected_pitch_hz, notes.first()) {
            analysis.tuning_error_cents = Some(crate::spectral::compute_tuning_error_cents(
                det_hz,
                first_note.note,
            ));
        }
    }
    let spectrogram_png = if req.include_spectrogram {
        Some(render_spectrogram_png(
            &spec,
            DEFAULT_SPEC_WIDTH,
            DEFAULT_SPEC_HEIGHT,
        )?)
    } else {
        None
    };

    // Deterministic PCM fingerprint (and optional 24-bit WAV encoding)
    let wav_bytes = if req.include_wav {
        Some(encode_wav_24bit(&out_l, &out_r, sr)?)
    } else {
        None
    };
    let mut hasher = Sha256::new();
    if let Some(ref w) = wav_bytes {
        hasher.update(w);
    } else {
        for (&l, &r) in out_l.iter().zip(out_r.iter()) {
            hasher.update(l.to_le_bytes());
            hasher.update(r.to_le_bytes());
        }
    }
    let sha256 = hex::encode(hasher.finalize());
    let elapsed_ms = ((t0.elapsed().as_secs_f64() * 1000.0) * 100.0).round() / 100.0;

    Ok(AuditionOutput {
        project_id: project.id.clone(),
        track_id: track_id.to_string(),
        elapsed_ms,
        duration_sec,
        sample_rate: sr,
        sha256,
        analysis,
        probes: peak_probes,
        wav_bytes,
        spectrogram_png,
    })
}

fn expand_phrase(phrase: &AuditionPhrase) -> (Vec<AuditionNote>, f64) {
    match phrase {
        AuditionPhrase::BassRiffC2 => (
            vec![
                AuditionNote {
                    onset_s: 0.0,
                    duration_s: 0.22,
                    note: 36, // C2
                    velocity: 0.92,
                },
                AuditionNote {
                    onset_s: 0.25,
                    duration_s: 0.20,
                    note: 39, // Eb2
                    velocity: 0.85,
                },
                AuditionNote {
                    onset_s: 0.50,
                    duration_s: 0.20,
                    note: 41, // F2
                    velocity: 0.88,
                },
                AuditionNote {
                    onset_s: 0.72,
                    duration_s: 0.22,
                    note: 43, // G2
                    velocity: 0.90,
                },
            ],
            0.16,
        ),
        AuditionPhrase::ChordC3Maj => (
            vec![
                AuditionNote {
                    onset_s: 0.0,
                    duration_s: 0.80,
                    note: 48,
                    velocity: 0.82,
                },
                AuditionNote {
                    onset_s: 0.0,
                    duration_s: 0.80,
                    note: 52,
                    velocity: 0.78,
                },
                AuditionNote {
                    onset_s: 0.0,
                    duration_s: 0.80,
                    note: 55,
                    velocity: 0.78,
                },
            ],
            0.20,
        ),
        AuditionPhrase::Arp16th => {
            let pitches = [48u8, 51, 55, 60, 55, 51, 58, 63];
            let notes = pitches
                .iter()
                .enumerate()
                .map(|(i, &p)| AuditionNote {
                    onset_s: i as f64 * 0.115,
                    duration_s: 0.095,
                    note: p,
                    velocity: if i % 4 == 0 { 0.92 } else { 0.76 },
                })
                .collect();
            (notes, 0.14)
        }
        AuditionPhrase::SingleNote { note, duration_s } => (
            vec![AuditionNote {
                onset_s: 0.0,
                duration_s: duration_s.clamp(0.05, 3.0),
                note: *note,
                velocity: 0.9,
            }],
            0.20,
        ),
        AuditionPhrase::DrumHit { note } => (
            vec![AuditionNote {
                onset_s: 0.0,
                duration_s: 0.12,
                note: *note,
                velocity: 0.95,
            }],
            0.48,
        ),
        AuditionPhrase::Custom { notes } => (notes.clone(), 0.20),
    }
}
