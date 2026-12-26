//! Thin workspace bridge connecting `audio-sample-forge` (Phase 3) to
//! `AudioForgeStore`, Imaginarium's `Library` (`library:{job_id}` ingest),
//! `ffmpeg` universal decode fallback, and full-duplex `DuplexEvent::SampleCaptured`.

use std::path::{Path, PathBuf};

use chrono::Utc;
use serde::{Deserialize, Serialize};

use audio_core::{
    Actor, Adsr, AudioCommand, DuplexEvent, SampleAsset, SamplerMode, SlicePad, SoundSource,
};
use audio_sample_forge::{
    apply_sample_recipe, auto_slice_sample, bounce_tracks_to_sample, hum_to_midi_pattern,
    inspect_sample, HumToMidiOptions, HumToMidiResult, SampleBuffer, SampleInspectReport, SampleOp,
};

use crate::audio_forge::open_forge_store;
use crate::config::Config;
use crate::error::{Error, Result};
use crate::library::{parse_library_ref, resolve_job_asset};

/// Result of `auto_slice_sample_in_project`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForgeSliceResult {
    pub project_id: String,
    pub sample_id: String,
    pub slice_count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warped_to_bpm: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kit_track_id: Option<String>,
    pub slices: Vec<SlicePad>,
}

/// Result of `bounce_tracks_to_sample_in_project`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForgeBounceResult {
    pub project_id: String,
    pub sample_id: String,
    pub source_tracks: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sampler_track_id: Option<String>,
    pub inspect: SampleInspectReport,
}

/// Ingest any `library:{job_id}` asset or local audio/video file into an Audio Forge
/// project's Sample Vault, saving immutable raw + cooked 48 kHz stereo WAV, analyzing
/// pitch/BPM/transients, and emitting `DuplexEvent::SampleCaptured`.
pub fn ingest_sample_to_project(
    cfg: &Config,
    project_id: &str,
    sample_id: &str,
    source: &str,
    note: Option<&str>,
    auto_trim_mic: bool,
) -> Result<SampleInspectReport> {
    let (resolved_path, library_ref) = if let Some((job_id, idx)) = parse_library_ref(source) {
        let p = resolve_job_asset(&cfg.library_dir(), &job_id, idx).ok_or_else(|| {
            Error::invalid_mode(format!(
                "library asset not found for sample ingest: {source}"
            ))
        })?;
        (p, Some(source.to_string()))
    } else {
        let p = PathBuf::from(source);
        if !p.exists() {
            return Err(Error::invalid_mode(format!(
                "sample source file not found: {}",
                p.display()
            )));
        }
        (p, None)
    };

    let raw_bytes = std::fs::read(&resolved_path).map_err(|e| {
        Error::other(format!(
            "read sample source {}: {e}",
            resolved_path.display()
        ))
    })?;
    let wav_bytes = ensure_wav_bytes(&raw_bytes, Some(&resolved_path))?;
    save_and_register_sample(
        cfg,
        project_id,
        sample_id,
        &wav_bytes,
        library_ref,
        note,
        auto_trim_mic,
        Actor::Agent,
    )
}

/// Ingest raw microphone audio bytes (WAV, WebM, OGG, MP3, M4A) uploaded from Vue UI
/// or local hardware capture, run automatic noise-floor trim + pitch/transient
/// inspection, and push `DuplexEvent::SampleCaptured` into the active agent inbox.
pub fn upload_mic_audio_to_project(
    cfg: &Config,
    project_id: &str,
    sample_id: &str,
    raw_audio_bytes: &[u8],
    note: Option<&str>,
    auto_trim_mic: bool,
) -> Result<SampleInspectReport> {
    let wav_bytes = ensure_wav_bytes(raw_audio_bytes, None)?;
    save_and_register_sample(
        cfg,
        project_id,
        sample_id,
        &wav_bytes,
        None,
        note,
        auto_trim_mic,
        Actor::Human,
    )
}

