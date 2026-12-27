//! Pure-Rust MiniMax H3 `5 + 17k` & `40 Hz` Timeline, Audio Stem Slicer, Sigma Presets & Seam Masks.
//!
//! Clean-room MIT Rust port adapted from `ComfyUI-MiniMaxH3-Experiment`:
//! - `timeline/{video_length,audio_selector,loop_output}.py`
//! - `conditioning/{flf_chain,flf_motion}.py`
//! - `sampling/{continuation,flow_continuation,seam_refinement,custom_sigmas}.py`
//!
//! (`Copyright (c) 2026 kentskooking`, MIT License).

use std::f64::consts::PI;
use std::ffi::OsString;
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

/// Native MiniMax H3 video generation frame rate (`24.0 fps`).
pub const H3_FPS: f64 = 24.0;
/// Native MiniMax H3 Audio-VAE tick rate (`32000 Hz / 800 hop = 40.0 Hz`).
pub const H3_AUDIO_TICK_HZ: f64 = 40.0;
/// Native MiniMax H3 Video-VAE temporal packing cycle (`1 + 4 + 4 + 4 + 4 = 17` frames per 5 latent tokens).
pub const H3_FRAME_PER_TOKEN: [usize; 5] = [1, 4, 4, 4, 4];
/// Maximum single-window frame count supported by H3 snapping helpers (`150s @ 24 fps`).
pub const H3_MAX_SNAP_FRAMES: usize = 3600;

/// Floor `frames` (`>= 5`) down to the largest valid MiniMax H3 `5 + 17k` window (`5, 22, 39, 56, 73, 90, 107, 124, ...`).
#[inline]
pub fn floor_h3_frames(frames: usize) -> usize {
    let clamped = frames.max(5);
    5 + ((clamped - 5) / 17) * 17
}

/// Snap `frames` to the nearest valid MiniMax H3 `5 + 17k` window (clamped `5..=3600`).
#[inline]
pub fn snap_h3_frames(frames: usize) -> usize {
    let clamped = frames.max(5);
    let k = (clamped - 5 + 8) / 17;
    (5 + k * 17).min(H3_MAX_SNAP_FRAMES)
}

/// Snap a duration in seconds (`24 fps`) to the nearest valid H3 `(frames, exact_seconds)` pair.
#[inline]
pub fn snap_h3_seconds(seconds: f64) -> (usize, f64) {
    let raw_frames = if seconds.is_finite() && seconds > 0.0 {
        (seconds * H3_FPS).round() as usize
    } else {
        5
    };
    let frames = snap_h3_frames(raw_frames);
    (frames, frames as f64 / H3_FPS)
}

/// Compute H3 Video-VAE temporal latent token count `T_v` for a pixel frame count `frames >= 1`.
///
/// For native `5 + 17k` windows, returns `2 + 5k`.
#[inline]
pub fn video_latent_steps(frames: usize) -> usize {
    let f = frames.max(1);
    let q = (f - 1) / 17;
    let r = (f - 1) % 17;
    1 + 5 * q + r.div_ceil(4)
}

/// Map a 0-based pixel frame index `frame` (`24 fps`) to its 0-based H3 Video-VAE `(1,4,4,4,4)` latent token index.
#[inline]
pub fn pixel_frame_to_latent_index(frame: usize) -> usize {
    let q = frame / 17;
    let rem = frame % 17;
    5 * q + if rem == 0 { 0 } else { 1 + (rem - 1) / 4 }
}

/// Convert a 0-based `24 fps` video frame index into an exact `40 Hz` H3 Audio-VAE tick index:
/// `round(frame * 40 / 24) = round(5 * frame / 3) = (5 * frame + 1) / 3`.
#[inline]
pub const fn audio_tick(frame: usize) -> usize {
    (5 * frame + 1) / 3
}

/// Snap a requested Diffusion-Forcing continuation overlap context to a valid `5 + 17k` window
/// strictly shorter than `window` (requires `window >= 22`; default `22` = 7 video latents / 37 audio ticks).
pub fn fit_flow_context(requested: usize, window: usize) -> Result<usize> {
    let win = floor_h3_frames(window);
    if win < 22 {
        return Err(Error::invalid_mode(format!(
            "H3 continuation window must be at least 22 frames (got {window} -> {win})"
        )));
    }
    let max_ctx = win - 17;
    Ok(floor_h3_frames(requested.max(5)).min(max_ctx))
}

/// Snap a `flf_motion` destination endpoint inset to the nearest multiple of `17` frames (`..., -34, -17, 0, +17, +34, ...`).
#[inline]
pub fn snap_flf_endpoint_inset(inset_frames: i32) -> i32 {
    ((f64::from(inset_frames)) / 17.0).round() as i32 * 17
}

/// Compute the `loop_all = true` closing bridge window length (`sampling/continuation.py::loop_closing_window`).
///
/// Guarantees a valid `5 + 17k` window carrying `context` outgoing tail frames, at least `29` free
/// bridge frames (default `window - context + 12`), and `context` opening head frames.
pub fn loop_closing_window(window: usize, context: usize, extra_frames: i32) -> usize {
    let w = floor_h3_frames(window);
    let ctx = floor_h3_frames(context);
    let snapped_extra = (f64::from(extra_frames) / 17.0).round() as isize * 17;
    let min_window = 2 * ctx + 29;
    let base_window = min_window.max(w + ctx + 12);
    (base_window as isize + snapped_extra).max(min_window as isize) as usize
}

fn default_anchor_count() -> usize {
    2
}
fn default_window_frames() -> usize {
    124
}
fn default_context_frames() -> usize {
    22
}

