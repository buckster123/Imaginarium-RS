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

// ---------------------------------------------------------------------------
// Planning (pure — the unit-test surface)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Canvas {
    pub w: u32,
    pub h: u32,
    pub fps: u32,
}

/// Floor to an even dimension (libx264 yuv420p requires even dims), min 2.
fn even_dim(d: u32) -> u32 {
    d.max(2) & !1
}

fn resolve_canvas(tl: &VideoTimeline, first_clip: Option<&MediaProbe>) -> Canvas {
    let (pw, ph, pf) = first_clip
        .map(|p| (p.width, p.height, p.fps))
        .unwrap_or((1280, 720, 24.0));
    let w = if tl.width >= 2 { tl.width } else { pw };
    let h = if tl.height >= 2 { tl.height } else { ph };
    let fps = if tl.fps >= 1 {
        tl.fps.min(120)
    } else {
        let f = pf.round() as u32;
        if f == 0 {
            24
        } else {
            f.min(120)
        }
    };
    Canvas {
        w: even_dim(w.min(MAX_CANVAS_EDGE)),
        h: even_dim(h.min(MAX_CANVAS_EDGE)),
        fps,
    }
}

/// Validate a color destined for a filtergraph: named colors and #RRGGBB only —
/// anything else could smuggle filter options.
fn safe_color(s: &str) -> Result<()> {
    let ok =
        !s.is_empty() && s.len() <= 32 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '#');
    if ok {
        Ok(())
    } else {
        Err(Error::other(format!(
            "invalid color {:?} — use a named color or #RRGGBB",
            s.chars().take(40).collect::<String>()
        )))
    }
}

/// ffmpeg's hex color spelling is `0xRRGGBB`; accept the web `#RRGGBB` form.
fn ffmpeg_color(s: &str) -> String {
    match s.strip_prefix('#') {
        Some(hex) => format!("0x{hex}"),
        None => s.to_string(),
    }
}

/// Clip lead filter — the cutting-room normalization recipe (aspect-fit onto
/// the canvas, pad the remainder, unify frame rate and pixel format), with
/// optional speed retiming. Every clip segment passes through this — which is
/// what makes the later `-c copy` concat valid. `setpts`
/// runs before the `fps` resample so the output stays constant-frame-rate.
fn clip_lead(c: Canvas, speed: f64) -> String {
    let setpts = if (speed - 1.0).abs() > 1e-9 {
        format!("setpts=PTS/{speed:.3},")
    } else {
        String::new()
    };
    format!(
        "scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2,{setpts}fps={fps},format=yuv420p",
        w = c.w,
        h = c.h,
        fps = c.fps
    )
}

/// Still lead — the Ken-Burns recipe: cover-scale + crop to 2× canvas (headroom
/// for the zoom window), then `zoompan` over ONE input frame (never `-loop 1`),
/// linear zoom `from`→`to`, center-locked, emitting exactly `frames` frames at
/// canvas size and rate.
fn still_lead(c: Canvas, zoom_from: f64, zoom_to: f64, frames: u32) -> String {
    let (w2, h2) = (c.w * 2, c.h * 2);
    format!(
        "scale={w2}:{h2}:force_original_aspect_ratio=increase,crop={w2}:{h2},\
         zoompan=z='{zf:.4}+({zt:.4}-{zf:.4})*on/{frames}':d={frames}:\
         x='iw/2-(iw/zoom/2)':y='ih/2-(ih/zoom/2)':s={w}x{h}:fps={fps},format=yuv420p",
        w = c.w,
        h = c.h,
        fps = c.fps,
        zf = zoom_from,
        zt = zoom_to,
    )
}

/// Letterbox bar geometry for one segment.
#[derive(Debug, Clone, PartialEq)]
struct LetterboxSpec {
    /// Bar height fraction of canvas height (each bar), 0–0.45.
    frac: f64,
    /// Reveal window in master-clock seconds (0 = static bars).
    reveal_s: f64,
    /// This segment's master-clock offset (drives the reveal expression).
    master_off: f64,
}

/// The bar-height expression: static `H*frac`, or — inside the reveal window —
/// bars opening from fully closed (`H/2`) down to their resting height.
/// Segment-local `t` is offset onto the master clock.
fn letterbox_height_expr(lb: &LetterboxSpec, canvas: Canvas) -> String {
    let fh = (lb.frac * canvas.h as f64).round();
    if lb.reveal_s <= 0.0 || lb.master_off >= lb.reveal_s {
        return format!("{fh}");
    }
    let h2 = canvas.h as f64 / 2.0;
    format!(
        "max({fh}\\,{h2}*(1-min((t+{off:.3})/{r:.3}\\,1)))",
        off = lb.master_off,
        r = lb.reveal_s
    )
}

fn letterbox_filters(lb: &LetterboxSpec, canvas: Canvas) -> Vec<String> {
    let h = letterbox_height_expr(lb, canvas);
    vec![
        format!("drawbox=x=0:y=0:w=iw:h='{h}':color=black:t=fill"),
        format!("drawbox=x=0:y='ih-({h})':w=iw:h='{h}':color=black:t=fill"),
    ]
}

#[derive(Debug, Clone)]
struct SegmentPlan {
    kind: SegmentKind,
    /// Source file (clip/still); None for cards.
    src: Option<PathBuf>,
    in_s: f64,
    /// Source seconds read (clip; = dur × speed).
    src_window: f64,
    /// Output seconds on the master clock (frame-quantized).
    dur: f64,
    /// Offset of this segment on the master clock.
    start_master: f64,
    has_audio: bool,
    gain_db: f64,
    speed: f64,
    zoom_from: f64,
    zoom_to: f64,
    /// Resolved card background (ffmpeg spelling).
    card_color: String,
    /// Segment-local captions with fontsize/color already resolved.
    captions: Vec<TextOverlay>,
    fade_in_s: f64,
    fade_out_s: f64,
    fade_in_color: &'static str,
    fade_out_color: &'static str,
    /// Cross-segment ffmpeg `xfade` transition `(kind, dur_s)` from `i - 1` → `i`.
    xfade_in: Option<(String, f64)>,
    letterbox: Option<LetterboxSpec>,
    /// Resolved segment-local musical-event Post-FX (if configured).
    fx: Option<ResolvedClipFx>,
}

#[derive(Debug, Clone, PartialEq)]
struct ResolvedClipFx {
    shift_px: i32,
    vshift_px: i32,
    contrast: f64,
    saturation: f64,
    window_s: f64,
    trigger_times_s: Vec<f64>,
}

/// Project a master-clock overlay into one segment's local time; None when the
/// overlay does not intersect the segment.
fn overlay_in_segment(ov: &TextOverlay, seg_start: f64, seg_dur: f64) -> Option<TextOverlay> {
    let a = ov.start_s.max(seg_start);
    let b = ov.end_s.min(seg_start + seg_dur);
    if b - a <= 0.001 {
        return None;
    }
    let mut local = ov.clone();
    local.start_s = a - seg_start;
    local.end_s = b - seg_start;
    Some(local)
}

/// Resolve a caption's inherited fields against the style block and validate
/// the color for filtergraph safety.
fn resolve_caption(ov: &TextOverlay, style: &CraftStyle) -> Result<TextOverlay> {
    let mut c = ov.clone();
    if c.fontsize == 0 {
        c.fontsize = if style.caption_fontsize > 0 {
            style.caption_fontsize
        } else {
            28
        };
    }
    if c.color.is_empty() {
        c.color = if style.caption_color.is_empty() {
            "white".into()
        } else {
            style.caption_color.clone()
        };
    }
    safe_color(&c.color)?;
    c.color = ffmpeg_color(&c.color);
    Ok(c)
}

/// Quantize a duration to the canvas frame grid (min one frame) — segment
/// encodes emit whole frames, and the master clock must agree with them.
fn quantize(dur: f64, fps: u32) -> f64 {
    let frames = (dur * fps as f64).round().max(1.0);
    frames / fps as f64
}

/// Look ahead to segment `i + 1`'s incoming transition; returns the quantized
/// overlap duration when it is an ffmpeg `xfade` (not `cut`/`dip_black`/`flash_white`).
fn next_xfade_overlap_s(tl: &VideoTimeline, style: &CraftStyle, i: usize, fps: u32) -> Option<f64> {
    let next = tl.clips.get(i + 1)?;
    let tr = next
        .transition
        .as_ref()
        .or(style.default_transition.as_ref())?;
    let kind = tr.kind.trim().to_ascii_lowercase();
    if XFADE_TRANSITIONS.contains(&kind.as_str())
        && tr.dur_s.is_finite()
        && (0.05..=2.0).contains(&tr.dur_s)
    {
        Some(quantize(tr.dur_s, fps))
    } else {
        None
    }
}

/// Build the segment plan from probed sources. Durations come from ffprobe or
/// explicit `dur_s` — there is no fallback constant. Errors are honest.
fn plan_segments(
    tl: &VideoTimeline,
    sources: &[(Option<PathBuf>, &TimelineClip)],
    probes: &[Option<MediaProbe>],
    canvas: Canvas,
) -> Result<(Vec<SegmentPlan>, f64)> {
    if tl.version > TIMELINE_VERSION {
        return Err(Error::other(format!(
            "timeline version {} is newer than this engine (max {TIMELINE_VERSION})",
            tl.version
        )));
    }
    if sources.is_empty() {
        return Err(Error::other("timeline has no segments"));
    }
    if sources.len() > MAX_SEGMENTS {
        return Err(Error::other(format!(
            "timeline has {} segments; max is {MAX_SEGMENTS}",
            sources.len()
        )));
    }
    let style = tl.style.clone().unwrap_or_default();
    if !(0.0..=0.45).contains(&style.letterbox_frac) {
        return Err(Error::other(
            "style.letterbox_frac must be between 0 and 0.45",
        ));
    }
    let letterbox_on = style.letterbox_frac > 0.0 || style.letterbox_reveal_s > 0.0;

    let mut plans: Vec<SegmentPlan> = Vec::with_capacity(sources.len());
    let mut cursor = 0.0f64;
    let mut pending_xfade_cap: Option<f64> = None;
    let last = sources.len() - 1;
    for (i, ((path, clip), probe)) in sources.iter().zip(probes).enumerate() {
        if !(0.5..=2.0).contains(&clip.speed) {
            return Err(Error::other(format!(
                "segment {i}: speed {:.2} out of range (0.5–2.0)",
                clip.speed
            )));
        }
        if clip.kind != SegmentKind::Clip && (clip.speed - 1.0).abs() > 1e-9 {
            return Err(Error::other(format!(
                "segment {i}: speed applies to clip segments only"
            )));
        }
        if clip.kind != SegmentKind::Still
            && ((clip.zoom_from - 1.0).abs() > 1e-9 || (clip.zoom_to - 1.0).abs() > 1e-9)
        {
            return Err(Error::other(format!(
                "segment {i}: zoom applies to still segments only"
            )));
        }
        let next_pad = if tl.auto_pad_xfade {
            next_xfade_overlap_s(tl, &style, i, canvas.fps)
        } else {
            None
        };
        let mut next_xfade_cap: Option<f64> = None;
        let (dur, src_window, has_audio) = match clip.kind {
            SegmentKind::Clip => {
                let probe = probe
                    .as_ref()
                    .ok_or_else(|| Error::other(format!("segment {i}: missing probe for clip")))?;
                let in_s = clip.in_s.max(0.0);
                let base_end = if clip.out_s > in_s {
                    clip.out_s.min(probe.duration_s)
                } else {
                    probe.duration_s
                };
                let src_end = if let Some(pad_s) = next_pad {
                    if clip.out_s > in_s {
                        // Reserve 40 ms safety margin below probed EOF so ffmpeg xfade never clamps.
                        let safe_cap = (probe.duration_s - 0.04).max(base_end);
                        let padded = (base_end + pad_s * clip.speed).min(safe_cap);
                        let actual_pad = ((padded - base_end) / clip.speed).max(0.0);
                        if actual_pad + 1e-4 < pad_s {
                            next_xfade_cap = Some(actual_pad);
                        }
                        padded
                    } else {
                        base_end
                    }
                } else {
                    base_end
                };
                let window = src_end - in_s;
                if window <= 0.05 {
                    return Err(Error::other(format!(
                        "segment {i} ({}): empty window — in_s {:.3} / out_s {:.3} against source duration {:.3}",
                        clip.job_id, clip.in_s, clip.out_s, probe.duration_s
                    )));
                }
                (
                    quantize(window / clip.speed, canvas.fps),
                    window,
                    probe.has_audio,
                )
            }
            SegmentKind::Still | SegmentKind::Card => {
                if clip.dur_s <= 0.05 {
                    return Err(Error::other(format!(
                        "segment {i}: {} segments need dur_s",
                        if clip.kind == SegmentKind::Still {
                            "still"
                        } else {
                            "card"
                        }
                    )));
                }
                if clip.dur_s > MAX_STILL_CARD_DUR_S {
                    return Err(Error::other(format!(
                        "segment {i}: dur_s {:.1}s exceeds the {MAX_STILL_CARD_DUR_S}s still/card cap",
                        clip.dur_s
                    )));
                }
                if clip.kind == SegmentKind::Still
                    && !((1.0..=3.0).contains(&clip.zoom_from)
                        && (1.0..=3.0).contains(&clip.zoom_to))
                {
                    return Err(Error::other(format!(
                        "segment {i}: zoom must be between 1.0 and 3.0"
                    )));
                }
                let eff_dur = if let Some(pad_s) = next_pad {
                    (clip.dur_s + pad_s).min(MAX_STILL_CARD_DUR_S)
                } else {
                    clip.dur_s
                };
                (quantize(eff_dur, canvas.fps), 0.0, false)
            }
        };
        let prev_xfade_cap = pending_xfade_cap.take();
        pending_xfade_cap = next_xfade_cap;
        let card_color = if clip.kind == SegmentKind::Card {
            let c = if !clip.card_color.is_empty() {
                clip.card_color.clone()
            } else if !style.card_bg.is_empty() {
                style.card_bg.clone()
            } else {
                "black".into()
            };
            safe_color(&c)?;
            ffmpeg_color(&c)
        } else {
            String::new()
        };

        // Validate & plan optional incoming transition from segment i - 1 -> i.
        // Segments i > 0 inherit `style.default_transition` when their own
        // `transition` is omitted; an explicit `kind: "cut"` overrides to a hard cut.
        let mut fade_in_s = if i == 0 { tl.video_fade_in_s } else { 0.0 };
        let mut fade_in_color: &'static str = "black";
        let mut xfade_in: Option<(String, f64)> = None;
        let effective_transition = clip.transition.as_ref().or(if i > 0 {
            style.default_transition.as_ref()
        } else {
            None
        });
        if let Some(tr) = effective_transition {
            let kind = tr.kind.trim().to_ascii_lowercase();
            if kind != "cut" {
                if i == 0 {
                    return Err(Error::other(
                        "segment 0 cannot have an incoming transition (use video_fade_in_s)",
                    ));
                }
                if !tr.dur_s.is_finite() || !(0.05..=2.0).contains(&tr.dur_s) {
                    return Err(Error::other(format!(
                        "segment {i}: transition dur_s must be 0.05–2.0s (got {})",
                        tr.dur_s
                    )));
                }
                let prev_dur = plans[i - 1].dur;
                match kind.as_str() {
                    "dip_black" | "flash_white" => {
                        let color = if kind == "flash_white" {
                            "white"
                        } else {
                            "black"
                        };
                        let half = quantize(
                            (tr.dur_s * 0.5).min(prev_dur * 0.4).min(dur * 0.4),
                            canvas.fps,
                        );
                        plans[i - 1].fade_out_s = plans[i - 1].fade_out_s.max(half);
                        plans[i - 1].fade_out_color = color;
                        fade_in_s = fade_in_s.max(half);
                        fade_in_color = color;
                    }
                    other if XFADE_TRANSITIONS.contains(&other) => {
                        let raw_td = match prev_xfade_cap {
                            Some(cap) if cap < tr.dur_s => cap,
                            _ => tr.dur_s,
                        };
                        if raw_td >= 0.05 {
                            let td = quantize(raw_td, canvas.fps);
                            let max_allowed = prev_dur.min(dur) * 0.45;
                            if td > max_allowed + 1e-6 {
                                return Err(Error::other(format!(
                                    "segment {i}: xfade dur_s {td:.3}s exceeds 45% of adjacent clip length (max {max_allowed:.3}s)"
                                )));
                            }
                            cursor = (cursor - td).max(0.0);
                            xfade_in = Some((other.to_string(), td));
                        }
                    }
                    other => {
                        return Err(Error::other(format!(
                            "segment {i}: unsupported transition kind {:?} (use cut, dip_black, flash_white, or an ffmpeg xfade name such as fade/dissolve/wipeleft/smoothleft)",
                            other
                        )));
                    }
                }
            }
        }

        let mut captions: Vec<TextOverlay> = Vec::new();
        for cap in clip.captions.iter().filter(|c| c.end_s - c.start_s > 0.001) {
            captions.push(resolve_caption(cap, &style)?);
        }
        for ov in &tl.overlays {
            if let Some(local) = overlay_in_segment(ov, cursor, dur) {
                captions.push(resolve_caption(&local, &style)?);
            }
        }
        if captions.len() > MAX_CAPTIONS_PER_SEGMENT {
            return Err(Error::other(format!(
                "segment {i}: {} captions exceed the per-segment cap of {MAX_CAPTIONS_PER_SEGMENT}",
                captions.len()
            )));
        }

        plans.push(SegmentPlan {
            kind: clip.kind,
            src: path.clone(),
            in_s: clip.in_s.max(0.0),
            src_window,
            dur,
            start_master: cursor,
            has_audio,
            gain_db: clip.gain_db,
            speed: clip.speed,
            zoom_from: clip.zoom_from,
            zoom_to: clip.zoom_to,
            card_color,
            captions,
            fade_in_s,
            fade_out_s: if i == last { tl.video_fade_out_s } else { 0.0 },
            fade_in_color,
            fade_out_color: "black",
            xfade_in,
            letterbox: letterbox_on.then_some(LetterboxSpec {
                frac: style.letterbox_frac,
                reveal_s: style.letterbox_reveal_s,
                master_off: cursor,
            }),
            fx: None,
        });
        cursor += dur;
    }
    if cursor > MAX_MASTER_DUR_S {
        return Err(Error::other(format!(
            "timeline is {cursor:.1}s; max assembled duration is {MAX_MASTER_DUR_S}s"
        )));
    }
    Ok((plans, cursor))
}

