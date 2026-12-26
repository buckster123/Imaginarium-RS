//! CLI handlers for Pure-Rust `Video-Forge` (`imaginarium video-forge ...`).

use std::path::Path;

use anyhow::{bail, Context, Result};
use imaginarium_core::jobs::JobStore;
use imaginarium_core::library::{media_from_local_input, Library};
use imaginarium_core::provider::ProviderRouter;
use imaginarium_core::reviews::{ReviewStore, TimelineNote};
use imaginarium_core::types::{H3AudioMode, H3OmniOptions, MediaRef, VideoLoraSpec};
use imaginarium_core::video_forge::{
    autoprompt_video_forge_project, build_h3_preset_sigmas, compose_h3_loras,
    compute_planned_slot_spans, export_selective_lora, extract_h3_audio_envelope_from_file,
    ingest_screening_verdict_for_project, inspect_h3_lora, list_confined_loras,
    plan_h3_continuation_chain, plan_selective_reroll, profile_png_mask_file,
    publish_project_to_screening_room, render_video_forge_project, resolve_confined_lora_path,
    run_h3_gemini_autoprompt_batch, H3AudioEnvelopeMode, H3AudioEnvelopeSpec, H3ChainScheduleSpec,
    H3GeminiBatchRequest, H3LoraComposeInput, H3LoraComposeRequest, H3LoraExportRequest,
    H3LoraPreset, H3MaskCurve, H3MaskProfileMode, H3MaskProfileSpec, H3SigmaPreset,
    H3SystemPromptPreset, SafetensorsDtype, VideoForgeBridgeStrategy, VideoForgeCreateRequest,
    VideoForgeCreateSourceInput, VideoForgeStore,
};
use serde_json::json;

use crate::cli_types::{load_cfg, resolve_cli_media_path, Cli, Commands, VideoForgeCmd};

pub(crate) fn build_cli_h3_omni_options(
    loras: &[String],
    guide_files: &[String],
    continue_from: Option<&str>,
    continue_overlap_frames: Option<u32>,
    audio_mode: Option<&str>,
    sigma_preset: Option<&str>,
    lib_dir: &Path,
) -> Result<Option<H3OmniOptions>> {
    let parsed_loras = loras
        .iter()
        .map(|s| VideoLoraSpec::parse_spec(s))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let parsed_guides: Vec<MediaRef> = guide_files
        .iter()
        .map(|s| media_from_local_input(s, lib_dir))
        .collect();
    let continue_from = continue_from
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let audio_mode = audio_mode
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(H3AudioMode::parse)
        .transpose()?;
    let sigma_preset = sigma_preset
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(H3SigmaPreset::parse)
        .transpose()?;

    if !parsed_loras.is_empty()
        || !parsed_guides.is_empty()
        || continue_from.is_some()
        || continue_overlap_frames.is_some()
        || audio_mode.is_some()
        || sigma_preset.is_some()
    {
        Ok(Some(H3OmniOptions {
            loras: parsed_loras,
            guide_files: parsed_guides,
            continue_from,
            continue_overlap_frames,
            audio_mode,
            flow_shift: None,
            audio_flow_shift: None,
            sigma_preset,
            num_inference_steps: None,
            sampler: None,
            seam_edit: None,
        }))
    } else {
        Ok(None)
    }
}

fn ensure_library_ref_for_cli(raw: &str, library: &Library, jobs: &JobStore) -> Result<String> {
    if let Some((jid, idx)) = imaginarium_core::library::parse_library_ref(raw) {
        return Ok(if idx > 0 {
            format!("library:{jid}#{idx}")
        } else {
            format!("library:{jid}")
        });
    }
    let trimmed = raw.trim();
    if imaginarium_core::library::is_safe_asset_id(trimmed)
        && imaginarium_core::library::resolve_job_asset(&library.root, trimmed, 0).is_some()
    {
        return Ok(format!("library:{trimmed}"));
    }
    let p = Path::new(trimmed);
    if p.is_file() {
        let bytes = std::fs::read(p)?;
        let hint = p
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("asset.bin");
        let imported = library.import_bytes(
            jobs,
            &bytes,
            hint,
            Some("video-forge cli import"),
            None,
            None,
        )?;
        return Ok(format!("library:{}", imported.job_id.0));
    }
    bail!("media not found as library:{{job_id}} or local file: {trimmed}")
}

