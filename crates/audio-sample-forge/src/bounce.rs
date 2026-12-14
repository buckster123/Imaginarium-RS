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
