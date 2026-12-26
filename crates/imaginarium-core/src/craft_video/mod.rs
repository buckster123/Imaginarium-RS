//! Local video craft — timeline → ffmpeg → library job (Studio+ 5.3).
//!
//! Render architecture (the cutting-room port — U2a correctness, U2b grammar):
//!
//! 1. **Probe** every clip source with ffprobe — real durations, dimensions,
//!    fps, audio presence. No guessed durations anywhere.
//! 2. **Normalize** each segment into a silent piece on one shared canvas
//!    (`scale=…:force_original_aspect_ratio=decrease,pad=…,fps=…,format=yuv420p`,
//!    identical codec settings). Three segment kinds: `clip` (trim + speed),
//!    `still` (one image → Ken-Burns zoompan), `card` (solid color). Captions,
//!    letterbox bars, and fades are drawn here, segment-local. Segments are
//!    content-hash cached — an unchanged segment is never re-encoded.
//! 3. **Concat** the segments with the concat demuxer and `-c copy` — valid by
//!    construction because every segment has identical stream parameters.
//! 4. **Audio master pass**: one ffmpeg run mixes every audio source (clip audio
//!    placed at its master-clock offset via `adelay`, speed-matched with
//!    `atempo`, plus the optional music bed) with `amix=normalize=0`, then muxes
//!    onto the concatenated video with `-c:v copy`. Segments carry no audio, so
//!    per-segment AAC priming can never accumulate into A/V drift.
//! 5. Optional **loudnorm ship pass**: two-pass EBU R128 (measure → apply with
//!    measured values), video stream-copied.
//!
//! Timeline-level `overlays` use the **master clock** and are mapped (and split)
//! into whichever segments they intersect; segment-level `captions` are
//! segment-local. Both render on every segment they touch — the historic
//! "overlays only on clip 0" defect is unrepresentable in this pipeline.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tracing::{info, warn};

use crate::error::{Error, Result};
use crate::jobs::JobStore;
use crate::library::Library;
use crate::types::JobResult;

/// Highest timeline contract version this engine understands.
/// 0 (absent) = the pre-versioned U2a shape — parsed identically, all new
/// fields defaulting off.
mod plan;
mod render;
#[cfg(test)]
mod tests;

pub use plan::Canvas;
use render::{base_args, path_ext, run_ffmpeg, IMAGE_EXTS, VIDEO_EXTS};
pub use render::{pick_spectral_flux_peaks, render_timeline};