fn parse_compose_input_spec(raw: &str, loras_dir: &Path) -> Result<H3LoraComposeInput> {
    // Format: FILENAME.safetensors[:STRENGTH[:PRESET]]
    let parts: Vec<&str> = raw.split(':').collect();
    if parts.is_empty() || parts[0].trim().is_empty() {
        bail!("invalid --input '{raw}' (expected FILENAME.safetensors[:STRENGTH[:PRESET]])");
    }
    let source_path = resolve_confined_lora_path(loras_dir, parts[0].trim())?;
    let strength = match parts.get(1).map(|s| s.trim()).filter(|s| !s.is_empty()) {
        Some(s) => s
            .parse::<f64>()
            .with_context(|| format!("invalid strength '{s}' in '{raw}'"))?,
        None => 1.0,
    };
    let preset = match parts.get(2).map(|s| s.trim()).filter(|s| !s.is_empty()) {
        Some(p) => Some(H3LoraPreset::parse(p)?),
        None => None,
    };
    Ok(H3LoraComposeInput {
        source_path,
        strength,
        preset,
        selection: None,
        recipe: None,
    })
}

pub(crate) async fn dispatch_video_forge(cli: &Cli) -> Result<()> {
    let Commands::VideoForge(ref cmd) = cli.command else {
        return Ok(());
    };
    let cfg = load_cfg(cli)?;

    match cmd {
        VideoForgeCmd::Loras { json } => {
            let loras = list_confined_loras(&cfg.loras_dir())?;
            if *json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "loras_dir": cfg.loras_dir(),
                        "remote_lora_dir": cfg.minimax_omni.remote_lora_dir,
                        "loras": loras,
                    }))?
                );
            } else {
                println!("loras_dir: {}", cfg.loras_dir().display());
                if loras.is_empty() {
                    println!("  (no .safetensors files found)");
                }
                for l in loras {
                    println!("  {}  ({} bytes)", l.file_name, l.file_bytes);
                }
            }
        }
        VideoForgeCmd::LoraInspect { filename, json } => {
            let path = resolve_confined_lora_path(&cfg.loras_dir(), filename)?;
            let info = inspect_h3_lora(&path)?;
            if *json {
                println!("{}", serde_json::to_string_pretty(&info)?);
            } else {
                println!(
                    "filename={}  modules={}/208 (main={}, refiner={})  dtypes={:?}  ranks={:?}",
                    info.file_name,
                    info.module_count,
                    info.main_block_modules,
                    info.refiner_modules,
                    info.dtypes,
                    info.ranks
                );
            }
        }
        VideoForgeCmd::LoraExport {
            source,
            output,
            strength,
            preset,
            overwrite,
            json,
        } => {
            let loras_dir = cfg.loras_dir();
            let source_path = resolve_confined_lora_path(&loras_dir, source)?;
            let output_path = resolve_confined_lora_path(&loras_dir, output)?;
            let preset = preset
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(H3LoraPreset::parse)
                .transpose()?;
            let rep = export_selective_lora(&H3LoraExportRequest {
                source_path,
                output_path,
                strength: *strength,
                preset,
                selection: None,
                recipe: None,
                base_schedule: None,
                overwrite: *overwrite,
            })?;
            if *json {
                println!("{}", serde_json::to_string_pretty(&rep)?);
            } else {
                println!(
                    "exported={}  exported_modules={}  omitted={}  strength={:.3}",
                    rep.output_path, rep.exported_modules, rep.omitted_modules, rep.strength
                );
            }
        }
        VideoForgeCmd::LoraCompose {
            inputs,
            output,
            output_dtype,
            overwrite,
            json,
        } => {
            let loras_dir = cfg.loras_dir();
            let output_path = resolve_confined_lora_path(&loras_dir, output)?;
            let output_dtype = output_dtype
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(SafetensorsDtype::parse)
                .transpose()?;
            let parsed_inputs = inputs
                .iter()
                .map(|s| parse_compose_input_spec(s, &loras_dir))
                .collect::<Result<Vec<_>>>()?;
            let rep = compose_h3_loras(&H3LoraComposeRequest {
                inputs: parsed_inputs,
                output_path,
                output_dtype,
                overwrite: *overwrite,
            })?;
            if *json {
                println!("{}", serde_json::to_string_pretty(&rep)?);
            } else {
                println!(
                    "composed={}  exported_modules={}  omitted={}  max_rank={}",
                    rep.output_path,
                    rep.exported_modules,
                    rep.omitted_modules,
                    rep.max_composed_rank
                );
            }
        }
        VideoForgeCmd::TimelinePlan {
            anchor_count,
            window_frames,
            context_frames,
            loop_all,
            endpoint_inset_frames,
            sigma_preset,
            steps,
            json,
        } => {
            let plan = plan_h3_continuation_chain(&H3ChainScheduleSpec {
                anchor_count: *anchor_count,
                window_frames: *window_frames,
                context_frames: *context_frames,
                loop_all: *loop_all,
                closing_extra_frames: 0,
                endpoint_inset_frames: *endpoint_inset_frames,
                skip_every_fourth_inset: false,
                song_start_seconds: 0.0,
            })?;
            let sigmas = match sigma_preset
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                Some(p) => Some(build_h3_preset_sigmas(H3SigmaPreset::parse(p)?, *steps)?),
                None => None,
            };
            if *json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "plan": plan,
                        "sigma_schedule": sigmas,
                    }))?
                );
            } else {
                println!(
                    "cycles={}  window={}f  context={}f  final={}f ({:.2}s)  loop_trim={}f",
                    plan.cycle_count,
                    plan.window_frames,
                    plan.context_frames,
                    plan.final_output_frames,
                    plan.final_duration_s,
                    plan.loop_trim_frames
                );
                for c in &plan.cycles {
                    println!(
                        "  [{}] {}->{}  frames={}..{} ({}f, {} latents)  audio_ticks={}..{} ({:.3}s..{:.3}s)",
                        c.cycle_index,
                        c.from_anchor,
                        c.to_anchor,
                        c.start_frame,
                        c.end_frame_exclusive,
                        c.window_frames,
                        c.video_latent_steps,
                        c.audio_tick_start,
                        c.audio_tick_end,
                        c.audio_start_s,
                        c.audio_end_s
                    );
                }
            }
        }
        VideoForgeCmd::Envelope {
            audio,
            mode,
            frames,
            start_seconds,
            no_chart,
            json,
        } => {
            let lib_dir = cfg.library_dir();
            let (audio_path, src_job) = resolve_cli_media_path(audio, &lib_dir)?;
            let spec = H3AudioEnvelopeSpec {
                mode: H3AudioEnvelopeMode::parse(mode)?,
                start_seconds: *start_seconds,
                num_frames: *frames,
                ..Default::default()
            };
            let (report, chart_bytes) =
                extract_h3_audio_envelope_from_file(&audio_path, &spec, !*no_chart)?;
            let mut chart_job_id = None;
            if let Some(bytes) = chart_bytes {
                let jobs = JobStore::open(&cfg.db_path())?;
                let library = Library::new(lib_dir);
                let j = library.import_bytes(
                    &jobs,
                    &bytes,
                    "h3_audio_envelope_chart.png",
                    Some("H3 audio-reactive envelope diagnostic chart"),
                    src_job.as_deref(),
                    None,
                )?;
                chart_job_id = Some(j.job_id.0);
            }
            if *json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "envelope": report,
                        "chart_job_id": chart_job_id,
                    }))?
                );
            } else {
                println!(
                    "mode={:?}  frames={}  latent_frames={}  guides={}  chart_job={}",
                    report.mode,
                    report.num_frames,
                    report.latent_frames,
                    report.suggested_guide_frames.len(),
                    chart_job_id.as_deref().unwrap_or("-")
                );
            }
        }
        VideoForgeCmd::MaskProfile {
            mask,
            mode,
            transition_width,
            outer_fade,
            curve,
            no_preview,
            json,
        } => {
            let lib_dir = cfg.library_dir();
            let (mask_path, src_job) = resolve_cli_media_path(mask, &lib_dir)?;
            let spec = H3MaskProfileSpec {
                mode: H3MaskProfileMode::parse(mode)?,
                blur: 32,
                transition_width: *transition_width,
                outer_fade: *outer_fade,
                curve: H3MaskCurve::parse(curve)?,
            };
            let work_dir =
                std::env::temp_dir().join(format!("imaginarium-cli-mask-{}", std::process::id()));
            std::fs::create_dir_all(&work_dir)?;
            let out_a = work_dir.join("mask_a.png");
            let out_prev = work_dir.join("mask_preview.png");
            let (w, h) = profile_png_mask_file(
                &mask_path,
                &spec,
                &out_a,
                if *no_preview {
                    None
                } else {
                    Some(out_prev.as_path())
                },
            )?;
            let jobs = JobStore::open(&cfg.db_path())?;
            let library = Library::new(lib_dir);
            let mask_job = library.import_bytes(
                &jobs,
                &std::fs::read(&out_a)?,
                "mask_a.png",
                Some("H3 spatial profiled mask A"),
                src_job.as_deref(),
                None,
            )?;
            let mut preview_job_id = None;
            if !*no_preview && out_prev.is_file() {
                let pj = library.import_bytes(
                    &jobs,
                    &std::fs::read(&out_prev)?,
                    "mask_profile_preview.png",
                    Some("H3 3-panel spatial mask profile preview"),
                    src_job.as_deref(),
                    None,
                )?;
                preview_job_id = Some(pj.job_id.0);
            }
            let _ = std::fs::remove_dir_all(&work_dir);
            if *json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "width": w,
                        "height": h,
                        "mask_job_id": mask_job.job_id.0,
                        "preview_job_id": preview_job_id,
                    }))?
                );
            } else {
                println!(
                    "dims={}x{}  mask_job=library:{}  preview_job={}",
                    w,
                    h,
                    mask_job.job_id.0,
                    preview_job_id.as_deref().unwrap_or("-")
                );
            }
        }
        VideoForgeCmd::Autoprompt {
            anchors,
            loop_all,
            preset,
            guidance,
            lora_trigger,
            audio_prompt,
            model,
            force_refresh,
            json,
        } => {
            let jobs = JobStore::open(&cfg.db_path())?;
            let library = Library::new(cfg.library_dir());
            let mut anchor_refs = Vec::with_capacity(anchors.len());
            for a in anchors {
                let cref = ensure_library_ref_for_cli(a, &library, &jobs)?;
                anchor_refs.push(MediaRef::Path { path: cref });
            }
            let preset = preset
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(H3SystemPromptPreset::parse)
                .transpose()?;
            let rep = run_h3_gemini_autoprompt_batch(
                &cfg,
                &jobs,
                &library,
                &H3GeminiBatchRequest {
                    anchors: anchor_refs,
                    loop_all: *loop_all,
                    preset,
                    use_shared_guidance: guidance.is_some(),
                    shared_guidance: guidance.clone(),
                    pair_guidances: vec![],
                    loop_guidance: None,
                    lora_trigger: lora_trigger.clone(),
                    shared_audio_prompt: audio_prompt.clone(),
                    wrap_h3_fl2va_duration_s: None,
                    model: model.clone(),
                    thinking_level: None,
                    seed: None,
                    force_refresh: *force_refresh,
                },
            )
            .await?;
            if *json {
                println!("{}", serde_json::to_string_pretty(&rep)?);
            } else {
                for p in &rep.prompts {
                    println!(
                        "  [{}] ({} -> {:?}) cache_hit={}\n    {}\n",
                        p.pair_index, p.from_anchor, p.to_anchor, p.cache_hit, p.final_h3_prompt
                    );
                }
            }
        }
        VideoForgeCmd::List { json } => {
            let store = VideoForgeStore::open(cfg.video_forge_dir())?;
            let list = store.list_projects()?;
            if *json {
                println!("{}", serde_json::to_string_pretty(&list)?);
            } else {
                for p in list {
                    println!(
                        "{}  \"{}\"  model={}  bridge={:?}  sources={}  bridges={}  dirty={}  master={}",
                        p.id,
                        p.name,
                        p.model,
                        p.bridge_strategy,
                        p.source_count,
                        p.bridge_count,
                        p.dirty_count,
                        p.assembled_master_job_id.as_deref().unwrap_or("-")
                    );
                }
            }
        }
        VideoForgeCmd::Get { project_id, json } => {
            let store = VideoForgeStore::open(cfg.video_forge_dir())?;
            let p = store.get_project(project_id)?;
            let spans = compute_planned_slot_spans(&p);
            if *json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "project": p,
                        "planned_spans": spans,
                    }))?
                );
            } else {
                println!(
                    "project={} \"{}\"  model={}  bridge={:?}  master={}",
                    p.id,
                    p.name,
                    p.model,
                    p.bridge_strategy,
                    p.assembled_master_job_id.as_deref().unwrap_or("-")
                );
                for sp in &spans {
                    println!(
                        "  {:10}  {:.2}s..{:.2}s (clip {:.2}s..{:.2}s)",
                        sp.slot_id, sp.master_start_s, sp.master_end_s, sp.clip_in_s, sp.clip_out_s
                    );
                }
            }
        }
        VideoForgeCmd::Create {
            spec,
            name,
            anchors,
            prompts,
            bridge,
            loop_all,
            model,
            window_frames,
            bridge_frames,
            loras,
            master_audio,
            json,
        } => {
            let jobs = JobStore::open(&cfg.db_path())?;
            let library = Library::new(cfg.library_dir());
            let req = if let Some(spec_path) = spec {
                let raw = std::fs::read_to_string(spec_path)
                    .with_context(|| format!("failed to read {}", spec_path.display()))?;
                serde_json::from_str::<VideoForgeCreateRequest>(&raw)?
            } else {
                let slot_count = anchors.len().max(prompts.len());
                if slot_count == 0 {
                    bail!("provide --spec <FILE>, or at least one --anchor or --prompt");
                }
                let mut sources = Vec::with_capacity(slot_count);
                for i in 0..slot_count {
                    let anchor_media = match anchors.get(i) {
                        Some(a) => Some(ensure_library_ref_for_cli(a, &library, &jobs)?),
                        None => None,
                    };
                    sources.push(VideoForgeCreateSourceInput {
                        label: Some(format!("S{i}")),
                        anchor_media,
                        last_frame_media: None,
                        existing_video_job_id: None,
                        reference_images: vec![],
                        reference_videos: vec![],
                        reference_audios: vec![],
                        user_guidance: None,
                        prompt: prompts.get(i).cloned(),
                        frames: None,
                        seed: None,
                    });
                }
                let parsed_loras = loras
                    .iter()
                    .map(|s| VideoLoraSpec::parse_spec(s))
                    .collect::<std::result::Result<Vec<_>, _>>()?;
                let master_audio_job_id = match master_audio {
                    Some(a) => Some(ensure_library_ref_for_cli(a, &library, &jobs)?),
                    None => None,
                };
                VideoForgeCreateRequest {
                    name: name
                        .clone()
                        .unwrap_or_else(|| "Video-Forge Chain".to_string()),
                    model: model.clone(),
                    aspect_ratio: None,
                    resolution: None,
                    bridge_strategy: VideoForgeBridgeStrategy::parse(bridge)?,
                    loop_all: *loop_all,
                    window_frames: Some(*window_frames),
                    bridge_frames: Some(*bridge_frames),
                    context_frames: None,
                    endpoint_inset_frames: 0,
                    loras: parsed_loras,
                    lora_trigger: None,
                    shared_audio_prompt: None,
                    master_audio_job_id,
                    song_start_seconds: 0.0,
                    audio_mode: None,
                    sigma_preset: None,
                    base_seed: None,
                    sources,
                }
            };
            let store = VideoForgeStore::open(cfg.video_forge_dir())?;
            let project = store.create_project(req)?;
            if *json {
                println!("{}", serde_json::to_string_pretty(&project)?);
            } else {
                println!(
                    "created project={} \"{}\"  sources={}  bridges={}",
                    project.id,
                    project.name,
                    project.sources.len(),
                    project.bridges.len()
                );
            }
        }
        VideoForgeCmd::ProjectAutoprompt {
            project_id,
            model,
            force_refresh,
            json,
        } => {
            let store = VideoForgeStore::open(cfg.video_forge_dir())?;
            let mut project = store.get_project(project_id)?;
            let jobs = JobStore::open(&cfg.db_path())?;
            let library = Library::new(cfg.library_dir());
            let rep = autoprompt_video_forge_project(
                &cfg,
                &jobs,
                &library,
                &mut project,
                model.clone(),
                None,
                *force_refresh,
            )
            .await?;
            store.save_project(&project)?;
            if *json {
                println!("{}", serde_json::to_string_pretty(&rep)?);
            } else {
                println!(
                    "autoprompted project={}  pairs={}",
                    project.id,
                    rep.prompts.len()
                );
            }
        }
        VideoForgeCmd::Reroll {
            project_id,
            slots,
            notes,
            review_id,
            ingest_review,
            json,
        } => {
            let store = VideoForgeStore::open(cfg.video_forge_dir())?;
            let mut project = store.get_project(project_id)?;
            let plan = if review_id.is_some() || *ingest_review {
                let rev_store = ReviewStore::open(&cfg.db_path())?;
                ingest_screening_verdict_for_project(
                    &mut project,
                    &rev_store,
                    review_id.as_deref(),
                )?
            } else {
                let mut parsed_notes = Vec::with_capacity(notes.len());
                for n in notes {
                    let (ts_s, text) = n.split_once(':').ok_or_else(|| {
                        anyhow::anyhow!("invalid --note '{n}' (expected TIMESTAMP_S:NOTE)")
                    })?;
                    let time_s: f64 = ts_s.trim().parse()?;
                    parsed_notes.push(TimelineNote {
                        item_id: String::new(),
                        time_s,
                        text: text.trim().to_string(),
                    });
                }
                let salt = format!(
                    "cli:{project_id}:{}",
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_nanos()
                );
                plan_selective_reroll(&mut project, slots, &parsed_notes, &salt)?
            };
            store.save_project(&project)?;
            if *json {
                println!("{}", serde_json::to_string_pretty(&plan)?);
            } else {
                println!(
                    "reroll planned for project={}  dirty_full={:?}  dirty_repair={:?}",
                    project.id, plan.full_reroll_slots, plan.non_cascading_repair_bridges
                );
            }
        }
        VideoForgeCmd::Render {
            project_id,
            no_master,
            json,
        } => {
            let store = VideoForgeStore::open(cfg.video_forge_dir())?;
            let jobs = JobStore::open(&cfg.db_path())?;
            let library = Library::new(cfg.library_dir());
            let router = ProviderRouter::from_config(cfg.clone());
            let rep = render_video_forge_project(
                &cfg,
                &router,
                &jobs,
                &library,
                &store,
                project_id,
                !*no_master,
            )
            .await?;
            if *json {
                println!("{}", serde_json::to_string_pretty(&rep)?);
            } else {
                println!(
                    "rendered project={}  sources={:?}  bridges={:?}  master={}",
                    rep.project_id,
                    rep.rendered_source_jobs,
                    rep.rendered_bridge_jobs,
                    rep.assembled_master_job_id.as_deref().unwrap_or("-")
                );
            }
        }
        VideoForgeCmd::PublishReview {
            project_id,
            question,
            json,
        } => {
            let store = VideoForgeStore::open(cfg.video_forge_dir())?;
            let mut project = store.get_project(project_id)?;
            let rev_store = ReviewStore::open(&cfg.db_path())?;
            let library = Library::new(cfg.library_dir());
            let rev = publish_project_to_screening_room(
                &mut project,
                &rev_store,
                &library,
                question.clone(),
            )?;
            store.save_project(&project)?;
            if *json {
                println!("{}", serde_json::to_string_pretty(&rev)?);
            } else {
                println!(
                    "published review_id={}  items={}  path=/#/screening/{}",
                    rev.review_id,
                    rev.items.len(),
                    rev.review_id
                );
            }
        }
        VideoForgeCmd::Checkpoint {
            project_id,
            create,
            rollback,
            json,
        } => {
            let store = VideoForgeStore::open(cfg.video_forge_dir())?;
            if let Some(label) = create {
                let chk = store.create_checkpoint(project_id, label)?;
                if *json {
                    println!("{}", serde_json::to_string_pretty(&chk)?);
                } else {
                    println!(
                        "created checkpoint={}  label=\"{}\"",
                        chk.checkpoint_id, chk.label
                    );
                }
            } else if let Some(chk_id) = rollback {
                let p = store.rollback_checkpoint(project_id, chk_id)?;
                if *json {
                    println!("{}", serde_json::to_string_pretty(&p)?);
                } else {
                    println!("rolled back project={} to checkpoint={chk_id}", p.id);
                }
            } else {
                let list = store.list_checkpoints(project_id)?;
                if *json {
                    println!("{}", serde_json::to_string_pretty(&list)?);
                } else {
                    for c in list {
                        println!("  {}  \"{}\"  ({})", c.checkpoint_id, c.label, c.created_at);
                    }
                }
            }
        }
    }

    Ok(())
}