/// Input specification for planning a multi-cycle H3 FLF / Flow continuation chain.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct H3ChainScheduleSpec {
    /// Number of keyframe slots / source anchors (`>= 2` for FLF transitions, `>= 1` for I2V chain).
    #[serde(default = "default_anchor_count")]
    pub anchor_count: usize,
    /// Base generation window in frames (`5 + 17k`, default `107` or `124`; must be `>= 22`).
    #[serde(default = "default_window_frames")]
    pub window_frames: usize,
    /// Overlap context carried between consecutive cycles (`5 + 17k < window_frames`, default `22`).
    #[serde(default = "default_context_frames")]
    pub context_frames: usize,
    /// Close the sequence back into anchor `0` (`N -> 1` loop bridge + post-decode `ctx` opening trim).
    #[serde(default)]
    pub loop_all: bool,
    /// Optional `±17k` extra frames added to the final cycle / closing loop bridge.
    #[serde(default)]
    pub closing_extra_frames: i32,
    /// Optional `flf_motion` destination guide inset (`±17k`: negative pushes guide past window end to prevent freeze; positive passes through guide early).
    #[serde(default)]
    pub endpoint_inset_frames: i32,
    /// Reset inset to `0` on every 4th input anchor (`4, 8, 12, ...`).
    #[serde(default)]
    pub skip_every_fourth_inset: bool,
    /// Song start offset in seconds corresponding to global frame `0` (default `0.0`).
    #[serde(default)]
    pub song_start_seconds: f64,
}

impl Default for H3ChainScheduleSpec {
    fn default() -> Self {
        Self {
            anchor_count: 2,
            window_frames: 124,
            context_frames: 22,
            loop_all: false,
            closing_extra_frames: 0,
            endpoint_inset_frames: 0,
            skip_every_fourth_inset: false,
            song_start_seconds: 0.0,
        }
    }
}

/// Planned timing and guide coordinates for a single cycle in [`H3ChainPlan`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct H3PlannedCycle {
    pub cycle_index: usize,
    pub from_anchor: usize,
    pub to_anchor: usize,
    pub is_closing_loop: bool,
    pub start_frame: usize,
    pub window_frames: usize,
    pub end_frame_exclusive: usize,
    pub video_latent_steps: usize,
    pub audio_tick_start: usize,
    pub audio_tick_end: usize,
    pub audio_tick_len: usize,
    pub audio_start_s: f64,
    pub audio_end_s: f64,
    /// Window-local destination guide frame index after `endpoint_inset_frames` (`signed`: can exceed `window_frames - 1` when inset `< 0`).
    pub local_destination_guide_frame: i32,
}

/// Complete deterministic frame, latent, and 40 Hz audio-tick plan for a multi-cycle H3 chain.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct H3ChainPlan {
    pub window_frames: usize,
    pub context_frames: usize,
    pub cycle_count: usize,
    pub loop_all: bool,
    pub snapped_endpoint_inset: i32,
    /// Raw total frames across all cycles before post-decode loop-overlap trim.
    pub raw_total_frames: usize,
    /// Frames trimmed off the opening of the decoded output when `loop_all == true` (`context_frames`, else `0`).
    pub loop_trim_frames: usize,
    /// Final playable output frame count (`raw_total_frames - loop_trim_frames`).
    pub final_output_frames: usize,
    /// Final playable duration in seconds at `24.0 fps`.
    pub final_duration_s: f64,
    pub cycles: Vec<H3PlannedCycle>,
}

/// Compute an exact, zero-drift multi-cycle H3 timeline & 40 Hz audio stem schedule.
pub fn plan_h3_continuation_chain(spec: &H3ChainScheduleSpec) -> Result<H3ChainPlan> {
    if spec.anchor_count < 2 {
        return Err(Error::invalid_mode(
            "H3 FLF / Flow continuation chain requires at least 2 anchors",
        ));
    }
    let window = floor_h3_frames(spec.window_frames);
    let context = fit_flow_context(spec.context_frames, window)?;
    let cycle_count = if spec.loop_all {
        spec.anchor_count
    } else {
        spec.anchor_count - 1
    };
    let snapped_inset = snap_flf_endpoint_inset(spec.endpoint_inset_frames);
    let snapped_extra = (f64::from(spec.closing_extra_frames) / 17.0).round() as isize * 17;
    let song_start = if spec.song_start_seconds.is_finite() && spec.song_start_seconds > 0.0 {
        spec.song_start_seconds
    } else {
        0.0
    };

    let mut cycles = Vec::with_capacity(cycle_count);
    let mut start_frame = 0usize;

    for c in 0..cycle_count {
        let is_last = c + 1 == cycle_count;
        let is_closing_loop = spec.loop_all && is_last;
        let w_c = if is_closing_loop {
            loop_closing_window(window, context, spec.closing_extra_frames)
        } else if is_last && snapped_extra != 0 {
            let min_w = if cycle_count > 1 {
                context + 17
            } else {
                window.min(22)
            };
            (window as isize + snapped_extra).max(min_w as isize) as usize
        } else {
            window
        };

        let end_frame = start_frame + w_c;
        let t0 = audio_tick(start_frame);
        let t1 = audio_tick(end_frame);
        let from_anchor = c;
        let to_anchor = (c + 1) % spec.anchor_count;
        let last_inset = if is_closing_loop || (spec.skip_every_fourth_inset && ((c + 2) % 4 == 0))
        {
            0
        } else {
            snapped_inset
        };
        let local_dest = (w_c as i32) - 1 - last_inset;

        cycles.push(H3PlannedCycle {
            cycle_index: c,
            from_anchor,
            to_anchor,
            is_closing_loop,
            start_frame,
            window_frames: w_c,
            end_frame_exclusive: end_frame,
            video_latent_steps: video_latent_steps(w_c),
            audio_tick_start: t0,
            audio_tick_end: t1,
            audio_tick_len: t1 - t0,
            audio_start_s: song_start + (t0 as f64 / H3_AUDIO_TICK_HZ),
            audio_end_s: song_start + (t1 as f64 / H3_AUDIO_TICK_HZ),
            local_destination_guide_frame: local_dest,
        });

        if !is_last {
            start_frame = end_frame - context;
        }
    }

    let raw_total_frames = cycles.last().map_or(0, |c| c.end_frame_exclusive);
    let loop_trim_frames = if spec.loop_all { context } else { 0 };
    let final_output_frames = raw_total_frames.saturating_sub(loop_trim_frames);

    Ok(H3ChainPlan {
        window_frames: window,
        context_frames: context,
        cycle_count,
        loop_all: spec.loop_all,
        snapped_endpoint_inset: snapped_inset,
        raw_total_frames,
        loop_trim_frames,
        final_output_frames,
        final_duration_s: final_output_frames as f64 / H3_FPS,
        cycles,
    })
}

