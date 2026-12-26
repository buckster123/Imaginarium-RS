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

pub(crate) async fn dispatch_visual(cli: &Cli) -> Result<()> {
    match cli.command {
        Commands::Visual(ref cmd) => {
            let cfg = load_cfg(cli)?;
            match cmd {
                VisualCmd::Presets { json } => {
                    let presets = imaginarium_core::visual_list_presets();
                    let anatomy = imaginarium_core::visual_list_anatomy_presets();
                    let isf = imaginarium_core::visual_list_isf_shaders();
                    if *json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&serde_json::json!({
                                "presets": presets,
                                "anatomy": anatomy,
                                "isf": isf,
                            }))?
                        );
                    } else {
                        println!("── WGSL Showcase Presets ──");
                        for p in presets {
                            println!(
                                "{:<22} {:<24} ({} params) — {}",
                                p.id,
                                p.name,
                                p.manifest.params.len(),
                                p.description
                            );
                        }
                        println!("\n── Post-Human SynthAnatomy Modes ──");
                        for a in anatomy {
                            println!(
                                "{:<22} {:<28} ({} params) — {}",
                                a.id,
                                a.name,
                                a.manifest.params.len(),
                                a.description
                            );
                        }
                        println!("\n── Built-In MIT ISF v2.0 Shaders ──");
                        for s in isf {
                            println!(
                                "{:<22} {:<24} ({} inputs) — {}",
                                s.id,
                                s.name,
                                s.manifest.params.len(),
                                s.description
                            );
                        }
                    }
                }
                VisualCmd::Isf {
                    source,
                    project,
                    layer,
                    json,
                } => {
                    if let Some(pid) = project {
                        let res = imaginarium_core::visual_load_isf_on_layer(
                            &cfg,
                            pid,
                            layer,
                            source,
                            imaginarium_core::audio_core::Actor::Human,
                        )?;
                        if *json {
                            println!("{}", serde_json::to_string_pretty(&res)?);
                        } else {
                            println!(
                                "LOADED ISF {} -> project={} layer={} ({} inputs)",
                                res.source_ref,
                                res.project_id,
                                res.layer_id,
                                res.manifest.params.len()
                            );
                        }
                    } else {
                        let tr = imaginarium_core::visual_transpile_isf(source)?;
                        if *json {
                            println!("{}", serde_json::to_string_pretty(&tr)?);
                        } else {
                            println!(
                                "TRANSPILED ISF -> {} bytes WGSL ({} inputs, {} persistent passes)",
                                tr.wgsl.len(),
                                tr.manifest.params.len(),
                                tr.persistent_passes
                            );
                        }
                    }
                }
                VisualCmd::New {
                    name,
                    width,
                    height,
                    fps,
                    seed,
                    preset,
                    audio_project,
                    audio_source,
                    json,
                } => {
                    let req = imaginarium_core::VisualCreateProjectRequest {
                        name: name.clone(),
                        width: *width,
                        height: *height,
                        fps: *fps,
                        seed: *seed,
                        preset_id: preset.clone(),
                        audio_project_id: audio_project.clone(),
                        audio_source: audio_source.clone(),
                    };
                    let proj = imaginarium_core::visual_create_project(&cfg, &req)?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&proj)?);
                    } else {
                        println!(
                            "project_id={}  name={:?}  {}x{}@{}fps  layers={}",
                            proj.id,
                            proj.name,
                            proj.resolution.0,
                            proj.resolution.1,
                            proj.target_fps,
                            proj.layers.len()
                        );
                    }
                }
                VisualCmd::Ls { json } => {
                    let list = imaginarium_core::visual_list_projects(&cfg)?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&list)?);
                    } else if list.is_empty() {
                        println!("(no visual-forge projects yet)");
                    } else {
                        for p in list {
                            println!(
                                "{}  {}x{}@{}fps  layers={}  bindings={}  {}",
                                p.id,
                                p.resolution.0,
                                p.resolution.1,
                                p.target_fps,
                                p.layers.len(),
                                p.bindings.len(),
                                p.name
                            );
                        }
                    }
                }
                VisualCmd::State { project_id } => {
                    let proj = imaginarium_core::visual_get_project(&cfg, project_id)?;
                    println!("{}", serde_json::to_string_pretty(&proj)?);
                }
                VisualCmd::EvalWgsl {
                    project_id,
                    file,
                    layer,
                    entry,
                    feedback_taps,
                    json,
                } => {
                    let code = std::fs::read_to_string(file)
                        .with_context(|| format!("read WGSL file {}", file.display()))?;
                    let res = imaginarium_core::visual_eval_wgsl_on_layer(
                        &cfg,
                        project_id,
                        layer,
                        &code,
                        entry,
                        *feedback_taps,
                        imaginarium_core::audio_core::Actor::Human,
                    )?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&res)?);
                    } else if res.compiled {
                        println!(
                            "COMPILED layer={} params={} — {}",
                            res.layer_id,
                            res.manifest.params.len(),
                            res.summary
                        );
                    } else {
                        eprintln!("WGSL ERROR on layer={}: {}", res.layer_id, res.summary);
                        for d in &res.diagnostics {
                            eprintln!("  line {}:{} — {}", d.line, d.col, d.message);
                        }
                        std::process::exit(1);
                    }
                }
                VisualCmd::Capture {
                    project_id,
                    time,
                    width,
                    height,
                    audio_project,
                    audio_source,
                    bpm,
                    json,
                } => {
                    let library = Library::new(cfg.library_dir());
                    let jobs = JobStore::open(&cfg.db_path())?;
                    let req = imaginarium_core::VisualCaptureRequest {
                        time_sec: *time,
                        width: *width,
                        height: *height,
                        audio_project_id: audio_project.clone(),
                        audio_source: audio_source.clone(),
                        bpm: *bpm,
                    };
                    let res = imaginarium_core::visual_capture_frame_to_library(
                        &cfg, project_id, &req, &library, &jobs,
                    )?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&res)?);
                    } else {
                        println!(
                            "{}  ({}x{} on {} {})  luma={:.3}  contrast={:.2}  gpu={:.2}ms  path={}",
                            res.library_ref,
                            res.telemetry.width,
                            res.telemetry.height,
                            res.adapter_name,
                            res.backend,
                            res.telemetry.mean_relative_luminance,
                            res.telemetry.contrast_ratio,
                            res.telemetry.gpu_frame_ms,
                            res.local_path.as_deref().unwrap_or("-")
                        );
                    }
                }
                VisualCmd::Render {
                    project_id,
                    audio_project,
                    audio_source,
                    start_s,
                    duration_s,
                    start_beat,
                    end_beat,
                    width,
                    height,
                    fps,
                    bpm,
                    note,
                    pass,
                    extra_passes,
                    json,
                } => {
                    let library = Library::new(cfg.library_dir());
                    let jobs = JobStore::open(&cfg.db_path())?;
                    let pass_kind = imaginarium_core::visual_engine::RenderPassKind::parse(pass)
                        .ok_or_else(|| {
                            anyhow::anyhow!(
                                "unknown render pass '{pass}' (use beauty, beauty_alpha, edges, depth, or flow)"
                            )
                        })?;
                    let mut parsed_extras = Vec::new();
                    for ep in extra_passes {
                        let k = imaginarium_core::visual_engine::RenderPassKind::parse(ep)
                            .ok_or_else(|| anyhow::anyhow!("unknown extra pass '{ep}'"))?;
                        parsed_extras.push(k);
                    }
                    let req = imaginarium_core::VisualRenderRequest {
                        audio_project_id: audio_project.clone(),
                        audio_source: audio_source.clone(),
                        start_s: *start_s,
                        duration_s: *duration_s,
                        start_beat: *start_beat,
                        end_beat: *end_beat,
                        width: *width,
                        height: *height,
                        fps: *fps,
                        bpm: *bpm,
                        note: note.clone(),
                        pass: pass_kind,
                        extra_passes: parsed_extras,
                        alpha_luma_threshold: None,
                    };
                    let res = imaginarium_core::visual_render_clip_to_library(
                        &cfg, project_id, &req, &library, &jobs,
                    )?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&res)?);
                    } else {
                        println!(
                            "{} [{}] ({}x{} @ {}fps, {} frames, {:.2}s in {:.2}s wall, avg GPU {:.2}ms on {} {})  clamps={}  path={}",
                            res.library_ref,
                            res.pass,
                            res.stats.width,
                            res.stats.height,
                            res.stats.fps,
                            res.stats.frames_rendered,
                            res.stats.duration_s,
                            res.stats.wall_time_s,
                            res.stats.avg_gpu_frame_ms,
                            res.stats.adapter_name,
                            res.stats.backend,
                            res.stats.safety_clamps_triggered,
                            res.local_path.as_deref().unwrap_or("-")
                        );
                        for (pname, exp) in &res.extra_pass_exports {
                            println!(
                                "  + extra pass [{pname}]: {}  path={}",
                                exp.library_ref,
                                exp.local_path.as_deref().unwrap_or("-")
                            );
                        }
                    }
                }
                VisualCmd::Evolve {
                    project_id,
                    generations,
                    population,
                    top_k,
                    seed,
                    no_mount,
                    json,
                } => {
                    let library = Library::new(cfg.library_dir());
                    let jobs = JobStore::open(&cfg.db_path())?;
                    let req = imaginarium_core::visual_engine::VisualEvolveRequest {
                        generations: *generations,
                        population: *population,
                        return_top_k: *top_k,
                        seed: *seed,
                        target_profile: Default::default(),
                        mount_winner: !*no_mount,
                    };
                    let res = imaginarium_core::visual_evolve_look_to_library(
                        &cfg, project_id, &req, &library, &jobs,
                    )?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&res)?);
                    } else {
                        println!(
                            "EVOLVED {} genomes in {:.1}ms on {} (mounted={})",
                            res.total_evaluated,
                            res.elapsed_ms,
                            res.adapter_name,
                            res.mounted_winner
                        );
                        for c in &res.candidates {
                            println!(
                                "  #{} {}  fit={:.3}  luma={:.3}  contrast={:.1}  motion={:.3}  {}",
                                c.rank,
                                c.name,
                                c.fitness,
                                c.metrics.luminance,
                                c.metrics.contrast_ratio,
                                c.metrics.motion_energy,
                                c.preview_library_ref
                            );
                        }
                    }
                }
                VisualCmd::Io { cmd } => match cmd {
                    VisualIoCmd::Status { json } => {
                        let caps = imaginarium_core::visual_io::io_capabilities();
                        if *json {
                            println!("{}", serde_json::to_string_pretty(&caps)?);
                        } else {
                            println!("Visual Forge Pro VJ I/O (platform={}):", caps.platform);
                            for (k, v) in [
                                ("OSC", &caps.osc),
                                ("Art-Net 4", &caps.artnet),
                                ("sACN E1.31", &caps.sacn),
                                ("WLED DDP", &caps.wled_ddp),
                                ("MIDI", &caps.midi),
                                ("LAN TV Stage", &caps.lan_tv_stage),
                                ("OMT", &caps.omt),
                                ("Syphon", &caps.syphon),
                                ("Spout2", &caps.spout2),
                            ] {
                                let mark = if v.available { "READY" } else { "OPTIONAL" };
                                println!("  {:<13} [{:<8}] {} — {}", k, mark, v.license, v.detail);
                            }
                        }
                    }
                    VisualIoCmd::Midi { json } => {
                        let rep = imaginarium_core::visual_io::list_midi_devices();
                        if *json {
                            println!("{}", serde_json::to_string_pretty(&rep)?);
                        } else {
                            println!(
                                "MIDI inputs={} outputs={} (midir={})",
                                rep.inputs.len(),
                                rep.outputs.len(),
                                rep.midir_enabled
                            );
                            for p in &rep.inputs {
                                println!("  IN  [{}] {} ({})", p.index, p.name, p.backend);
                            }
                        }
                    }
                    VisualIoCmd::Osc {
                        target,
                        address,
                        float,
                        text,
                        json,
                    } => {
                        let mut args = Vec::new();
                        if let Some(f) = float {
                            args.push(imaginarium_core::visual_io::OscArgValue::Float(*f));
                        }
                        if let Some(t) = text {
                            args.push(imaginarium_core::visual_io::OscArgValue::Text(t.clone()));
                        }
                        let res = imaginarium_core::visual_io::send_osc_message(
                            &imaginarium_core::visual_io::OscSendRequest {
                                target: target.clone(),
                                address: address.clone(),
                                args,
                            },
                        )?;
                        if *json {
                            println!("{}", serde_json::to_string_pretty(&res)?);
                        } else {
                            println!(
                                "OSC SENT {} -> {} ({} bytes, {} args)",
                                res.address, res.target, res.bytes_sent, res.arg_count
                            );
                        }
                    }
                    VisualIoCmd::Dmx {
                        protocol,
                        target,
                        universe,
                        color,
                        leds,
                        brightness,
                        json,
                    } => {
                        let proto =
                            imaginarium_core::visual_io::LightingProtocol::parse(protocol)
                                .ok_or_else(|| {
                                    anyhow::anyhow!(
                                        "unknown lighting protocol '{protocol}' (use artnet, sacn, or wled_ddp)"
                                    )
                                })?;
                        let res = imaginarium_core::visual_io::send_lighting_frame(
                            &imaginarium_core::visual_io::LightingSendRequest {
                                protocol: proto,
                                target: target.clone(),
                                universe: *universe,
                                channels: Vec::new(),
                                color_hex: Some(color.clone()),
                                led_count: Some(*leds),
                                brightness: *brightness,
                            },
                        )?;
                        if *json {
                            println!("{}", serde_json::to_string_pretty(&res)?);
                        } else {
                            println!(
                                "LIGHTING SENT [{}] -> {} univ={} ({} bytes, {} channels)",
                                res.protocol,
                                res.target,
                                res.universe,
                                res.bytes_sent,
                                res.channels_written
                            );
                        }
                    }
                    VisualIoCmd::SyncLights {
                        project_id,
                        target,
                        protocol,
                        color,
                        brightness,
                        json,
                    } => {
                        let proto = imaginarium_core::visual_io::LightingProtocol::parse(protocol)
                            .ok_or_else(|| {
                                anyhow::anyhow!("unknown lighting protocol '{protocol}'")
                            })?;
                        let res = imaginarium_core::visual_sync_project_lights(
                            &cfg,
                            project_id,
                            proto,
                            target,
                            color.as_deref(),
                            *brightness,
                        )?;
                        if *json {
                            println!("{}", serde_json::to_string_pretty(&res)?);
                        } else {
                            println!(
                                "SYNCED LIGHTS project={} color={} brightness={:.2} ({} packet(s))",
                                res.project_id,
                                res.color_hex,
                                res.brightness,
                                res.packets.len()
                            );
                        }
                    }
                },
            }
        }
        _ => unreachable!(),
    }
    Ok(())
}