#[allow(clippy::too_many_arguments)]
fn save_and_register_sample(
    cfg: &Config,
    project_id: &str,
    sample_id: &str,
    wav_bytes: &[u8],
    library_ref: Option<String>,
    note: Option<&str>,
    auto_trim_mic: bool,
    actor: Actor,
) -> Result<SampleInspectReport> {
    let clean_id = sanitize_sample_id(sample_id);
    let store = open_forge_store(cfg)?;
    let _ = store
        .load_project(project_id)
        .map_err(|e| Error::other(e.to_string()))?;
    let proj_dir = store
        .project_dir(project_id)
        .map_err(|e| Error::other(e.to_string()))?;
    let samples_dir = proj_dir.join("samples");
    std::fs::create_dir_all(&samples_dir)
        .map_err(|e| Error::other(format!("create samples dir: {e}")))?;

    let raw_buf = SampleBuffer::from_wav_bytes_48k(wav_bytes)
        .map_err(|e| Error::other(format!("decode sample WAV: {e}")))?;
    let raw_rel = format!("samples/{clean_id}_raw.wav");
    let cooked_rel = format!("samples/{clean_id}.wav");
    let raw_wav_48k = raw_buf
        .to_wav_24bit()
        .map_err(|e| Error::other(format!("encode raw 48k WAV: {e}")))?;
    std::fs::write(proj_dir.join(&raw_rel), &raw_wav_48k)
        .map_err(|e| Error::other(format!("write raw sample WAV: {e}")))?;

    let initial_ops = if auto_trim_mic {
        vec![
            SampleOp::StripSilence {
                threshold_db: -42.0,
                pad_ms: 12.0,
            },
            SampleOp::HighPass { cutoff_hz: 75.0 },
            SampleOp::Normalize {
                target_lufs: None,
                target_peak_db: Some(-1.0),
            },
        ]
    } else {
        Vec::new()
    };

    let (cooked_buf, loop_pts) = if initial_ops.is_empty() {
        (raw_buf, None)
    } else {
        apply_sample_recipe(&raw_buf, &initial_ops)
            .map_err(|e| Error::other(format!("apply initial mic trim recipe: {e}")))?
    };

    let cooked_wav = cooked_buf
        .to_wav_24bit()
        .map_err(|e| Error::other(format!("encode cooked 48k WAV: {e}")))?;
    std::fs::write(proj_dir.join(&cooked_rel), &cooked_wav)
        .map_err(|e| Error::other(format!("write cooked sample WAV: {e}")))?;

    let report = inspect_sample(&clean_id, &cooked_buf, loop_pts)
        .map_err(|e| Error::other(format!("inspect sample: {e}")))?;

    let recipe_json: Vec<serde_json::Value> = initial_ops
        .iter()
        .filter_map(|op| serde_json::to_value(op).ok())
        .collect();

    let asset = SampleAsset {
        id: clean_id.clone(),
        file_path: cooked_rel,
        raw_file_path: Some(raw_rel),
        library_ref,
        sample_rate: cooked_buf.sample_rate,
        channels: 2,
        duration_s: report.duration_s,
        root_note: report.recommended_root_midi,
        detected_pitch_hz: report.detected_pitch_hz,
        estimated_bpm: report.estimated_bpm,
        loop_start_frame: loop_pts.map(|p| p.0),
        loop_end_frame: loop_pts.map(|p| p.1),
        recipe: recipe_json,
        note: note.map(str::to_string),
    };

    store
        .apply_commands(
            project_id,
            actor,
            vec![AudioCommand::RegisterSample { asset }],
        )
        .map_err(|e| Error::other(format!("register sample in project: {e}")))?;

    let _ = store.append_events(
        project_id,
        &[DuplexEvent::SampleCaptured {
            at: Utc::now(),
            sample_id: clean_id,
            duration_s: report.duration_s,
            root_note: report.recommended_root_midi,
            detected_notes: report.detected_notes.clone(),
            transient_count: report.transient_count,
            note: note.map(str::to_string),
        }],
    );

    Ok(report)
}

/// Inspect a registered sample inside an Audio Forge project.
pub fn inspect_sample_in_project(
    cfg: &Config,
    project_id: &str,
    sample_id: &str,
) -> Result<SampleInspectReport> {
    let store = open_forge_store(cfg)?;
    let proj = store
        .load_project(project_id)
        .map_err(|e| Error::other(e.to_string()))?;
    let proj_dir = store
        .project_dir(project_id)
        .map_err(|e| Error::other(e.to_string()))?;
    let asset = proj.sample_vault.get(sample_id).ok_or_else(|| {
        Error::invalid_mode(format!(
            "sample '{sample_id}' not found in project '{project_id}'"
        ))
    })?;
    let buf = load_sample_buf(&proj_dir, &asset.file_path)?;
    let loop_pts = match (asset.loop_start_frame, asset.loop_end_frame) {
        (Some(s), Some(e)) => Some((s, e)),
        _ => None,
    };
    inspect_sample(sample_id, &buf, loop_pts)
        .map_err(|e| Error::other(format!("inspect sample '{sample_id}': {e}")))
}