// ---------------------------------------------------------------------------
// ffmpeg argument builders (pure)
// ---------------------------------------------------------------------------

/// Every ffmpeg invocation starts here — `-nostdin` is non-negotiable (a craft
/// render must never pause a headless node waiting for console input).
fn base_args() -> Vec<String> {
    ["-nostdin", "-y", "-hide_banner", "-loglevel", "error"]
        .into_iter()
        .map(String::from)
        .collect()
}

/// Build optional musical-event Post-FX filter stages (`rgbashift` + `eq`)
/// firing strictly on the resolved peak timestamps.
fn clip_fx_filters(fx: &ResolvedClipFx, seg_dur: f64) -> Vec<String> {
    if fx.trigger_times_s.is_empty() {
        return Vec::new();
    }
    let half = fx.window_s * 0.5;
    let terms: Vec<String> = fx
        .trigger_times_s
        .iter()
        .filter_map(|&t| {
            let a = (t - half).max(0.0);
            let b = (t + half).min(seg_dur);
            (b - a > 0.01).then(|| format!("between(t\\,{a:.3}\\,{b:.3})"))
        })
        .collect();
    if terms.is_empty() {
        return Vec::new();
    }
    let enable = terms.join("+");
    vec![
        format!(
            "rgbashift=rh={}:bh=-{}:gv={}:edge=smear:enable='{enable}'",
            fx.shift_px, fx.shift_px, fx.vshift_px
        ),
        format!(
            "eq=contrast={:.3}:saturation={:.3}:enable='{enable}'",
            fx.contrast, fx.saturation
        ),
    ]
}

/// Pure-Rust spectral-flux onset peak picker over 16 kHz mono signed 16-bit PCM.
///
/// Computes per-25ms-hop RMS energy + high-frequency first-difference energy,
/// extracts positive onset novelty (`max(0, dE) + 0.6 * max(0, dHF)`), and
/// greedily selects up to `max_peaks` strongest local maxima separated by at
/// least `min_gap_s` seconds (skipping `margin_s` at clip edges so transitions
/// stay clean).
pub fn pick_spectral_flux_peaks(
    pcm: &[i16],
    sample_rate: u32,
    max_peaks: usize,
    min_gap_s: f64,
    margin_s: f64,
) -> Vec<f64> {
    if pcm.is_empty() || sample_rate == 0 || max_peaks == 0 {
        return Vec::new();
    }
    let hop = ((sample_rate as f64) * 0.025).round().max(1.0) as usize;
    let n_hops = pcm.len() / hop;
    if n_hops < 3 {
        return Vec::new();
    }
    let mut rms = Vec::with_capacity(n_hops);
    let mut hf = Vec::with_capacity(n_hops);
    for h in 0..n_hops {
        let slice = &pcm[h * hop..(h + 1) * hop];
        let mut sum_sq = 0.0f64;
        let mut sum_diff = 0.0f64;
        let mut prev = f64::from(slice[0]) / 32768.0;
        for &s in slice {
            let v = f64::from(s) / 32768.0;
            sum_sq += v * v;
            sum_diff += (v - prev).abs();
            prev = v;
        }
        let n = slice.len() as f64;
        rms.push((sum_sq / n).sqrt());
        hf.push(sum_diff / n);
    }

    let mut novelty = vec![0.0f64; n_hops];
    for h in 1..n_hops {
        let de = (rms[h] - rms[h - 1]).max(0.0);
        let dhf = (hf[h] - hf[h - 1]).max(0.0);
        novelty[h] = de + 0.6 * dhf;
    }

    let total_s = (pcm.len() as f64) / (sample_rate as f64);
    let hop_s = (hop as f64) / (sample_rate as f64);
    let mean = novelty.iter().sum::<f64>() / (n_hops as f64);
    let var = novelty.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (n_hops as f64);
    let threshold = mean + var.sqrt() * 0.75;

    let mut candidates: Vec<(f64, f64)> = Vec::new();
    for h in 1..(n_hops - 1) {
        let v = novelty[h];
        if v <= threshold || v < novelty[h - 1] || v < novelty[h + 1] {
            continue;
        }
        let t = (h as f64 + 0.5) * hop_s;
        if t < margin_s || t > total_s - margin_s {
            continue;
        }
        candidates.push((t, v));
    }
    candidates.sort_by(|a, b| b.1.total_cmp(&a.1));

    let mut picked: Vec<f64> = Vec::new();
    for (t, _) in candidates {
        if picked.len() >= max_peaks {
            break;
        }
        if picked.iter().all(|&p| (p - t).abs() >= min_gap_s) {
            picked.push((t * 1000.0).round() / 1000.0);
        }
    }
    picked.sort_by(|a, b| a.total_cmp(b));
    picked
}

/// Stream a mono 16 kHz PCM window from an audio/video file via ffmpeg and pick
/// its top musical onset transients.
fn detect_audio_onset_peaks(
    audio_path: &Path,
    start_s: f64,
    dur_s: f64,
    max_peaks: usize,
    min_gap_s: f64,
) -> Result<Vec<f64>> {
    let output = crate::subprocess::run_ffmpeg_bounded(
        [
            "-nostdin",
            "-hide_banner",
            "-loglevel",
            "error",
            "-ss",
            &format!("{:.3}", start_s.max(0.0)),
            "-t",
            &format!("{:.3}", dur_s.max(0.1)),
            "-i",
            &audio_path.display().to_string(),
            "-ac",
            "1",
            "-ar",
            "16000",
            "-f",
            "s16le",
            "pipe:1",
        ],
        Duration::from_secs(60),
        crate::subprocess::PCM_MAX_STDOUT_BYTES,
    )?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        return Err(Error::other(format!(
            "onset ffmpeg decode failed for {}: {}",
            audio_path.display(),
            err.trim()
        )));
    }
    let raw = &output.stdout;
    let mut pcm = Vec::with_capacity(raw.len() / 2);
    for chunk in raw.as_chunks::<2>().0 {
        pcm.push(i16::from_le_bytes(*chunk));
    }
    Ok(pick_spectral_flux_peaks(
        &pcm, 16_000, max_peaks, min_gap_s, 0.35,
    ))
}

fn resolve_clip_fx(
    seg_idx: usize,
    spec: &ClipFxSpec,
    plan: &SegmentPlan,
    music: Option<(&Path, &AudioTrack)>,
) -> Result<ResolvedClipFx> {
    let preset = spec.preset.trim().to_ascii_lowercase();
    let (def_shift, def_vshift, def_contrast, def_sat) = match preset.as_str() {
        "" | "chromatic_breath" => (4, 1, 1.05, 1.06),
        "rave_prism" => (7, 2, 1.08, 1.12),
        "custom" => (5, 1, 1.06, 1.08),
        other => {
            return Err(Error::other(format!(
                "segment {seg_idx}: unsupported fx.preset {:?} (use chromatic_breath, rave_prism, or custom)",
                other
            )));
        }
    };
    let shift_px = spec.shift_px.unwrap_or(def_shift);
    if !(1..=24).contains(&shift_px) {
        return Err(Error::other(format!(
            "segment {seg_idx}: fx.shift_px must be 1..=24 (got {shift_px})"
        )));
    }
    let contrast = spec.contrast.unwrap_or(def_contrast);
    if !contrast.is_finite() || !(0.8..=1.5).contains(&contrast) {
        return Err(Error::other(format!(
            "segment {seg_idx}: fx.contrast must be 0.8..=1.5 (got {contrast})"
        )));
    }
    let saturation = spec.saturation.unwrap_or(def_sat);
    if !saturation.is_finite() || !(0.5..=2.0).contains(&saturation) {
        return Err(Error::other(format!(
            "segment {seg_idx}: fx.saturation must be 0.5..=2.0 (got {saturation})"
        )));
    }
    if !spec.window_s.is_finite() || !(0.06..=0.80).contains(&spec.window_s) {
        return Err(Error::other(format!(
            "segment {seg_idx}: fx.window_s must be 0.06..=0.80 (got {})",
            spec.window_s
        )));
    }
    if !spec.min_gap_s.is_finite() || !(0.2..=30.0).contains(&spec.min_gap_s) {
        return Err(Error::other(format!(
            "segment {seg_idx}: fx.min_gap_s must be 0.2..=30.0 (got {})",
            spec.min_gap_s
        )));
    }
    if !(1..=16).contains(&spec.max_peaks) {
        return Err(Error::other(format!(
            "segment {seg_idx}: fx.max_peaks must be 1..=16 (got {})",
            spec.max_peaks
        )));
    }

    let trigger_times_s = if !spec.trigger_times_s.is_empty() {
        let mut ts: Vec<f64> = spec
            .trigger_times_s
            .iter()
            .copied()
            .filter(|t| t.is_finite() && *t >= 0.0 && *t < plan.dur)
            .collect();
        ts.sort_by(|a, b| a.total_cmp(b));
        ts.truncate(16);
        ts
    } else if let Some((music_path, music_tr)) = music {
        // Account for delayed music beds (`music_tr.start_s > plan.start_master`) so
        // segment-local FX triggers align accurately to the master-clock audio offset!
        let seg_offset = (music_tr.start_s - plan.start_master).max(0.0);
        if seg_offset >= plan.dur - 0.1 {
            Vec::new()
        } else {
            let audio_start =
                (music_tr.in_s + (plan.start_master - music_tr.start_s).max(0.0)).max(0.0);
            let window = (plan.dur - seg_offset).max(0.1);
            detect_audio_onset_peaks(
                music_path,
                audio_start,
                window,
                spec.max_peaks,
                spec.min_gap_s,
            )?
            .into_iter()
            .map(|t| ((t + seg_offset) * 1000.0).round() / 1000.0)
            .filter(|&t| t >= 0.0 && t < plan.dur)
            .collect()
        }
    } else if plan.has_audio {
        if let Some(src) = &plan.src {
            let spd = plan.speed.clamp(0.5, 2.0);
            detect_audio_onset_peaks(
                src,
                plan.in_s,
                plan.src_window,
                spec.max_peaks,
                spec.min_gap_s * spd,
            )?
            .into_iter()
            .map(|t_src| ((t_src / spd) * 1000.0).round() / 1000.0)
            .filter(|&t| t >= 0.0 && t < plan.dur)
            .collect()
        } else {
            Vec::new()
        }
    } else {
        Vec::new()
    };

    Ok(ResolvedClipFx {
        shift_px,
        vshift_px: def_vshift.min(shift_px),
        contrast,
        saturation,
        window_s: spec.window_s,
        trigger_times_s,
    })
}

fn segment_vf(plan: &SegmentPlan, canvas: Canvas) -> String {
    let mut vf = vec![match plan.kind {
        SegmentKind::Clip => clip_lead(canvas, plan.speed),
        SegmentKind::Still => still_lead(
            canvas,
            plan.zoom_from,
            plan.zoom_to,
            (plan.dur * canvas.fps as f64).round() as u32,
        ),
        // the lavfi color source is already canvas-sized at canvas rate
        SegmentKind::Card => "format=yuv420p".to_string(),
    }];
    if let Some(lb) = &plan.letterbox {
        vf.extend(letterbox_filters(lb, canvas));
    }
    if let Some(fx) = &plan.fx {
        vf.extend(clip_fx_filters(fx, plan.dur));
    }
    for cap in &plan.captions {
        let escaped = escape_drawtext(&cap.text);
        let x_expr = if cap.x < 0 {
            "(w-text_w)/2".to_string()
        } else {
            cap.x.to_string()
        };
        let y_expr = if cap.y < 0 {
            format!("h-text_h-{}", cap.y.saturating_neg())
        } else {
            cap.y.to_string()
        };
        let box_part = if cap.bg_box {
            ":box=1:boxcolor=black@0.55:boxborderw=10"
        } else {
            ""
        };
        vf.push(format!(
            "drawtext=text='{escaped}':expansion=none:x={x_expr}:y={y_expr}:fontsize={}:fontcolor={}:borderw=2:bordercolor=black{box_part}:enable='between(t\\,{:.3}\\,{:.3})'",
            cap.fontsize, cap.color, cap.start_s, cap.end_s
        ));
    }
    if plan.fade_in_s > 0.0 {
        if plan.fade_in_color == "black" {
            vf.push(format!("fade=t=in:st=0:d={:.3}", plan.fade_in_s));
        } else {
            vf.push(format!(
                "fade=t=in:st=0:d={:.3}:c={}",
                plan.fade_in_s, plan.fade_in_color
            ));
        }
    }
    if plan.fade_out_s > 0.0 {
        let st = (plan.dur - plan.fade_out_s).max(0.0);
        if plan.fade_out_color == "black" {
            vf.push(format!("fade=t=out:st={st:.3}:d={:.3}", plan.fade_out_s));
        } else {
            vf.push(format!(
                "fade=t=out:st={st:.3}:d={:.3}:c={}",
                plan.fade_out_s, plan.fade_out_color
            ));
        }
    }
    // Always clamp back to yuv420p + SAR 1:1 at the tail of the filtergraph:
    // filters like `fade=c=white` promote frames to yuv444p/RGB, which would
    // otherwise encode as High 4:4:4 Predictive and force VLC/hardware decoders
    // to re-init the video surface across `-c copy` concat joins.
    vf.push("setsar=1,format=yuv420p".to_string());
    vf.join(",")
}

/// One normalized, **silent** segment. A fixed track timescale keeps every
/// segment's mp4 timebase identical — belt-and-braces for the `-c copy` concat.
fn segment_args(plan: &SegmentPlan, canvas: Canvas, out: &Path) -> Vec<String> {
    let mut args = base_args();
    match plan.kind {
        SegmentKind::Clip => {
            let src = plan.src.as_ref().expect("clip has src");
            if plan.in_s > 0.0 {
                args.extend(["-ss".into(), format!("{:.3}", plan.in_s)]);
            }
            args.extend(["-i".into(), src.display().to_string()]);
            // -t after -i is OUTPUT duration. After setpts=PTS/speed the
            // output length is plan.dur, not the source window.
            args.extend(["-t".into(), format!("{:.3}", plan.dur)]);
            args.extend(["-vf".into(), segment_vf(plan, canvas)]);
        }
        SegmentKind::Still => {
            let src = plan.src.as_ref().expect("still has src");
            let frames = (plan.dur * canvas.fps as f64).round() as u32;
            args.extend(["-i".into(), src.display().to_string()]);
            args.extend(["-vf".into(), segment_vf(plan, canvas)]);
            args.extend(["-frames:v".into(), frames.to_string()]);
        }
        SegmentKind::Card => {
            args.extend(["-t".into(), format!("{:.3}", plan.dur)]);
            args.extend([
                "-f".into(),
                "lavfi".into(),
                "-i".into(),
                format!(
                    "color=c={}:s={}x{}:r={}",
                    plan.card_color, canvas.w, canvas.h, canvas.fps
                ),
            ]);
            args.extend(["-vf".into(), segment_vf(plan, canvas)]);
        }
    }
    args.extend([
        "-an".into(),
        "-pix_fmt".into(),
        "yuv420p".into(),
        "-c:v".into(),
        "libx264".into(),
        "-profile:v".into(),
        "high".into(),
        "-preset".into(),
        "veryfast".into(),
        "-crf".into(),
        "23".into(),
        "-video_track_timescale".into(),
        "90000".into(),
        out.display().to_string(),
    ]);
    args
}