pub const TIMELINE_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SegmentKind {
    /// A trimmed video clip (the historic behavior).
    #[default]
    Clip,
    /// One still image animated with a Ken-Burns zoom (`zoom_from` → `zoom_to`).
    Still,
    /// A solid-color title card (captions carry the text).
    Card,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimelineClip {
    /// Segment kind — `clip` (default), `still`, or `card`.
    #[serde(default)]
    pub kind: SegmentKind,
    /// Source library job id (required for `clip`/`still`; forbidden on `card`).
    #[serde(default)]
    pub job_id: String,
    /// Inclusive start seconds (clip).
    #[serde(default)]
    pub in_s: f64,
    /// Exclusive end seconds; 0 / omitted = full remaining duration (probed).
    #[serde(default)]
    pub out_s: f64,
    /// Audio gain in dB for this clip's own audio (0 = unchanged).
    #[serde(default)]
    pub gain_db: f64,
    /// Playback speed (clip only), 0.5–2.0. Audio follows via `atempo`.
    #[serde(default = "default_speed")]
    pub speed: f64,
    /// Segment duration in seconds — required for `still` and `card`.
    #[serde(default)]
    pub dur_s: f64,
    /// Ken-Burns start zoom (still only), 1.0–3.0.
    #[serde(default = "default_zoom")]
    pub zoom_from: f64,
    /// Ken-Burns end zoom (still only), 1.0–3.0. Equal to `zoom_from` = static.
    #[serde(default = "default_zoom")]
    pub zoom_to: f64,
    /// Card background color (card only); empty = style `card_bg`, then black.
    #[serde(default)]
    pub card_color: String,
    /// Captions owned by this segment; times are **segment-local** seconds.
    #[serde(default)]
    pub captions: Vec<TextOverlay>,
    /// Optional incoming transition from the previous segment (`i > 0`).
    /// Supports `"cut"`, `"dip_black"`, `"flash_white"` (zero-overlap), or ffmpeg
    /// `xfade` transitions (`"fade"`, `"dissolve"`, `"wipeleft"`, `"smoothleft"`, …).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition: Option<TransitionSpec>,
    /// Optional musical-event-triggered (or explicit-timestamp) visual Post-FX
    /// applied to this segment (calm RGB chromatic shift + subtle contrast/sat pop).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fx: Option<ClipFxSpec>,
}

/// Musical-event-triggered (or explicit-timestamp) segment Post-FX specification.
///
/// Rather than pulsing mechanically on every beat, when `trigger_times_s` is
/// omitted the engine runs a pure-Rust spectral-flux onset peak picker on the
/// corresponding slice of the timeline's `music` track (falling back to the
/// clip's own audio) and fires calm `rgbashift` + subtle `eq` contrast/saturation
/// lifts strictly on the top `max_peaks` musical transients spaced at least
/// `min_gap_s` seconds apart.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClipFxSpec {
    /// Preset: `"chromatic_breath"` (±4 px calm shift, default), `"rave_prism"`
    /// (±7 px energetic shift + brighter pop), or `"custom"`.
    #[serde(default = "default_fx_preset")]
    pub preset: String,
    /// Optional horizontal RGB shift override (`1..=24` pixels).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shift_px: Option<i32>,
    /// Optional contrast override (`0.8..=1.5`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contrast: Option<f64>,
    /// Optional saturation override (`0.5..=2.0`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saturation: Option<f64>,
    /// Duration of each onset flash window in seconds (`0.06..=0.80`, default `0.22`).
    #[serde(default = "default_fx_window_s")]
    pub window_s: f64,
    /// Minimum spacing between triggered peaks in seconds (`0.2..=30.0`, default `2.4`).
    #[serde(default = "default_fx_min_gap_s")]
    pub min_gap_s: f64,
    /// Maximum number of triggered peaks per segment (`1..=16`, default `4`).
    #[serde(default = "default_fx_max_peaks")]
    pub max_peaks: usize,
    /// Optional explicit segment-local trigger timestamps in seconds. When empty,
    /// triggers are auto-detected from the master `music` slice or clip audio.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trigger_times_s: Vec<f64>,
}

fn default_fx_preset() -> String {
    "chromatic_breath".to_string()
}
fn default_fx_window_s() -> f64 {
    0.22
}
fn default_fx_min_gap_s() -> f64 {
    2.4
}
fn default_fx_max_peaks() -> usize {
    4
}

/// Incoming transition applied at the boundary between segment `i - 1` and `i`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransitionSpec {
    pub kind: String,
    #[serde(default = "default_transition_dur")]
    pub dur_s: f64,
}

fn default_transition_dur() -> f64 {
    0.35
}

/// Allowed ffmpeg `xfade` transition names (strict allowlist — never interpolate
/// unvalidated user strings into `-filter_complex`).
pub const XFADE_TRANSITIONS: &[&str] = &[
    "fade",
    "fadeblack",
    "fadewhite",
    "dissolve",
    "wipeleft",
    "wiperight",
    "wipeup",
    "wipedown",
    "slideleft",
    "slideright",
    "smoothleft",
    "smoothright",
    "circleopen",
    "circleclose",
    "radial",
    "pixelize",
    "zoomin",
    "hblur",
    "diagtl",
    "diagtr",
    "diagbl",
    "diagbr",
];