/// Parse a flexible timecode string (`"12.5"`, `"01:23.4"`, `"00:02:15.25"`) into non-negative seconds.
pub fn parse_timecode_seconds(raw: &str) -> Result<f64> {
    let s = raw.trim();
    if s.is_empty() {
        return Ok(0.0);
    }
    if !s.contains(':') {
        let val: f64 = s.parse().map_err(|_| {
            Error::invalid_mode(format!(
                "invalid timecode '{s}' (expected seconds or [HH:]MM:SS[.ms])"
            ))
        })?;
        if !val.is_finite() || val < 0.0 {
            return Err(Error::invalid_mode(format!(
                "timecode '{s}' must be finite and >= 0"
            )));
        }
        return Ok(val);
    }

    let parts: Vec<&str> = s.split(':').collect();
    let (hours, mins, secs) = match parts.as_slice() {
        [m_s, sec_s] => {
            let m: u32 = m_s
                .parse()
                .map_err(|_| Error::invalid_mode(format!("invalid minutes in '{s}'")))?;
            let sec: f64 = sec_s
                .parse()
                .map_err(|_| Error::invalid_mode(format!("invalid seconds in '{s}'")))?;
            (0u32, m, sec)
        }
        [h_s, m_s, sec_s] => {
            let h: u32 = h_s
                .parse()
                .map_err(|_| Error::invalid_mode(format!("invalid hours in '{s}'")))?;
            let m: u32 = m_s
                .parse()
                .map_err(|_| Error::invalid_mode(format!("invalid minutes in '{s}'")))?;
            let sec: f64 = sec_s
                .parse()
                .map_err(|_| Error::invalid_mode(format!("invalid seconds in '{s}'")))?;
            (h, m, sec)
        }
        _ => {
            return Err(Error::invalid_mode(format!(
                "invalid timecode '{s}' (expected MM:SS[.ms] or HH:MM:SS[.ms])"
            )))
        }
    };

    if mins >= 60 || !secs.is_finite() || !(0.0..60.0).contains(&secs) {
        return Err(Error::invalid_mode(format!(
            "out-of-range MM:SS components in timecode '{s}' (require MM < 60, 0 <= SS < 60)"
        )));
    }
    Ok(f64::from(hours) * 3600.0 + f64::from(mins) * 60.0 + secs)
}

/// Metadata returned by [`slice_h3_audio_stem_wav`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct H3AudioStemSlice {
    pub output_path: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub tick_start: usize,
    pub tick_end: usize,
    pub tick_count: usize,
    pub start_s: f64,
    pub duration_s: f64,
    pub padded_tail_frames: usize,
}

/// Slice a drift-free `40 Hz` H3-tick-aligned audio stem WAV for global video span `[start_frame, start_frame + window_frames)`.
///
/// Uses pure-Rust `hound` directly on WAV sources (preserving native sample rate & stereo channels,
/// zero subprocess overhead) and falls back to bounded `ffmpeg` PCM decode for compressed formats.
/// Automatically zero-pads trailing silence if the source track ends before `tick_end`.
pub fn slice_h3_audio_stem_wav(
    audio_path: &Path,
    song_start_s: f64,
    start_frame: usize,
    window_frames: usize,
    out_wav_path: &Path,
) -> Result<H3AudioStemSlice> {
    if !audio_path.is_file() {
        return Err(Error::invalid_mode(format!(
            "source audio file does not exist: {}",
            audio_path.display()
        )));
    }
    if window_frames < 5 {
        return Err(Error::invalid_mode(
            "H3 audio stem slice window_frames must be >= 5",
        ));
    }
    let song_offset = if song_start_s.is_finite() && song_start_s > 0.0 {
        song_start_s
    } else {
        0.0
    };
    let t0 = audio_tick(start_frame);
    let t1 = audio_tick(start_frame + window_frames);
    let start_s = song_offset + (t0 as f64 / H3_AUDIO_TICK_HZ);
    let end_s = song_offset + (t1 as f64 / H3_AUDIO_TICK_HZ);

    let decoded = decode_audio_interleaved_i16(audio_path)?;
    let sr = decoded.sample_rate;
    let ch = usize::from(decoded.channels.max(1));
    let total_frames = decoded.samples.len() / ch;

    let sample_0 = (start_s * f64::from(sr)).round() as usize;
    let sample_1 = (end_s * f64::from(sr)).round() as usize;
    let needed_frames = sample_1.saturating_sub(sample_0).max(1);

    if let Some(parent) = out_wav_path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }

    let spec = hound::WavSpec {
        channels: decoded.channels.max(1),
        sample_rate: sr,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(out_wav_path, spec)
        .map_err(|e| Error::other(format!("create stem WAV {}: {e}", out_wav_path.display())))?;

    let avail_start = sample_0.min(total_frames);
    let avail_end = sample_1.min(total_frames);
    let copied_frames = avail_end.saturating_sub(avail_start);
    let padded_tail_frames = needed_frames.saturating_sub(copied_frames);

    for &s in &decoded.samples[avail_start * ch..avail_end * ch] {
        writer
            .write_sample(s)
            .map_err(|e| Error::other(format!("write stem WAV sample: {e}")))?;
    }
    for _ in 0..(padded_tail_frames * ch) {
        writer
            .write_sample(0i16)
            .map_err(|e| Error::other(format!("pad stem WAV sample: {e}")))?;
    }
    writer
        .finalize()
        .map_err(|e| Error::other(format!("finalize stem WAV: {e}")))?;

    Ok(H3AudioStemSlice {
        output_path: out_wav_path.display().to_string(),
        sample_rate: sr,
        channels: decoded.channels.max(1),
        tick_start: t0,
        tick_end: t1,
        tick_count: t1 - t0,
        start_s,
        duration_s: needed_frames as f64 / f64::from(sr),
        padded_tail_frames,
    })
}