fn concat_args(list_path: &Path, out: &Path) -> Vec<String> {
    let mut args = base_args();
    args.extend([
        "-f".into(),
        "concat".into(),
        "-safe".into(),
        "0".into(),
        "-i".into(),
        list_path.display().to_string(),
        "-c".into(),
        "copy".into(),
        "-movflags".into(),
        "+faststart".into(),
        out.display().to_string(),
    ]);
    args
}

/// Build an ffmpeg `xfade` filtergraph chaining `inputs.len() >= 2` normalized
/// silent video clips, where `joins[k]` gives `(transition_name, dur_s)` between
/// clip `k` and clip `k + 1`, and `durs[k]` is clip `k`'s real probed duration.
/// Normalizes timebase + PTS per input (`settb=AVTB,fps=…,setpts=PTS-STARTPTS`)
/// so `xfade` never drops or freezes frames at boundaries.
fn xfade_filter_graph(durs: &[f64], joins: &[(String, f64)], fps: u32) -> String {
    debug_assert_eq!(durs.len(), joins.len() + 1);
    let mut parts = Vec::with_capacity(durs.len() + joins.len());
    for idx in 0..durs.len() {
        parts.push(format!(
            "[{idx}:v]settb=AVTB,fps={fps},setsar=1,format=yuv420p,setpts=PTS-STARTPTS[in{idx}]"
        ));
    }
    let mut running_dur = durs[0];
    let mut prev_label = "[in0]".to_string();
    for (idx, (kind, td)) in joins.iter().enumerate() {
        let offset = (running_dur - td).max(0.0);
        let next_in = format!("[in{}]", idx + 1);
        let out_label = if idx + 1 == joins.len() {
            "[vout]".to_string()
        } else {
            format!("[vx{idx}]")
        };
        parts.push(format!(
            "{prev_label}{next_in}xfade=transition={kind}:duration={td:.3}:offset={offset:.3}{out_label}"
        ));
        running_dur = offset + durs[idx + 1];
        prev_label = out_label;
    }
    parts.join(";")
}

fn xfade_args(inputs: &[PathBuf], filter: &str, canvas: Canvas, out: &Path) -> Vec<String> {
    let mut args = base_args();
    for p in inputs {
        args.extend(["-i".into(), p.display().to_string()]);
    }
    args.extend([
        "-filter_complex".into(),
        filter.into(),
        "-map".into(),
        "[vout]".into(),
        "-an".into(),
        "-r".into(),
        canvas.fps.to_string(),
        "-pix_fmt".into(),
        "yuv420p".into(),
        "-c:v".into(),
        "libx264".into(),
        "-profile:v".into(),
        "high".into(),
        "-preset".into(),
        "veryfast".into(),
        "-crf".into(),
        "23".into(),
        "-video_track_timescale".into(),
        "90000".into(),
        "-movflags".into(),
        "+faststart".into(),
        out.display().to_string(),
    ]);
    args
}

/// Assemble a contiguous run of xfade-linked segments in bounded batches of up to
/// 12 inputs per ffmpeg process so memory stays low even on long music videos.
fn render_xfade_run(
    run_paths: &[PathBuf],
    run_durs: &[f64],
    run_joins: &[(String, f64)],
    canvas: Canvas,
    work: &Path,
    run_idx: usize,
) -> Result<PathBuf> {
    const MAX_BATCH: usize = 12;
    if run_paths.len() == 1 {
        return Ok(run_paths[0].clone());
    }
    // Probe real encoded durations so xfade offsets never drift by even 1 frame.
    let actual_durs: Vec<f64> = run_paths
        .iter()
        .zip(run_durs.iter())
        .map(|(p, &fallback)| {
            probe_media(p)
                .ok()
                .map(|m| m.duration_s)
                .filter(|&d| d > 0.05)
                .unwrap_or(fallback)
        })
        .collect();

    let mut acc_path = run_paths[0].clone();
    let mut acc_dur = actual_durs[0];
    let mut pos = 1usize;
    let mut batch_idx = 0usize;

    while pos < run_paths.len() {
        let take = (MAX_BATCH - 1).min(run_paths.len() - pos);
        let mut batch_paths = Vec::with_capacity(take + 1);
        let mut batch_durs = Vec::with_capacity(take + 1);
        let mut batch_joins = Vec::with_capacity(take);
        batch_paths.push(acc_path.clone());
        batch_durs.push(acc_dur);
        for k in 0..take {
            let seg_i = pos + k;
            batch_paths.push(run_paths[seg_i].clone());
            batch_durs.push(actual_durs[seg_i]);
            batch_joins.push(run_joins[seg_i - 1].clone());
        }
        let filter = xfade_filter_graph(&batch_durs, &batch_joins, canvas.fps);
        let out = work.join(format!("xfade-r{run_idx}-b{batch_idx}.mp4"));
        run_ffmpeg(&xfade_args(&batch_paths, &filter, canvas, &out))?;

        let mut planned_dur = batch_durs[0];
        for (k, (_, td)) in batch_joins.iter().enumerate() {
            planned_dur = (planned_dur - td).max(0.0) + batch_durs[k + 1];
        }
        acc_dur = probe_media(&out)
            .ok()
            .map(|m| m.duration_s)
            .filter(|&d| d > 0.05)
            .unwrap_or(planned_dur);
        acc_path = out;
        pos += take;
        batch_idx += 1;
    }
    Ok(acc_path)
}

// ---------------------------------------------------------------------------
// Master-clock transparent RGBA image overlays (Nano Banana 3 layers / logos)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct ResolvedImageOverlay {
    src: PathBuf,
    start_s: f64,
    end_s: f64,
    x: i32,
    y: i32,
    x_end: Option<i32>,
    y_end: Option<i32>,
    width: Option<u32>,
    height: Option<u32>,
    opacity: f64,
    fade_in_s: f64,
    fade_out_s: f64,
}

/// Parse `"01ABC"`, `"library:01ABC"`, `"01ABC#2"`, or `"library:01ABC#2"` into
/// a validated `(job_id, asset_index)` pair.
fn parse_overlay_job_ref(raw: &str, explicit_index: Option<u32>) -> Result<(String, u32)> {
    let trimmed = raw.trim();
    let rest = trimmed.strip_prefix("library:").unwrap_or(trimmed);
    let (id, hash_idx) = match rest.split_once('#') {
        Some((id, idx_s)) => {
            let idx: u32 = idx_s.parse().map_err(|_| {
                Error::other(format!("invalid image_overlay asset index in {raw:?}"))
            })?;
            (id, Some(idx))
        }
        None => (rest, None),
    };
    if !crate::library::is_safe_asset_id(id) {
        return Err(Error::forbidden(format!(
            "invalid image_overlay job_id: {raw}"
        )));
    }
    Ok((id.to_string(), explicit_index.or(hash_idx).unwrap_or(0)))
}

fn plan_image_overlays(
    overlays: &[ImageOverlay],
    library_root: &Path,
    master_dur: f64,
) -> Result<Vec<ResolvedImageOverlay>> {
    if overlays.len() > MAX_IMAGE_OVERLAYS {
        return Err(Error::other(format!(
            "timeline has {} image_overlays; max is {MAX_IMAGE_OVERLAYS}",
            overlays.len()
        )));
    }
    let mut out = Vec::with_capacity(overlays.len());
    for (i, ov) in overlays.iter().enumerate() {
        let (job_id, asset_idx) = parse_overlay_job_ref(&ov.job_id, ov.asset_index)?;
        let path = crate::library::resolve_job_asset(library_root, &job_id, asset_idx).ok_or_else(
            || {
                Error::other(format!(
                    "image_overlay {i}: no local asset #{asset_idx} for job_id {job_id}"
                ))
            },
        )?;
        let ext = path_ext(&path);
        if !IMAGE_EXTS.contains(&ext.as_str()) && !is_animated_video_overlay(&path) {
            return Err(Error::other(format!(
                "image_overlay {i} ({job_id}#{asset_idx}) resolves to .{ext} — overlays require an image (PNG/WebP/JPEG/GIF) or alpha video (WebM/MOV/APNG)"
            )));
        }
        if !ov.opacity.is_finite() || !(0.0..=1.0).contains(&ov.opacity) {
            return Err(Error::other(format!(
                "image_overlay {i}: opacity must be 0.0..=1.0 (got {})",
                ov.opacity
            )));
        }
        if let Some(w) = ov.width {
            if w == 0 || w > MAX_CANVAS_EDGE {
                return Err(Error::other(format!(
                    "image_overlay {i}: width must be 1..={MAX_CANVAS_EDGE}"
                )));
            }
        }
        if let Some(h) = ov.height {
            if h == 0 || h > MAX_CANVAS_EDGE {
                return Err(Error::other(format!(
                    "image_overlay {i}: height must be 1..={MAX_CANVAS_EDGE}"
                )));
            }
        }
        let start_s = ov.start_s.max(0.0);
        let end_s = if ov.end_s > start_s {
            ov.end_s.min(master_dur)
        } else {
            master_dur
        };
        if end_s - start_s <= 0.001 {
            continue;
        }
        out.push(ResolvedImageOverlay {
            src: path,
            start_s,
            end_s,
            x: ov.x,
            y: ov.y,
            x_end: ov.x_end,
            y_end: ov.y_end,
            width: ov.width,
            height: ov.height,
            opacity: ov.opacity,
            fade_in_s: ov.fade_in_s.max(0.0),
            fade_out_s: ov.fade_out_s.max(0.0),
        });
    }
    Ok(out)
}

fn overlay_coord_expr(start_v: i32, end_v: Option<i32>, start_s: f64, end_s: f64) -> String {
    match end_v {
        Some(ev) if ev != start_v => {
            let span = (end_s - start_s).max(0.001);
            let delta = ev - start_v;
            format!("'{start_v}+({delta})*min(max((t-{start_s:.3})/{span:.3}\\,0)\\,1)'")
        }
        _ => start_v.to_string(),
    }
}

fn is_animated_video_overlay(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .as_deref(),
        Some("webm" | "mov" | "mp4" | "mkv")
    )
}

fn is_vp9_webm(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .as_deref(),
        Some("webm")
    )
}

/// Build an RGBA compositing filtergraph for master-clock transparent image
/// or animated alpha-video overlays (e.g. NB3 PNGs or `craft_svg` VP9 alpha `.webm`),
/// clamping cleanly back to `setsar=1,format=yuv420p[vout]` at the tail.
fn image_overlay_filter_graph(overlays: &[ResolvedImageOverlay]) -> String {
    debug_assert!(!overlays.is_empty());
    let mut parts: Vec<String> = Vec::with_capacity(overlays.len() * 2 + 2);
    // Composite in full-resolution RGBA so transparent edges (hair, glow, logos, HUDs)
    // stay razor sharp before the single final yuv420p clamp.
    parts.push("[0:v]format=rgba[base0]".to_string());
    let mut prev = "[base0]".to_string();
    for (k, ov) in overlays.iter().enumerate() {
        let input_idx = k + 1;
        let mut chain = if is_animated_video_overlay(&ov.src) {
            // Shift animated alpha-video timestamps onto the master clock at ov.start_s.
            format!(
                "[{input_idx}:v]setpts=PTS-STARTPTS+{:.3}/TB,format=rgba",
                ov.start_s
            )
        } else {
            format!("[{input_idx}:v]format=rgba")
        };
        match (ov.width, ov.height) {
            (Some(w), Some(h)) => chain.push_str(&format!(",scale={w}:{h}")),
            (Some(w), None) => chain.push_str(&format!(",scale={w}:-1")),
            (None, Some(h)) => chain.push_str(&format!(",scale=-1:{h}")),
            (None, None) => {}
        }
        if ov.opacity < 0.999 {
            chain.push_str(&format!(",colorchannelmixer=aa={:.3}", ov.opacity));
        }
        if ov.fade_in_s > 0.0 {
            chain.push_str(&format!(
                ",fade=t=in:st={:.3}:d={:.3}:alpha=1",
                ov.start_s, ov.fade_in_s
            ));
        }
        if ov.fade_out_s > 0.0 {
            let st = (ov.end_s - ov.fade_out_s).max(ov.start_s);
            chain.push_str(&format!(
                ",fade=t=out:st={st:.3}:d={:.3}:alpha=1",
                ov.fade_out_s
            ));
        }
        chain.push_str(&format!("[ov{k}]"));
        parts.push(chain);

        let x_expr = overlay_coord_expr(ov.x, ov.x_end, ov.start_s, ov.end_s);
        let y_expr = overlay_coord_expr(ov.y, ov.y_end, ov.start_s, ov.end_s);
        let next = format!("[comp{k}]");
        parts.push(format!(
            "{prev}[ov{k}]overlay=x={x_expr}:y={y_expr}:format=rgb:eof_action=pass:enable='between(t\\,{:.3}\\,{:.3})'{next}",
            ov.start_s, ov.end_s
        ));
        prev = next;
    }
    parts.push(format!("{prev}setsar=1,format=yuv420p[vout]"));
    parts.join(";")
}

fn image_overlay_args(
    master: &Path,
    overlays: &[ResolvedImageOverlay],
    canvas: Canvas,
    master_dur: f64,
    out: &Path,
) -> Vec<String> {
    let mut args = base_args();
    args.extend(["-i".into(), master.display().to_string()]);
    for ov in overlays {
        if is_animated_video_overlay(&ov.src) {
            if is_vp9_webm(&ov.src) {
                // Critical: ffmpeg's default VP9 decoder drops yuva420p alpha unless libvpx-vp9 is explicit!
                args.extend(["-c:v".into(), "libvpx-vp9".into()]);
            }
            args.extend(["-i".into(), ov.src.display().to_string()]);
        } else {
            args.extend([
                "-loop".into(),
                "1".into(),
                "-framerate".into(),
                canvas.fps.to_string(),
                "-t".into(),
                format!("{master_dur:.3}"),
                "-i".into(),
                ov.src.display().to_string(),
            ]);
        }
    }
    let filter = image_overlay_filter_graph(overlays);
    args.extend([
        "-filter_complex".into(),
        filter,
        "-map".into(),
        "[vout]".into(),
        "-an".into(),
        "-r".into(),
        canvas.fps.to_string(),
        "-pix_fmt".into(),
        "yuv420p".into(),
        "-c:v".into(),
        "libx264".into(),
        "-profile:v".into(),
        "high".into(),
        "-preset".into(),
        "veryfast".into(),
        "-crf".into(),
        "23".into(),
        "-video_track_timescale".into(),
        "90000".into(),
        "-movflags".into(),
        "+faststart".into(),
        out.display().to_string(),
    ]);
    args
}

/// One mixable audio source, placed on the master clock.
#[derive(Debug, Clone)]
struct AudioChain {
    /// ffmpeg input index (0 is the concatenated video).
    input: usize,
    gain_db: f64,
    delay_ms: u64,
    /// Speed retiming to match the video segment (1.0 = none).
    atempo: f64,
    /// Bed-local fades (music only; clips fade via the mix-level fades).
    fade_in_s: f64,
    fade_out_s: f64,
    /// Post-trim, post-atempo length of this source (fade-out anchor).
    local_len_s: f64,
}

/// The master-clock audio mix: every source is format-unified, speed-matched,
/// gained, placed with `adelay`, then mixed with `normalize=0` (load-bearing —
/// the default normalize=1 divides by input count and buries the mix).
fn audio_mix_filter(chains: &[AudioChain], master_dur: f64, fade_in: f64, fade_out: f64) -> String {
    let mut parts = Vec::with_capacity(chains.len() + 1);
    for c in chains {
        let mut f = format!(
            "[{}:a]aformat=sample_rates=48000:channel_layouts=stereo",
            c.input
        );
        if (c.atempo - 1.0).abs() > 1e-9 {
            f.push_str(&format!(",atempo={:.3}", c.atempo));
        }
        f.push_str(&format!(",volume={:.3}dB", c.gain_db));
        if c.fade_in_s > 0.0 {
            f.push_str(&format!(",afade=t=in:st=0:d={:.3}", c.fade_in_s));
        }
        if c.fade_out_s > 0.0 {
            let st = (c.local_len_s - c.fade_out_s).max(0.0);
            f.push_str(&format!(",afade=t=out:st={st:.3}:d={:.3}", c.fade_out_s));
        }
        f.push_str(&format!(",adelay={}:all=1[a{}]", c.delay_ms, c.input));
        parts.push(f);
    }
    let labels: String = chains.iter().map(|c| format!("[a{}]", c.input)).collect();
    let mut mix = format!(
        "{labels}amix=inputs={}:duration=longest:normalize=0",
        chains.len()
    );
    if fade_in > 0.0 {
        mix.push_str(&format!(",afade=t=in:st=0:d={fade_in:.3}"));
    }
    if fade_out > 0.0 {
        let st = (master_dur - fade_out).max(0.0);
        mix.push_str(&format!(",afade=t=out:st={st:.3}:d={fade_out:.3}"));
    }
    mix.push_str("[aout]");
    parts.push(mix);
    parts.join(";")
}