fn default_speed() -> f64 {
    1.0
}
fn default_zoom() -> f64 {
    1.0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TextOverlay {
    pub text: String,
    #[serde(default)]
    pub start_s: f64,
    #[serde(default = "default_end")]
    pub end_s: f64,
    #[serde(default = "default_x")]
    pub x: i32,
    #[serde(default = "default_y")]
    pub y: i32,
    /// 0 = inherit (style `caption_fontsize`, then 28).
    #[serde(default)]
    pub fontsize: u32,
    /// Empty = inherit (style `caption_color`, then white).
    #[serde(default)]
    pub color: String,
    /// Optional translucent dark backdrop pill behind text (ideal for cinema/X subtitles).
    #[serde(default)]
    pub bg_box: bool,
}

fn default_end() -> f64 {
    3.0
}
fn default_x() -> i32 {
    40
}
fn default_y() -> i32 {
    40
}
fn default_opacity() -> f64 {
    1.0
}

/// Transparent RGBA image overlay composited on the **master clock** via
/// FFmpeg `overlay=` before the final `yuv420p` clamp. Supports indexed
/// multi-asset jobs (e.g. Nano Banana 3 `image decompose` layers via
/// `asset_index` or `"<job_id>#<index>"`), optional 2.5D parallax drift
/// (`x_end`/`y_end`), scaling (`width`/`height`), opacity, and alpha fades.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImageOverlay {
    /// Library job id (bare id, `"library:<id>"`, or `"<id>#<index>"`).
    pub job_id: String,
    /// Optional 0-based asset index for multi-asset jobs (e.g. `decompose` layers).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset_index: Option<u32>,
    /// Master-clock start time in seconds (default 0.0).
    #[serde(default)]
    pub start_s: f64,
    /// Master-clock end time in seconds; 0 / omitted = full video duration.
    #[serde(default)]
    pub end_s: f64,
    /// Horizontal pixel offset from top-left (default 0; negative allowed).
    #[serde(default)]
    pub x: i32,
    /// Vertical pixel offset from top-left (default 0; negative allowed).
    #[serde(default)]
    pub y: i32,
    /// Optional end horizontal pixel offset at `end_s` for 2.5D parallax / slide motion.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x_end: Option<i32>,
    /// Optional end vertical pixel offset at `end_s` for 2.5D parallax / slide motion.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y_end: Option<i32>,
    /// Optional target width in pixels (1..=4096; preserves aspect when height omitted).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    /// Optional target height in pixels (1..=4096; preserves aspect when width omitted).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    /// Master opacity 0.0..=1.0 (default 1.0).
    #[serde(default = "default_opacity")]
    pub opacity: f64,
    /// Optional alpha fade-in duration in seconds at `start_s`.
    #[serde(default)]
    pub fade_in_s: f64,
    /// Optional alpha fade-out duration in seconds ending at `end_s`.
    #[serde(default)]
    pub fade_out_s: f64,
}

/// Music bed mixed under the whole piece on the master clock.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioTrack {
    /// Library job id holding the audio (an imported track — e.g. a Sonus
    /// composition — or any video job whose audio should be borrowed).
    pub job_id: String,
    /// Seconds into the source track to start reading from.
    #[serde(default)]
    pub in_s: f64,
    /// Optional max duration to read from the source track (0 / omitted = full remaining).
    #[serde(default)]
    pub dur_s: f64,
    /// Placement on the master clock (seconds from the start of the video).
    #[serde(default)]
    pub start_s: f64,
    /// Gain in dB (music beds usually want a negative value).
    #[serde(default)]
    pub gain_db: f64,
    /// Fade-in seconds at the start of the bed.
    #[serde(default)]
    pub fade_in_s: f64,
    /// Fade-out seconds at the end of the bed (bed end = track end or video
    /// end, whichever comes first).
    #[serde(default)]
    pub fade_out_s: f64,
}