/// Report returned by [`trim_h3_loop_output_mp4`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct H3LoopTrimReport {
    pub output_path: String,
    pub trimmed_opening_frames: usize,
    pub output_frames: usize,
    pub video_start_s: f64,
    pub audio_start_s: f64,
    pub output_duration_s: f64,
}

/// Post-decode closed-loop overlap trimmer (`timeline/loop_output.py::H3LoopOutputTrim`).
///
/// When an H3 chain runs with `loop_all = true`, the final closing bridge carries a revised copy
/// of the opening `loop_trim_frames` (`ctx_b`) at the end of the clip. Trimming the opening `ctx_b`
/// video frames (`ctx_b / 24.0` s) and exact `audio_tick(ctx_b) / 40.0` s of audio produces a
/// zero-seam infinite loop.
pub fn trim_h3_loop_output_mp4(
    input_mp4: &Path,
    loop_trim_frames: usize,
    raw_total_frames: usize,
    output_mp4: &Path,
) -> Result<H3LoopTrimReport> {
    if !input_mp4.is_file() {
        return Err(Error::invalid_mode(format!(
            "input loop MP4 does not exist: {}",
            input_mp4.display()
        )));
    }
    if loop_trim_frames == 0 {
        if input_mp4 != output_mp4 {
            std::fs::copy(input_mp4, output_mp4)?;
        }
        return Ok(H3LoopTrimReport {
            output_path: output_mp4.display().to_string(),
            trimmed_opening_frames: 0,
            output_frames: raw_total_frames,
            video_start_s: 0.0,
            audio_start_s: 0.0,
            output_duration_s: raw_total_frames as f64 / H3_FPS,
        });
    }
    if raw_total_frames <= loop_trim_frames {
        return Err(Error::invalid_mode(format!(
            "raw_total_frames ({raw_total_frames}) must exceed loop_trim_frames ({loop_trim_frames})"
        )));
    }

    let output_frames = raw_total_frames - loop_trim_frames;
    let video_start_s = loop_trim_frames as f64 / H3_FPS;
    let video_dur_s = output_frames as f64 / H3_FPS;
    let audio_start_s = audio_tick(loop_trim_frames) as f64 / H3_AUDIO_TICK_HZ;
    let audio_end_s = audio_tick(raw_total_frames) as f64 / H3_AUDIO_TICK_HZ;

    if let Some(parent) = output_mp4.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }

    let probe = crate::craft_video::probe_media(input_mp4).ok();
    let has_audio = probe.map(|p| p.has_audio).unwrap_or(false);

    let vf = format!(
        "trim=start_frame={loop_trim_frames}:end_frame={raw_total_frames},setpts=PTS-STARTPTS"
    );
    let mut args: Vec<OsString> = ["-nostdin", "-y", "-hide_banner", "-loglevel", "error", "-i"]
        .into_iter()
        .map(OsString::from)
        .collect();
    args.push(input_mp4.as_os_str().to_os_string());
    args.push(OsString::from("-vf"));
    args.push(OsString::from(vf));
    if has_audio {
        let af =
            format!("atrim=start={audio_start_s:.6}:end={audio_end_s:.6},asetpts=PTS-STARTPTS");
        args.push(OsString::from("-af"));
        args.push(OsString::from(af));
        args.push(OsString::from("-c:a"));
        args.push(OsString::from("aac"));
        args.push(OsString::from("-b:a"));
        args.push(OsString::from("192k"));
    } else {
        args.push(OsString::from("-an"));
    }
    args.extend(
        [
            "-c:v",
            "libx264",
            "-preset",
            "fast",
            "-crf",
            "14",
            "-pix_fmt",
            "yuv420p",
            "-t",
            &format!("{video_dur_s:.6}"),
            "-movflags",
            "+faststart",
        ]
        .into_iter()
        .map(OsString::from),
    );
    args.push(output_mp4.as_os_str().to_os_string());

    let out = crate::subprocess::run_ffmpeg_bounded(
        args,
        Duration::from_secs(180),
        crate::subprocess::DEFAULT_MAX_STDOUT_BYTES,
    )?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(Error::other(format!(
            "ffmpeg H3 loop trim failed: {}",
            stderr.trim()
        )));
    }

    Ok(H3LoopTrimReport {
        output_path: output_mp4.display().to_string(),
        trimmed_opening_frames: loop_trim_frames,
        output_frames,
        video_start_s,
        audio_start_s,
        output_duration_s: video_dur_s,
    })
}

// ============================================================================
// Curated H3 Sigma & Shift Presets (`sampling/custom_sigmas.py`)
// ============================================================================

/// Curated MiniMax H3 video/audio shift & 21-knot sigma curve presets (`custom_sigmas.py`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum H3SigmaPreset {
    /// `"T2V - Max Surreal (shift 6, denoise 0.75)"` (`shift_video = 6.0`, `shift_audio = 3.0`).
    #[serde(
        rename = "t2v_max_surreal_6",
        alias = "t2v_max_surreal6",
        alias = "t2v-max-surreal-6",
        alias = "t2v_max_surreal"
    )]
    T2vMaxSurreal6,
    /// `"T2V - Balanced (shift 7, denoise 0.80)"` (`shift_video = 7.0`, `shift_audio = 3.0`, default).
    #[serde(
        rename = "t2v_balanced_7",
        alias = "t2v_balanced7",
        alias = "t2v-balanced-7",
        alias = "t2v_balanced"
    )]
    T2vBalanced7,
    /// `"T2V - Safest (shift 8, denoise 0.85)"` (`shift_video = 8.0`, `shift_audio = 3.0`).
    #[serde(
        rename = "t2v_safest_8",
        alias = "t2v_safest8",
        alias = "t2v-safest-8",
        alias = "t2v_safest"
    )]
    T2vSafest8,
    /// `"I2V - Surreal (shift 7, 1.0 anchor)"` (`shift_video = 7.0`, `shift_audio = 3.0`).
    #[serde(
        rename = "i2v_surreal_7",
        alias = "i2v_surreal7",
        alias = "i2v-surreal-7",
        alias = "i2v_surreal"
    )]
    I2vSurreal7,
    /// `"I2V - Safe Surreal (shift 8, 1.0 anchor)"` (`shift_video = 8.0`, `shift_audio = 3.0`).
    #[serde(
        rename = "i2v_safe_surreal_8",
        alias = "i2v_safe_surreal8",
        alias = "i2v-safe-surreal-8",
        alias = "i2v_safe_surreal"
    )]
    I2vSafeSurreal8,
}

