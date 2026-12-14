//! Thin bridge connecting `audio-core` (Imaginarium Audio Forge) to Imaginarium's
//! `Config`, `Library` (`library:{job_id}` zero-copy export), and `JobStore`.

use std::collections::BTreeMap;

use chrono::Utc;
use serde::{Deserialize, Serialize};

use audio_core::{render_project, AudioForgeStore, DuplexEvent, LiveTelemetryFrame, RenderOptions};

use crate::config::Config;
use crate::error::{Error, Result};
use crate::jobs::JobStore;
use crate::library::Library;

/// Exported stem reference imported directly into the Imaginarium Library.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForgeStemExport {
    pub track_id: String,
    pub job_id: String,
    pub library_ref: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_path: Option<String>,
}

/// Complete library-backed render result returned by CLI, HTTP, and MCP.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForgeRenderLibraryResult {
    pub project_id: String,
    pub sha256: String,
    pub duration_s: f64,
    pub sample_rate: u32,
    pub total_frames: usize,
    pub master_job_id: String,
    pub master_library_ref: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub master_local_path: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub stems: BTreeMap<String, ForgeStemExport>,
    pub telemetry: LiveTelemetryFrame,
}

/// Open the Audio Forge project store under `{data_home}/audio-forge`.
pub fn open_forge_store(cfg: &Config) -> Result<AudioForgeStore> {
    AudioForgeStore::open(cfg.data_home.join("audio-forge"))
        .map_err(|e| Error::other(format!("open audio-forge store: {e}")))
}

/// Render an Audio Forge project deterministically at 48 kHz stereo 24-bit WAV and
/// import the master (and optional per-track stems) straight into the Imaginarium
/// `Library` as native `library:{job_id}` assets.
pub fn render_project_to_library(
    cfg: &Config,
    project_id: &str,
    opts: &RenderOptions,
    note: Option<&str>,
    library: &Library,
    jobs: &JobStore,
) -> Result<ForgeRenderLibraryResult> {
    let store = open_forge_store(cfg)?;
    let proj = store
        .load_project(project_id)
        .map_err(|e| Error::other(e.to_string()))?;
    let proj_dir = store
        .project_dir(project_id)
        .map_err(|e| Error::other(e.to_string()))?;

    let out = render_project(&proj, opts, &proj_dir)
        .map_err(|e| Error::other(format!("audio-forge render failed: {e}")))?;

    let slug = sanitize_filename(&proj.name);
    let master_filename = format!(
        "{slug}_beats_{}_{}.wav",
        opts.start_beat as u64, opts.end_beat as u64
    );
    let master_note = note.map(str::to_string).unwrap_or_else(|| {
        format!(
            "Audio Forge render: {} (beats {:.1}..{:.1}, sha256={})",
            proj.name,
            opts.start_beat,
            opts.end_beat,
            &out.sha256[..12]
        )
    });
    let master_job = library.import_bytes(
        jobs,
        &out.master_wav,
        &master_filename,
        Some(&master_note),
        None,
        None,
    )?;
    let master_job_id = master_job.job_id.to_string();
    let master_library_ref = format!("library:{master_job_id}");
    let master_local_path = master_job.assets.first().and_then(|a| a.local_path.clone());

    let mut stems = BTreeMap::new();
    for (tid, wav_bytes) in &out.stems_wav {
        let stem_filename = format!("{slug}_stem_{}.wav", sanitize_filename(tid));
        let stem_note = format!(
            "Audio Forge stem '{tid}': {} (beats {:.1}..{:.1})",
            proj.name, opts.start_beat, opts.end_beat
        );
        let sj = library.import_bytes(
            jobs,
            wav_bytes,
            &stem_filename,
            Some(&stem_note),
            None,
            None,
        )?;
        let sj_id = sj.job_id.to_string();
        stems.insert(
            tid.clone(),
            ForgeStemExport {
                track_id: tid.clone(),
                library_ref: format!("library:{sj_id}"),
                job_id: sj_id,
                local_path: sj.assets.first().and_then(|a| a.local_path.clone()),
            },
        );
    }

    let _ = store.append_events(
        project_id,
        &[DuplexEvent::RenderCompleted {
            at: Utc::now(),
            start_beat: opts.start_beat,
            end_beat: opts.end_beat,
            sha256: out.sha256.clone(),
            library_job_id: Some(master_job_id.clone()),
        }],
    );

    Ok(ForgeRenderLibraryResult {
        project_id: project_id.to_string(),
        sha256: out.sha256,
        duration_s: out.duration_s,
        sample_rate: out.sample_rate,
        total_frames: out.total_frames,
        master_job_id,
        master_library_ref,
        master_local_path,
        stems,
        telemetry: out.telemetry,
    })
}

fn sanitize_filename(raw: &str) -> String {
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
        "forge".to_string()
    } else {
        trimmed.chars().take(48).collect()
    }
}