/// Non-destructively append (or replace) `SampleOp`s on a sample's recipe chain,
/// re-cooking cleanly from immutable `raw_file_path` -> `file_path`.
pub fn apply_sample_recipe_in_project(
    cfg: &Config,
    project_id: &str,
    sample_id: &str,
    ops: Vec<SampleOp>,
    replace: bool,
) -> Result<SampleInspectReport> {
    let store = open_forge_store(cfg)?;
    let proj = store
        .load_project(project_id)
        .map_err(|e| Error::other(e.to_string()))?;
    let proj_dir = store
        .project_dir(project_id)
        .map_err(|e| Error::other(e.to_string()))?;
    let existing = proj.sample_vault.get(sample_id).ok_or_else(|| {
        Error::invalid_mode(format!(
            "sample '{sample_id}' not found in project '{project_id}'"
        ))
    })?;

    // Build combined recipe (either replace or append onto existing chain)
    let mut full_ops: Vec<SampleOp> = if replace {
        Vec::new()
    } else {
        existing
            .recipe
            .iter()
            .filter_map(|v| serde_json::from_value::<SampleOp>(v.clone()).ok())
            .collect()
    };
    full_ops.extend(ops);

    let raw_rel = existing
        .raw_file_path
        .clone()
        .unwrap_or_else(|| existing.file_path.clone());
    let raw_buf = load_sample_buf(&proj_dir, &raw_rel)?;
    let (cooked_buf, loop_pts) = apply_sample_recipe(&raw_buf, &full_ops)
        .map_err(|e| Error::other(format!("apply sample recipe: {e}")))?;

    let clean_id = sanitize_sample_id(sample_id);
    let cooked_rel = format!("samples/{clean_id}.wav");
    let cooked_wav = cooked_buf
        .to_wav_24bit()
        .map_err(|e| Error::other(format!("encode cooked sample WAV: {e}")))?;
    std::fs::write(proj_dir.join(&cooked_rel), &cooked_wav)
        .map_err(|e| Error::other(format!("write cooked sample WAV: {e}")))?;

    let report = inspect_sample(sample_id, &cooked_buf, loop_pts)
        .map_err(|e| Error::other(format!("inspect cooked sample: {e}")))?;

    let mut updated = existing.clone();
    updated.file_path = cooked_rel;
    updated.raw_file_path = Some(raw_rel);
    updated.sample_rate = cooked_buf.sample_rate;
    updated.duration_s = report.duration_s;
    updated.root_note = report.recommended_root_midi;
    updated.detected_pitch_hz = report.detected_pitch_hz;
    updated.estimated_bpm = report.estimated_bpm;
    updated.loop_start_frame = loop_pts.map(|p| p.0);
    updated.loop_end_frame = loop_pts.map(|p| p.1);
    updated.recipe = full_ops
        .iter()
        .filter_map(|op| serde_json::to_value(op).ok())
        .collect();

    store
        .apply_commands(
            project_id,
            Actor::Agent,
            vec![AudioCommand::RegisterSample { asset: updated }],
        )
        .map_err(|e| Error::other(format!("update sample asset: {e}")))?;

    Ok(report)
}

