use super::{plan::*, *};

// ---------------------------------------------------------------------------
// ffmpeg argument builders (pure)
// ---------------------------------------------------------------------------

/// Every ffmpeg invocation starts here — `-nostdin` is non-negotiable (a craft
/// render must never pause a headless node waiting for console input).
pub(super) fn base_args() -> Vec<String> {
    ["-nostdin", "-y", "-hide_banner", "-loglevel", "error"]
        .into_iter()
        .map(String::from)
        .collect()
}

/// Build optional musical-event Post-FX filter stages (`rgbashift` + `eq`)
/// firing strictly on the resolved peak timestamps.
pub(super) fn clip_fx_filters(fx: &ResolvedClipFx, seg_dur: f64) -> Vec<String> {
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
pub(super) fn detect_audio_onset_peaks(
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

pub(super) fn resolve_clip_fx(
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

pub(super) fn segment_vf(plan: &SegmentPlan, canvas: Canvas) -> String {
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
pub(super) fn segment_args(plan: &SegmentPlan, canvas: Canvas, out: &Path) -> Vec<String> {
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

pub(super) fn concat_args(list_path: &Path, out: &Path) -> Vec<String> {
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
pub(super) fn xfade_filter_graph(durs: &[f64], joins: &[(String, f64)], fps: u32) -> String {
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

pub(super) fn xfade_args(
    inputs: &[PathBuf],
    filter: &str,
    canvas: Canvas,
    out: &Path,
) -> Vec<String> {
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
pub(super) fn render_xfade_run(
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
pub(super) struct ResolvedImageOverlay {
    pub(super) src: PathBuf,
    pub(super) start_s: f64,
    pub(super) end_s: f64,
    pub(super) x: i32,
    pub(super) y: i32,
    pub(super) x_end: Option<i32>,
    pub(super) y_end: Option<i32>,
    pub(super) width: Option<u32>,
    pub(super) height: Option<u32>,
    pub(super) opacity: f64,
    pub(super) fade_in_s: f64,
    pub(super) fade_out_s: f64,
}

/// Parse `"01ABC"`, `"library:01ABC"`, `"01ABC#2"`, or `"library:01ABC#2"` into
/// a validated `(job_id, asset_index)` pair.
pub(super) fn parse_overlay_job_ref(
    raw: &str,
    explicit_index: Option<u32>,
) -> Result<(String, u32)> {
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

pub(super) fn plan_image_overlays(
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

pub(super) fn overlay_coord_expr(
    start_v: i32,
    end_v: Option<i32>,
    start_s: f64,
    end_s: f64,
) -> String {
    match end_v {
        Some(ev) if ev != start_v => {
            let span = (end_s - start_s).max(0.001);
            let delta = ev - start_v;
            format!("'{start_v}+({delta})*min(max((t-{start_s:.3})/{span:.3}\\,0)\\,1)'")
        }
        _ => start_v.to_string(),
    }
}

pub(super) fn is_animated_video_overlay(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .as_deref(),
        Some("webm" | "mov" | "mp4" | "mkv")
    )
}

pub(super) fn is_vp9_webm(path: &Path) -> bool {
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
pub(super) fn image_overlay_filter_graph(overlays: &[ResolvedImageOverlay]) -> String {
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

pub(super) fn image_overlay_args(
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
pub(super) struct AudioChain {
    /// ffmpeg input index (0 is the concatenated video).
    pub(super) input: usize,
    pub(super) gain_db: f64,
    pub(super) delay_ms: u64,
    /// Speed retiming to match the video segment (1.0 = none).
    pub(super) atempo: f64,
    /// Bed-local fades (music only; clips fade via the mix-level fades).
    pub(super) fade_in_s: f64,
    pub(super) fade_out_s: f64,
    /// Post-trim, post-atempo length of this source (fade-out anchor).
    pub(super) local_len_s: f64,
}

/// The master-clock audio mix: every source is format-unified, speed-matched,
/// gained, placed with `adelay`, then mixed with `normalize=0` (load-bearing —
/// the default normalize=1 divides by input count and buries the mix).
pub(super) fn audio_mix_filter(
    chains: &[AudioChain],
    master_dur: f64,
    fade_in: f64,
    fade_out: f64,
) -> String {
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
pub(super) fn mux_args(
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

pub(super) const LOUDNORM_TARGET: &str = "I=-16:TP=-1.5:LRA=11";

#[derive(Debug, Clone, PartialEq)]
pub(super) struct LoudnormStats {
    pub(super) input_i: f64,
    pub(super) input_tp: f64,
    pub(super) input_lra: f64,
    pub(super) input_thresh: f64,
    pub(super) target_offset: f64,
}

/// Extract the loudnorm JSON block that the measure pass prints on stderr.
pub(super) fn parse_loudnorm_stats(stderr: &str) -> Result<LoudnormStats> {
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

pub(super) fn loudnorm_measure_args(input: &Path) -> Vec<String> {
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
pub(super) fn loudnorm_apply_args(input: &Path, stats: &LoudnormStats, out: &Path) -> Vec<String> {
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
pub(super) fn segment_cache_dir(library: &Library) -> PathBuf {
    library
        .root
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(std::env::temp_dir)
        .join("craft-segcache")
}

/// Source-file identity for the cache key: path + size + mtime seconds.
pub(super) fn src_identity(path: &Path) -> String {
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
pub(super) fn segment_cache_key(plan: &SegmentPlan, canvas: Canvas) -> String {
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

pub(super) struct SegmentCachePinGuard(Vec<PathBuf>);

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

pub(super) fn touch_mtime(path: &Path) {
    let now = std::time::SystemTime::now();
    if let Ok(f) = std::fs::OpenOptions::new().write(true).open(path) {
        let _ = f.set_modified(now);
    }
}

/// Prune oldest cache entries beyond the byte ceiling. Never unlinks a path
/// in `keep` (this render's concat list).
pub(super) fn prune_segment_cache(
    dir: &Path,
    max_bytes: u64,
    keep: &std::collections::HashSet<PathBuf>,
) {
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

pub(super) const VIDEO_EXTS: &[&str] = &["mp4", "webm", "mov", "mkv"];
pub(super) const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "webp", "gif"];

pub(super) fn path_ext(p: &Path) -> String {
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
pub(super) fn render_plans(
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

pub(super) fn run_ffmpeg(args: &[String]) -> Result<()> {
    run_ffmpeg_capture(args).map(|_| ())
}

/// Run ffmpeg; on success return its stderr (the loudnorm measure pass prints
/// its JSON there), on failure surface a bounded stderr excerpt. A wedged
/// encode is killed after [`FFMPEG_TIMEOUT`] so a Write token cannot hang the node.
pub(super) fn run_ffmpeg_capture(args: &[String]) -> Result<String> {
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
pub(super) fn escape_drawtext(s: &str) -> String {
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