/// Mux pass: silent master video + all audio sources → final file. Video is
/// stream-copied; only audio is encoded, exactly once, on the master clock.
fn mux_args(
    master: &Path,
    audio_inputs: &[(PathBuf, f64, f64)],
    filter: &str,
    out: &Path,
) -> Vec<String> {
    let mut args = base_args();
    args.extend(["-i".into(), master.display().to_string()]);
    for (src, ss, t) in audio_inputs {
        if *ss > 0.0 {
            args.extend(["-ss".into(), format!("{ss:.3}")]);
        }
        args.extend(["-t".into(), format!("{t:.3}")]);
        args.extend(["-i".into(), src.display().to_string()]);
    }
    args.extend([
        "-filter_complex".into(),
        filter.into(),
        "-map".into(),
        "0:v".into(),
        "-map".into(),
        "[aout]".into(),
        "-c:v".into(),
        "copy".into(),
        "-c:a".into(),
        "aac".into(),
        "-b:a".into(),
        "192k".into(),
        "-movflags".into(),
        "+faststart".into(),
        out.display().to_string(),
    ]);
    args
}

// ---------------------------------------------------------------------------
// Loudness ship pass (two-pass EBU R128)
// ---------------------------------------------------------------------------

const LOUDNORM_TARGET: &str = "I=-16:TP=-1.5:LRA=11";

#[derive(Debug, Clone, PartialEq)]
struct LoudnormStats {
    input_i: f64,
    input_tp: f64,
    input_lra: f64,
    input_thresh: f64,
    target_offset: f64,
}

/// Extract the loudnorm JSON block that the measure pass prints on stderr.
fn parse_loudnorm_stats(stderr: &str) -> Result<LoudnormStats> {
    let start = stderr
        .rfind('{')
        .ok_or_else(|| Error::other("loudnorm measure: no JSON in ffmpeg output"))?;
    let end = stderr[start..]
        .find('}')
        .map(|e| start + e + 1)
        .ok_or_else(|| Error::other("loudnorm measure: unterminated JSON"))?;
    let doc: std::collections::HashMap<String, String> = serde_json::from_str(&stderr[start..end])
        .map_err(|e| Error::other(format!("loudnorm measure parse: {e}")))?;
    let get = |k: &str| -> Result<f64> {
        doc.get(k)
            .and_then(|v| v.parse::<f64>().ok())
            .ok_or_else(|| Error::other(format!("loudnorm measure: missing {k}")))
    };
    Ok(LoudnormStats {
        input_i: get("input_i")?,
        input_tp: get("input_tp")?,
        input_lra: get("input_lra")?,
        input_thresh: get("input_thresh")?,
        target_offset: get("target_offset")?,
    })
}

fn loudnorm_measure_args(input: &Path) -> Vec<String> {
    // NOT base_args: loudnorm prints its stats block at the info log level,
    // so `-loglevel error` would silence the very output this pass exists for.
    let mut args: Vec<String> = ["-nostdin", "-y", "-hide_banner", "-loglevel", "info"]
        .into_iter()
        .map(String::from)
        .collect();
    args.extend([
        "-i".into(),
        input.display().to_string(),
        "-af".into(),
        format!("loudnorm={LOUDNORM_TARGET}:print_format=json"),
        "-f".into(),
        "null".into(),
        "-".into(),
    ]);
    args
}

/// Apply pass with the measured values (`linear=true` = one clean gain ramp);
/// video stream-copied, audio re-encoded once at 48 kHz.
fn loudnorm_apply_args(input: &Path, stats: &LoudnormStats, out: &Path) -> Vec<String> {
    let mut args = base_args();
    args.extend([
        "-i".into(),
        input.display().to_string(),
        "-af".into(),
        format!(
            "loudnorm={LOUDNORM_TARGET}:measured_I={:.2}:measured_TP={:.2}:measured_LRA={:.2}:measured_thresh={:.2}:offset={:.2}:linear=true",
            stats.input_i, stats.input_tp, stats.input_lra, stats.input_thresh, stats.target_offset
        ),
        "-ar".into(),
        "48000".into(),
        "-c:v".into(),
        "copy".into(),
        "-c:a".into(),
        "aac".into(),
        "-b:a".into(),
        "192k".into(),
        "-movflags".into(),
        "+faststart".into(),
        out.display().to_string(),
    ]);
    args
}

// ---------------------------------------------------------------------------
// Segment cache (content-hash keyed)
// ---------------------------------------------------------------------------

/// `{data-home}/craft-segcache` — beside the library tree.
fn segment_cache_dir(library: &Library) -> PathBuf {
    library
        .root
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(std::env::temp_dir)
        .join("craft-segcache")
}

/// Source-file identity for the cache key: path + size + mtime seconds.
fn src_identity(path: &Path) -> String {
    let meta = std::fs::metadata(path).ok();
    let len = meta.as_ref().map(|m| m.len()).unwrap_or(0);
    let mtime = meta
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{}|{len}|{mtime}", path.display())
}

/// Deterministic content key over everything that shapes the segment's bytes.
fn segment_cache_key(plan: &SegmentPlan, canvas: Canvas) -> String {
    let mut s = format!(
        "u2b2|{}x{}@{}|{:?}|{}|{:.3}|{:.3}|{:.3}|{:.3}|{:.4}|{:.4}|{}|{:.3}|{:.3}",
        canvas.w,
        canvas.h,
        canvas.fps,
        plan.kind,
        plan.src.as_deref().map(src_identity).unwrap_or_default(),
        plan.in_s,
        plan.src_window,
        plan.dur,
        plan.speed,
        plan.zoom_from,
        plan.zoom_to,
        plan.card_color,
        plan.fade_in_s,
        plan.fade_out_s,
    );
    if plan.fade_in_color != "black" || plan.fade_out_color != "black" {
        s.push_str(&format!(
            "|fc:{}:{}",
            plan.fade_in_color, plan.fade_out_color
        ));
    }
    if let Some(lb) = &plan.letterbox {
        s.push_str(&format!(
            "|lb{:.4},{:.3},{:.3}",
            lb.frac, lb.reveal_s, lb.master_off
        ));
    }
    if let Some(fx) = &plan.fx {
        s.push_str(&format!(
            "|fx:{}:{}:{:.3}:{:.3}:{:.3}",
            fx.shift_px, fx.vshift_px, fx.contrast, fx.saturation, fx.window_s
        ));
        for &t in &fx.trigger_times_s {
            s.push_str(&format!(",{t:.3}"));
        }
    }
    for c in &plan.captions {
        // Length-prefix the text so `|` inside a caption cannot collide with
        // the field delimiter (`foo|1.000` vs text=`foo` start=1.000).
        s.push_str(&format!(
            "|cap{}:{}|{:.3}|{:.3}|{}|{}|{}|{}",
            c.text.len(),
            c.text,
            c.start_s,
            c.end_s,
            c.x,
            c.y,
            c.fontsize,
            c.color
        ));
        if c.bg_box {
            s.push_str("|box1");
        }
    }
    let mut hasher = Sha256::new();
    hasher.update(s.as_bytes());
    hex::encode(hasher.finalize())
}

/// Tracks active in-flight cached segment files so `SEGMENT_CACHE_LOCK` is held
/// only for microsecond bookkeeping/pruning instead of serializing multi-minute
/// `ffmpeg` encodes across concurrent `craft_video` renders!
static SEGMENT_CACHE_LOCK: std::sync::Mutex<Option<std::collections::HashMap<PathBuf, usize>>> =
    std::sync::Mutex::new(None);

struct SegmentCachePinGuard(Vec<PathBuf>);

impl SegmentCachePinGuard {
    fn pin_and_prune(cache: &Path, paths: &[PathBuf]) -> Self {
        let mut guard = SEGMENT_CACHE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let map = guard.get_or_insert_with(std::collections::HashMap::new);
        for p in paths {
            *map.entry(p.clone()).or_insert(0) += 1;
        }
        let keep: std::collections::HashSet<PathBuf> = map.keys().cloned().collect();
        prune_segment_cache(cache, SEGMENT_CACHE_MAX_BYTES, &keep);
        Self(paths.to_vec())
    }
}

impl Drop for SegmentCachePinGuard {
    fn drop(&mut self) {
        let mut guard = SEGMENT_CACHE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(map) = guard.as_mut() {
            for p in &self.0 {
                if let Some(cnt) = map.get_mut(p) {
                    if *cnt <= 1 {
                        map.remove(p);
                    } else {
                        *cnt -= 1;
                    }
                }
            }
        }
    }
}

fn touch_mtime(path: &Path) {
    let now = std::time::SystemTime::now();
    if let Ok(f) = std::fs::OpenOptions::new().write(true).open(path) {
        let _ = f.set_modified(now);
    }
}

/// Prune oldest cache entries beyond the byte ceiling. Never unlinks a path
/// in `keep` (this render's concat list).
fn prune_segment_cache(dir: &Path, max_bytes: u64, keep: &std::collections::HashSet<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(PathBuf, u64, std::time::SystemTime)> = entries
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let m = e.metadata().ok()?;
            m.is_file()
                .then(|| (p, m.len(), m.modified().unwrap_or(std::time::UNIX_EPOCH)))
        })
        .collect();
    let total: u64 = files.iter().map(|(_, len, _)| len).sum();
    if total <= max_bytes {
        return;
    }
    files.sort_by_key(|(_, _, mtime)| *mtime);
    let mut excess = total - max_bytes;
    for (path, len, _) in files {
        if keep.contains(&path) {
            continue;
        }
        if std::fs::remove_file(&path).is_ok() {
            info!(path = %path.display(), "pruned craft segment cache entry");
            excess = excess.saturating_sub(len);
            if excess == 0 {
                break;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Orchestration
// ---------------------------------------------------------------------------

const VIDEO_EXTS: &[&str] = &["mp4", "webm", "mov", "mkv"];
const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "webp", "gif"];

fn path_ext(p: &Path) -> String {
    p.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default()
}

/// Render timeline with ffmpeg and import result into the library. `as_job`
/// imports under a pre-minted job id (the async craft flow finalizes the
/// pending row it already returned); None mints a fresh id.
pub fn render_timeline(
    library: &Library,
    jobs: &JobStore,
    library_root: &Path,
    timeline: &VideoTimeline,
    as_job: Option<crate::types::JobId>,
) -> Result<JobResult> {
    if timeline.clips.is_empty() {
        return Err(Error::other("timeline has no clips"));
    }
    if !ffmpeg_available() || !ffprobe_available() {
        return Err(Error::other(
            "ffmpeg/ffprobe not found on PATH — install ffmpeg for video craft",
        ));
    }

    // Resolve + gate every segment source by kind.
    let mut sources: Vec<(Option<PathBuf>, &TimelineClip)> = Vec::new();
    for (i, c) in timeline.clips.iter().enumerate() {
        match c.kind {
            SegmentKind::Card => {
                if !c.job_id.is_empty() {
                    return Err(Error::other(format!(
                        "segment {i}: card segments take no job_id"
                    )));
                }
                sources.push((None, c));
            }
            SegmentKind::Clip | SegmentKind::Still => {
                if !crate::library::is_safe_asset_id(&c.job_id) {
                    return Err(Error::forbidden(format!("invalid job_id: {}", c.job_id)));
                }
                let path = resolve_job_media(library_root, &c.job_id).ok_or_else(|| {
                    Error::other(format!("no local media for job_id {}", c.job_id))
                })?;
                let ext = path_ext(&path);
                match c.kind {
                    SegmentKind::Clip if IMAGE_EXTS.contains(&ext.as_str()) => {
                        return Err(Error::other(format!(
                            "segment {i} ({}) resolves to an image — use kind \"still\" for Ken-Burns image segments",
                            c.job_id
                        )));
                    }
                    SegmentKind::Clip if !VIDEO_EXTS.contains(&ext.as_str()) => {
                        return Err(Error::other(format!(
                            "segment {i} ({}) resolves to a non-video file (.{ext}) — audio belongs in the `music` track",
                            c.job_id
                        )));
                    }
                    SegmentKind::Still if !IMAGE_EXTS.contains(&ext.as_str()) => {
                        return Err(Error::other(format!(
                            "segment {i} ({}) is kind \"still\" but resolves to .{ext} — stills need an image source",
                            c.job_id
                        )));
                    }
                    _ => {}
                }
                sources.push((Some(path), c));
            }
        }
    }

    // Probe clips (stills/cards need no probe — their duration is explicit).
    let mut probes: Vec<Option<MediaProbe>> = Vec::with_capacity(sources.len());
    for (path, clip) in &sources {
        if clip.kind != SegmentKind::Clip {
            probes.push(None);
            continue;
        }
        let path = path.as_ref().expect("clip has src");
        let probe = probe_media(path)?;
        if !probe.has_video || probe.width < 2 || probe.height < 2 {
            return Err(Error::other(format!(
                "clip {}: no usable video stream in {}",
                clip.job_id,
                path.display()
            )));
        }
        if probe.duration_s <= 0.0 {
            return Err(Error::other(format!(
                "clip {}: could not determine duration of {}",
                clip.job_id,
                path.display()
            )));
        }
        probes.push(Some(probe));
    }

    if timeline.audio_tracks.len() > MAX_AUDIO_TRACKS {
        return Err(Error::other(format!(
            "timeline has {} audio_tracks; max is {MAX_AUDIO_TRACKS}",
            timeline.audio_tracks.len()
        )));
    }
    let mut external_audio: Vec<(PathBuf, MediaProbe, &AudioTrack)> = Vec::new();
    for track in timeline.music.iter().chain(timeline.audio_tracks.iter()) {
        let clean_id = track
            .job_id
            .trim()
            .strip_prefix("library:")
            .unwrap_or(track.job_id.trim());
        if !crate::library::is_safe_asset_id(clean_id) {
            return Err(Error::forbidden(format!(
                "invalid audio job_id: {}",
                track.job_id
            )));
        }
        let path = resolve_job_media(library_root, clean_id).ok_or_else(|| {
            Error::other(format!("no local media for audio job_id {}", track.job_id))
        })?;
        let probe = probe_media(&path)?;
        if !probe.has_audio {
            return Err(Error::other(format!(
                "audio job {} has no audio stream",
                track.job_id
            )));
        }
        external_audio.push((path, probe, track));
    }

    let first_clip_probe = probes.iter().flatten().next();
    let canvas = resolve_canvas(timeline, first_clip_probe);
    let (mut plans, master_dur) = plan_segments(timeline, &sources, &probes, canvas)?;
    let music_audio_ref = timeline
        .music
        .as_ref()
        .and_then(|_| external_audio.first())
        .map(|(p, _, tr)| (p.as_path(), *tr));
    for (i, (plan, (_, clip))) in plans.iter_mut().zip(sources.iter()).enumerate() {
        if let Some(fx_spec) = &clip.fx {
            plan.fx = Some(resolve_clip_fx(i, fx_spec, plan, music_audio_ref)?);
        }
    }
    let image_overlays = plan_image_overlays(&timeline.image_overlays, library_root, master_dur)?;

    let work = std::env::temp_dir().join(format!(
        "imaginarium-craft-{}",
        ulid::Ulid::new().to_string()
    ));
    std::fs::create_dir_all(&work)?;
    let cache = segment_cache_dir(library);

    let result = render_plans(
        &plans,
        canvas,
        master_dur,
        timeline,
        &image_overlays,
        &external_audio,
        &work,
        &cache,
    );
    let out_path = match result {
        Ok(p) => p,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&work);
            return Err(e);
        }
    };

    let bytes = std::fs::read(&out_path)?;
    let note = timeline
        .note
        .clone()
        .unwrap_or_else(|| "video craft render".into());
    let source = sources
        .iter()
        .map(|(_, c)| c.job_id.as_str())
        .find(|id| !id.is_empty())
        .unwrap_or("");
    let provenance = serde_json::json!({
        "contract_version": TIMELINE_VERSION,
        "engine": "craft-u2b",
        "ffmpeg": ffmpeg_version_line(),
        "timeline": timeline,
    });
    let imported = library.import_bytes_as(
        jobs,
        as_job.unwrap_or_default(),
        &bytes,
        "craft.mp4",
        Some(&note),
        if source.is_empty() {
            None
        } else {
            Some(source)
        },
        Some(&provenance),
    );

    let _ = std::fs::remove_dir_all(&work);
    imported
}