impl H3SigmaPreset {
    pub fn parse(raw: &str) -> Result<Self> {
        let s = raw.trim().to_ascii_lowercase();
        match s.as_str() {
            "t2v_max_surreal_6"
            | "t2v-max-surreal-6"
            | "t2v_max_surreal"
            | "t2v - max surreal (shift 6, denoise 0.75)" => Ok(Self::T2vMaxSurreal6),
            "t2v_balanced_7"
            | "t2v-balanced-7"
            | "t2v_balanced"
            | "default"
            | "t2v - balanced (shift 7, denoise 0.80)" => Ok(Self::T2vBalanced7),
            "t2v_safest_8"
            | "t2v-safest-8"
            | "t2v_safest"
            | "t2v - safest (shift 8, denoise 0.85)" => Ok(Self::T2vSafest8),
            "i2v_surreal_7"
            | "i2v-surreal-7"
            | "i2v_surreal"
            | "i2v - surreal (shift 7, 1.0 anchor)" => Ok(Self::I2vSurreal7),
            "i2v_safe_surreal_8"
            | "i2v-safe-surreal-8"
            | "i2v_safe_surreal"
            | "i2v - safe surreal (shift 8, 1.0 anchor)" => Ok(Self::I2vSafeSurreal8),
            _ => Err(Error::invalid_mode(format!(
                "unknown H3 sigma preset '{raw}' (expected t2v_max_surreal_6, t2v_balanced_7, t2v_safest_8, i2v_surreal_7, or i2v_safe_surreal_8)"
            ))),
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::T2vMaxSurreal6 => "T2V - Max Surreal (shift 6, denoise 0.75)",
            Self::T2vBalanced7 => "T2V - Balanced (shift 7, denoise 0.80)",
            Self::T2vSafest8 => "T2V - Safest (shift 8, denoise 0.85)",
            Self::I2vSurreal7 => "I2V - Surreal (shift 7, 1.0 anchor)",
            Self::I2vSafeSurreal8 => "I2V - Safe Surreal (shift 8, 1.0 anchor)",
        }
    }

    pub const fn shifts(self) -> (f32, f32) {
        match self {
            Self::T2vMaxSurreal6 => (6.0, 3.0),
            Self::T2vBalanced7 => (7.0, 3.0),
            Self::T2vSafest8 => (8.0, 3.0),
            Self::I2vSurreal7 => (7.0, 3.0),
            Self::I2vSafeSurreal8 => (8.0, 3.0),
        }
    }

    #[allow(clippy::approx_constant)]
    pub const fn reference_knots(self) -> [f32; 21] {
        match self {
            Self::T2vMaxSurreal6 => [
                0.9450, 0.9345, 0.9232, 0.9108, 0.8974, 0.8825, 0.8662, 0.8481, 0.8279, 0.8053,
                0.7797, 0.7506, 0.7171, 0.6783, 0.6326, 0.5782, 0.5123, 0.4308, 0.3273, 0.1916,
                0.0900,
            ],
            Self::T2vBalanced7 => [
                0.9655, 0.9568, 0.9474, 0.9370, 0.9256, 0.9130, 0.8991, 0.8835, 0.8660, 0.8462,
                0.8235, 0.7975, 0.7671, 0.7313, 0.6885, 0.6364, 0.5714, 0.4884, 0.3784, 0.2258,
                0.1000,
            ],
            Self::T2vSafest8 => [
                0.9757, 0.9682, 0.9600, 0.9512, 0.9413, 0.9302, 0.9182, 0.9045, 0.8889, 0.8716,
                0.8512, 0.8276, 0.8005, 0.7674, 0.7273, 0.6788, 0.6160, 0.5333, 0.4232, 0.2597,
                0.1200,
            ],
            Self::I2vSurreal7 => [
                1.0000, 0.9680, 0.9589, 0.9490, 0.9380, 0.9260, 0.9125, 0.8975, 0.8805, 0.8613,
                0.8394, 0.8140, 0.7844, 0.7493, 0.7071, 0.6555, 0.5908, 0.5073, 0.3955, 0.2381,
                0.0500,
            ],
            Self::I2vSafeSurreal8 => [
                1.0000, 0.9780, 0.9702, 0.9617, 0.9522, 0.9418, 0.9301, 0.9170, 0.9021, 0.8851,
                0.8656, 0.8429, 0.8161, 0.7841, 0.7451, 0.6966, 0.6347, 0.5528, 0.4393, 0.2719,
                0.0500,
            ],
        }
    }
}

/// Resampled H3 sigma schedule & coupled video/audio flow shifts.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct H3SigmaSchedule {
    pub preset: H3SigmaPreset,
    pub label: String,
    pub steps: usize,
    pub shift_video: f32,
    pub shift_audio: f32,
    /// Length `steps + 1`, strictly decreasing, ending at `0.0`.
    pub video_sigmas: Vec<f32>,
    /// Cross-modality shifted audio sigmas (`length = steps + 1`, ending at `0.0`).
    pub audio_sigmas: Vec<f32>,
}

impl H3SigmaSchedule {
    /// Format the `steps` non-zero sigma values as a `DMD2SigmaSchedule` `base_schedule` CSV string
    /// (compatible with `vLLM-Omni` native-LoRA safetensors `__metadata__.base_schedule`).
    pub fn to_dmd2_base_schedule_csv(&self) -> String {
        self.video_sigmas[..self.steps]
            .iter()
            .map(|s| format!("{s:.4}"))
            .collect::<Vec<_>>()
            .join(",")
    }
}

