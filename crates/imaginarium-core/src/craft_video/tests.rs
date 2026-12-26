use super::{plan::*, render::*, *};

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
    assert!(fg.contains("overlay=x='10+(50)*min(max((t-0.500)/2.000\\,0)\\,1)':y=20:format=rgb"));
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