/// Global styling — config-not-code aesthetics (the cutting-room style block).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CraftStyle {
    /// Default caption fontsize for captions that don't set one (0 = 28).
    #[serde(default)]
    pub caption_fontsize: u32,
    /// Default caption color (empty = white). Named color or #RRGGBB.
    #[serde(default)]
    pub caption_color: String,
    /// Default card background (empty = black). Named color or #RRGGBB.
    #[serde(default)]
    pub card_bg: String,
    /// Cinematic letterbox bars: height of EACH bar as a fraction of canvas
    /// height, 0–0.45. 0 with `letterbox_reveal_s` > 0 = bars open fully.
    #[serde(default)]
    pub letterbox_frac: f64,
    /// Animated reveal: bars open from fully closed over this many seconds at
    /// the start of the piece (master clock).
    #[serde(default)]
    pub letterbox_reveal_s: f64,
    /// Two-pass EBU R128 loudness normalization on the final mix (ship pass).
    #[serde(default)]
    pub loudnorm: bool,
    /// Optional fallback incoming transition for every segment `i > 0` whose own
    /// `transition` is omitted (e.g. `{ kind: "dip_black", dur_s: 0.22 }` for dark
    /// cinema music videos or `{ kind: "flash_white", dur_s: 0.20 }` for bright reels).
    /// Explicit per-clip `transition: { kind: "cut" }` still overrides to a hard cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_transition: Option<TransitionSpec>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoTimeline {
    /// Contract version; 0/absent = legacy (identical semantics, defaults off).
    #[serde(default)]
    pub version: u32,
    pub clips: Vec<TimelineClip>,
    #[serde(default)]
    pub audio_fade_in_s: f64,
    #[serde(default)]
    pub audio_fade_out_s: f64,
    #[serde(default)]
    pub video_fade_in_s: f64,
    #[serde(default)]
    pub video_fade_out_s: f64,
    /// Overlays on the **master clock** (absolute seconds across the whole
    /// piece); they render on every segment they intersect.
    #[serde(default)]
    pub overlays: Vec<TextOverlay>,
    /// Transparent RGBA image overlays composited on the **master clock** (e.g.
    /// Nano Banana 3 transparent PNGs, `decompose` parallax layers, watermarks).
    #[serde(default)]
    pub image_overlays: Vec<ImageOverlay>,
    /// Optional music bed (see [`AudioTrack`]).
    #[serde(default)]
    pub music: Option<AudioTrack>,
    /// Additional master-clock audio tracks (narrator VO cues, SFX stingers,
    /// ambient beds — mixed alongside `music` and clip audio via `amix=normalize=0`).
    #[serde(default)]
    pub audio_tracks: Vec<AudioTrack>,
    /// Global styling (see [`CraftStyle`]).
    #[serde(default)]
    pub style: Option<CraftStyle>,
    /// Output canvas width; 0 = derive from the first clip (even-floored).
    #[serde(default)]
    pub width: u32,
    /// Output canvas height; 0 = derive from the first clip (even-floored).
    #[serde(default)]
    pub height: u32,
    /// Output frame rate; 0 = derive from the first clip (rounded, fallback 24).
    #[serde(default)]
    pub fps: u32,
    /// When `true`, each segment's `out_s` (or `dur_s` for still/card) represents
    /// its **net master-clock slot**: the planner automatically tail-pads segment `i`
    /// by segment `i + 1`'s incoming `xfade` duration (clamped safely to
    /// `probed_duration - 0.04s`, gracefully reducing `xfade` duration if source
    /// headroom is tighter) so A/V never drifts across overlapping xfade cuts.
    #[serde(default)]
    pub auto_pad_xfade: bool,
    /// Optional note stored on the craft job.
    #[serde(default)]
    pub note: Option<String>,
}