/// Auto-slice a sample with our pure-Rust STFT spectral-flux slicer, optionally
/// warping to `target_bpm` first via `signalsmith-stretch` and optionally creating
/// a ready-to-sequence `SoundSource::SlicedKit` track.
#[allow(clippy::too_many_arguments)]
pub fn auto_slice_sample_in_project(
    cfg: &Config,
    project_id: &str,
    sample_id: &str,
    sensitivity: f32,
    min_slice_ms: f32,
    choke_group: Option<u8>,
    target_bpm: Option<f64>,
    create_kit_track_id: Option<&str>,
) -> Result<ForgeSliceResult> {
    let mut warped_to_bpm = None;
    if let Some(tbpm) = target_bpm {
        let insp = inspect_sample_in_project(cfg, project_id, sample_id)?;
        if let Some(src_bpm) = insp.estimated_bpm {
            if src_bpm > 20.0 && (tbpm - src_bpm).abs() > 0.3 {
                let time_ratio = (src_bpm / tbpm).clamp(0.5, 2.0) as f32;
                let _ = apply_sample_recipe_in_project(
                    cfg,
                    project_id,
                    sample_id,
                    vec![SampleOp::StretchAndPitch {
                        time_ratio,
                        semitones: 0.0,
                        preserve_formants: true,
                    }],
                    false,
                )?;
                warped_to_bpm = Some(tbpm);
            }
        }
    }

    let store = open_forge_store(cfg)?;
    let proj = store
        .load_project(project_id)
        .map_err(|e| Error::other(e.to_string()))?;
    let proj_dir = store
        .project_dir(project_id)
        .map_err(|e| Error::other(e.to_string()))?;
    let asset = proj.sample_vault.get(sample_id).ok_or_else(|| {
        Error::invalid_mode(format!(
            "sample '{sample_id}' not found in project '{project_id}'"
        ))
    })?;
    let buf = load_sample_buf(&proj_dir, &asset.file_path)?;
    let slices = auto_slice_sample(&buf, sensitivity, min_slice_ms, choke_group);

    let kit_track_id = if let Some(tid) = create_kit_track_id {
        store
            .apply_commands(
                project_id,
                Actor::Agent,
                vec![AudioCommand::CreateTrack {
                    track_id: tid.to_string(),
                    name: format!("Kit ({sample_id})"),
                    source: SoundSource::SlicedKit {
                        sample_id: sample_id.to_string(),
                        slices: slices.clone(),
                    },
                    bus_id: None,
                }],
            )
            .map_err(|e| Error::other(format!("create SlicedKit track '{tid}': {e}")))?;
        Some(tid.to_string())
    } else {
        None
    };

    Ok(ForgeSliceResult {
        project_id: project_id.to_string(),
        sample_id: sample_id.to_string(),
        slice_count: slices.len(),
        warped_to_bpm,
        kit_track_id,
        slices,
    })
}

/// Convert a hummed vocal/melodic sample into a quantized `Pattern` via `pitch-core`
/// and upsert it directly into the Audio Forge project.
pub fn pitch_to_midi_in_project(
    cfg: &Config,
    project_id: &str,
    sample_id: &str,
    pattern_id: &str,
    opts: &HumToMidiOptions,
) -> Result<HumToMidiResult> {
    let store = open_forge_store(cfg)?;
    let proj = store
        .load_project(project_id)
        .map_err(|e| Error::other(e.to_string()))?;
    let proj_dir = store
        .project_dir(project_id)
        .map_err(|e| Error::other(e.to_string()))?;
    let asset = proj.sample_vault.get(sample_id).ok_or_else(|| {
        Error::invalid_mode(format!(
            "sample '{sample_id}' not found in project '{project_id}'"
        ))
    })?;
    let buf = load_sample_buf(&proj_dir, &asset.file_path)?;

    let mut eff_opts = opts.clone();
    if eff_opts.bpm <= 0.0 {
        eff_opts.bpm = proj.bpm_at(0.0);
    }
    let result = hum_to_midi_pattern(&buf, pattern_id, &eff_opts);

    store
        .apply_commands(
            project_id,
            Actor::Agent,
            vec![AudioCommand::UpsertPattern {
                pattern: result.pattern.clone(),
            }],
        )
        .map_err(|e| Error::other(format!("upsert hum-to-MIDI pattern: {e}")))?;

    Ok(result)
}

