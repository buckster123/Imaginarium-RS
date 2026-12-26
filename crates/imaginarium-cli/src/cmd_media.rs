#![allow(unused_imports)]
use anyhow::{bail, Context, Result};
use imaginarium_core::client::{
    ImageDecomposeRequest, ImageEditRequest, ImageGenerateRequest, ImageUpscaleRequest,
    VideoEditRequest, VideoExtendRequest, VideoGenerateRequest,
};
use imaginarium_core::jobs::JobStore;
use imaginarium_core::library::{audio_from_local_input, media_from_local_input, Library};
use imaginarium_core::models::{
    self, parse_optional_image_background, parse_optional_image_quality,
    parse_optional_thinking_level, ImageOutputFormat, ModelId,
};
use imaginarium_core::provider::ProviderRouter;
use imaginarium_core::types::MediaRef;
use std::path::PathBuf;

use crate::cli_types::*;

pub(crate) async fn dispatch_media(cli: &Cli) -> Result<()> {
    match cli.command {
        Commands::Image(ref cmd) => {
            let cfg = load_cfg(cli)?;
            let client = ProviderRouter::from_config(cfg.clone());
            let library = Library::new(cfg.library_dir());
            let store = JobStore::open(&cfg.db_path())?;
            match cmd {
                ImageCmd::Gen {
                    prompt,
                    model,
                    n,
                    aspect_ratio,
                    resolution,
                    quality,
                    background,
                    thinking,
                    grounding,
                    continue_job,
                    svg,
                    format,
                    json,
                } => {
                    let model = ModelId::parse(model)?;
                    let quality = parse_optional_image_quality(quality.as_deref())?;
                    let background = parse_optional_image_background(background.as_deref())?;
                    let thinking_level = parse_optional_thinking_level(thinking.as_deref())?;
                    let output_format = if *svg {
                        ImageOutputFormat::Svg
                    } else {
                        ImageOutputFormat::Png
                    };
                    let result = client
                        .image_generate(
                            ImageGenerateRequest {
                                prompt: prompt.clone(),
                                model,
                                n: *n,
                                aspect_ratio: aspect_ratio.clone(),
                                resolution: resolution
                                    .clone()
                                    .or_else(|| Some(cfg.defaults.image_resolution.clone())),
                                quality,
                                response_format: (*format).into(),
                                background,
                                thinking_level,
                                google_search: *grounding,
                                previous_interaction_id: continue_job.clone(),
                                output_format,
                            },
                            &library,
                            Some(&store),
                        )
                        .await
                        .context("image generate failed")?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&result)?);
                    } else {
                        println!("job_id={} status={}", result.job_id, result.status.as_str());
                        for (i, a) in result.assets.iter().enumerate() {
                            println!(
                                "  [{i}] local={} upstream={}",
                                a.local_path.as_deref().unwrap_or("-"),
                                a.upstream_url.as_deref().unwrap_or("-")
                            );
                        }
                        if let Some(u) = &result.usage {
                            if let Some(usd) = u.estimated_usd {
                                println!("estimated_usd≈{usd:.4}");
                            }
                        }
                    }
                }
                ImageCmd::Edit {
                    prompt,
                    images,
                    mask,
                    model,
                    n,
                    aspect_ratio,
                    resolution,
                    quality,
                    background,
                    thinking,
                    grounding,
                    continue_job,
                    svg,
                    format,
                    json,
                } => {
                    let model = ModelId::parse(model)?;
                    let quality = parse_optional_image_quality(quality.as_deref())?;
                    let background = parse_optional_image_background(background.as_deref())?;
                    let thinking_level = parse_optional_thinking_level(thinking.as_deref())?;
                    let output_format = if *svg {
                        ImageOutputFormat::Svg
                    } else {
                        ImageOutputFormat::Png
                    };
                    let refs: Vec<MediaRef> = images
                        .iter()
                        .map(|s| media_from_local_input(s, &cfg.library_dir()))
                        .collect();
                    let mask_ref = mask
                        .as_deref()
                        .map(|s| media_from_local_input(s, &cfg.library_dir()));
                    let result = client
                        .image_edit(
                            ImageEditRequest {
                                prompt: prompt.clone(),
                                model,
                                images: refs,
                                mask: mask_ref,
                                n: *n,
                                aspect_ratio: aspect_ratio.clone(),
                                resolution: resolution.clone(),
                                quality,
                                response_format: (*format).into(),
                                background,
                                thinking_level,
                                google_search: *grounding,
                                previous_interaction_id: continue_job.clone(),
                                output_format,
                            },
                            &library,
                            Some(&store),
                        )
                        .await
                        .context("image edit failed")?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&result)?);
                    } else {
                        println!("job_id={} status={}", result.job_id, result.status.as_str());
                        for (i, a) in result.assets.iter().enumerate() {
                            println!("  [{i}] local={}", a.local_path.as_deref().unwrap_or("-"));
                        }
                    }
                }
                ImageCmd::Decompose {
                    image,
                    prompt,
                    model,
                    resolution,
                    thinking,
                    json,
                } => {
                    let model = ModelId::parse(model)?;
                    let thinking_level = parse_optional_thinking_level(thinking.as_deref())?;
                    let img_ref = media_from_local_input(image, &cfg.library_dir());
                    let result = client
                        .image_decompose(
                            ImageDecomposeRequest {
                                image: img_ref,
                                prompt: prompt.clone(),
                                model,
                                resolution: resolution.clone(),
                                thinking_level,
                            },
                            &library,
                            Some(&store),
                        )
                        .await
                        .context("image decompose failed")?;
                    print_job_result(&result, *json)?;
                }
                ImageCmd::Upscale {
                    image,
                    model,
                    resolution,
                    gcs_uri,
                    json,
                } => {
                    let model = ModelId::parse(model)?;
                    let img_ref = media_from_local_input(image, &cfg.library_dir());
                    let result = client
                        .image_upscale(
                            ImageUpscaleRequest {
                                image: img_ref,
                                model,
                                resolution: resolution.clone(),
                                gcs_uri: gcs_uri.clone(),
                            },
                            &library,
                            Some(&store),
                        )
                        .await
                        .context("image upscale failed")?;
                    print_job_result(&result, *json)?;
                }
            }
        }
        Commands::Video(ref cmd) => {
            let cfg = load_cfg(cli)?;
            match cmd {
                VideoCmd::Gen {
                    prompt,
                    model,
                    duration,
                    aspect_ratio,
                    resolution,
                    last_frame,
                    keyframes,
                    voices,
                    ref_videos,
                    seed,
                    control_type,
                    control_reference,
                    source_reference,
                    mask_reference,
                    control_scale,
                    timeline_guides,
                    guide_files,
                    loras,
                    continue_from,
                    continue_overlap,
                    audio_mode,
                    sigma_preset,
                    no_wait,
                    json,
                } => {
                    let client = ProviderRouter::from_config(cfg.clone());
                    let library = Library::new(cfg.library_dir());
                    let store = JobStore::open(&cfg.db_path())?;
                    let (model, explicit) = parse_optional_model(model.as_deref())?;
                    let lib_dir = cfg.library_dir();
                    let control = match (control_type.as_deref(), control_reference.as_deref()) {
                        (Some(ct), Some(cr)) => Some(imaginarium_core::ControlConditioning {
                            control_type: imaginarium_core::ControlType::parse(ct)?,
                            control_reference: media_from_local_input(cr, &lib_dir),
                            source_reference: source_reference
                                .as_deref()
                                .map(|s| media_from_local_input(s, &lib_dir)),
                            mask_reference: mask_reference
                                .as_deref()
                                .map(|s| media_from_local_input(s, &lib_dir)),
                            control_context_scale: *control_scale,
                        }),
                        (None, None) => None,
                        _ => anyhow::bail!(
                            "--control-type and --control-ref must be provided together"
                        ),
                    };
                    let reference_audios = voices
                        .iter()
                        .map(|s| audio_from_local_input(s, &lib_dir))
                        .collect::<std::result::Result<Vec<_>, _>>()?;
                    let reference_videos: Vec<MediaRef> = ref_videos
                        .iter()
                        .map(|s| media_from_local_input(s, &lib_dir))
                        .collect();
                    let last_frame = last_frame
                        .as_deref()
                        .map(|s| media_from_local_input(s, &lib_dir));
                    let keyframes = parse_cli_keyframes(keyframes, &lib_dir)?;
                    let parsed_timeline_guides = timeline_guides
                        .iter()
                        .map(|s| imaginarium_core::TimelineGuide::parse_spec(s))
                        .collect::<std::result::Result<Vec<_>, _>>()?;
                    let h3_omni = crate::cmd_video_forge::build_cli_h3_omni_options(
                        loras,
                        guide_files,
                        continue_from.as_deref(),
                        *continue_overlap,
                        audio_mode.as_deref(),
                        sigma_preset.as_deref(),
                        &lib_dir,
                    )?;
                    let default_res = if model.map(ModelId::is_minimax_h3).unwrap_or(false) {
                        "768p".into()
                    } else {
                        cfg.defaults.video_resolution.clone()
                    };
                    let result = client
                        .video_generate(
                            VideoGenerateRequest {
                                prompt: prompt.clone(),
                                model,
                                explicit_model: explicit,
                                image: None,
                                last_frame,
                                keyframes,
                                reference_images: vec![],
                                reference_videos,
                                reference_audios,
                                duration: Some(*duration),
                                aspect_ratio: aspect_ratio.clone().or_else(|| Some("16:9".into())),
                                resolution: resolution.clone().or(Some(default_res)),
                                seed: *seed,
                                enable_transcription: None,
                                control,
                                timeline_guides: parsed_timeline_guides,
                                h3_omni,
                            },
                            &library,
                            Some(&store),
                            !*no_wait,
                        )
                        .await
                        .context("video generate failed")?;
                    print_job_result(&result, *json)?;
                }
                VideoCmd::I2v {
                    image,
                    prompt,
                    model,
                    duration,
                    aspect_ratio,
                    resolution,
                    last_frame,
                    keyframes,
                    references,
                    ref_videos,
                    voices,
                    seed,
                    transcription,
                    loras,
                    continue_from,
                    continue_overlap,
                    audio_mode,
                    sigma_preset,
                    no_wait,
                    json,
                } => {
                    let client = ProviderRouter::from_config(cfg.clone());
                    let library = Library::new(cfg.library_dir());
                    let store = JobStore::open(&cfg.db_path())?;
                    let (model, explicit) = parse_optional_model(model.as_deref())?;
                    let lib_dir = cfg.library_dir();
                    let last_frame = last_frame
                        .as_deref()
                        .map(|s| media_from_local_input(s, &lib_dir));
                    let keyframes = parse_cli_keyframes(keyframes, &lib_dir)?;
                    let refs: Vec<MediaRef> = references
                        .iter()
                        .map(|s| media_from_local_input(s, &lib_dir))
                        .collect();
                    let reference_videos: Vec<MediaRef> = ref_videos
                        .iter()
                        .map(|s| media_from_local_input(s, &lib_dir))
                        .collect();
                    let reference_audios = voices
                        .iter()
                        .map(|s| audio_from_local_input(s, &lib_dir))
                        .collect::<std::result::Result<Vec<_>, _>>()?;
                    let h3_omni = crate::cmd_video_forge::build_cli_h3_omni_options(
                        loras,
                        &[],
                        continue_from.as_deref(),
                        *continue_overlap,
                        audio_mode.as_deref(),
                        sigma_preset.as_deref(),
                        &lib_dir,
                    )?;
                    let result = client
                        .video_generate(
                            VideoGenerateRequest {
                                prompt: prompt.clone(),
                                model,
                                explicit_model: explicit,
                                image: Some(media_from_local_input(image, &lib_dir)),
                                last_frame,
                                keyframes,
                                reference_images: refs,
                                reference_videos,
                                reference_audios,
                                duration: Some(*duration),
                                aspect_ratio: aspect_ratio.clone(),
                                resolution: resolution.clone(),
                                seed: *seed,
                                enable_transcription: *transcription,
                                control: None,
                                timeline_guides: vec![],
                                h3_omni,
                            },
                            &library,
                            Some(&store),
                            !*no_wait,
                        )
                        .await
                        .context("video i2v failed")?;
                    print_job_result(&result, *json)?;
                }
                VideoCmd::Ref {
                    prompt,
                    references,
                    ref_videos,
                    image,
                    last_frame,
                    keyframes,
                    model,
                    duration,
                    aspect_ratio,
                    resolution,
                    voices,
                    seed,
                    no_wait,
                    json,
                } => {
                    let client = ProviderRouter::from_config(cfg.clone());
                    let library = Library::new(cfg.library_dir());
                    let store = JobStore::open(&cfg.db_path())?;
                    let (model, explicit) = parse_optional_model(model.as_deref())?;
                    let lib_dir = cfg.library_dir();
                    let refs: Vec<MediaRef> = references
                        .iter()
                        .map(|s| media_from_local_input(s, &lib_dir))
                        .collect();
                    let reference_videos: Vec<MediaRef> = ref_videos
                        .iter()
                        .map(|s| media_from_local_input(s, &lib_dir))
                        .collect();
                    let image = image
                        .as_deref()
                        .map(|s| media_from_local_input(s, &lib_dir));
                    let last_frame = last_frame
                        .as_deref()
                        .map(|s| media_from_local_input(s, &lib_dir));
                    let keyframes = parse_cli_keyframes(keyframes, &lib_dir)?;
                    let reference_audios = voices
                        .iter()
                        .map(|s| audio_from_local_input(s, &lib_dir))
                        .collect::<std::result::Result<Vec<_>, _>>()?;
                    let default_res = if model.map(ModelId::is_minimax_h3).unwrap_or(false) {
                        "768p".into()
                    } else {
                        cfg.defaults.video_resolution.clone()
                    };
                    let result = client
                        .video_generate(
                            VideoGenerateRequest {
                                prompt: prompt.clone(),
                                model,
                                explicit_model: explicit,
                                image,
                                last_frame,
                                keyframes,
                                reference_images: refs,
                                reference_videos,
                                reference_audios,
                                duration: Some(*duration),
                                aspect_ratio: aspect_ratio.clone().or_else(|| Some("16:9".into())),
                                resolution: resolution.clone().or(Some(default_res)),
                                seed: *seed,
                                enable_transcription: None,
                                control: None,
                                timeline_guides: vec![],
                                h3_omni: None,
                            },
                            &library,
                            Some(&store),
                            !*no_wait,
                        )
                        .await
                        .context("video ref failed")?;
                    print_job_result(&result, *json)?;
                }
                VideoCmd::Edit {
                    prompt,
                    video,
                    model,
                    control_type,
                    control_reference,
                    mask_reference,
                    control_scale,
                    no_wait,
                    json,
                } => {
                    let client = ProviderRouter::from_config(cfg.clone());
                    let library = Library::new(cfg.library_dir());
                    let store = JobStore::open(&cfg.db_path())?;
                    let (model, _) = parse_optional_model(model.as_deref())?;
                    let lib_dir = cfg.library_dir();
                    let vid_ref = media_from_local_input(video, &lib_dir);
                    let control = match control_type.as_deref() {
                        Some(ct) => Some(imaginarium_core::ControlConditioning {
                            control_type: imaginarium_core::ControlType::parse(ct)?,
                            control_reference: control_reference
                                .as_deref()
                                .map(|s| media_from_local_input(s, &lib_dir))
                                .unwrap_or_else(|| vid_ref.clone()),
                            source_reference: Some(vid_ref.clone()),
                            mask_reference: mask_reference
                                .as_deref()
                                .map(|s| media_from_local_input(s, &lib_dir)),
                            control_context_scale: *control_scale,
                        }),
                        None => None,
                    };
                    let result = client
                        .video_edit(
                            VideoEditRequest {
                                prompt: prompt.clone(),
                                video: vid_ref,
                                model,
                                control,
                            },
                            &library,
                            Some(&store),
                            !*no_wait,
                        )
                        .await
                        .context("video edit failed")?;
                    print_job_result(&result, *json)?;
                }
                VideoCmd::Extend {
                    prompt,
                    video,
                    duration,
                    model,
                    no_wait,
                    json,
                } => {
                    let client = ProviderRouter::from_config(cfg.clone());
                    let library = Library::new(cfg.library_dir());
                    let store = JobStore::open(&cfg.db_path())?;
                    let (model, _) = parse_optional_model(model.as_deref())?;
                    let result = client
                        .video_extend(
                            VideoExtendRequest {
                                prompt: prompt.clone(),
                                video: media_from_local_input(video, &cfg.library_dir()),
                                duration: Some(*duration),
                                model,
                            },
                            &library,
                            Some(&store),
                            !*no_wait,
                        )
                        .await
                        .context("video extend failed")?;
                    print_job_result(&result, *json)?;
                }
                VideoCmd::ExtractFrame {
                    video,
                    position,
                    timestamp_s,
                    note,
                    json,
                } => {
                    let library = Library::new(cfg.library_dir());
                    let store = JobStore::open(&cfg.db_path())?;
                    let (src_path, src_job_id) = resolve_cli_media_path(video, &cfg.library_dir())?;
                    let pos = if let Some(t) = timestamp_s {
                        imaginarium_core::craft_video::FramePosition::Timestamp(*t)
                    } else {
                        match position.trim() {
                            "first" => imaginarium_core::craft_video::FramePosition::First,
                            "last" => imaginarium_core::craft_video::FramePosition::Last,
                            other => bail!(
                                "invalid --position {other:?} (use last, first, or pass --at <seconds>)"
                            ),
                        }
                    };
                    let result = imaginarium_core::craft_video::extract_frame(
                        &library,
                        &store,
                        &src_path,
                        pos,
                        note.as_deref(),
                        src_job_id.as_deref(),
                    )
                    .context("extract frame failed")?;
                    print_job_result(&result, *json)?;
                }
                VideoCmd::Qa {
                    video,
                    reference_video,
                    prompt,
                    sample_frames,
                    min_motion_similarity,
                    min_stability_score,
                    min_physics_score,
                    escalate_vlm,
                    always_run_vlm,
                    json,
                } => {
                    let lib_root = cfg.library_dir();
                    let vid_path =
                        imaginarium_core::resolve_local_or_library_video(video, &lib_root)?;
                    let ref_path = match reference_video.as_deref() {
                        Some(r) if !r.trim().is_empty() => Some(
                            imaginarium_core::resolve_local_or_library_video(r, &lib_root)?,
                        ),
                        _ => None,
                    };
                    let store = JobStore::open(&cfg.db_path())?;
                    let req = imaginarium_core::VideoQaRequest {
                        video: video.clone(),
                        reference_video: reference_video.clone(),
                        prompt: prompt.clone(),
                        sample_frames: *sample_frames,
                        min_motion_similarity: *min_motion_similarity,
                        min_stability_score: *min_stability_score,
                        min_physics_score: *min_physics_score,
                        escalate_vlm: escalate_vlm.clone(),
                        always_run_vlm: *always_run_vlm,
                    };
                    let report = imaginarium_core::run_video_qa(
                        &cfg,
                        &vid_path,
                        ref_path.as_deref(),
                        &req,
                        Some(&store),
                    )
                    .await?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&report)?);
                    } else {
                        println!("{}", report.summary);
                        println!(
                            "  tiers={}  ms={}  dur={:.2}s  glitches={:?}",
                            report.tiers_executed.join("+"),
                            report.inference_ms,
                            report.duration_s,
                            report.glitch_timestamps_s
                        );
                    }
                    if !report.passed {
                        std::process::exit(2);
                    }
                }
                VideoCmd::Status { job_id, json } => {
                    let store = JobStore::open(&cfg.db_path())?;
                    let library = Library::new(cfg.library_dir());
                    let jid = imaginarium_core::types::JobId(job_id.clone());
                    // If we have credentials for the job's provider, poll upstream once; else local only.
                    let router = ProviderRouter::from_config(cfg.clone());
                    let result = match router.video_status_once(&jid, &library, &store).await {
                        Ok(r) => r,
                        Err(imaginarium_core::Error::MissingCredential(_)) => store
                            .get(&jid)?
                            .ok_or_else(|| anyhow::anyhow!("job not found: {job_id}"))?,
                        Err(e) => return Err(e).context("status failed"),
                    };
                    print_job_result(&result, *json)?;
                }
                VideoCmd::Wait { job_id, json } => {
                    let client = ProviderRouter::from_config(cfg.clone());
                    let library = Library::new(cfg.library_dir());
                    let store = JobStore::open(&cfg.db_path())?;
                    let result = client
                        .video_wait(
                            &imaginarium_core::types::JobId(job_id.clone()),
                            &library,
                            &store,
                        )
                        .await
                        .context("wait failed")?;
                    print_job_result(&result, *json)?;
                }
            }
        }
        Commands::Audio(ref cmd) => {
            let cfg = load_cfg(cli)?;
            match cmd {
                AudioCmd::Analyze {
                    source,
                    min_shot_s,
                    max_shot_s,
                    include_beats,
                    semantic,
                    model,
                    lyrics,
                    lyrics_file,
                    style_context,
                    lipsync_max_shot_s,
                    json,
                } => {
                    let (src_path, _) = resolve_cli_media_path(source, &cfg.library_dir())?;
                    let opts = imaginarium_core::audio_analysis::AudioAnalysisOptions {
                        min_shot_s: *min_shot_s,
                        max_shot_s: *max_shot_s,
                        include_beats: *include_beats,
                    };
                    let loaded_lyrics = match (lyrics, lyrics_file) {
                        (Some(t), _) => Some(t.clone()),
                        (None, Some(p)) => Some(
                            std::fs::read_to_string(p)
                                .with_context(|| format!("read lyrics file {}", p.display()))?,
                        ),
                        (None, None) => None,
                    };
                    let want_semantic = *semantic || loaded_lyrics.is_some() || model.is_some();
                    let sem_opts =
                        want_semantic.then_some(imaginarium_core::SemanticAudioOptions {
                            model: model.clone(),
                            lyrics: loaded_lyrics,
                            style_context: style_context.clone(),
                            lipsync_max_shot_s: *lipsync_max_shot_s,
                        });
                    let store = JobStore::open(&cfg.db_path()).ok();
                    let analysis = imaginarium_core::analyze_audio_hybrid(
                        &cfg,
                        &src_path,
                        &opts,
                        sem_opts.as_ref(),
                        store.as_ref(),
                    )
                    .await
                    .context("audio analysis failed")?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&analysis)?);
                    } else {
                        println!(
                            "duration={:.2}s  bpm={:.1} (conf={:.2})  beats={}  downbeats={}  pauses={}  sections={}  shots={}",
                            analysis.duration_s,
                            analysis.bpm,
                            analysis.bpm_confidence,
                            analysis.beat_count,
                            analysis.downbeats_s.len(),
                            analysis.vocal_pauses.len(),
                            analysis.sections.len(),
                            analysis.suggested_shots.len()
                        );
                        if let Some(sem) = &analysis.semantic {
                            println!(
                                "\nSemantic Musical Director (model={}{}):",
                                sem.model,
                                analysis
                                    .usage
                                    .as_ref()
                                    .and_then(|u| u.estimated_usd)
                                    .map(|u| format!(", est=${u:.4}"))
                                    .unwrap_or_default()
                            );
                            println!(
                                "  Key: {}  |  Genres: {}",
                                sem.musical_profile.key,
                                sem.musical_profile.genre_tags.join(", ")
                            );
                            println!("  Vocal timbre: {}", sem.musical_profile.vocal_timbre);
                            println!("  Arc: {}", sem.musical_profile.overall_arc);
                            println!("\nMusical Sections (snapped to DSP pauses/downbeats):");
                            for s in &sem.sections {
                                println!(
                                    "  {:<13} {:6.2}s..{:6.2}s | voc={:<5} | {:<12} | int={:2}/10 | {:<11} | {}",
                                    s.label,
                                    s.start_s,
                                    s.end_s,
                                    s.has_vocals,
                                    s.vocal_delivery,
                                    s.intensity_0_10,
                                    s.recommended_transition_in,
                                    s.facial_expression_cue
                                );
                            }
                            if !sem.emotional_peaks.is_empty() {
                                println!("\nEmotional Peaks:");
                                for ep in &sem.emotional_peaks {
                                    println!(
                                        "  @{:6.2}s  {} — {}",
                                        ep.t_s, ep.label, ep.description
                                    );
                                }
                            }
                        }
                        if let Some(blocks) = &analysis.lipsync_blocks {
                            println!("\nSafe Lip-Sync & B-Roll Blocks (never split mid-sentence):");
                            for b in blocks {
                                let tag = if b.has_vocals { "SING" } else { "BROL" };
                                println!(
                                    "  #{:02} [{}] {:<12} {:6.2}s..{:6.2}s ({:5.2}s) trans={:<11}({:.2}s) cut={:<16} | {}",
                                    b.index,
                                    tag,
                                    b.section,
                                    b.start_s,
                                    b.end_s,
                                    b.duration_s,
                                    b.recommended_transition_in,
                                    b.recommended_transition_dur_s,
                                    b.cut_safety,
                                    if b.sung_lyrics.is_empty() {
                                        &b.facial_expression_cue
                                    } else {
                                        &b.sung_lyrics
                                    }
                                );
                            }
                        } else {
                            println!("\nSections:");
                            for s in &analysis.sections {
                                println!(
                                    "  [{:02}] {:<8} {:6.2}s..{:6.2}s ({:5.2}s)  energy={:.2} ({})",
                                    s.index,
                                    s.label,
                                    s.start_s,
                                    s.end_s,
                                    s.duration_s,
                                    s.avg_energy,
                                    s.energy_tier
                                );
                            }
                            println!("\nSuggested beat-locked shots:");
                            for sh in &analysis.suggested_shots {
                                println!(
                                    "  #{:02} {:6.2}s..{:6.2}s ({:5.2}s -> gen {:2}s) [{:<6} / {:<6}] keyframes={:?}",
                                    sh.index,
                                    sh.start_s,
                                    sh.end_s,
                                    sh.duration_s,
                                    sh.recommended_gen_duration_s,
                                    sh.section_label,
                                    sh.energy_tier,
                                    sh.recommended_keyframe_timestamps_s
                                );
                            }
                        }
                    }
                }
                AudioCmd::Slice {
                    source,
                    start_s,
                    duration_s,
                    format,
                    note,
                    json,
                } => {
                    let library = Library::new(cfg.library_dir());
                    let store = JobStore::open(&cfg.db_path())?;
                    let (src_path, src_job_id) =
                        resolve_cli_media_path(source, &cfg.library_dir())?;
                    let fmt = imaginarium_core::audio_analysis::AudioSliceFormat::parse(format)?;
                    let req = imaginarium_core::audio_analysis::AudioSliceRequest {
                        start_s: *start_s,
                        duration_s: *duration_s,
                        format: fmt,
                        note: note.clone(),
                        source_job_id: src_job_id,
                    };
                    let result = imaginarium_core::audio_analysis::slice_audio_to_library(
                        &src_path, &req, &library, &store,
                    )
                    .context("audio slice failed")?;
                    print_job_result(&result, *json)?;
                }
                AudioCmd::Speak {
                    text,
                    model,
                    voice,
                    style,
                    lang,
                    format,
                    json,
                } => {
                    let model = ModelId::parse(model)?;
                    let client = ProviderRouter::from_config(cfg.clone());
                    let library = Library::new(cfg.library_dir());
                    let store = JobStore::open(&cfg.db_path())?;
                    let result = client
                        .speech_generate(
                            imaginarium_core::SpeechGenerateRequest {
                                text: text.clone(),
                                model,
                                voice: voice.clone(),
                                style: style.clone(),
                                language: lang.clone(),
                                output_format: format.clone(),
                            },
                            &library,
                            Some(&store),
                        )
                        .await
                        .context("speech synthesis failed")?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&result)?);
                    } else {
                        println!(
                            "job_id={} status={} model={}",
                            result.job_id,
                            result.status.as_str(),
                            result.model
                        );
                        for (i, a) in result.assets.iter().enumerate() {
                            println!("  [{i}] local={}", a.local_path.as_deref().unwrap_or("-"));
                        }
                    }
                }
                AudioCmd::Music {
                    style,
                    lyrics,
                    lyrics_file,
                    model,
                    instrumental,
                    duration_s,
                    bpm,
                    key,
                    time_sig,
                    lang,
                    takes,
                    seed,
                    steps,
                    reference_audio,
                    continue_job,
                    format,
                    json,
                } => {
                    let model = ModelId::parse(model)?;
                    let lyrics_text = if let Some(path) = lyrics_file {
                        Some(
                            std::fs::read_to_string(path)
                                .with_context(|| format!("read lyrics file {}", path.display()))?,
                        )
                    } else {
                        lyrics.clone()
                    };
                    let ref_media = match reference_audio.as_deref() {
                        Some(s) => {
                            let (p, _) = resolve_cli_media_path(s, &cfg.library_dir())?;
                            Some(MediaRef::Path {
                                path: p.display().to_string(),
                            })
                        }
                        None => None,
                    };
                    let client = ProviderRouter::from_config(cfg.clone());
                    let library = Library::new(cfg.library_dir());
                    let store = JobStore::open(&cfg.db_path())?;
                    let result = client
                        .music_generate(
                            imaginarium_core::MusicGenerateRequest {
                                model,
                                style: style.clone(),
                                lyrics: lyrics_text,
                                instrumental: *instrumental,
                                duration_s: *duration_s,
                                bpm: *bpm,
                                key_scale: key.clone(),
                                time_signature: time_sig.clone(),
                                vocal_language: lang.clone(),
                                n: *takes,
                                seed: *seed,
                                steps: *steps,
                                thinking: None,
                                reference_audio: ref_media,
                                continue_job: continue_job.clone(),
                                init_noise_level: None,
                                repaint_start_s: None,
                                repaint_end_s: None,
                                output_format: format.clone(),
                            },
                            &library,
                            Some(&store),
                        )
                        .await
                        .context("open-weight music generation failed")?;
                    print_job_result(&result, *json)?;
                }
                AudioCmd::Sfx {
                    prompt,
                    negative,
                    model,
                    duration_s,
                    steps,
                    cfg_scale,
                    takes,
                    seed,
                    init_audio,
                    init_noise,
                    inpaint_start,
                    inpaint_end,
                    json,
                } => {
                    let model = ModelId::parse(model)?;
                    let init_media = match init_audio.as_deref() {
                        Some(s) => {
                            let (p, _) = resolve_cli_media_path(s, &cfg.library_dir())?;
                            Some(MediaRef::Path {
                                path: p.display().to_string(),
                            })
                        }
                        None => None,
                    };
                    let client = ProviderRouter::from_config(cfg.clone());
                    let library = Library::new(cfg.library_dir());
                    let store = JobStore::open(&cfg.db_path())?;
                    let result = client
                        .sfx_generate(
                            imaginarium_core::SfxGenerateRequest {
                                model,
                                prompt: prompt.clone(),
                                negative_prompt: negative.clone(),
                                duration_s: *duration_s,
                                steps: *steps,
                                cfg_scale: *cfg_scale,
                                n: *takes,
                                seed: *seed,
                                init_audio: init_media,
                                init_noise_level: *init_noise,
                                inpaint_start_s: *inpaint_start,
                                inpaint_end_s: *inpaint_end,
                            },
                            &library,
                            Some(&store),
                        )
                        .await
                        .context("SFX generation failed")?;
                    print_job_result(&result, *json)?;
                }
            }
        }
        _ => unreachable!(),
    }
    Ok(())
}