/// Unshift a video sigma `sigma_v` (at `shift_v`) and re-shift to audio flow shift `shift_a`.
#[inline]
pub fn time_shift_audio_sigma(sigma_v: f32, shift_v: f32, shift_a: f32) -> f32 {
    if sigma_v <= 0.0 {
        return 0.0;
    }
    if sigma_v >= 1.0 {
        return 1.0;
    }
    let sv = f64::from(shift_v.max(1e-4));
    let sa = f64::from(shift_a.max(1e-4));
    let sig = f64::from(sigma_v);
    let denom = sv + (sa - sv) * sig;
    if denom <= 1e-8 {
        sigma_v
    } else {
        ((sa * sig) / denom).clamp(0.0, 1.0) as f32
    }
}

/// Build a log-linearly resampled H3 sigma schedule for `steps` (`1..=200`) from a curated preset.
pub fn build_h3_preset_sigmas(preset: H3SigmaPreset, steps: usize) -> Result<H3SigmaSchedule> {
    if steps == 0 || steps > 200 {
        return Err(Error::invalid_mode(format!(
            "H3 sigma schedule steps must be in 1..=200 (got {steps})"
        )));
    }
    let knots = preset.reference_knots();
    let (shift_video, shift_audio) = preset.shifts();

    let mut video_sigmas = if steps == 20 {
        let mut v = knots.to_vec();
        v[20] = 0.0;
        v
    } else {
        // Flip ascending & log-interpolate in f64 (matching custom_sigmas.py::loglinear_interp).
        let mut y_asc = [0.0_f64; 21];
        for (j, slot) in y_asc.iter_mut().enumerate() {
            *slot = f64::from(knots[20 - j]).ln();
        }
        let target_len = steps + 1;
        let mut interp_asc = vec![0.0_f64; target_len];
        for (m, slot) in interp_asc.iter_mut().enumerate() {
            let pos = (m as f64 * 20.0) / (steps as f64);
            let i0 = (pos.floor() as usize).min(19);
            let frac = pos - (i0 as f64);
            *slot = y_asc[i0] + frac * (y_asc[i0 + 1] - y_asc[i0]);
        }
        let mut out = Vec::with_capacity(target_len);
        for k in 0..target_len {
            out.push(interp_asc[steps - k].exp() as f32);
        }
        out[steps] = 0.0;
        out
    };
    video_sigmas[steps] = 0.0;

    let audio_sigmas: Vec<f32> = video_sigmas
        .iter()
        .map(|&sv| time_shift_audio_sigma(sv, shift_video, shift_audio))
        .collect();

    Ok(H3SigmaSchedule {
        preset,
        label: preset.label().to_string(),
        steps,
        shift_video,
        shift_audio,
        video_sigmas,
        audio_sigmas,
    })
}

// ============================================================================
// Pure-Rust `1/256`-Quantized Per-Token Cosine Seam Noise Masks
// (`sampling/seam_refinement.py` + `vLLM-Omni` `video_noise_mask.json`)
// ============================================================================

/// Parameters for generating `1/256`-quantized temporal seam/bridge regeneration masks.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct H3SeamMaskSpec {
    /// Total window length in frames (`5 + 17k`, e.g. `73`, `90`, `107`, `124`).
    pub window_frames: usize,
    /// Strictly preserved leading frames (`mask = 0.0`, default `5`).
    pub locked_prefix_frames: usize,
    /// Cosine ramp frames following `locked_prefix_frames` (`0.15 -> 1.0`, default `17`).
    pub ramp_prefix_frames: usize,
    /// Strictly preserved trailing frames (`mask = 0.0`, default `5`, or `0` for one-sided continuation).
    pub locked_suffix_frames: usize,
    /// Cosine ramp frames preceding `locked_suffix_frames` (`1.0 -> 0.15`, default `17`, or `0` for one-sided).
    pub ramp_suffix_frames: usize,
    /// When `true`, lock audio stream completely (`0.0`, e.g. when `audio_mode = "lock_source"`).
    #[serde(default)]
    pub lock_all_audio: bool,
}

/// Generated `vLLM-Omni`-compatible per-token latent regeneration masks (`0.0` = preserve, `1.0` = generate).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct H3SeamNoiseMasks {
    pub window_frames: usize,
    pub video_latent_steps: usize,
    pub audio_ticks: usize,
    /// Shape `[T_v, 1, 1]` broadcastable across `[T_v, H/32, W/32]` in `vLLM-Omni` `video_noise_mask.json`.
    pub video_noise_mask: Vec<Vec<Vec<f32>>>,
    /// Shape `[T_a]` 40 Hz audio noise mask (`audio_noise_mask.json`).
    pub audio_noise_mask: Vec<f32>,
}

/// Quantize a positive mask weight in `(0, 1]` to `1/256` steps matching H3's per-token AdaLN timestep resolution.
#[inline]
fn quantize_256(v: f64) -> f32 {
    if v <= 0.0 {
        0.0
    } else if v >= 1.0 {
        1.0
    } else {
        ((v * 256.0).ceil() / 256.0).clamp(1.0 / 256.0, 1.0) as f32
    }
}

