use super::*;
use std::path::PathBuf;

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
pub(super) fn even_dim(d: u32) -> u32 {
    d.max(2) & !1
}

pub(super) fn resolve_canvas(tl: &VideoTimeline, first_clip: Option<&MediaProbe>) -> Canvas {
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
pub(super) fn safe_color(s: &str) -> Result<()> {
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
pub(super) fn ffmpeg_color(s: &str) -> String {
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
pub(super) fn clip_lead(c: Canvas, speed: f64) -> String {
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
pub(super) fn still_lead(c: Canvas, zoom_from: f64, zoom_to: f64, frames: u32) -> String {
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
pub(super) struct LetterboxSpec {
    /// Bar height fraction of canvas height (each bar), 0–0.45.
    pub(super) frac: f64,
    /// Reveal window in master-clock seconds (0 = static bars).
    pub(super) reveal_s: f64,
    /// This segment's master-clock offset (drives the reveal expression).
    pub(super) master_off: f64,
}

/// The bar-height expression: static `H*frac`, or — inside the reveal window —
/// bars opening from fully closed (`H/2`) down to their resting height.
/// Segment-local `t` is offset onto the master clock.
pub(super) fn letterbox_height_expr(lb: &LetterboxSpec, canvas: Canvas) -> String {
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

pub(super) fn letterbox_filters(lb: &LetterboxSpec, canvas: Canvas) -> Vec<String> {
    let h = letterbox_height_expr(lb, canvas);
    vec![
        format!("drawbox=x=0:y=0:w=iw:h='{h}':color=black:t=fill"),
        format!("drawbox=x=0:y='ih-({h})':w=iw:h='{h}':color=black:t=fill"),
    ]
}

#[derive(Debug, Clone)]
pub(super) struct SegmentPlan {
    pub(super) kind: SegmentKind,
    /// Source file (clip/still); None for cards.
    pub(super) src: Option<PathBuf>,
    pub(super) in_s: f64,
    /// Source seconds read (clip; = dur × speed).
    pub(super) src_window: f64,
    /// Output seconds on the master clock (frame-quantized).
    pub(super) dur: f64,
    /// Offset of this segment on the master clock.
    pub(super) start_master: f64,
    pub(super) has_audio: bool,
    pub(super) gain_db: f64,
    pub(super) speed: f64,
    pub(super) zoom_from: f64,
    pub(super) zoom_to: f64,
    /// Resolved card background (ffmpeg spelling).
    pub(super) card_color: String,
    /// Segment-local captions with fontsize/color already resolved.
    pub(super) captions: Vec<TextOverlay>,
    pub(super) fade_in_s: f64,
    pub(super) fade_out_s: f64,
    pub(super) fade_in_color: &'static str,
    pub(super) fade_out_color: &'static str,
    /// Cross-segment ffmpeg `xfade` transition `(kind, dur_s)` from `i - 1` → `i`.
    pub(super) xfade_in: Option<(String, f64)>,
    pub(super) letterbox: Option<LetterboxSpec>,
    /// Resolved segment-local musical-event Post-FX (if configured).
    pub(super) fx: Option<ResolvedClipFx>,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct ResolvedClipFx {
    pub(super) shift_px: i32,
    pub(super) vshift_px: i32,
    pub(super) contrast: f64,
    pub(super) saturation: f64,
    pub(super) window_s: f64,
    pub(super) trigger_times_s: Vec<f64>,
}

/// Project a master-clock overlay into one segment's local time; None when the
/// overlay does not intersect the segment.
pub(super) fn overlay_in_segment(
    ov: &TextOverlay,
    seg_start: f64,
    seg_dur: f64,
) -> Option<TextOverlay> {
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
pub(super) fn resolve_caption(ov: &TextOverlay, style: &CraftStyle) -> Result<TextOverlay> {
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
pub(super) fn quantize(dur: f64, fps: u32) -> f64 {
    let frames = (dur * fps as f64).round().max(1.0);
    frames / fps as f64
}

/// Look ahead to segment `i + 1`'s incoming transition; returns the quantized
/// overlap duration when it is an ffmpeg `xfade` (not `cut`/`dip_black`/`flash_white`).
pub(super) fn next_xfade_overlap_s(
    tl: &VideoTimeline,
    style: &CraftStyle,
    i: usize,
    fps: u32,
) -> Option<f64> {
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
pub(super) fn plan_segments(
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