/// Bounce selected tracks over `[start_beat, end_beat)` into a brand-new `SampleAsset`
/// and optionally mount it straight onto a playable chromatic `SoundSource::Sampler` track!
#[allow(clippy::too_many_arguments)]
pub fn bounce_tracks_to_sample_in_project(
    cfg: &Config,
    project_id: &str,
    target_sample_id: &str,
    source_tracks: Vec<String>,
    start_beat: f64,
    end_beat: f64,
    create_sampler_track_id: Option<&str>,
) -> Result<ForgeBounceResult> {
    let store = open_forge_store(cfg)?;
    let proj = store
        .load_project(project_id)
        .map_err(|e| Error::other(e.to_string()))?;
    let proj_dir = store
        .project_dir(project_id)
        .map_err(|e| Error::other(e.to_string()))?;

    let bounced = bounce_tracks_to_sample(&proj, &source_tracks, start_beat, end_beat, &proj_dir)
        .map_err(|e| Error::other(format!("bounce tracks to sample: {e}")))?;
    let wav_bytes = bounced
        .to_wav_24bit()
        .map_err(|e| Error::other(format!("encode bounced sample WAV: {e}")))?;

    let note = if source_tracks.is_empty() {
        format!("Bounced master beats {start_beat:.1}..{end_beat:.1}")
    } else {
        format!(
            "Bounced [{}] beats {start_beat:.1}..{end_beat:.1}",
            source_tracks.join(", ")
        )
    };
    let clean_id = sanitize_sample_id(target_sample_id);
    let inspect = save_and_register_sample(
        cfg,
        project_id,
        &clean_id,
        &wav_bytes,
        None,
        Some(&note),
        false,
        Actor::Agent,
    )?;

    let sampler_track_id = if let Some(tid) = create_sampler_track_id {
        let mode = match inspect.loop_points {
            Some((s, e)) => SamplerMode::SustainedLoop {
                loop_start_frame: s,
                loop_end_frame: e,
            },
            None => SamplerMode::OneShot,
        };
        store
            .apply_commands(
                project_id,
                Actor::Agent,
                vec![AudioCommand::CreateTrack {
                    track_id: tid.to_string(),
                    name: format!("Sampler ({clean_id})"),
                    source: SoundSource::Sampler {
                        sample_id: clean_id.clone(),
                        root_note: inspect.recommended_root_midi,
                        mode,
                        adsr: Adsr::default(),
                    },
                    bus_id: None,
                }],
            )
            .map_err(|e| Error::other(format!("create chromatic sampler track '{tid}': {e}")))?;
        Some(tid.to_string())
    } else {
        None
    };

    Ok(ForgeBounceResult {
        project_id: project_id.to_string(),
        sample_id: clean_id,
        source_tracks,
        sampler_track_id,
        inspect,
    })
}

fn load_sample_buf(proj_dir: &Path, rel_or_abs: &str) -> Result<SampleBuffer> {
    let p = PathBuf::from(rel_or_abs);
    let full = if p.is_absolute() { p } else { proj_dir.join(p) };
    let bytes = std::fs::read(&full)
        .map_err(|e| Error::other(format!("read sample file {}: {e}", full.display())))?;
    SampleBuffer::from_wav_bytes_48k(&bytes)
        .map_err(|e| Error::other(format!("decode sample {}: {e}", full.display())))
}

fn ensure_wav_bytes(raw: &[u8], path_hint: Option<&Path>) -> Result<Vec<u8>> {
    if raw.len() >= 12 && &raw[0..4] == b"RIFF" && &raw[8..12] == b"WAVE" {
        return Ok(raw.to_vec());
    }
    // Decode non-WAV audio/video (MP3, FLAC, OGG, M4A, WebM mic blob, MP4) via local ffmpeg
    let tmp_holder;
    let src_path: &Path = if let Some(p) = path_hint {
        p
    } else {
        let tmp = std::env::temp_dir().join(format!("forge-mic-{}.bin", ulid::Ulid::new()));
        std::fs::write(&tmp, raw).map_err(|e| Error::other(format!("write temp mic blob: {e}")))?;
        tmp_holder = tmp;
        &tmp_holder
    };

    let mut args = vec![
        std::ffi::OsString::from("-nostdin"),
        std::ffi::OsString::from("-v"),
        std::ffi::OsString::from("error"),
        std::ffi::OsString::from("-i"),
        src_path.as_os_str().to_os_string(),
    ];
    args.extend(
        [
            "-t", "300", "-ar", "48000", "-ac", "2", "-f", "wav", "pipe:1",
        ]
        .into_iter()
        .map(std::ffi::OsString::from),
    );
    let out_res = crate::subprocess::run_ffmpeg_bounded(
        args,
        std::time::Duration::from_secs(120),
        crate::subprocess::PCM_MAX_STDOUT_BYTES,
    );

    if path_hint.is_none() {
        let _ = std::fs::remove_file(src_path);
    }

    let out = out_res?;

    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(Error::other(format!(
            "ffmpeg audio decode failed: {}",
            stderr.trim()
        )));
    }
    Ok(out.stdout)
}

fn sanitize_sample_id(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('_');
    if trimmed.is_empty() {
        format!("sample_{}", ulid::Ulid::new())
    } else {
        trimmed.chars().take(48).collect()
    }
}