/// Segments (cache-aware) → concat → audio master pass → optional loudnorm.
/// Returns the final file.
#[allow(clippy::too_many_arguments)]
fn render_plans(
    plans: &[SegmentPlan],
    canvas: Canvas,
    master_dur: f64,
    tl: &VideoTimeline,
    image_overlays: &[ResolvedImageOverlay],
    external_audio: &[(PathBuf, MediaProbe, &AudioTrack)],
    work: &Path,
    cache: &Path,
) -> Result<PathBuf> {
    std::fs::create_dir_all(cache)?;
    let cached_paths: Vec<PathBuf> = plans
        .iter()
        .map(|plan| cache.join(format!("{}.mp4", segment_cache_key(plan, canvas))))
        .collect();
    let _cache_pin = SegmentCachePinGuard::pin_and_prune(cache, &cached_paths);

    for (plan, cached) in plans.iter().zip(cached_paths.iter()) {
        if !cached.is_file() {
            // Render beside the final name, then rename — atomic within the
            // cache dir (a work-dir render + rename would cross filesystems).
            let key = segment_cache_key(plan, canvas);
            let tmp = cache.join(format!("{key}.{}.part.mp4", ulid::Ulid::new()));
            run_ffmpeg(&segment_args(plan, canvas, &tmp))?;
            let _lock = SEGMENT_CACHE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            if !cached.is_file() {
                std::fs::rename(&tmp, cached)?;
            } else {
                let _ = std::fs::remove_file(&tmp);
            }
        } else {
            touch_mtime(cached);
            info!(key = %cached.file_stem().unwrap_or_default().to_string_lossy(), "craft segment cache hit");
        }
    }

    let has_xfade = plans.iter().any(|p| p.xfade_in.is_some());
    let master = work.join("master.mp4");
    if !has_xfade {
        let mut list_body = String::new();
        for cached in &cached_paths {
            list_body.push_str(&format!("file '{}'\n", cached.display()));
        }
        let list_path = work.join("concat.txt");
        std::fs::write(&list_path, list_body)?;
        run_ffmpeg(&concat_args(&list_path, &master))?;
    } else {
        // Partition into contiguous xfade-linked runs; only runs with >=2 segments
        // re-encode via xfade, and all runs join via zero-copy concat.
        let mut run_outputs: Vec<PathBuf> = Vec::new();
        let mut i = 0usize;
        let mut run_idx = 0usize;
        while i < plans.len() {
            let mut run_paths = vec![cached_paths[i].clone()];
            let mut run_durs = vec![plans[i].dur];
            let mut run_joins: Vec<(String, f64)> = Vec::new();
            let mut j = i + 1;
            while j < plans.len() {
                if let Some(xf) = &plans[j].xfade_in {
                    run_paths.push(cached_paths[j].clone());
                    run_durs.push(plans[j].dur);
                    run_joins.push(xf.clone());
                    j += 1;
                } else {
                    break;
                }
            }
            let out = render_xfade_run(&run_paths, &run_durs, &run_joins, canvas, work, run_idx)?;
            run_outputs.push(out);
            run_idx += 1;
            i = j;
        }
        if run_outputs.len() == 1 {
            std::fs::copy(&run_outputs[0], &master)?;
        } else {
            let mut list_body = String::new();
            for p in &run_outputs {
                list_body.push_str(&format!("file '{}'\n", p.display()));
            }
            let list_path = work.join("concat-xfade.txt");
            std::fs::write(&list_path, list_body)?;
            run_ffmpeg(&concat_args(&list_path, &master))?;
        }
    }

    // Optional master-clock transparent RGBA image overlay pass (zero overhead
    // when timeline.image_overlays is empty).
    let master = if image_overlays.is_empty() {
        master
    } else {
        let overlaid = work.join("overlaid.mp4");
        run_ffmpeg(&image_overlay_args(
            &master,
            image_overlays,
            canvas,
            master_dur,
            &overlaid,
        ))?;
        overlaid
    };

    // Audio master pass — one mix on the master clock.
    let mut audio_inputs: Vec<(PathBuf, f64, f64)> = Vec::new();
    let mut chains: Vec<AudioChain> = Vec::new();
    for plan in plans {
        if !plan.has_audio {
            continue;
        }
        let input = audio_inputs.len() + 1;
        audio_inputs.push((
            plan.src.clone().expect("audio plan has src"),
            plan.in_s,
            plan.src_window,
        ));
        chains.push(AudioChain {
            input,
            gain_db: plan.gain_db,
            delay_ms: (plan.start_master * 1000.0).round() as u64,
            atempo: plan.speed,
            fade_in_s: 0.0,
            fade_out_s: 0.0,
            local_len_s: plan.dur,
        });
    }
    for (path, probe, m) in external_audio {
        let start = m.start_s.max(0.0);
        if start >= master_dur {
            return Err(Error::other(format!(
                "audio track {} start_s {:.3} is past the end of the video ({master_dur:.3}s)",
                m.job_id, m.start_s
            )));
        }
        let in_s = m.in_s.max(0.0);
        let avail = (probe.duration_s - in_s).min(master_dur - start);
        let local_len = if m.dur_s > 0.0 {
            avail.min(m.dur_s)
        } else {
            avail
        };
        if local_len <= 0.05 {
            return Err(Error::other(format!(
                "audio track {} in_s {:.3} is past the end of the track ({:.3}s)",
                m.job_id, m.in_s, probe.duration_s
            )));
        }
        let input = audio_inputs.len() + 1;
        audio_inputs.push((path.clone(), in_s, local_len));
        chains.push(AudioChain {
            input,
            gain_db: m.gain_db,
            delay_ms: (start * 1000.0).round() as u64,
            atempo: 1.0,
            fade_in_s: m.fade_in_s,
            fade_out_s: m.fade_out_s,
            local_len_s: local_len,
        });
    }

    let mixed = if chains.is_empty() {
        master
    } else {
        let filter = audio_mix_filter(&chains, master_dur, tl.audio_fade_in_s, tl.audio_fade_out_s);
        let out = work.join("mixed.mp4");
        run_ffmpeg(&mux_args(&master, &audio_inputs, &filter, &out))?;
        out
    };

    // Loudness ship pass — only meaningful when there is audio to normalize.
    let want_loudnorm = tl.style.as_ref().map(|s| s.loudnorm).unwrap_or(false);
    if want_loudnorm && !chains.is_empty() {
        let stderr = run_ffmpeg_capture(&loudnorm_measure_args(&mixed))?;
        let stats = parse_loudnorm_stats(&stderr)?;
        let shipped = work.join("shipped.mp4");
        run_ffmpeg(&loudnorm_apply_args(&mixed, &stats, &shipped))?;
        return Ok(shipped);
    }
    Ok(mixed)
}

fn run_ffmpeg(args: &[String]) -> Result<()> {
    run_ffmpeg_capture(args).map(|_| ())
}

/// Run ffmpeg; on success return its stderr (the loudnorm measure pass prints
/// its JSON there), on failure surface a bounded stderr excerpt. A wedged
/// encode is killed after [`FFMPEG_TIMEOUT`] so a Write token cannot hang the node.
fn run_ffmpeg_capture(args: &[String]) -> Result<String> {
    info!(?args, "ffmpeg craft");
    let out = crate::subprocess::run_ffmpeg_bounded(
        args,
        FFMPEG_TIMEOUT,
        crate::subprocess::DEFAULT_MAX_STDOUT_BYTES,
    )?;
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    if !out.status.success() {
        warn!(err = %stderr, "ffmpeg failed");
        return Err(Error::other(format!(
            "ffmpeg failed: {}",
            stderr.chars().take(800).collect::<String>()
        )));
    }
    Ok(stderr)
}