/// Hard cap on drawtext filters per segment — an unbounded caption list is an
/// ffmpeg-filtergraph DoS vector (audit G4 follow-up).
const MAX_CAPTIONS_PER_SEGMENT: usize = 32;
/// Hard cap on master-clock RGBA image overlays per timeline.
const MAX_IMAGE_OVERLAYS: usize = 32;
/// Hard cap on additional master-clock audio tracks (VO cues, SFX, score beds).
const MAX_AUDIO_TRACKS: usize = 32;
/// Each canvas edge is clamped to this (4K). Stops a Write token asking for 32k².
const MAX_CANVAS_EDGE: u32 = 4096;
/// A timeline with hundreds of clips is an ffmpeg spawn/CPU bomb; 96 covers a
/// full 3–5 minute beat-locked music video (40–80 shots) in one pass.
const MAX_SEGMENTS: usize = 96;
/// Still / title-card duration cap (seconds).
const MAX_STILL_CARD_DUR_S: f64 = 30.0;
/// Whole-piece master-clock cap (seconds).
const MAX_MASTER_DUR_S: f64 = 20.0 * 60.0;
/// Kill a wedged ffmpeg rather than hold the node forever.
const FFMPEG_TIMEOUT: Duration = Duration::from_secs(300);

/// Segment cache ceiling — oldest entries pruned past this.
const SEGMENT_CACHE_MAX_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// Resolve first media file for a job under library root (YYYY/MM/DD/job_id/).
/// Delegates to the library's indexed resolver (index 0 = the historic
/// first-file behavior) so craft renders and the content route share one walk.
pub fn resolve_job_media(library_root: &Path, job_id: &str) -> Option<PathBuf> {
    crate::library::resolve_job_asset(library_root, job_id, 0)
}

pub fn ffmpeg_available() -> bool {
    tool_available("ffmpeg")
}

pub fn ffprobe_available() -> bool {
    tool_available("ffprobe")
}

fn tool_available(bin: &str) -> bool {
    crate::subprocess::run_command_bounded(bin, ["-version"], Duration::from_secs(5), 4096, 4096)
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn ffmpeg_version_line() -> String {
    crate::subprocess::run_ffmpeg_bounded(["-version"], Duration::from_secs(5), 16 * 1024)
        .ok()
        .and_then(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .next()
                .map(str::to_string)
        })
        .unwrap_or_else(|| "unknown".into())
}

// ---------------------------------------------------------------------------
// Thumbnails (posters)
// ---------------------------------------------------------------------------

/// Write a 480px-wide `thumb.jpg` poster for a media file. Videos take their
/// poster at 1s in (falling back to the first frame on very short clips);
/// images are plain downscales. Audio has no thumbnail (honest error).
pub fn generate_thumb(src: &Path, dest: &Path) -> Result<()> {
    let ext = path_ext(src);
    let is_video = VIDEO_EXTS.contains(&ext.as_str());
    if !is_video && !IMAGE_EXTS.contains(&ext.as_str()) {
        return Err(Error::other(format!("no thumbnail for .{ext}")));
    }
    let attempt = |ss: Option<f64>| -> Result<()> {
        let mut args = base_args();
        if let Some(ss) = ss {
            args.extend(["-ss".into(), format!("{ss:.3}")]);
        }
        args.extend([
            "-i".into(),
            src.display().to_string(),
            "-frames:v".into(),
            "1".into(),
            "-vf".into(),
            "scale=480:-2".into(),
            "-q:v".into(),
            "4".into(),
            dest.display().to_string(),
        ]);
        run_ffmpeg(&args)
    };
    let produced = |p: &Path| std::fs::metadata(p).map(|m| m.len() > 0).unwrap_or(false);
    if is_video {
        // -ss past a short clip's end exits 0 with an empty/missing file —
        // check the artifact, not the exit code.
        if attempt(Some(1.0)).is_ok() && produced(dest) {
            return Ok(());
        }
        let _ = std::fs::remove_file(dest);
    }
    attempt(None)?;
    if produced(dest) {
        Ok(())
    } else {
        Err(Error::other("thumbnail pass produced no file"))
    }
}

// ---------------------------------------------------------------------------
// Frame extraction (zero-drift shot chaining)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FramePosition {
    First,
    Last,
    Timestamp(f64),
}

