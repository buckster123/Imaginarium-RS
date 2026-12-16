//! Internal Resampling ("Bounce to Sample") — renders selected tracks from an
//! `AudioProject` over `[start_beat, end_beat)` into a 48 kHz stereo `SampleBuffer`
//! ready to be sliced, warped, looped, or mounted back onto a playable Sampler track.

use std::collections::BTreeSet;
use std::path::Path;

use audio_core::{render_project_with_buffers, AudioProject, RenderOptions};

use crate::types::SampleBuffer;

/// Deterministically render ONLY `source_tracks` (or all unmuted tracks when
/// `source_tracks` is empty) over `[start_beat, end_beat)` into a `SampleBuffer`.
pub fn bounce_tracks_to_sample(
    project: &AudioProject,
    source_tracks: &[String],
    start_beat: f64,
    end_beat: f64,
    project_dir: &Path,
) -> anyhow::Result<SampleBuffer> {
    let mut cloned = project.clone();
    if !source_tracks.is_empty() {
        let wanted: BTreeSet<&str> = source_tracks.iter().map(String::as_str).collect();
        for (tid, track) in &mut cloned.tracks {
            if wanted.contains(tid.as_str()) {
                track.mute = false;
                track.solo = true;
            } else {
                track.mute = true;
                track.solo = false;
            }
        }
    }

    let opts = RenderOptions {
        start_beat,
        end_beat,
        render_stems: false,
    };
    let (_, buffers) = render_project_with_buffers(&cloned, &opts, project_dir, false)?;
    Ok(SampleBuffer {
        left: buffers.master_l,
        right: buffers.master_r,
        sample_rate: buffers.sample_rate,
    })
}

/// One-call Audio Forge stem self-resampling + BPM-synced WSOLA slicing:
/// bounces `source_tracks` over `[start_beat, end_beat)`, optionally WSOLA-syncs to `target_bpm`,
/// and returns both the rendered stereo `SampleBuffer` and its transient `SlicePad`s ready to
/// mount directly onto a `SoundSource::SlicedKit` track!
#[allow(clippy::too_many_arguments)]
pub fn resample_and_slice_tracks(
    project: &AudioProject,
    source_tracks: &[String],
    start_beat: f64,
    end_beat: f64,
    project_dir: &Path,
    target_bpm: Option<f64>,
    sensitivity: f32,
    choke_group: Option<u8>,
) -> anyhow::Result<(SampleBuffer, Vec<audio_core::SlicePad>, f32)> {
    let bounced =
        bounce_tracks_to_sample(project, source_tracks, start_beat, end_beat, project_dir)?;
    let src_bpm = project.bpm_at(start_beat);
    let dst_bpm = target_bpm.unwrap_or(src_bpm);
    Ok(crate::slicer::slice_and_bpm_sync(
        &bounced,
        Some(src_bpm),
        dst_bpm,
        sensitivity,
        55.0,
        choke_group,
    ))
}