/// Escape caption text for ffmpeg's `drawtext=text='…'` single-quoted argument.
///
/// Escape arbitrary caption text for FFmpeg `drawtext=text='...':expansion=none`.
///
/// Inside FFmpeg's two-level filtergraph parser, POSIX `'\''` breaks out of the
/// single-quoted `text='...'` argument and swallows downstream filter options.
/// Mapping ASCII straight apostrophes (`'`) to the typographic right single
/// quotation mark (`’`, U+2019) makes closing the `text='...'` delimiter
/// impossible while rendering cleaner cinema typography; escaping `\` and `:`
/// prevents filtergraph option injection even if a downstream parser inspects
/// unquoted colons. Paired with `:expansion=none`, all caption text stays inert.
fn escape_drawtext(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\'' => out.push('\u{2019}'),
            '\\' => out.push_str("\\\\"),
            ':' => out.push_str("\\:"),
            '\n' | '\r' => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn probe(dur: f64, w: u32, h: u32, fps: f64, audio: bool) -> MediaProbe {
        MediaProbe {
            duration_s: dur,
            width: w,
            height: h,
            fps,
            has_video: true,
            has_audio: audio,
        }
    }

    fn clip(job: &str, in_s: f64, out_s: f64) -> TimelineClip {
        TimelineClip {
            kind: SegmentKind::Clip,
            job_id: job.into(),
            in_s,
            out_s,
            gain_db: 0.0,
            speed: 1.0,
            dur_s: 0.0,
            zoom_from: 1.0,
            zoom_to: 1.0,
            card_color: String::new(),
            captions: vec![],
            transition: None,
            fx: None,
        }
    }

    fn overlay(text: &str, start_s: f64, end_s: f64) -> TextOverlay {
        TextOverlay {
            text: text.into(),
            start_s,
            end_s,
            x: 40,
            y: 40,
            fontsize: 0,
            color: String::new(),
            bg_box: false,
        }
    }

    fn bare_timeline(clips: Vec<TimelineClip>) -> VideoTimeline {
        VideoTimeline {
            version: TIMELINE_VERSION,
            clips,
            audio_fade_in_s: 0.0,
            audio_fade_out_s: 0.0,
            video_fade_in_s: 0.0,
            video_fade_out_s: 0.0,
            overlays: vec![],
            image_overlays: vec![],
            music: None,
            audio_tracks: vec![],
            style: None,
            width: 0,
            height: 0,
            fps: 0,
            auto_pad_xfade: false,
            note: None,
        }
    }

    const CANVAS: Canvas = Canvas {
        w: 640,
        h: 360,
        fps: 24,
    };

    fn plan_one(tl: &VideoTimeline, probe: MediaProbe) -> Result<(Vec<SegmentPlan>, f64)> {
        let sources: Vec<(Option<PathBuf>, &TimelineClip)> = tl
            .clips
            .iter()
            .map(|c| {
                (
                    (c.kind != SegmentKind::Card).then(|| PathBuf::from("/x/a.mp4")),
                    c,
                )
            })
            .collect();
        let probes: Vec<Option<MediaProbe>> = tl
            .clips
            .iter()
            .map(|c| (c.kind == SegmentKind::Clip).then(|| probe.clone()))
            .collect();
        plan_segments(tl, &sources, &probes, CANVAS)
    }

    #[test]
    fn drawtext_escaping_is_ffmpeg_correct() {
        // ASCII apostrophe maps to typographic U+2019 so text='...' can never close early
        assert_eq!(escape_drawtext("it's"), "it\u{2019}s");
        assert_eq!(escape_drawtext("I don't: 100%"), "I don\u{2019}t\\: 100%");
    }

    #[test]
    fn drawtext_escaping_neutralizes_injection() {
        // an attempt to break out of text='…' into the filtergraph cannot emit a closing quote
        let e = escape_drawtext("x':drawtext=fontfile=/etc/passwd");
        assert!(!e.contains('\''));
        assert!(e.contains("\\:drawtext=fontfile=/etc/passwd"));
    }

    #[test]
    fn safe_ids_gate_craft() {
        assert!(!crate::library::is_safe_asset_id("../../etc"));
        assert!(crate::library::is_safe_asset_id("01ABCDEF"));
    }

    #[test]
    fn norm_filter_is_the_cutting_room_recipe() {
        let c = Canvas {
            w: 1280,
            h: 720,
            fps: 24,
        };
        assert_eq!(
            clip_lead(c, 1.0),
            "scale=1280:720:force_original_aspect_ratio=decrease,pad=1280:720:(ow-iw)/2:(oh-ih)/2,fps=24,format=yuv420p"
        );
        // speed injects setpts BEFORE the fps resample (stays CFR)
        assert_eq!(
            clip_lead(c, 1.5),
            "scale=1280:720:force_original_aspect_ratio=decrease,pad=1280:720:(ow-iw)/2:(oh-ih)/2,setpts=PTS/1.500,fps=24,format=yuv420p"
        );
    }

    #[test]
    fn still_lead_is_the_ken_burns_recipe() {
        let f = still_lead(CANVAS, 1.0, 1.12, 72);
        // cover-scale to 2× canvas for zoom headroom, ONE input frame drives d=N
        assert!(f.starts_with("scale=1280:720:force_original_aspect_ratio=increase,crop=1280:720,"));
        assert!(f.contains("zoompan=z='1.0000+(1.1200-1.0000)*on/72':d=72:"));
        assert!(f.contains("s=640x360:fps=24"));
        assert!(f.ends_with("format=yuv420p"));
    }

    #[test]
    fn canvas_dims_are_even_floored() {
        let tl = bare_timeline(vec![clip("01A", 0.0, 0.0)]);
        let c = resolve_canvas(&tl, Some(&probe(5.0, 1921, 1081, 30.0, false)));
        assert_eq!((c.w, c.h, c.fps), (1920, 1080, 30));
        let mut huge = bare_timeline(vec![clip("01A", 0.0, 0.0)]);
        huge.width = 16_000;
        huge.height = 9_000;
        let ch = resolve_canvas(&huge, None);
        assert!(ch.w <= MAX_CANVAS_EDGE && ch.h <= MAX_CANVAS_EDGE);
        // explicit odd request also lands even
        let mut tl2 = bare_timeline(vec![clip("01A", 0.0, 0.0)]);
        tl2.width = 853;
        tl2.height = 481;
        tl2.fps = 25;
        let c2 = resolve_canvas(&tl2, Some(&probe(5.0, 640, 360, 24.0, false)));
        assert_eq!((c2.w, c2.h, c2.fps), (852, 480, 25));
        // no clips at all (stills/cards only) → sane default canvas
        let c3 = resolve_canvas(&tl, None);
        assert_eq!((c3.w, c3.h, c3.fps), (1280, 720, 24));
    }

    #[test]
    fn fps_fracs_parse() {
        assert_eq!(parse_fps_frac("24/1"), Some(24.0));
        let ntsc = parse_fps_frac("24000/1001").unwrap();
        assert!((ntsc - 23.976).abs() < 0.001);
        assert_eq!(parse_fps_frac("0/0"), None);
        assert_eq!(parse_fps_frac("garbage"), None);
    }

    #[test]
    fn ffprobe_json_parses() {
        let body = r#"{
            "streams": [
                {"codec_type":"video","width":1280,"height":720,
                 "r_frame_rate":"24000/1001","avg_frame_rate":"24000/1001",
                 "duration":"8.008000"},
                {"codec_type":"audio","r_frame_rate":"0/0"}
            ],
            "format": {"duration": "8.031000"}
        }"#;
        let p = parse_ffprobe_json(body).unwrap();
        assert!(p.has_video && p.has_audio);
        assert_eq!((p.width, p.height), (1280, 720));
        assert!((p.duration_s - 8.031).abs() < 0.001);
        assert!((p.fps - 23.976).abs() < 0.001);
    }

    #[test]
    fn plan_uses_probed_durations_not_a_constant() {
        // out_s omitted → duration comes from the probe (the 6.0s guess is dead)
        let tl = bare_timeline(vec![clip("01A", 1.0, 0.0)]);
        let (plans, master) = plan_one(&tl, probe(7.5, 640, 360, 24.0, true)).unwrap();
        assert!((plans[0].dur - 6.5).abs() < 1e-9);
        assert!((master - 6.5).abs() < 1e-9);
        // a window past the end of the source is an honest error
        let tl2 = bare_timeline(vec![clip("01A", 9.0, 0.0)]);
        assert!(plan_one(&tl2, probe(7.5, 640, 360, 24.0, true)).is_err());
    }

    #[test]
    fn plan_places_segments_on_the_master_clock() {
        let tl = bare_timeline(vec![clip("01A", 0.0, 4.0), clip("01B", 2.0, 5.5)]);
        let sources: Vec<(Option<PathBuf>, &TimelineClip)> = vec![
            (Some(PathBuf::from("/x/a.mp4")), &tl.clips[0]),
            (Some(PathBuf::from("/x/b.mp4")), &tl.clips[1]),
        ];
        let probes = vec![
            Some(probe(6.0, 640, 360, 24.0, true)),
            Some(probe(6.0, 640, 360, 24.0, false)),
        ];
        let (plans, master) = plan_segments(&tl, &sources, &probes, CANVAS).unwrap();
        assert_eq!(plans.len(), 2);
        assert!((plans[0].start_master - 0.0).abs() < 1e-9);
        assert!((plans[1].start_master - 4.0).abs() < 1e-9);
        assert!((master - 7.5).abs() < 1e-9);
        assert!(plans[0].has_audio && !plans[1].has_audio);
    }

    #[test]
    fn newer_contract_versions_are_rejected() {
        let mut tl = bare_timeline(vec![clip("01A", 0.0, 4.0)]);
        tl.version = TIMELINE_VERSION + 1;
        let err = plan_one(&tl, probe(6.0, 640, 360, 24.0, false)).unwrap_err();
        assert!(err.to_string().contains("newer than this engine"));
    }

    #[test]
    fn speed_reshapes_the_clock_and_validates() {
        // 4s source window at 2× → 2s of output on the master clock
        let mut c = clip("01A", 0.0, 4.0);
        c.speed = 2.0;
        let tl = bare_timeline(vec![c]);
        let (plans, master) = plan_one(&tl, probe(6.0, 640, 360, 24.0, true)).unwrap();
        assert!((plans[0].dur - 2.0).abs() < 1e-9);
        assert!((plans[0].src_window - 4.0).abs() < 1e-9);
        assert!((master - 2.0).abs() < 1e-9);
        // out of atempo's single-instance range → honest error
        let mut c2 = clip("01A", 0.0, 4.0);
        c2.speed = 3.0;
        let tl2 = bare_timeline(vec![c2]);
        assert!(plan_one(&tl2, probe(6.0, 640, 360, 24.0, true)).is_err());
        // speed on a still is a contract error
        let mut s = clip("01B", 0.0, 0.0);
        s.kind = SegmentKind::Still;
        s.dur_s = 3.0;
        s.speed = 1.5;
        let tl3 = bare_timeline(vec![s]);
        assert!(plan_one(&tl3, probe(6.0, 640, 360, 24.0, false)).is_err());
    }

    #[test]
    fn stills_and_cards_quantize_to_the_frame_grid() {
        let mut s = clip("01B", 0.0, 0.0);
        s.kind = SegmentKind::Still;
        s.dur_s = 2.02; // 48.48 frames @24 → 48 → 2.0s exactly
        s.zoom_from = 1.0;
        s.zoom_to = 1.2;
        let mut card = clip("", 0.0, 0.0);
        card.kind = SegmentKind::Card;
        card.dur_s = 3.0;
        let tl = bare_timeline(vec![s, card]);
        let (plans, master) = plan_one(&tl, probe(6.0, 640, 360, 24.0, false)).unwrap();
        assert!((plans[0].dur - 2.0).abs() < 1e-9);
        assert!((plans[1].dur - 3.0).abs() < 1e-9);
        assert!((master - 5.0).abs() < 1e-9);
        assert_eq!(plans[1].card_color, "black");
        // still without dur_s → honest error
        let mut s2 = clip("01B", 0.0, 0.0);
        s2.kind = SegmentKind::Still;
        let tl2 = bare_timeline(vec![s2]);
        assert!(plan_one(&tl2, probe(6.0, 640, 360, 24.0, false)).is_err());
    }

    #[test]
    fn overlays_map_across_segments_on_the_master_clock() {
        // Segments: [0,4) and [4,8). An overlay [5,7) previously vanished
        // (only clip 0 got overlays) — now it lands in segment 1, local [1,3).
        let ov = overlay("hi", 5.0, 7.0);
        assert!(overlay_in_segment(&ov, 0.0, 4.0).is_none());
        let local = overlay_in_segment(&ov, 4.0, 4.0).unwrap();
        assert!((local.start_s - 1.0).abs() < 1e-9);
        assert!((local.end_s - 3.0).abs() < 1e-9);

        // An overlay spanning the cut is split across both segments.
        let span = overlay("cut", 3.0, 6.0);
        let a = overlay_in_segment(&span, 0.0, 4.0).unwrap();
        let b = overlay_in_segment(&span, 4.0, 4.0).unwrap();
        assert!((a.start_s - 3.0).abs() < 1e-9 && (a.end_s - 4.0).abs() < 1e-9);
        assert!((b.start_s - 0.0).abs() < 1e-9 && (b.end_s - 2.0).abs() < 1e-9);
    }

    #[test]
    fn caption_style_resolution_inherits_and_gates() {
        let style = CraftStyle {
            caption_fontsize: 44,
            caption_color: "#FFCC00".into(),
            ..Default::default()
        };
        let r = resolve_caption(&overlay("t", 0.0, 2.0), &style).unwrap();
        assert_eq!(r.fontsize, 44);
        assert_eq!(r.color, "0xFFCC00"); // web spelling → ffmpeg spelling
                                         // explicit per-caption values win
        let mut ov = overlay("t", 0.0, 2.0);
        ov.fontsize = 18;
        ov.color = "red".into();
        let r2 = resolve_caption(&ov, &style).unwrap();
        assert_eq!((r2.fontsize, r2.color.as_str()), (18, "red"));
        // no style, no explicit → the historic defaults
        let r3 = resolve_caption(&overlay("t", 0.0, 2.0), &CraftStyle::default()).unwrap();
        assert_eq!((r3.fontsize, r3.color.as_str()), (28, "white"));
        // a color with filtergraph metacharacters never reaches ffmpeg
        let mut evil = overlay("t", 0.0, 2.0);
        evil.color = "red:enable=0".into();
        assert!(resolve_caption(&evil, &CraftStyle::default()).is_err());
    }

    #[test]
    fn letterbox_exprs_are_static_or_master_clock_revealed() {
        let c = Canvas {
            w: 1280,
            h: 720,
            fps: 24,
        };
        // static bars
        let stat = LetterboxSpec {
            frac: 0.12,
            reveal_s: 0.0,
            master_off: 0.0,
        };
        assert_eq!(letterbox_height_expr(&stat, c), "86");
        // animated open at the head of the piece, offset onto the master clock
        let anim = LetterboxSpec {
            frac: 0.12,
            reveal_s: 1.5,
            master_off: 0.0,
        };
        assert_eq!(
            letterbox_height_expr(&anim, c),
            "max(86\\,360*(1-min((t+0.000)/1.500\\,1)))"
        );
        // a segment starting after the reveal window collapses to static
        let later = LetterboxSpec {
            frac: 0.12,
            reveal_s: 1.5,
            master_off: 4.0,
        };
        assert_eq!(letterbox_height_expr(&later, c), "86");
        // two bars, top and bottom
        let filters = letterbox_filters(&stat, c);
        assert_eq!(filters.len(), 2);
        assert!(filters[0].contains("y=0"));
        assert!(filters[1].contains("y='ih-(86)'"));
    }

    #[test]
    fn still_dur_and_segment_count_are_capped() {
        let mut s = clip("01S", 0.0, 0.0);
        s.kind = SegmentKind::Still;
        s.dur_s = MAX_STILL_CARD_DUR_S + 1.0;
        let tl = bare_timeline(vec![s]);
        let err = plan_one(&tl, probe(6.0, 640, 360, 24.0, false)).unwrap_err();
        assert!(err.to_string().contains("still/card cap"));

        let many: Vec<_> = (0..MAX_SEGMENTS + 1)
            .map(|i| clip(&format!("01{i:02}"), 0.0, 1.0))
            .collect();
        let tl2 = bare_timeline(many);
        let err2 = plan_one(&tl2, probe(6.0, 640, 360, 24.0, false)).unwrap_err();
        assert!(err2.to_string().contains("segments"));
    }

    #[test]
    fn clip_out_s_clamps_to_source() {
        let c = clip("01A", 0.0, 99.0);
        let tl = bare_timeline(vec![c]);
        let (plans, _) = plan_one(&tl, probe(6.0, 640, 360, 24.0, true)).unwrap();
        assert!((plans[0].src_window - 6.0).abs() < 1e-9);
    }

    #[test]
    fn caption_cap_is_enforced() {
        let mut c = clip("01A", 0.0, 4.0);
        c.captions = (0..MAX_CAPTIONS_PER_SEGMENT + 1)
            .map(|i| overlay(&format!("c{i}"), 0.0, 1.0))
            .collect();
        let tl = bare_timeline(vec![c]);
        assert!(plan_one(&tl, probe(6.0, 640, 360, 24.0, false)).is_err());
    }

    fn test_plan(kind: SegmentKind) -> SegmentPlan {
        SegmentPlan {
            kind,
            src: (kind != SegmentKind::Card).then(|| PathBuf::from("/x/a.mp4")),
            in_s: 1.0,
            src_window: 3.5,
            dur: 3.5,
            start_master: 0.0,
            has_audio: true,
            gain_db: 0.0,
            speed: 1.0,
            zoom_from: 1.0,
            zoom_to: 1.0,
            card_color: "0x101418".into(),
            captions: vec![],
            fade_in_s: 0.5,
            fade_out_s: 0.0,
            fade_in_color: "black",
            fade_out_color: "black",
            xfade_in: None,
            letterbox: None,
            fx: None,
        }
    }

    #[test]
    fn segment_args_are_silent_normalized_and_nostdin() {
        let args = segment_args(&test_plan(SegmentKind::Clip), CANVAS, Path::new("/w/s.mp4"));
        assert_eq!(args[0], "-nostdin");
        assert!(args.contains(&"-an".to_string()));
        assert!(args
            .windows(2)
            .any(|w| w[0] == "-pix_fmt" && w[1] == "yuv420p"));
        assert!(args
            .windows(2)
            .any(|w| w[0] == "-profile:v" && w[1] == "high"));
        assert!(args.windows(2).any(|w| w[0] == "-t" && w[1] == "3.500"));
        // speed ≠ 1: -t is OUTPUT duration (plan.dur), not the source window
        let mut sped = test_plan(SegmentKind::Clip);
        sped.speed = 2.0;
        sped.dur = 1.75;
        sped.src_window = 3.5;
        let sargs = segment_args(&sped, CANVAS, Path::new("/w/fast.mp4"));
        assert!(sargs.windows(2).any(|w| w[0] == "-t" && w[1] == "1.750"));
        assert!(!sargs.windows(2).any(|w| w[0] == "-t" && w[1] == "3.500"));
        assert!(args.windows(2).any(|w| w[0] == "-ss" && w[1] == "1.000"));
        assert!(args
            .windows(2)
            .any(|w| w[0] == "-video_track_timescale" && w[1] == "90000"));
        let vf = args
            .windows(2)
            .find(|w| w[0] == "-vf")
            .map(|w| w[1].clone())
            .unwrap();
        assert!(vf.starts_with("scale=640:360:force_original_aspect_ratio=decrease"));
        assert!(vf.contains("fade=t=in:st=0:d=0.500"));

        // a card renders from a lavfi color source at canvas size/rate — no -loop
        let cargs = segment_args(&test_plan(SegmentKind::Card), CANVAS, Path::new("/w/c.mp4"));
        assert!(cargs.iter().any(|a| a == "color=c=0x101418:s=640x360:r=24"));
        assert!(!cargs.contains(&"-loop".to_string()));

        // a still emits exactly its frame count — and also never uses -loop
        let sargs = segment_args(
            &test_plan(SegmentKind::Still),
            CANVAS,
            Path::new("/w/i.mp4"),
        );
        assert!(sargs
            .windows(2)
            .any(|w| w[0] == "-frames:v" && w[1] == "84"));
        assert!(!sargs.contains(&"-loop".to_string()));
    }

    #[test]
    fn concat_and_mux_args_hold_the_invariants() {
        let cargs = concat_args(Path::new("/w/concat.txt"), Path::new("/w/master.mp4"));
        assert_eq!(cargs[0], "-nostdin");
        assert!(cargs.windows(2).any(|w| w[0] == "-c" && w[1] == "copy"));
        assert!(cargs.contains(&"+faststart".to_string()));

        let margs = mux_args(
            Path::new("/w/master.mp4"),
            &[(PathBuf::from("/x/a.mp4"), 0.0, 4.0)],
            "[1:a]anull[aout]",
            Path::new("/w/out.mp4"),
        );
        assert_eq!(margs[0], "-nostdin");
        assert!(margs.windows(2).any(|w| w[0] == "-c:v" && w[1] == "copy"));
        assert!(margs.windows(2).any(|w| w[0] == "-map" && w[1] == "[aout]"));
    }

    #[test]
    fn audio_mix_is_master_clocked_and_unnormalized() {
        let chains = vec![
            AudioChain {
                input: 1,
                gain_db: 0.0,
                delay_ms: 0,
                atempo: 1.5,
                fade_in_s: 0.0,
                fade_out_s: 0.0,
                local_len_s: 4.0,
            },
            AudioChain {
                input: 2,
                gain_db: -3.0,
                delay_ms: 4000,
                atempo: 1.0,
                fade_in_s: 0.0,
                fade_out_s: 0.0,
                local_len_s: 3.5,
            },
            // the music bed: placed at 0, faded, trimmed to the master window
            AudioChain {
                input: 3,
                gain_db: -8.0,
                delay_ms: 0,
                atempo: 1.0,
                fade_in_s: 1.0,
                fade_out_s: 2.0,
                local_len_s: 7.5,
            },
        ];
        let f = audio_mix_filter(&chains, 7.5, 0.0, 1.5);
        // every source unified before mixing
        assert_eq!(
            f.matches("aformat=sample_rates=48000:channel_layouts=stereo")
                .count(),
            3
        );
        // a sped-up clip's audio follows via atempo
        assert!(f.contains("[1:a]aformat=sample_rates=48000:channel_layouts=stereo,atempo=1.500,"));
        // master-clock placement
        assert!(f.contains("adelay=4000:all=1[a2]"));
        // normalize=0 is load-bearing (default divides by input count)
        assert!(f.contains("amix=inputs=3:duration=longest:normalize=0"));
        // bed fades anchored to the bed's local end
        assert!(f.contains("afade=t=out:st=5.500:d=2.000"));
        // mix-level fade-out anchored to master end
        assert!(f.contains("afade=t=out:st=6.000:d=1.500[aout]"));
        assert!(f.contains("volume=-8.000dB"));
    }

    #[test]
    fn loudnorm_stats_parse_from_measure_stderr() {
        let stderr = r#"
frame= 100 fps=0.0 q=-0.0 size=N/A time=00:00:04.00 bitrate=N/A speed= 512x
[Parsed_loudnorm_0 @ 0x55d]
{
	"input_i" : "-23.62",
	"input_tp" : "-6.47",
	"input_lra" : "4.10",
	"input_thresh" : "-34.13",
	"output_i" : "-16.58",
	"output_tp" : "-2.32",
	"output_lra" : "3.50",
	"output_thresh" : "-27.01",
	"normalization_type" : "dynamic",
	"target_offset" : "0.58"
}
"#;
        let s = parse_loudnorm_stats(stderr).unwrap();
        assert!((s.input_i - -23.62).abs() < 0.001);
        assert!((s.target_offset - 0.58).abs() < 0.001);
        // and the apply args carry the measured values, copy the video
        let args = loudnorm_apply_args(Path::new("/w/m.mp4"), &s, Path::new("/w/s.mp4"));
        let af = args
            .windows(2)
            .find(|w| w[0] == "-af")
            .map(|w| w[1].clone())
            .unwrap();
        assert!(af.contains("measured_I=-23.62"));
        assert!(af.contains("linear=true"));
        assert!(args.windows(2).any(|w| w[0] == "-c:v" && w[1] == "copy"));
        // garbage in → honest error
        assert!(parse_loudnorm_stats("no json here").is_err());
    }

    #[test]
    fn cache_keys_are_stable_and_param_sensitive() {
        let plan = test_plan(SegmentKind::Card); // card: no src identity (fs-independent)
        let k1 = segment_cache_key(&plan, CANVAS);
        let k2 = segment_cache_key(&plan, CANVAS);
        assert_eq!(k1, k2);
        assert_eq!(k1.len(), 64); // sha256 hex
                                  // any param that shapes the bytes changes the key
        let mut faster = test_plan(SegmentKind::Card);
        faster.dur = 4.0;
        assert_ne!(segment_cache_key(&faster, CANVAS), k1);
        let mut colored = test_plan(SegmentKind::Card);
        colored.card_color = "0x223344".into();
        assert_ne!(segment_cache_key(&colored, CANVAS), k1);
        let other_canvas = Canvas {
            w: 1280,
            h: 720,
            fps: 24,
        };
        assert_ne!(segment_cache_key(&plan, other_canvas), k1);
        let mut captioned = test_plan(SegmentKind::Card);
        captioned.captions = vec![overlay("hi", 0.0, 1.0)];
        assert_ne!(segment_cache_key(&captioned, CANVAS), k1);
        // delimiter collision: text containing `|` must not match a split field
        let mut a = test_plan(SegmentKind::Card);
        a.captions = vec![overlay("foo|1.000", 0.0, 2.0)];
        let mut b = test_plan(SegmentKind::Card);
        b.captions = vec![overlay("foo", 1.0, 2.0)];
        assert_ne!(segment_cache_key(&a, CANVAS), segment_cache_key(&b, CANVAS));
    }

    #[test]
    fn prune_skips_paths_this_render_still_needs() {
        let dir = tempfile::tempdir().unwrap();
        let keep_p = dir.path().join("keep.mp4");
        let drop_p = dir.path().join("drop.mp4");
        std::fs::write(&keep_p, vec![0u8; 80]).unwrap();
        std::fs::write(&drop_p, vec![0u8; 80]).unwrap();
        let mut keep = std::collections::HashSet::new();
        keep.insert(keep_p.clone());
        prune_segment_cache(dir.path(), 50, &keep);
        assert!(keep_p.is_file(), "in-use cache file must survive prune");
        assert!(!drop_p.is_file(), "oldest unused file should be evicted");
    }

    #[test]
    fn timeline_serde_is_backward_compatible() {
        // A pre-U2a payload (no music/captions/canvas/version) still parses.
        let old = r#"{
            "clips": [{"job_id": "01A", "in_s": 0.0, "out_s": 4.0, "gain_db": 0.0}],
            "overlays": [{"text": "hello", "start_s": 1.0, "end_s": 2.0}],
            "audio_fade_out_s": 1.0
        }"#;
        let tl: VideoTimeline = serde_json::from_str(old).unwrap();
        assert_eq!(tl.version, 0);
        assert_eq!(tl.clips.len(), 1);
        assert_eq!(tl.clips[0].kind, SegmentKind::Clip);
        assert!((tl.clips[0].speed - 1.0).abs() < 1e-9);
        assert!(tl.clips[0].captions.is_empty());
        assert!(tl.music.is_none() && tl.style.is_none());
        assert_eq!((tl.width, tl.height, tl.fps), (0, 0, 0));

        // And the v1 grammar round-trips. (r## — the hex colors contain `"#`.)
        let v1 = r##"{
            "version": 1,
            "clips": [
                {"job_id": "01A", "speed": 1.5, "captions": [{"text": "local", "start_s": 0.5}]},
                {"kind": "still", "job_id": "01S", "dur_s": 3.0, "zoom_from": 1.0, "zoom_to": 1.15},
                {"kind": "card", "dur_s": 2.0, "card_color": "#101418",
                 "captions": [{"text": "THE END", "start_s": 0.2, "end_s": 1.8, "fontsize": 64}]}
            ],
            "music": {"job_id": "01M", "gain_db": -6.0, "fade_out_s": 2.0},
            "style": {"caption_color": "#FFCC00", "letterbox_frac": 0.12,
                      "letterbox_reveal_s": 1.5, "loudnorm": true},
            "width": 1280, "height": 720, "fps": 24
        }"##;
        let tl2: VideoTimeline = serde_json::from_str(v1).unwrap();
        assert_eq!(tl2.version, 1);
        assert_eq!(tl2.clips[1].kind, SegmentKind::Still);
        assert_eq!(tl2.clips[2].kind, SegmentKind::Card);
        assert!(tl2.style.as_ref().unwrap().loudnorm);
        assert_eq!(tl2.music.as_ref().unwrap().job_id, "01M");
        // and kinds serialize snake_case
        let back = serde_json::to_string(&tl2).unwrap();
        assert!(back.contains("\"kind\":\"still\""));
    }

    // -- integration: the full engine against real ffmpeg (skips when absent) --

    fn synth(args: &[&str]) {
        let ok = std::process::Command::new("ffmpeg")
            .args(["-nostdin", "-y", "-hide_banner", "-loglevel", "error"])
            .args(args)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        assert!(ok, "ffmpeg synth failed: {args:?}");
    }

    #[test]
    fn thumbs_poster_video_and_image_not_audio() {
        if !ffmpeg_available() || !ffprobe_available() {
            eprintln!("skipping thumb test: ffmpeg/ffprobe not on PATH");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let clip = dir.path().join("c.mp4");
        let img = dir.path().join("i.png");
        let wav = dir.path().join("m.wav");
        synth(&[
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=2:size=640x360:rate=24",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            clip.to_str().unwrap(),
        ]);
        synth(&[
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=1:size=800x600:rate=1",
            "-frames:v",
            "1",
            img.to_str().unwrap(),
        ]);
        synth(&[
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=220:duration=1",
            wav.to_str().unwrap(),
        ]);

        // video poster (1s in) and image downscale both land as real JPEGs
        for src in [&clip, &img] {
            let t = dir.path().join(format!(
                "{}.thumb.jpg",
                src.file_stem().unwrap().to_str().unwrap()
            ));
            generate_thumb(src, &t).unwrap();
            let bytes = std::fs::read(&t).unwrap();
            assert!(bytes.len() > 100, "thumb too small: {}", bytes.len());
            assert_eq!(&bytes[..2], &[0xff, 0xd8], "not a JPEG");
        }
        // a sub-1s poster point still yields a first-frame poster
        let short = dir.path().join("s.mp4");
        synth(&[
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=0.5:size=320x240:rate=24",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            short.to_str().unwrap(),
        ]);
        let st = dir.path().join("s.thumb.jpg");
        generate_thumb(&short, &st).unwrap();
        assert!(std::fs::metadata(&st).unwrap().len() > 100);
        // audio has no thumbnail — honest error, no file
        let at = dir.path().join("a.thumb.jpg");
        assert!(generate_thumb(&wav, &at).is_err());
        assert!(!at.exists());
    }

    #[test]
    fn e2e_full_grammar_render_with_cache() {
        if !ffmpeg_available() || !ffprobe_available() {
            eprintln!("skipping e2e craft test: ffmpeg/ffprobe not on PATH");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("library");
        std::fs::create_dir_all(&root).unwrap();
        let library = Library::new(&root);
        let jobs = JobStore::open(&dir.path().join("jobs.sqlite")).unwrap();

        // Two clips with mismatched resolution AND frame rate — exactly the
        // input that broke the old unnormalized `-c copy` concat — plus a
        // still image and a music bed.
        let a = dir.path().join("a.mp4");
        let b = dir.path().join("b.mp4");
        let img = dir.path().join("i.png");
        let m = dir.path().join("m.wav");
        synth(&[
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=2:size=320x240:rate=30",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=2:sample_rate=44100",
            "-shortest",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-c:a",
            "aac",
            a.to_str().unwrap(),
        ]);
        synth(&[
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=2:size=640x360:rate=25",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            b.to_str().unwrap(),
        ]);
        synth(&[
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=1:size=500x400:rate=1",
            "-frames:v",
            "1",
            img.to_str().unwrap(),
        ]);
        synth(&[
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=220:duration=6:sample_rate=48000",
            m.to_str().unwrap(),
        ]);

        let ja = library
            .import_bytes(
                &jobs,
                &std::fs::read(&a).unwrap(),
                "a.mp4",
                None,
                None,
                None,
            )
            .unwrap();
        let jb = library
            .import_bytes(
                &jobs,
                &std::fs::read(&b).unwrap(),
                "b.mp4",
                None,
                None,
                None,
            )
            .unwrap();
        let ji = library
            .import_bytes(
                &jobs,
                &std::fs::read(&img).unwrap(),
                "i.png",
                None,
                None,
                None,
            )
            .unwrap();
        let jm = library
            .import_bytes(
                &jobs,
                &std::fs::read(&m).unwrap(),
                "m.wav",
                None,
                None,
                None,
            )
            .unwrap();
        // the wav import lands as an audio asset
        assert!(matches!(jm.assets[0].kind, crate::types::AssetKind::Audio));

        let mut speed_clip = clip(&jb.job_id.to_string(), 0.0, 2.0);
        speed_clip.speed = 2.0; // 2s source → 1s on the master clock
        let mut still = clip(&ji.job_id.to_string(), 0.0, 0.0);
        still.kind = SegmentKind::Still;
        still.dur_s = 1.0;
        still.zoom_from = 1.0;
        still.zoom_to = 1.2;
        let mut card = clip("", 0.0, 0.0);
        card.kind = SegmentKind::Card;
        card.dur_s = 1.0;
        card.card_color = "#101418".into();
        card.captions = vec![TextOverlay {
            text: "THE END".into(),
            start_s: 0.1,
            end_s: 0.9,
            x: 40,
            y: 40,
            fontsize: 40,
            color: String::new(),
            bg_box: false,
        }];
        let mut first = clip(&ja.job_id.to_string(), 0.0, 0.0); // probed → 2s
        first.gain_db = -2.0;
        first.captions = vec![overlay("clip-local", 0.2, 1.0)];

        let tl = VideoTimeline {
            version: 1,
            clips: vec![first, speed_clip, still, card],
            audio_fade_in_s: 0.2,
            audio_fade_out_s: 0.5,
            video_fade_in_s: 0.2,
            video_fade_out_s: 0.3,
            // master-clock overlay living entirely in the SECOND segment —
            // the old engine dropped this one
            overlays: vec![overlay("second act", 2.2, 2.8)],
            image_overlays: vec![],
            music: Some(AudioTrack {
                job_id: jm.job_id.to_string(),
                in_s: 0.0,
                dur_s: 0.0,
                start_s: 0.0,
                gain_db: -6.0,
                fade_in_s: 0.3,
                fade_out_s: 0.5,
            }),
            audio_tracks: vec![],
            style: Some(CraftStyle {
                caption_color: "#FFCC00".into(),
                letterbox_frac: 0.1,
                letterbox_reveal_s: 0.8,
                loudnorm: true,
                ..Default::default()
            }),
            width: 0,
            height: 0,
            fps: 0,
            auto_pad_xfade: false,
            note: Some("u2b e2e".into()),
        };

        let out = render_timeline(&library, &jobs, &root, &tl, None).unwrap();
        assert!(out.ok);
        let out_path = PathBuf::from(out.assets[0].local_path.as_ref().unwrap());
        let p = probe_media(&out_path).unwrap();
        // canvas derived from the first clip; every segment normalized onto it
        assert_eq!((p.width, p.height), (320, 240));
        assert!((p.fps - 30.0).abs() < 0.5);
        // master duration = 2 (clip) + 1 (2s@2×) + 1 (still) + 1 (card)
        assert!(
            (p.duration_s - 5.0).abs() < 0.35,
            "duration {}",
            p.duration_s
        );
        // the mix + loudnorm passes delivered an audio track
        assert!(p.has_audio);

        // eager thumbs: the imported video and the craft output both carry posters
        let ja_media = resolve_job_media(&root, &ja.job_id.to_string()).unwrap();
        assert!(ja_media.parent().unwrap().join("thumb.jpg").is_file());
        assert!(out_path.parent().unwrap().join("thumb.jpg").is_file());

        // provenance rides the craft job's meta.json
        let meta_path = out_path.parent().unwrap().join("meta.json");
        let meta: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(meta_path).unwrap()).unwrap();
        assert_eq!(meta["provenance"]["engine"], "craft-u2b");
        assert_eq!(meta["provenance"]["contract_version"], 1);
        assert_eq!(meta["provenance"]["timeline"]["version"], 1);

        // the segment cache filled, and a second render rides it entirely
        let cache = segment_cache_dir(&library);
        let count = std::fs::read_dir(&cache).unwrap().flatten().count();
        assert_eq!(count, 4, "each segment cached once");
        let pre = crate::types::JobId::new();
        let out2 = render_timeline(&library, &jobs, &root, &tl, Some(pre.clone())).unwrap();
        assert!(out2.ok);
        // the async flow's pre-minted id is honored on import
        assert_eq!(out2.job_id, pre);
        assert!(matches!(
            jobs.get(&pre).unwrap().unwrap().status,
            crate::types::JobStatus::Done
        ));
        let count2 = std::fs::read_dir(&cache).unwrap().flatten().count();
        assert_eq!(count2, 4, "second render re-used every cached segment");
    }

    #[test]
    fn transitions_plan_dip_flash_and_xfade_accurately() {
        // flash_white keeps exact duration (zero overlap) and paints white fades
        let a = clip("01A", 0.0, 4.0);
        let mut b = clip("01B", 0.0, 4.0);
        b.transition = Some(TransitionSpec {
            kind: "flash_white".into(),
            dur_s: 0.5,
        });
        let tl = bare_timeline(vec![a, b]);
        let (plans, total) = plan_one(&tl, probe(4.0, 640, 360, 24.0, false)).unwrap();
        assert!((total - 8.0).abs() < 1e-6);
        assert_eq!(plans[0].fade_out_color, "white");
        assert_eq!(plans[1].fade_in_color, "white");
        assert!(plans[1].xfade_in.is_none());

        // style.default_transition applies to every i > 0 with zero lip-sync drift
        // when dip_black/flash_white, and explicit `kind: "cut"` overrides to hard cut.
        let c0 = clip("01A", 0.0, 4.0);
        let c1 = clip("01B", 0.0, 4.0);
        let mut c2 = clip("01C", 0.0, 4.0);
        c2.transition = Some(TransitionSpec {
            kind: "cut".into(),
            dur_s: 0.0,
        });
        let mut c3 = clip("01D", 0.0, 4.0);
        c3.transition = Some(TransitionSpec {
            kind: "flash_white".into(),
            dur_s: 0.25,
        });
        let mut tl_def = bare_timeline(vec![c0, c1, c2, c3]);
        tl_def.style = Some(CraftStyle {
            default_transition: Some(TransitionSpec {
                kind: "dip_black".into(),
                dur_s: 0.25,
            }),
            ..Default::default()
        });
        let (p_def, tot_def) = plan_one(&tl_def, probe(4.0, 640, 360, 24.0, false)).unwrap();
        assert!((tot_def - 16.0).abs() < 1e-6, "zero-overlap drift check");
        assert_eq!(p_def[0].fade_in_s, 0.0, "segment 0 never inherits default");
        assert!(p_def[0].fade_out_s > 0.0 && p_def[1].fade_in_s > 0.0);
        assert_eq!(p_def[1].fade_in_color, "black");
        assert_eq!(
            p_def[1].fade_out_s, 0.0,
            "explicit cut on c2 suppresses dip"
        );
        assert_eq!(p_def[2].fade_in_s, 0.0, "explicit cut on c2 suppresses dip");
        assert_eq!(p_def[2].fade_out_color, "white");
        assert_eq!(p_def[3].fade_in_color, "white");

        // xfade dissolve overlaps by dur_s and adjusts master clock
        let a2 = clip("01A", 0.0, 4.0);
        let mut b2 = clip("01B", 0.0, 4.0);
        b2.transition = Some(TransitionSpec {
            kind: "dissolve".into(),
            dur_s: 0.5,
        });
        let tl2 = bare_timeline(vec![a2, b2]);
        let (plans2, total2) = plan_one(&tl2, probe(4.0, 640, 360, 24.0, false)).unwrap();
        assert!((total2 - 7.5).abs() < 1e-6);
        assert!((plans2[1].start_master - 3.5).abs() < 1e-6);
        assert_eq!(
            plans2[1].xfade_in.as_ref().map(|(k, _)| k.as_str()),
            Some("dissolve")
        );

        // segment 0 cannot have a non-cut incoming transition
        let mut bad0 = clip("01A", 0.0, 4.0);
        bad0.transition = Some(TransitionSpec {
            kind: "fade".into(),
            dur_s: 0.5,
        });
        assert!(plan_one(
            &bare_timeline(vec![bad0]),
            probe(4.0, 640, 360, 24.0, false)
        )
        .is_err());

        // unknown xfade kind is rejected (no filtergraph injection)
        let a3 = clip("01A", 0.0, 4.0);
        let mut bad3 = clip("01B", 0.0, 4.0);
        bad3.transition = Some(TransitionSpec {
            kind: "fade:offset=0;evil".into(),
            dur_s: 0.5,
        });
        assert!(plan_one(
            &bare_timeline(vec![a3, bad3]),
            probe(4.0, 640, 360, 24.0, false)
        )
        .is_err());
    }

    #[test]
    fn e2e_extract_frame_and_xfade_render() {
        if !ffmpeg_available() || !ffprobe_available() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("library");
        std::fs::create_dir_all(&root).unwrap();
        let library = Library::new(&root);
        let jobs = JobStore::open(&dir.path().join("jobs.sqlite")).unwrap();

        let v1 = dir.path().join("v1.mp4");
        let v2 = dir.path().join("v2.mp4");
        synth(&[
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=2:size=320x180:rate=24",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            v1.to_str().unwrap(),
        ]);
        synth(&[
            "-f",
            "lavfi",
            "-i",
            "color=c=blue:duration=2:size=320x180:rate=24",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            v2.to_str().unwrap(),
        ]);

        // Extract exact last frame and verify it imports as a PNG library image
        let extracted = extract_frame(
            &library,
            &jobs,
            &v1,
            FramePosition::Last,
            Some("last frame test"),
            None,
        )
        .unwrap();
        assert!(extracted.ok);
        assert!(matches!(
            extracted.assets[0].kind,
            crate::types::AssetKind::Image
        ));
        let frame_path = PathBuf::from(extracted.assets[0].local_path.as_ref().unwrap());
        let png_bytes = std::fs::read(&frame_path).unwrap();
        assert_eq!(&png_bytes[..8], b"\x89PNG\r\n\x1a\n");

        // Render two clips joined with a 0.5s dissolve xfade -> ~3.5s total
        let j1 = library
            .import_bytes(
                &jobs,
                &std::fs::read(&v1).unwrap(),
                "v1.mp4",
                None,
                None,
                None,
            )
            .unwrap();
        let j2 = library
            .import_bytes(
                &jobs,
                &std::fs::read(&v2).unwrap(),
                "v2.mp4",
                None,
                None,
                None,
            )
            .unwrap();
        let c1 = clip(&j1.job_id.to_string(), 0.0, 2.0);
        let mut c2 = clip(&j2.job_id.to_string(), 0.0, 2.0);
        c2.transition = Some(TransitionSpec {
            kind: "dissolve".into(),
            dur_s: 0.5,
        });
        let tl = bare_timeline(vec![c1, c2]);
        let out = render_timeline(&library, &jobs, &root, &tl, None).unwrap();
        assert!(out.ok);
        let out_path = PathBuf::from(out.assets[0].local_path.as_ref().unwrap());
        let p = probe_media(&out_path).unwrap();
        assert!(
            (p.duration_s - 3.5).abs() < 0.3,
            "expected ~3.5s after 0.5s dissolve, got {:.3}s",
            p.duration_s
        );
    }

    #[test]
    fn image_overlay_parsing_and_filter_graph() {
        assert_eq!(
            parse_overlay_job_ref("library:01ABCDEF#2", None).unwrap(),
            ("01ABCDEF".to_string(), 2)
        );
        assert_eq!(
            parse_overlay_job_ref("01ABCDEF#1", Some(3)).unwrap(),
            ("01ABCDEF".to_string(), 3)
        );
        assert!(parse_overlay_job_ref("../evil#0", None).is_err());

        let fg = image_overlay_filter_graph(&[ResolvedImageOverlay {
            src: PathBuf::from("/tmp/layer.png"),
            start_s: 0.5,
            end_s: 2.5,
            x: 10,
            y: 20,
            x_end: Some(60),
            y_end: None,
            width: Some(128),
            height: None,
            opacity: 0.8,
            fade_in_s: 0.3,
            fade_out_s: 0.4,
        }]);
        assert!(fg.starts_with("[0:v]format=rgba[base0];"));
        assert!(fg.contains("[1:v]format=rgba,scale=128:-1,colorchannelmixer=aa=0.800"));
        assert!(fg.contains("fade=t=in:st=0.500:d=0.300:alpha=1"));
        assert!(fg.contains("fade=t=out:st=2.100:d=0.400:alpha=1"));
        assert!(
            fg.contains("overlay=x='10+(50)*min(max((t-0.500)/2.000\\,0)\\,1)':y=20:format=rgb")
        );
        assert!(fg.ends_with("setsar=1,format=yuv420p[vout]"));

        // Animated VP9 alpha WebM overlay: must prepend `-c:v libvpx-vp9` and shift PTS onto master clock.
        let webm_ov = ResolvedImageOverlay {
            src: PathBuf::from("/tmp/stamp.webm"),
            start_s: 1.25,
            end_s: 3.75,
            x: 0,
            y: 0,
            x_end: None,
            y_end: None,
            width: None,
            height: None,
            opacity: 1.0,
            fade_in_s: 0.0,
            fade_out_s: 0.0,
        };
        let fg_webm = image_overlay_filter_graph(std::slice::from_ref(&webm_ov));
        assert!(fg_webm.contains("[1:v]setpts=PTS-STARTPTS+1.250/TB,format=rgba[ov0]"));
        let args = image_overlay_args(
            Path::new("/tmp/base.mp4"),
            &[webm_ov],
            CANVAS,
            5.0,
            Path::new("/tmp/out.mp4"),
        );
        assert!(
            args.windows(4).any(|w| {
                w[0] == "-c:v" && w[1] == "libvpx-vp9" && w[2] == "-i" && w[3] == "/tmp/stamp.webm"
            }),
            "expected `-c:v libvpx-vp9 -i /tmp/stamp.webm`, got: {args:?}"
        );
    }

    #[test]
    fn e2e_rgba_image_overlay_render() {
        if !ffmpeg_available() || !ffprobe_available() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("library");
        std::fs::create_dir_all(&root).unwrap();
        let library = Library::new(&root);
        let jobs = JobStore::open(&dir.path().join("jobs.sqlite")).unwrap();

        let v1 = dir.path().join("base.mp4");
        let ov_png = dir.path().join("badge.png");
        synth(&[
            "-f",
            "lavfi",
            "-i",
            "color=c=navy:duration=2:size=320x180:rate=24",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            v1.to_str().unwrap(),
        ]);
        // Synthesize a genuine RGBA transparent PNG overlay (semi-transparent gold box)
        synth(&[
            "-f",
            "lavfi",
            "-i",
            "color=c=0xD4A84B@0.75:size=64x64",
            "-frames:v",
            "1",
            "-pix_fmt",
            "rgba",
            ov_png.to_str().unwrap(),
        ]);
        let jv = library
            .import_bytes(
                &jobs,
                &std::fs::read(&v1).unwrap(),
                "base.mp4",
                None,
                None,
                None,
            )
            .unwrap();
        let jov = library
            .import_bytes(
                &jobs,
                &std::fs::read(&ov_png).unwrap(),
                "badge.png",
                None,
                None,
                None,
            )
            .unwrap();
        let mut tl = bare_timeline(vec![clip(&jv.job_id.to_string(), 0.0, 2.0)]);
        tl.image_overlays.push(ImageOverlay {
            job_id: format!("library:{}#0", jov.job_id),
            asset_index: None,
            start_s: 0.2,
            end_s: 1.8,
            x: 10,
            y: 20,
            x_end: Some(120),
            y_end: Some(40),
            width: Some(48),
            height: None,
            opacity: 0.9,
            fade_in_s: 0.2,
            fade_out_s: 0.2,
        });
        let out = render_timeline(&library, &jobs, &root, &tl, None).unwrap();
        assert!(out.ok);
        let out_path = PathBuf::from(out.assets[0].local_path.as_ref().unwrap());
        let p = probe_media(&out_path).unwrap();
        assert_eq!((p.width, p.height), (320, 180));
        assert!(
            (p.duration_s - 2.0).abs() < 0.25,
            "expected ~2.0s, got {:.3}s",
            p.duration_s
        );
    }

    #[test]
    fn e2e_animated_webm_alpha_overlay_render() {
        if !ffmpeg_available() || !ffprobe_available() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("library");
        std::fs::create_dir_all(&root).unwrap();
        let library = Library::new(&root);
        let jobs = JobStore::open(&dir.path().join("jobs.sqlite")).unwrap();

        let base = dir.path().join("base.mp4");
        let ov_webm = dir.path().join("stamp.webm");
        synth(&[
            "-f",
            "lavfi",
            "-i",
            "color=c=0x112233:duration=2:size=320x180:rate=24",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            base.to_str().unwrap(),
        ]);
        // Synthesize a genuine VP9 yuva420p transparent animated WebM overlay.
        synth(&[
            "-f",
            "lavfi",
            "-i",
            "color=c=0xFF2244@0.65:duration=1:size=80x40:rate=24",
            "-c:v",
            "libvpx-vp9",
            "-pix_fmt",
            "yuva420p",
            "-auto-alt-ref",
            "0",
            "-deadline",
            "realtime",
            ov_webm.to_str().unwrap(),
        ]);
        let jbase = library
            .import_bytes(
                &jobs,
                &std::fs::read(&base).unwrap(),
                "base.mp4",
                None,
                None,
                None,
            )
            .unwrap();
        let jov = library
            .import_bytes(
                &jobs,
                &std::fs::read(&ov_webm).unwrap(),
                "stamp.webm",
                None,
                None,
                None,
            )
            .unwrap();
        let mut tl = bare_timeline(vec![clip(&jbase.job_id.to_string(), 0.0, 2.0)]);
        tl.image_overlays.push(ImageOverlay {
            job_id: jov.job_id.to_string(),
            asset_index: None,
            start_s: 0.5,
            end_s: 1.5,
            x: 24,
            y: 24,
            x_end: None,
            y_end: None,
            width: None,
            height: None,
            opacity: 1.0,
            fade_in_s: 0.0,
            fade_out_s: 0.0,
        });
        let out = render_timeline(&library, &jobs, &root, &tl, None).unwrap();
        assert!(out.ok);
        let out_path = PathBuf::from(out.assets[0].local_path.as_ref().unwrap());
        let p = probe_media(&out_path).unwrap();
        assert_eq!((p.width, p.height), (320, 180));
        assert!(
            (p.duration_s - 2.0).abs() < 0.25,
            "expected ~2.0s, got {:.3}s",
            p.duration_s
        );
    }

    #[test]
    fn e2e_multitrack_audio_and_centered_subtitles() {
        if !ffmpeg_available() || !ffprobe_available() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("library");
        std::fs::create_dir_all(&root).unwrap();
        let library = Library::new(&root);
        let jobs = JobStore::open(&dir.path().join("jobs.sqlite")).unwrap();

        let v1 = dir.path().join("scene.mp4");
        let bed = dir.path().join("bed.wav");
        let vo = dir.path().join("vo.wav");
        synth(&[
            "-f",
            "lavfi",
            "-i",
            "color=c=#111622:duration=3:size=320x180:rate=24",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            v1.to_str().unwrap(),
        ]);
        synth(&[
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=220:duration=3",
            bed.to_str().unwrap(),
        ]);
        synth(&[
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=1.2",
            vo.to_str().unwrap(),
        ]);
        let jv = library
            .import_bytes(
                &jobs,
                &std::fs::read(&v1).unwrap(),
                "scene.mp4",
                None,
                None,
                None,
            )
            .unwrap();
        let jbed = library
            .import_bytes(
                &jobs,
                &std::fs::read(&bed).unwrap(),
                "bed.wav",
                None,
                None,
                None,
            )
            .unwrap();
        let jvo = library
            .import_bytes(
                &jobs,
                &std::fs::read(&vo).unwrap(),
                "vo.wav",
                None,
                None,
                None,
            )
            .unwrap();

        let mut tl = bare_timeline(vec![clip(&jv.job_id.to_string(), 0.0, 3.0)]);
        tl.overlays.push(TextOverlay {
            text: "SIGNAL LOCKED".into(),
            start_s: 0.4,
            end_s: 2.6,
            x: -1,
            y: -24,
            fontsize: 20,
            color: "#ECE8DE".into(),
            bg_box: true,
        });
        tl.music = Some(AudioTrack {
            job_id: jbed.job_id.to_string(),
            in_s: 0.0,
            dur_s: 0.0,
            start_s: 0.0,
            gain_db: -14.0,
            fade_in_s: 0.2,
            fade_out_s: 0.4,
        });
        tl.audio_tracks.push(AudioTrack {
            job_id: format!("library:{}", jvo.job_id),
            in_s: 0.0,
            dur_s: 1.0,
            start_s: 0.6,
            gain_db: 0.0,
            fade_in_s: 0.05,
            fade_out_s: 0.05,
        });

        let out = render_timeline(&library, &jobs, &root, &tl, None).unwrap();
        assert!(out.ok);
        let out_path = PathBuf::from(out.assets[0].local_path.as_ref().unwrap());
        let p = probe_media(&out_path).unwrap();
        assert!(p.has_audio);
        assert_eq!((p.width, p.height), (320, 180));
        assert!((p.duration_s - 3.0).abs() < 0.3, "got {:.3}s", p.duration_s);
    }

    #[test]
    fn auto_pad_xfade_preserves_exact_master_clock_and_clamps_tight_headroom() {
        let mut c0 = clip("job_a", 0.0, 14.0);
        let mut c1 = clip("job_b", 0.0, 14.0);
        c1.transition = Some(TransitionSpec {
            kind: "zoomin".into(),
            dur_s: 0.333,
        });
        let mut c2 = clip("job_c", 0.0, 10.0);
        c2.transition = Some(TransitionSpec {
            kind: "pixelize".into(),
            dur_s: 0.375,
        });
        let mut tl = bare_timeline(vec![c0.clone(), c1.clone(), c2.clone()]);
        tl.auto_pad_xfade = true;

        // c0 has 14.375s (enough slack for full 0.333s pad -> 14.333s <= 14.335s),
        // c1 has 14.200s (only 0.160s safe slack -> clamps c2 xfade cleanly to ~0.167s!).
        let sources: Vec<(Option<PathBuf>, &TimelineClip)> = tl
            .clips
            .iter()
            .map(|c| (Some(PathBuf::from("/x/clip.mp4")), c))
            .collect();
        let probes = vec![
            Some(MediaProbe {
                duration_s: 14.375,
                width: 1536,
                height: 672,
                fps: 24.0,
                has_video: true,
                has_audio: false,
            }),
            Some(MediaProbe {
                duration_s: 14.200,
                width: 1536,
                height: 672,
                fps: 24.0,
                has_video: true,
                has_audio: false,
            }),
            Some(MediaProbe {
                duration_s: 14.375,
                width: 1536,
                height: 672,
                fps: 24.0,
                has_video: true,
                has_audio: false,
            }),
        ];
        let (plans, master) = plan_segments(&tl, &sources, &probes, CANVAS).unwrap();
        // Segment 0 padded by 8 frames (0.333s), segment 1 starts at exact 14.000s!
        assert!((plans[0].dur - (14.0 + 8.0 / 24.0)).abs() < 1e-4);
        assert!((plans[1].start_master - 14.0).abs() < 1e-4);
        // Segment 1 clamped safely <= 14.160s and c2's xfade clamped to match -> master stays 38.0s!
        assert!(plans[1].src_window <= 14.161);
        assert!(plans[2].xfade_in.as_ref().unwrap().1 < 0.25);
        assert!((plans[2].start_master - 28.0).abs() < 0.05);
        assert!((master - 38.0).abs() < 0.05, "got master={master:.4}");

        // Suppress unused-variable warning on cloned templates
        c0.out_s = 1.0;
        c1.out_s = 1.0;
        c2.out_s = 1.0;
    }

    #[test]
    fn spectral_flux_peak_picker_hits_transients_and_respects_min_gap() {
        let sr = 16_000usize;
        let total = sr * 10; // 10s
        let mut pcm = vec![0i16; total];
        // Inject 4 crisp snare/bass bursts at 1.5s, 2.1s (too close to 1.5s!), 4.8s, 7.9s.
        for &(sec, amp) in &[
            (1.5, 28_000.0),
            (2.1, 20_000.0),
            (4.8, 26_000.0),
            (7.9, 24_000.0),
        ] {
            let start = (sec * sr as f64) as usize;
            for k in 0..800 {
                let env = (-f64::from(k as u32) / 250.0).exp();
                let sign = if k % 2 == 0 { 1.0 } else { -1.0 };
                pcm[start + k] = (amp * env * sign) as i16;
            }
        }
        let peaks = pick_spectral_flux_peaks(&pcm, sr as u32, 4, 2.2, 0.35);
        assert_eq!(
            peaks.len(),
            3,
            "expected 3 well-spaced peaks, got {peaks:?}"
        );
        assert!((peaks[0] - 1.5).abs() < 0.08, "p0={}", peaks[0]);
        assert!((peaks[1] - 4.8).abs() < 0.08, "p1={}", peaks[1]);
        assert!((peaks[2] - 7.9).abs() < 0.08, "p2={}", peaks[2]);
    }

    #[test]
    fn clip_fx_filters_and_cache_key_reflect_triggers() {
        let mut plan = SegmentPlan {
            kind: SegmentKind::Clip,
            src: Some(PathBuf::from("/x/a.mp4")),
            in_s: 0.0,
            src_window: 8.0,
            dur: 8.0,
            start_master: 0.0,
            has_audio: false,
            gain_db: 0.0,
            speed: 1.0,
            zoom_from: 1.0,
            zoom_to: 1.0,
            card_color: String::new(),
            captions: vec![],
            fade_in_s: 0.0,
            fade_out_s: 0.0,
            fade_in_color: "black",
            fade_out_color: "black",
            xfade_in: None,
            letterbox: None,
            fx: None,
        };
        let k_none = segment_cache_key(&plan, CANVAS);
        plan.fx = Some(ResolvedClipFx {
            shift_px: 6,
            vshift_px: 2,
            contrast: 1.08,
            saturation: 1.10,
            window_s: 0.22,
            trigger_times_s: vec![1.5, 4.8],
        });
        let k_fx = segment_cache_key(&plan, CANVAS);
        assert_ne!(k_none, k_fx);
        let vf = segment_vf(&plan, CANVAS);
        assert!(vf.contains("rgbashift=rh=6:bh=-6:gv=2:edge=smear:enable='between(t\\,1.390\\,1.610)+between(t\\,4.690\\,4.910)'"), "vf={vf}");
        assert!(vf.contains("eq=contrast=1.080:saturation=1.100:enable='between(t\\,1.390\\,1.610)+between(t\\,4.690\\,4.910)'"));
    }
}