impl FramePosition {
    pub fn label(self) -> String {
        match self {
            Self::First => "first".into(),
            Self::Last => "last".into(),
            Self::Timestamp(t) => format!("{t:.3}s"),
        }
    }
}

/// Extract a single lossless PNG frame from a video file and import it into the
/// library as a reusable `library:{job_id}` image job (for zero-drift shot chaining).
pub fn extract_frame(
    library: &Library,
    jobs: &JobStore,
    src: &Path,
    position: FramePosition,
    note: Option<&str>,
    source_job_id: Option<&str>,
) -> Result<JobResult> {
    if !src.is_file() {
        return Err(Error::other(format!(
            "source video not found: {}",
            src.display()
        )));
    }
    if !ffmpeg_available() || !ffprobe_available() {
        return Err(Error::other(
            "ffmpeg/ffprobe not found on PATH — install ffmpeg for frame extraction",
        ));
    }
    let probe = probe_media(src)?;
    if !probe.has_video || probe.width < 2 || probe.height < 2 {
        return Err(Error::other(format!(
            "source has no usable video stream: {}",
            src.display()
        )));
    }
    if let FramePosition::Timestamp(t) = position {
        if !t.is_finite() || t < 0.0 || (probe.duration_s > 0.0 && t > probe.duration_s + 0.05) {
            return Err(Error::invalid_mode(format!(
                "timestamp_s={t} out of range for video duration {:.3}s",
                probe.duration_s
            )));
        }
    }

    let work = std::env::temp_dir().join(format!(
        "imaginarium-frame-{}",
        ulid::Ulid::new().to_string()
    ));
    std::fs::create_dir_all(&work)?;
    let out_png = work.join("frame.png");

    let run_extract = || -> Result<()> {
        let produced = |p: &Path| std::fs::metadata(p).map(|m| m.len() > 0).unwrap_or(false);
        match position {
            FramePosition::First => {
                let mut args = base_args();
                args.extend([
                    "-i".into(),
                    src.display().to_string(),
                    "-frames:v".into(),
                    "1".into(),
                    out_png.display().to_string(),
                ]);
                run_ffmpeg(&args)?;
            }
            FramePosition::Last => {
                let mut args = base_args();
                if probe.duration_s > 1.5 {
                    args.extend(["-sseof".into(), "-1.5".into()]);
                }
                args.extend([
                    "-i".into(),
                    src.display().to_string(),
                    "-update".into(),
                    "1".into(),
                    out_png.display().to_string(),
                ]);
                run_ffmpeg(&args)?;
            }
            FramePosition::Timestamp(t) => {
                let clamped = if probe.duration_s > 0.05 {
                    t.min((probe.duration_s - 0.04).max(0.0))
                } else {
                    t.max(0.0)
                };
                let mut args = base_args();
                if clamped > 0.0 {
                    args.extend(["-ss".into(), format!("{clamped:.3}")]);
                }
                args.extend([
                    "-i".into(),
                    src.display().to_string(),
                    "-frames:v".into(),
                    "1".into(),
                    out_png.display().to_string(),
                ]);
                let ok = run_ffmpeg(&args).is_ok() && produced(&out_png);
                if !ok {
                    // Fallback: decode tail and take the last frame if seeking right at EOF missed.
                    let _ = std::fs::remove_file(&out_png);
                    let mut fb = base_args();
                    if probe.duration_s > 1.5 {
                        fb.extend(["-sseof".into(), "-1.5".into()]);
                    }
                    fb.extend([
                        "-i".into(),
                        src.display().to_string(),
                        "-update".into(),
                        "1".into(),
                        out_png.display().to_string(),
                    ]);
                    run_ffmpeg(&fb)?;
                }
            }
        }
        if !produced(&out_png) {
            return Err(Error::other("frame extraction produced no output image"));
        }
        Ok(())
    };

    if let Err(e) = run_extract() {
        let _ = std::fs::remove_dir_all(&work);
        return Err(e);
    }

    let bytes = std::fs::read(&out_png)?;
    let default_note = format!("extracted {} frame", position.label());
    let note_str = note.unwrap_or(&default_note);
    let provenance = serde_json::json!({
        "source": "extract_frame",
        "position": position.label(),
        "source_job_id": source_job_id,
        "source_duration_s": probe.duration_s,
        "width": probe.width,
        "height": probe.height,
    });
    let imported = library.import_bytes(
        jobs,
        &bytes,
        "frame.png",
        Some(note_str),
        source_job_id,
        Some(&provenance),
    );
    let _ = std::fs::remove_dir_all(&work);
    imported
}

