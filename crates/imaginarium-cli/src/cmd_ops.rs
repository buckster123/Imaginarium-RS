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

pub(crate) async fn dispatch_ops(cli: &Cli) -> Result<()> {
    match cli.command {
        Commands::Craft(ref cmd) => {
            let cfg = load_cfg(cli)?;
            let library = Library::new(cfg.library_dir());
            let store = JobStore::open(&cfg.db_path())?;
            match cmd {
                CraftCmd::Video {
                    timeline,
                    export,
                    json,
                } => {
                    let raw = std::fs::read_to_string(timeline).with_context(|| {
                        format!("read video timeline JSON {}", timeline.display())
                    })?;
                    let val: serde_json::Value =
                        serde_json::from_str(&raw).context("parse video timeline JSON")?;
                    let tl_val = val.get("timeline").cloned().unwrap_or(val);
                    let tl: imaginarium_core::craft_video::VideoTimeline =
                        serde_json::from_value(tl_val).context("deserialize VideoTimeline JSON")?;
                    let lib_root = cfg.library_dir();
                    let result = tokio::task::spawn_blocking(move || {
                        imaginarium_core::craft_video::render_timeline(
                            &library, &store, &lib_root, &tl, None,
                        )
                    })
                    .await
                    .context("craft video task panicked")??;
                    if let Some(dst) = export {
                        let src = result
                            .assets
                            .first()
                            .and_then(|a| a.local_path.as_deref())
                            .ok_or_else(|| anyhow::anyhow!("rendered job has no local_path"))?;
                        if let Some(parent) = dst.parent() {
                            if !parent.as_os_str().is_empty() {
                                std::fs::create_dir_all(parent)?;
                            }
                        }
                        std::fs::copy(src, dst).with_context(|| {
                            format!("export rendered video to {}", dst.display())
                        })?;
                    }
                    print_job_result(&result, *json)?;
                }
                CraftCmd::Svg { spec, export, json } => {
                    let raw = std::fs::read_to_string(spec)
                        .with_context(|| format!("read SVG spec JSON {}", spec.display()))?;
                    let req: imaginarium_core::SvgRenderRequest =
                        serde_json::from_str(&raw).context("deserialize SvgRenderRequest JSON")?;
                    let result =
                        imaginarium_core::render_svg_to_library(&cfg, req, &library, &store)
                            .await?;
                    if let Some(dst) = export {
                        let src = result
                            .assets
                            .first()
                            .and_then(|a| a.local_path.as_deref())
                            .ok_or_else(|| anyhow::anyhow!("rendered SVG job has no local_path"))?;
                        if let Some(parent) = dst.parent() {
                            if !parent.as_os_str().is_empty() {
                                std::fs::create_dir_all(parent)?;
                            }
                        }
                        std::fs::copy(src, dst).with_context(|| {
                            format!("export rendered SVG asset to {}", dst.display())
                        })?;
                    }
                    print_job_result(&result, *json)?;
                }
            }
        }
        Commands::Jobs(ref cmd) => {
            let cfg = load_cfg(cli)?;
            let store = JobStore::open(&cfg.db_path())?;
            match cmd {
                JobsCmd::Ls { limit, json } => {
                    let items = store.list_recent(*limit)?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&items)?);
                    } else if items.is_empty() {
                        println!("(no jobs yet)");
                    } else {
                        for it in items {
                            println!(
                                "{}  {}  {}  {}  {}",
                                it.job_id, it.status, it.mode, it.model, it.created_at
                            );
                        }
                    }
                }
                JobsCmd::Get { job_id, json: _ } => {
                    match store.get(&imaginarium_core::types::JobId(job_id.clone()))? {
                        Some(j) => {
                            println!("{}", serde_json::to_string_pretty(&j)?);
                        }
                        None => bail!("job not found: {job_id}"),
                    }
                }
                JobsCmd::Wait {
                    job_ids,
                    interval_ms,
                    timeout_s,
                    json,
                } => {
                    let clean_ids: Vec<String> = job_ids
                        .iter()
                        .map(|s| {
                            s.trim()
                                .strip_prefix("library:")
                                .unwrap_or(s.trim())
                                .to_string()
                        })
                        .collect();
                    let router = ProviderRouter::from_config(cfg.clone());
                    let library = Library::new(cfg.library_dir());
                    let start = std::time::Instant::now();
                    let deadline = std::time::Duration::from_secs((*timeout_s).max(1));
                    let interval = std::time::Duration::from_millis((*interval_ms).max(200));
                    let mut final_jobs: Vec<imaginarium_core::JobResult> = Vec::new();
                    loop {
                        final_jobs.clear();
                        let mut all_terminal = true;
                        for id in &clean_ids {
                            let jid = imaginarium_core::types::JobId(id.clone());
                            let j = match router.video_status_once(&jid, &library, &store).await {
                                Ok(r) => r,
                                Err(imaginarium_core::Error::MissingCredential(_)) => store
                                    .get(&jid)?
                                    .ok_or_else(|| anyhow::anyhow!("job not found: {id}"))?,
                                Err(imaginarium_core::Error::JobNotFound(_)) => {
                                    bail!("job not found: {id}");
                                }
                                Err(_) => store
                                    .get(&jid)?
                                    .ok_or_else(|| anyhow::anyhow!("job not found: {id}"))?,
                            };
                            if !matches!(
                                j.status,
                                imaginarium_core::JobStatus::Done
                                    | imaginarium_core::JobStatus::Failed
                                    | imaginarium_core::JobStatus::Expired
                                    | imaginarium_core::JobStatus::Cancelled
                            ) {
                                all_terminal = false;
                            }
                            final_jobs.push(j);
                        }
                        if all_terminal {
                            break;
                        }
                        if start.elapsed() >= deadline {
                            bail!(
                                "timed out after {}s waiting for jobs: {}",
                                timeout_s,
                                clean_ids.join(", ")
                            );
                        }
                        tokio::time::sleep(interval).await;
                    }
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&final_jobs)?);
                    } else {
                        for j in &final_jobs {
                            let path = j
                                .assets
                                .first()
                                .and_then(|a| a.local_path.as_deref())
                                .unwrap_or("-");
                            println!("{}  {}  {}", j.job_id, j.status.as_str(), path);
                        }
                    }
                    let non_ok: Vec<String> = final_jobs
                        .iter()
                        .filter(|j| {
                            !j.ok
                                || matches!(
                                    j.status,
                                    imaginarium_core::JobStatus::Failed
                                        | imaginarium_core::JobStatus::Expired
                                        | imaginarium_core::JobStatus::Cancelled
                                )
                        })
                        .map(|j| format!("{} ({})", j.job_id, j.status.as_str()))
                        .collect();
                    if !non_ok.is_empty() {
                        bail!("one or more jobs did not succeed: {}", non_ok.join(", "));
                    }
                }
            }
        }
        Commands::Library(ref cmd) => match cmd {
            LibraryCmd::Path => {
                let cfg = load_cfg(cli)?;
                println!("{}", cfg.library_dir().display());
            }
            LibraryCmd::Import { path, note, json } => {
                let cfg = load_cfg(cli)?;
                let meta = std::fs::metadata(path)
                    .with_context(|| format!("failed to stat {}", path.display()))?;
                if meta.len() as usize > imaginarium_core::library::IMPORT_MAX_BYTES {
                    bail!("file exceeds max 40MB import limit ({} bytes)", meta.len());
                }
                let bytes = std::fs::read(path)
                    .with_context(|| format!("failed to read {}", path.display()))?;
                let filename = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("import.bin");
                let library = Library::new(cfg.library_dir());
                let store = JobStore::open(&cfg.db_path())?;
                let result = library
                    .import_bytes(&store, &bytes, filename, note.as_deref(), None, None)
                    .context("library import failed")?;
                print_job_result(&result, *json)?;
            }
        },
        Commands::Token(ref cmd) => {
            let cfg = load_cfg(cli)?;
            let store = imaginarium_core::TokenStore::open(
                &cfg.tokens_db_path(),
                cfg.resolve_node_token(),
            )?;
            match cmd {
                TokenCmd::Create { label, scope, json } => {
                    let scope = imaginarium_core::TokenScope::parse(scope)?;
                    let minted = store.mint(label, scope)?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&minted)?);
                    } else {
                        println!("id={}", minted.id);
                        println!("label={}", minted.label);
                        println!("scope={}", minted.scope);
                        println!("token={}  (store now — shown once)", minted.token);
                        println!(
                            "export IMAGINARIUM_TOKEN={}  # optional node-wide admin alias",
                            minted.token
                        );
                    }
                }
                TokenCmd::Ls { json } => {
                    let list = store.list()?;
                    if *json {
                        let pub_list: Vec<_> = list
                            .iter()
                            .map(|t| {
                                serde_json::json!({
                                    "id": t.id,
                                    "label": t.label,
                                    "scope": t.scope,
                                    "created_at": t.created_at,
                                })
                            })
                            .collect();
                        println!("{}", serde_json::to_string_pretty(&pub_list)?);
                    } else if list.is_empty() {
                        println!("(no minted tokens — set IMAGINARIUM_TOKEN or create one)");
                    } else {
                        for t in list {
                            println!("{}  {}  {}  {}", t.id, t.scope, t.label, t.created_at);
                        }
                    }
                }
                TokenCmd::Revoke { id } => {
                    if store.revoke(id)? {
                        println!("revoked {id}");
                    } else {
                        bail!("token not found: {id}");
                    }
                }
            }
        }
        Commands::Mcp { ref proxy } => {
            // Pass explicit config/data-home overrides directly (zero `std::env::set_var` UB).
            imaginarium_mcp::run_with_options(imaginarium_mcp::McpRunOptions {
                proxy_url: proxy.clone(),
                config_path: cli.config.clone(),
                data_home: cli.data_home.clone(),
            })
            .await?;
        }
        Commands::Blender(ref cmd) => {
            let cfg = load_cfg(cli)?;
            match cmd {
                BlenderCmd::Status { json } => {
                    let st = imaginarium_core::blender::probe_status(&cfg);
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&st)?);
                    } else {
                        println!(
                            "blender: {} (enabled={}, binary={}, version={})",
                            if st.ready { "READY" } else { "UNAVAILABLE" },
                            st.enabled,
                            st.binary,
                            st.version.as_deref().unwrap_or("not found")
                        );
                        for p in &st.presets {
                            println!("  - {:16} {}", p.id, p.description);
                        }
                    }
                }
                BlenderCmd::Render(args) => {
                    let preset = imaginarium_core::blender::BlenderPreset::parse(&args.preset)?;
                    let req = imaginarium_core::blender::BlenderRenderRequest {
                        preset,
                        source_job_id: args.source.clone(),
                        audio_job_id: args.audio.clone(),
                        scene: args.scene.clone(),
                        camera_move: args.camera_move.clone(),
                        style: args.style.clone(),
                        material: args.material.clone(),
                        palette: args.palette.clone(),
                        bg_color: None,
                        accent_color: None,
                        engine: args.engine.clone(),
                        particles: args.particles.clone(),
                        aspect_ratio: args.aspect_ratio.clone(),
                        width: args.width,
                        height: args.height,
                        fps: args.fps,
                        dur_s: args.dur_s,
                        in_s: args.in_s,
                        intensity: args.intensity,
                        speed: args.speed,
                        depth_spread_m: args.depth_spread,
                        dof_fstop: args.dof_fstop,
                        extrude_depth: args.extrude_depth,
                        seed: args.seed,
                        samples: args.samples,
                        export_passes: args.export_passes.clone(),
                        subject_proxy: args.subject_proxy,
                        choreo_motion: args.choreo_motion.clone(),
                        key_light_azimuth_deg: args.key_light_azimuth_deg,
                        lens_mm: args.lens_mm,
                        safe_zone_21_9: args.safe_zone_21_9,
                        note: args.note.clone(),
                    };
                    let lib = Library::new(cfg.library_dir());
                    let jobs = JobStore::open(&cfg.db_path())?;
                    let job = imaginarium_core::blender::render_to_library(
                        &cfg, &lib, &jobs, &req, None,
                    )?;
                    if args.json {
                        println!("{}", serde_json::to_string_pretty(&job)?);
                    } else {
                        println!("job_id={}  status={}", job.job_id, job.status.as_str());
                        for (i, a) in job.assets.iter().enumerate() {
                            if let Some(p) = &a.local_path {
                                println!("  [{i}] {p}");
                            }
                        }
                    }
                }
            }
        }
        Commands::Svg(ref cmd) => {
            let cfg = load_cfg(cli)?;
            match cmd {
                SvgCmd::Status { json } => {
                    let st = imaginarium_core::detect_svg_renderer(&cfg);
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&st)?);
                    } else {
                        println!(
                            "svg-renderer: {} (binary={}, version={})",
                            if st.available { "READY" } else { "UNAVAILABLE" },
                            st.binary.as_deref().unwrap_or("not found"),
                            st.version.as_deref().unwrap_or("-")
                        );
                        for p in &st.presets {
                            println!("  - {:16} {}", p.id, p.description);
                        }
                    }
                }
                SvgCmd::Render(args) => {
                    let preset = imaginarium_core::SvgPreset::parse(&args.preset)?;
                    let svg_xml = match &args.svg_file {
                        Some(p) => Some(
                            std::fs::read_to_string(p)
                                .with_context(|| format!("read svg file {}", p.display()))?,
                        ),
                        None => None,
                    };
                    let inject_css = match &args.css_file {
                        Some(p) => Some(
                            std::fs::read_to_string(p)
                                .with_context(|| format!("read css file {}", p.display()))?,
                        ),
                        None => None,
                    };
                    let inject_script = match &args.script_file {
                        Some(p) => Some(
                            std::fs::read_to_string(p)
                                .with_context(|| format!("read script file {}", p.display()))?,
                        ),
                        None => None,
                    };
                    let cues: Vec<imaginarium_core::svg_render::KineticCue> = match &args.cues_file
                    {
                        Some(p) => {
                            let raw = std::fs::read_to_string(p)
                                .with_context(|| format!("read cues file {}", p.display()))?;
                            serde_json::from_str(&raw).context("parse cues JSON")?
                        }
                        None => Vec::new(),
                    };
                    let req = imaginarium_core::SvgRenderRequest {
                        preset,
                        svg_xml,
                        source_job_id: args.source.clone(),
                        inject_css,
                        inject_script,
                        title: args.title.clone(),
                        subtitle: args.subtitle.clone(),
                        lines: args.lines.clone(),
                        cues,
                        theme: args.theme.clone(),
                        accent_color: args.accent.clone(),
                        bg_color: args.bg.clone(),
                        progress_end: args.progress_end,
                        dur_s: args.dur_s,
                        fps: args.fps,
                        aspect_ratio: args.aspect_ratio.clone(),
                        width: args.width,
                        height: args.height,
                        transparent: args.transparent,
                        note: args.note.clone(),
                    };
                    let lib = Library::new(cfg.library_dir());
                    let jobs = JobStore::open(&cfg.db_path())?;
                    let job =
                        imaginarium_core::render_svg_to_library(&cfg, req, &lib, &jobs).await?;
                    if args.json {
                        println!("{}", serde_json::to_string_pretty(&job)?);
                    } else {
                        println!("job_id={}  status={}", job.job_id, job.status.as_str());
                        for (i, a) in job.assets.iter().enumerate() {
                            if let Some(p) = &a.local_path {
                                println!("  [{i}] {p}");
                            }
                        }
                    }
                }
            }
        }
        Commands::Review(ref rcmd) => {
            let cfg = load_cfg(cli)?;
            let store = imaginarium_core::reviews::ReviewStore::open(&cfg.db_path())?;
            match rcmd {
                ReviewCmd::Create {
                    spec,
                    title,
                    question,
                    items,
                    single_select,
                    json,
                } => {
                    let req: imaginarium_core::reviews::CreateReviewRequest =
                        if let Some(spec_path) = spec {
                            let raw = std::fs::read_to_string(spec_path).with_context(|| {
                                format!("reading review spec {}", spec_path.display())
                            })?;
                            serde_json::from_str(&raw).context("parsing review spec JSON")?
                        } else {
                            let title = title
                                .clone()
                                .ok_or_else(|| anyhow::anyhow!("--title or --spec is required"))?;
                            let parsed_items: Vec<imaginarium_core::reviews::CreateReviewItem> =
                                items
                                    .iter()
                                    .map(|s| {
                                        let parts: Vec<&str> = s.splitn(3, '|').collect();
                                        match parts.as_slice() {
                                            [id, label, src] => {
                                                imaginarium_core::reviews::CreateReviewItem {
                                                    id: Some((*id).trim().to_string()),
                                                    label: (*label).trim().to_string(),
                                                    subtitle: None,
                                                    group: None,
                                                    kind: None,
                                                    source: Some((*src).trim().to_string()),
                                                    inline_text: None,
                                                    notes: None,
                                                }
                                            }
                                            [label, src] => {
                                                imaginarium_core::reviews::CreateReviewItem {
                                                    id: None,
                                                    label: (*label).trim().to_string(),
                                                    subtitle: None,
                                                    group: None,
                                                    kind: None,
                                                    source: Some((*src).trim().to_string()),
                                                    inline_text: None,
                                                    notes: None,
                                                }
                                            }
                                            _ => imaginarium_core::reviews::CreateReviewItem {
                                                id: None,
                                                label: s.trim().to_string(),
                                                subtitle: None,
                                                group: None,
                                                kind: None,
                                                source: Some(s.trim().to_string()),
                                                inline_text: None,
                                                notes: None,
                                            },
                                        }
                                    })
                                    .collect();
                            imaginarium_core::reviews::CreateReviewRequest {
                                title,
                                question: question.clone(),
                                allow_multi_select: !single_select,
                                items: parsed_items,
                            }
                        };
                    let rec = store.create(req, &cfg.library_dir())?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&rec)?);
                    } else {
                        println!("review_id: {}", rec.review_id);
                        println!("title:     {}", rec.title);
                        println!("items:     {}", rec.items.len());
                        println!("screen:    /#/screening/{}", rec.review_id);
                    }
                }
                ReviewCmd::List { limit, json } => {
                    let list = store.list_recent(*limit)?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&list)?);
                    } else if list.is_empty() {
                        println!("(no reviews)");
                    } else {
                        for r in list {
                            let picks = r
                                .decision
                                .as_ref()
                                .map(|d| d.selected_ids.join(","))
                                .unwrap_or_default();
                            println!(
                                "{}  {:8}  {} ({} items){}",
                                r.review_id,
                                r.status.as_str(),
                                r.title,
                                r.items.len(),
                                if picks.is_empty() {
                                    String::new()
                                } else {
                                    format!("  picks=[{picks}]")
                                }
                            );
                        }
                    }
                }
                ReviewCmd::Get { review_id } => {
                    let rec = store
                        .get(review_id)?
                        .ok_or_else(|| anyhow::anyhow!("review not found: {review_id}"))?;
                    println!("{}", serde_json::to_string_pretty(&rec)?);
                }
                ReviewCmd::Wait { review_id, timeout } => {
                    let deadline =
                        tokio::time::Instant::now() + std::time::Duration::from_secs(*timeout);
                    loop {
                        let rec = store
                            .get(review_id)?
                            .ok_or_else(|| anyhow::anyhow!("review not found: {review_id}"))?;
                        if rec.status.is_decided() || tokio::time::Instant::now() >= deadline {
                            println!(
                                "{}",
                                serde_json::to_string_pretty(
                                    &imaginarium_core::reviews::redact_for_client(rec)
                                )?
                            );
                            break;
                        }
                        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                    }
                }
                ReviewCmd::Decide {
                    review_id,
                    verdict,
                    picks,
                    note,
                } => {
                    let v = imaginarium_core::reviews::ReviewStatus::parse_verdict(verdict)?;
                    let rec = store.decide(review_id, v, picks.clone(), note.clone())?;
                    println!("{}", serde_json::to_string_pretty(&rec)?);
                }
            }
        }
        _ => unreachable!(),
    }
    Ok(())
}