/// Build `(1,4,4,4,4)` video and `40 Hz` audio fractional regeneration masks for two-pass seam refinement
/// or one-sided continuation over `vLLM-Omni /v1/videos`.
pub fn build_h3_seam_noise_masks(spec: &H3SeamMaskSpec) -> Result<H3SeamNoiseMasks> {
    let w = floor_h3_frames(spec.window_frames);
    if spec.locked_prefix_frames
        + spec.ramp_prefix_frames
        + spec.ramp_suffix_frames
        + spec.locked_suffix_frames
        > w
    {
        return Err(Error::invalid_mode(format!(
            "seam mask locked+ramp regions exceed window_frames ({w})"
        )));
    }

    // Build 24 fps pixel-frame envelope `frame_mask[0..w]`
    let mut frame_mask = vec![1.0_f64; w];
    for slot in frame_mask.iter_mut().take(spec.locked_prefix_frames) {
        *slot = 0.0;
    }
    if spec.ramp_prefix_frames > 0 {
        let n = spec.ramp_prefix_frames;
        for i in 0..n {
            let u = (i as f64 + 0.5) / (n as f64);
            let cos_u = 0.5 - 0.5 * (PI * u).cos();
            frame_mask[spec.locked_prefix_frames + i] = 0.15 + 0.85 * cos_u;
        }
    }
    for i in 0..spec.locked_suffix_frames {
        frame_mask[w - 1 - i] = 0.0;
    }
    if spec.ramp_suffix_frames > 0 {
        let n = spec.ramp_suffix_frames;
        let suffix_ramp_start = w - spec.locked_suffix_frames - n;
        for i in 0..n {
            let u = 1.0 - ((i as f64 + 0.5) / (n as f64));
            let cos_u = 0.5 - 0.5 * (PI * u).cos();
            let val = 0.15 + 0.85 * cos_u;
            frame_mask[suffix_ramp_start + i] = frame_mask[suffix_ramp_start + i].min(val);
        }
    }

    // Pool to H3's `(1, 4, 4, 4, 4)` video latent rows (keeping strict `0.0` if any frame in a locked row is `0.0` at boundary)
    let t_v = video_latent_steps(w);
    let mut video_noise_mask = Vec::with_capacity(t_v);
    let mut offset = 0usize;
    for k in 0..t_v {
        let span = H3_FRAME_PER_TOKEN[k % 5];
        let end = (offset + span).min(w);
        let slice = &frame_mask[offset..end];
        let mean = if slice.is_empty() || slice.iter().all(|&x| x == 0.0) {
            0.0
        } else {
            slice.iter().sum::<f64>() / (slice.len() as f64)
        };
        video_noise_mask.push(vec![vec![quantize_256(mean)]]);
        offset = end;
    }

    let t_a = audio_tick(w);
    let mut audio_noise_mask = Vec::with_capacity(t_a);
    if spec.lock_all_audio {
        audio_noise_mask.resize(t_a, 0.0);
    } else {
        for tick in 0..t_a {
            let f_pos = ((tick as f64 + 0.5) * H3_FPS / H3_AUDIO_TICK_HZ).floor() as usize;
            let f_idx = f_pos.min(w - 1);
            audio_noise_mask.push(quantize_256(frame_mask[f_idx]));
        }
    }

    Ok(H3SeamNoiseMasks {
        window_frames: w,
        video_latent_steps: t_v,
        audio_ticks: t_a,
        video_noise_mask,
        audio_noise_mask,
    })
}

// ============================================================================
// Internal Pure-Rust `hound` + `ffmpeg` Fallback Audio Decoder
// ============================================================================

pub(crate) struct DecodedInterleavedI16 {
    pub sample_rate: u32,
    pub channels: u16,
    pub samples: Vec<i16>,
}