// ---------------------------------------------------------------------------
// Probing
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct MediaProbe {
    pub duration_s: f64,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub has_video: bool,
    pub has_audio: bool,
}

#[derive(Debug, Deserialize)]
struct ProbeDoc {
    #[serde(default)]
    streams: Vec<ProbeStream>,
    format: Option<ProbeFormat>,
}

#[derive(Debug, Deserialize)]
struct ProbeStream {
    codec_type: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    r_frame_rate: Option<String>,
    avg_frame_rate: Option<String>,
    duration: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ProbeFormat {
    duration: Option<String>,
}

/// Parse an ffprobe rational like `"24000/1001"`; `"0/0"` and malformed input
/// yield None.
fn parse_fps_frac(s: &str) -> Option<f64> {
    let (num, den) = s.trim().split_once('/')?;
    let num: f64 = num.parse().ok()?;
    let den: f64 = den.parse().ok()?;
    if den <= 0.0 || num <= 0.0 {
        return None;
    }
    Some(num / den)
}

fn parse_ffprobe_json(body: &str) -> Result<MediaProbe> {
    let doc: ProbeDoc =
        serde_json::from_str(body).map_err(|e| Error::other(format!("ffprobe parse: {e}")))?;
    let mut probe = MediaProbe {
        duration_s: 0.0,
        width: 0,
        height: 0,
        fps: 0.0,
        has_video: false,
        has_audio: false,
    };
    let mut stream_duration = 0.0f64;
    for s in &doc.streams {
        match s.codec_type.as_deref() {
            Some("video") if !probe.has_video => {
                probe.has_video = true;
                probe.width = s.width.unwrap_or(0);
                probe.height = s.height.unwrap_or(0);
                probe.fps = s
                    .r_frame_rate
                    .as_deref()
                    .and_then(parse_fps_frac)
                    .or_else(|| s.avg_frame_rate.as_deref().and_then(parse_fps_frac))
                    .unwrap_or(0.0);
                if let Some(d) = s.duration.as_deref().and_then(|d| d.parse::<f64>().ok()) {
                    stream_duration = stream_duration.max(d);
                }
            }
            Some("audio") => probe.has_audio = true,
            _ => {}
        }
    }
    probe.duration_s = doc
        .format
        .and_then(|f| f.duration)
        .and_then(|d| d.parse::<f64>().ok())
        .unwrap_or(stream_duration);
    Ok(probe)
}

/// Probe a media file with ffprobe (real duration/dims/fps — never guessed).
pub fn probe_media(path: &Path) -> Result<MediaProbe> {
    let output = crate::subprocess::run_ffprobe_bounded(
        [
            std::ffi::OsStr::new("-v"),
            std::ffi::OsStr::new("error"),
            std::ffi::OsStr::new("-print_format"),
            std::ffi::OsStr::new("json"),
            std::ffi::OsStr::new("-show_format"),
            std::ffi::OsStr::new("-show_streams"),
            path.as_os_str(),
        ],
        Duration::from_secs(30),
    )?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        return Err(Error::other(format!(
            "ffprobe failed on {}: {}",
            path.display(),
            err.chars().take(300).collect::<String>()
        )));
    }
    parse_ffprobe_json(&String::from_utf8_lossy(&output.stdout))
}