pub(crate) fn decode_audio_interleaved_i16(path: &Path) -> Result<DecodedInterleavedI16> {
    if let Ok(reader) = hound::WavReader::open(path) {
        let spec = reader.spec();
        if spec.sample_rate > 0 && spec.channels > 0 {
            let samples: std::result::Result<Vec<i16>, _> = match spec.sample_format {
                hound::SampleFormat::Int => {
                    let bits = spec.bits_per_sample;
                    if bits <= 16 {
                        let shift = 16u16.saturating_sub(bits);
                        reader
                            .into_samples::<i16>()
                            .map(|r| r.map(|v| v << shift))
                            .collect()
                    } else {
                        let shift = bits - 16;
                        reader
                            .into_samples::<i32>()
                            .map(|r| r.map(|v| (v >> shift).clamp(-32768, 32767) as i16))
                            .collect()
                    }
                }
                hound::SampleFormat::Float => reader
                    .into_samples::<f32>()
                    .map(|r| {
                        r.map(|v| {
                            if v.is_finite() {
                                (v.clamp(-1.0, 1.0) * 32767.0).round() as i16
                            } else {
                                0
                            }
                        })
                    })
                    .collect(),
            };
            if let Ok(samples) = samples {
                return Ok(DecodedInterleavedI16 {
                    sample_rate: spec.sample_rate,
                    channels: spec.channels,
                    samples,
                });
            }
        }
    }

    // Fallback: bounded ffmpeg decode to 48 kHz stereo s16le PCM
    let sr = 48_000u32;
    let channels = 2u16;
    let args = vec![
        OsString::from("-nostdin"),
        OsString::from("-v"),
        OsString::from("error"),
        OsString::from("-i"),
        path.as_os_str().to_os_string(),
        OsString::from("-vn"),
        OsString::from("-ac"),
        OsString::from("2"),
        OsString::from("-ar"),
        OsString::from(sr.to_string()),
        OsString::from("-f"),
        OsString::from("s16le"),
        OsString::from("pipe:1"),
    ];
    let out =
        crate::subprocess::run_ffmpeg_bounded(args, Duration::from_secs(120), 256 * 1024 * 1024)?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(Error::other(format!(
            "ffmpeg audio decode failed for {}: {}",
            path.display(),
            stderr.trim()
        )));
    }
    let samples: Vec<i16> = out
        .stdout
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&[lo, hi]| i16::from_le_bytes([lo, hi]))
        .collect();
    if samples.is_empty() {
        return Err(Error::invalid_mode(format!(
            "decoded 0 audio samples from {}",
            path.display()
        )));
    }
    Ok(DecodedInterleavedI16 {
        sample_rate: sr,
        channels,
        samples,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn h3_frame_snapping_and_40hz_audio_ticks_are_drift_free() {
        assert_eq!(floor_h3_frames(5), 5);
        assert_eq!(floor_h3_frames(21), 5);
        assert_eq!(floor_h3_frames(22), 22);
        assert_eq!(floor_h3_frames(124), 124);
        assert_eq!(floor_h3_frames(130), 124);

        // Nearest snapping boundary: 5 + 8 = 13 -> 5; 5 + 9 = 14 -> 22
        assert_eq!(snap_h3_frames(13), 5);
        assert_eq!(snap_h3_frames(14), 22);
        assert_eq!(snap_h3_frames(120), 124);

        assert_eq!(video_latent_steps(5), 2);
        assert_eq!(video_latent_steps(22), 7);
        assert_eq!(video_latent_steps(124), 37);

        // Verify integer `(5*f + 1)/3` matches IEEE float `(f * 40 / 24).round()` across 0..10_000 frames!
        for f in 0..10_000usize {
            let expected = ((f as f64) * 40.0 / 24.0).round() as usize;
            assert_eq!(audio_tick(f), expected, "mismatch at frame {f}");
        }
    }

    #[test]
    fn multi_cycle_loop_plan_and_audio_stem_slicer_preserve_exact_duration() {
        // 4 images with loop_all = true -> 4 cycles (1->2, 2->3, 3->4, 4->1 closing bridge)
        // W = 124, ctx = 22 -> W_close = 124 + 22 + 12 = 158 (5 + 17*9)
        // Raw frames = 124 + 102 + 102 + 136 = 464; trimmed = 464 - 22 = 442 frames!
        let plan = plan_h3_continuation_chain(&H3ChainScheduleSpec {
            anchor_count: 4,
            window_frames: 124,
            context_frames: 22,
            loop_all: true,
            closing_extra_frames: 0,
            endpoint_inset_frames: -17,
            skip_every_fourth_inset: false,
            song_start_seconds: 10.0,
        })
        .expect("plan loop chain");

        assert_eq!(plan.cycle_count, 4);
        assert_eq!(plan.cycles[3].window_frames, 158);
        assert!(plan.cycles[3].is_closing_loop);
        assert_eq!(plan.raw_total_frames, 464);
        assert_eq!(plan.loop_trim_frames, 22);
        assert_eq!(plan.final_output_frames, 442);
        // Non-closing cycle with -17 inset places destination guide 17 frames past window end (123 - (-17) = 140)
        assert_eq!(plan.cycles[0].local_destination_guide_frame, 140);

        // Write a synthetic 2s 32 kHz stereo WAV and slice cycle 0 (124f = 207 ticks @ 40 Hz -> 5.175s, testing tail silence padding!)
        let dir = tempfile::tempdir().unwrap();
        let src_wav = dir.path().join("song.wav");
        let out_wav = dir.path().join("stem0.wav");
        {
            let mut w = hound::WavWriter::create(
                &src_wav,
                hound::WavSpec {
                    channels: 2,
                    sample_rate: 32_000,
                    bits_per_sample: 16,
                    sample_format: hound::SampleFormat::Int,
                },
            )
            .unwrap();
            for i in 0..(32_000 * 2) {
                let s = ((i as f64 * 0.05).sin() * 12_000.0) as i16;
                w.write_sample(s).unwrap();
                w.write_sample(-s).unwrap();
            }
            w.finalize().unwrap();
        }

        let sliced = slice_h3_audio_stem_wav(&src_wav, 0.0, 0, 124, &out_wav).expect("slice stem");
        assert_eq!(sliced.tick_start, 0);
        assert_eq!(sliced.tick_end, 207);
        assert!(sliced.padded_tail_frames > 0);
        assert!(out_wav.is_file());
    }

    #[test]
    fn custom_sigma_presets_and_seam_masks_satisfy_monotonicity_and_locks() {
        for preset in [
            H3SigmaPreset::T2vMaxSurreal6,
            H3SigmaPreset::T2vBalanced7,
            H3SigmaPreset::T2vSafest8,
            H3SigmaPreset::I2vSurreal7,
            H3SigmaPreset::I2vSafeSurreal8,
        ] {
            for steps in [4, 8, 20, 35] {
                let sched = build_h3_preset_sigmas(preset, steps).unwrap();
                assert_eq!(sched.video_sigmas.len(), steps + 1);
                assert_eq!(sched.video_sigmas[steps], 0.0);
                for pair in sched.video_sigmas.windows(2) {
                    assert!(
                        pair[0] > pair[1],
                        "non-decreasing sigma {:?} at steps={steps}",
                        pair
                    );
                }
            }
        }

        let masks = build_h3_seam_noise_masks(&H3SeamMaskSpec {
            window_frames: 73,
            locked_prefix_frames: 5,
            ramp_prefix_frames: 17,
            locked_suffix_frames: 5,
            ramp_suffix_frames: 17,
            lock_all_audio: false,
        })
        .expect("build seam masks");
        assert_eq!(masks.video_latent_steps, 22);
        // First 2 latent rows (1 + 4 = 5 frames) and last 2 latent rows must be strictly locked (0.0)
        assert_eq!(masks.video_noise_mask[0][0][0], 0.0);
        assert_eq!(masks.video_noise_mask[1][0][0], 0.0);
        assert_eq!(masks.video_noise_mask[21][0][0], 0.0);
        // Middle free gap must be 1.0
        assert_eq!(masks.video_noise_mask[11][0][0], 1.0);
    }

    #[test]
    fn sigma_preset_serde_matches_mcp_openapi_slugs_and_accepts_legacy_compact_aliases() {
        let cases = [
            (
                H3SigmaPreset::T2vMaxSurreal6,
                "t2v_max_surreal_6",
                "t2v_max_surreal6",
            ),
            (
                H3SigmaPreset::T2vBalanced7,
                "t2v_balanced_7",
                "t2v_balanced7",
            ),
            (H3SigmaPreset::T2vSafest8, "t2v_safest_8", "t2v_safest8"),
            (H3SigmaPreset::I2vSurreal7, "i2v_surreal_7", "i2v_surreal7"),
            (
                H3SigmaPreset::I2vSafeSurreal8,
                "i2v_safe_surreal_8",
                "i2v_safe_surreal8",
            ),
        ];
        for (variant, canonical, legacy) in cases {
            let encoded = serde_json::to_string(&variant).unwrap();
            assert_eq!(encoded, format!("\"{canonical}\""));
            let from_canon: H3SigmaPreset = serde_json::from_str(&encoded).unwrap();
            assert_eq!(from_canon, variant);
            let from_legacy: H3SigmaPreset =
                serde_json::from_str(&format!("\"{legacy}\"")).unwrap();
            assert_eq!(from_legacy, variant);
            assert_eq!(H3SigmaPreset::parse(canonical).unwrap(), variant);
        }
    }
}
