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

pub(crate) async fn dispatch_forge(cli: &Cli) -> Result<()> {
    match cli.command {
        Commands::Forge(ref cmd) => {
            let cfg = load_cfg(cli)?;
            let store = imaginarium_core::open_forge_store(&cfg)?;
            match cmd {
                ForgeCmd::New {
                    name,
                    bpm,
                    key_hint,
                    seed,
                    json,
                } => {
                    let proj = store.create_project(name, *bpm, key_hint.clone(), *seed)?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&proj)?);
                    } else {
                        println!(
                            "project_id={}  name={:?}  bpm={:.1}  sr={}Hz",
                            proj.id,
                            proj.name,
                            proj.bpm_at(0.0),
                            proj.sample_rate
                        );
                    }
                }
                ForgeCmd::Ls { json } => {
                    let list = store.list_projects()?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&list)?);
                    } else if list.is_empty() {
                        println!("(no audio-forge projects yet)");
                    } else {
                        for p in list {
                            println!(
                                "{}  {:.1} BPM  tracks={}  patterns={}  locks={}  {}",
                                p.id, p.bpm, p.track_count, p.pattern_count, p.lock_count, p.name
                            );
                        }
                    }
                }
                ForgeCmd::State { project_id } => {
                    let proj = store.load_project(project_id)?;
                    println!("{}", serde_json::to_string_pretty(&proj)?);
                }
                ForgeCmd::Cmd {
                    project_id,
                    payload,
                    actor,
                    json,
                } => {
                    let raw = if let Some(path) = payload.strip_prefix('@') {
                        std::fs::read_to_string(path)
                            .with_context(|| format!("read command file {path}"))?
                    } else if std::path::Path::new(payload).is_file() {
                        std::fs::read_to_string(payload)
                            .with_context(|| format!("read command file {payload}"))?
                    } else {
                        payload.clone()
                    };
                    let val: serde_json::Value =
                        serde_json::from_str(&raw).context("parse AudioCommand JSON")?;
                    let commands: Vec<imaginarium_core::audio_core::AudioCommand> =
                        if val.is_array() {
                            serde_json::from_value(val).context("deserialize AudioCommand array")?
                        } else {
                            vec![serde_json::from_value(val).context("deserialize AudioCommand")?]
                        };
                    let act = match actor.trim().to_ascii_lowercase().as_str() {
                        "human" => imaginarium_core::audio_core::Actor::Human,
                        _ => imaginarium_core::audio_core::Actor::Agent,
                    };
                    let (proj, outcomes) = store.apply_commands(project_id, act, commands)?;
                    if *json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&serde_json::json!({
                                "ok": true,
                                "outcomes": outcomes,
                                "project_id": proj.id,
                            }))?
                        );
                    } else {
                        for o in &outcomes {
                            println!(
                                "{}  {}  warnings={}",
                                if o.applied { "APPLIED" } else { "BLOCKED" },
                                o.path,
                                o.warnings.len()
                            );
                        }
                    }
                }
                ForgeCmd::Checkpoint {
                    project_id,
                    label,
                    json,
                } => {
                    let meta = store.create_checkpoint(project_id, label)?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&meta)?);
                    } else {
                        println!(
                            "checkpoint_id={}  label={:?}",
                            meta.checkpoint_id, meta.label
                        );
                    }
                }
                ForgeCmd::Rollback {
                    project_id,
                    checkpoint_id,
                    json,
                } => {
                    let proj = store.rollback_checkpoint(project_id, checkpoint_id)?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&proj)?);
                    } else {
                        println!("rolled back {} to {}", proj.id, checkpoint_id);
                    }
                }
                ForgeCmd::Render {
                    project_id,
                    start_beat,
                    end_beat,
                    stems,
                    analyze,
                    spectrogram,
                    note,
                    export,
                    json,
                } => {
                    let library = Library::new(cfg.library_dir());
                    let jobs = JobStore::open(&cfg.db_path())?;
                    let opts = imaginarium_core::audio_core::RenderOptions {
                        start_beat: *start_beat,
                        end_beat: *end_beat,
                        render_stems: *stems,
                    };
                    let res = imaginarium_core::render_project_to_library_with_analysis(
                        &cfg,
                        project_id,
                        &opts,
                        note.as_deref(),
                        *analyze,
                        *spectrogram,
                        &library,
                        &jobs,
                    )?;
                    if let Some(dst) = export {
                        let src = res
                            .master_local_path
                            .as_deref()
                            .ok_or_else(|| anyhow::anyhow!("rendered master has no local path"))?;
                        if let Some(parent) = dst.parent() {
                            if !parent.as_os_str().is_empty() {
                                std::fs::create_dir_all(parent)?;
                            }
                        }
                        std::fs::copy(src, dst)
                            .with_context(|| format!("export master WAV to {}", dst.display()))?;
                    }
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&res)?);
                    } else {
                        println!(
                            "master={}  dur={:.2}s  sha256={}  stems={}",
                            res.master_library_ref,
                            res.duration_s,
                            &res.sha256[..12],
                            res.stems.len()
                        );
                        if let Some(p) = &res.master_local_path {
                            println!("  wav: {p}");
                        }
                        if let Some(sref) = &res.spectrogram_library_ref {
                            println!("  spectrogram: {sref}");
                        }
                        if let Some(rep) = &res.analysis {
                            println!(
                                "  MIR: {:.1} LUFS · {:.2} dBTP · dom={} · diag={}",
                                rep.master.integrated_lufs,
                                rep.master.true_peak_dbtp,
                                rep.master.dominant_band,
                                rep.diagnostics.len()
                            );
                        }
                    }
                }
                ForgeCmd::Analyze {
                    target,
                    start_beat,
                    end_beat,
                    spectrogram,
                    json,
                } => {
                    let library = Library::new(cfg.library_dir());
                    let jobs = JobStore::open(&cfg.db_path())?;
                    let is_source =
                        target.starts_with("library:") || std::path::Path::new(target).exists();
                    let rep = if is_source {
                        imaginarium_core::analyze_audio_source_to_library(
                            &cfg,
                            target,
                            *spectrogram,
                            &library,
                            &jobs,
                        )?
                    } else {
                        imaginarium_core::analyze_project_to_library(
                            &cfg,
                            target,
                            *start_beat,
                            *end_beat,
                            *spectrogram,
                            &library,
                            &jobs,
                        )?
                    };
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&rep)?);
                    } else {
                        println!(
                            "LUFS={:.1}  LRA={:.1}  TruePeak={:.2} dBTP  Corr={:.2} (low={:.2})  Dom={}  Onsets={}",
                            rep.master.integrated_lufs,
                            rep.master.loudness_range_lu,
                            rep.master.true_peak_dbtp,
                            rep.master.stereo_correlation,
                            rep.master.low_end_correlation,
                            rep.master.dominant_band,
                            rep.master.onset_count
                        );
                        if let Some(sref) = &rep.spectrogram_ref {
                            println!("  spectrogram: {sref}");
                        }
                        for d in &rep.diagnostics {
                            println!("  [{:?}] {}: {}", d.severity, d.code, d.detail);
                        }
                    }
                }
                ForgeCmd::Audition {
                    project_id,
                    track_id,
                    phrase,
                    params,
                    seed,
                    save,
                    spectrogram,
                    json,
                } => {
                    let library = Library::new(cfg.library_dir());
                    let jobs = JobStore::open(&cfg.db_path())?;
                    let parsed_phrase = imaginarium_core::parse_audition_phrase_str(phrase)?;
                    let param_overrides: std::collections::BTreeMap<String, f64> =
                        if let Some(raw) = params {
                            serde_json::from_str(raw)
                                .with_context(|| "parse --params JSON object (param_id -> f64)")?
                        } else {
                            Default::default()
                        };
                    let req = imaginarium_core::audio_analyze::AuditionRequest {
                        phrase: parsed_phrase,
                        param_overrides,
                        seed: *seed,
                        include_wav: *save,
                        include_spectrogram: *spectrogram,
                    };
                    let res = imaginarium_core::audition_track_to_library(
                        &cfg, project_id, track_id, &req, *save, &library, &jobs,
                    )?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&res)?);
                    } else {
                        println!(
                            "audition track={}  elapsed={:.2}ms  LUFS={:.1}  TruePeak={:.2} dBTP  centroid={:.0}Hz  dom={}",
                            res.track_id,
                            res.elapsed_ms,
                            res.analysis.integrated_lufs,
                            res.analysis.true_peak_dbtp,
                            res.analysis.spectral_centroid_hz,
                            res.analysis.dominant_band
                        );
                        if let Some(aref) = &res.audio_library_ref {
                            println!("  audio: {aref}");
                        }
                        if let Some(sref) = &res.spectrogram_library_ref {
                            println!("  spectrogram: {sref}");
                        }
                    }
                }
                ForgeCmd::Events {
                    project_id,
                    all,
                    keep_unread,
                } => {
                    let events = store.read_events(project_id, !*all, !*keep_unread)?;
                    println!("{}", serde_json::to_string_pretty(&events)?);
                }
                ForgeCmd::MidiImport {
                    project_id,
                    midi_file,
                    pattern_id,
                    json,
                } => {
                    let bytes = std::fs::read(midi_file)
                        .with_context(|| format!("read MIDI file {}", midi_file.display()))?;
                    let (pat, detected_bpm) =
                        imaginarium_core::audio_core::import_midi_bytes(&bytes, pattern_id)?;
                    let ev_count = pat.events.len();
                    let mut cmds =
                        vec![imaginarium_core::audio_core::AudioCommand::UpsertPattern {
                            pattern: pat,
                        }];
                    if let Some(bpm) = detected_bpm {
                        cmds.push(imaginarium_core::audio_core::AudioCommand::SetTempo {
                            bpm,
                            at_beat: 0.0,
                        });
                    }
                    let (_, outcomes) = store.apply_commands(
                        project_id,
                        imaginarium_core::audio_core::Actor::Agent,
                        cmds,
                    )?;
                    if *json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&serde_json::json!({
                                "ok": true,
                                "pattern_id": pattern_id,
                                "events": ev_count,
                                "detected_bpm": detected_bpm,
                                "outcomes": outcomes,
                            }))?
                        );
                    } else {
                        println!(
                            "imported {} MIDI notes into pattern '{}' (bpm={:?})",
                            ev_count, pattern_id, detected_bpm
                        );
                    }
                }
                ForgeCmd::MidiExport {
                    project_id,
                    pattern_id,
                    out_file,
                } => {
                    let proj = store.load_project(project_id)?;
                    let pat = proj
                        .patterns
                        .get(pattern_id)
                        .ok_or_else(|| anyhow::anyhow!("pattern not found: {pattern_id}"))?;
                    let bytes = imaginarium_core::audio_core::export_pattern_to_midi_bytes(
                        pat,
                        proj.bpm_at(0.0),
                    )?;
                    std::fs::write(out_file, bytes)
                        .with_context(|| format!("write MIDI file {}", out_file.display()))?;
                    println!(
                        "exported pattern '{}' ({} notes) -> {}",
                        pattern_id,
                        pat.events.len(),
                        out_file.display()
                    );
                }
                ForgeCmd::Sample { cmd: scmd } => match scmd {
                    ForgeSampleCmd::Ingest {
                        project_id,
                        sample_id,
                        source,
                        mic_trim,
                        note,
                        json,
                    } => {
                        let rep = imaginarium_core::ingest_sample_to_project(
                            &cfg,
                            project_id,
                            sample_id,
                            source,
                            note.as_deref(),
                            *mic_trim,
                        )?;
                        if *json {
                            println!("{}", serde_json::to_string_pretty(&rep)?);
                        } else {
                            println!(
                                "ingested '{}' dur={:.2}s root=MIDI {} ({:?} Hz) bpm={:?} transients={} notes={:?}",
                                rep.sample_id,
                                rep.duration_s,
                                rep.recommended_root_midi,
                                rep.detected_pitch_hz,
                                rep.estimated_bpm,
                                rep.transient_count,
                                rep.detected_notes
                            );
                        }
                    }
                    ForgeSampleCmd::Inspect {
                        project_id,
                        sample_id,
                        json,
                    } => {
                        let rep = imaginarium_core::inspect_sample_in_project(
                            &cfg, project_id, sample_id,
                        )?;
                        if *json {
                            println!("{}", serde_json::to_string_pretty(&rep)?);
                        } else {
                            println!(
                                "sample '{}' dur={:.2}s peak={:.1}dBFS LUFS={:.1} root={} pitch={:?}Hz bpm={:?} slices={}",
                                rep.sample_id,
                                rep.duration_s,
                                rep.peak_dbfs,
                                rep.integrated_lufs,
                                rep.recommended_root_midi,
                                rep.detected_pitch_hz,
                                rep.estimated_bpm,
                                rep.transient_count
                            );
                        }
                    }
                    ForgeSampleCmd::Recipe {
                        project_id,
                        sample_id,
                        payload,
                        replace,
                        json,
                    } => {
                        let raw_json = if let Some(path) = payload.strip_prefix('@') {
                            std::fs::read_to_string(path)
                                .with_context(|| format!("read recipe file {path}"))?
                        } else if std::path::Path::new(payload).exists() {
                            std::fs::read_to_string(payload)
                                .with_context(|| format!("read recipe file {payload}"))?
                        } else {
                            payload.clone()
                        };
                        let trimmed = raw_json.trim();
                        let ops: Vec<imaginarium_core::audio_sample_forge::SampleOp> =
                            if trimmed.starts_with('[') {
                                serde_json::from_str(trimmed)
                                    .with_context(|| "parse SampleOp JSON array")?
                            } else {
                                vec![serde_json::from_str(trimmed)
                                    .with_context(|| "parse SampleOp JSON object")?]
                            };
                        let rep = imaginarium_core::apply_sample_recipe_in_project(
                            &cfg, project_id, sample_id, ops, *replace,
                        )?;
                        if *json {
                            println!("{}", serde_json::to_string_pretty(&rep)?);
                        } else {
                            println!(
                                "cooked '{}' dur={:.2}s peak={:.1}dBFS root={} loop={:?}",
                                rep.sample_id,
                                rep.duration_s,
                                rep.peak_dbfs,
                                rep.recommended_root_midi,
                                rep.loop_points
                            );
                        }
                    }
                    ForgeSampleCmd::Slice {
                        project_id,
                        sample_id,
                        sensitivity,
                        min_ms,
                        choke_group,
                        target_bpm,
                        kit_track,
                        json,
                    } => {
                        let res = imaginarium_core::auto_slice_sample_in_project(
                            &cfg,
                            project_id,
                            sample_id,
                            *sensitivity,
                            *min_ms,
                            *choke_group,
                            *target_bpm,
                            kit_track.as_deref(),
                        )?;
                        if *json {
                            println!("{}", serde_json::to_string_pretty(&res)?);
                        } else {
                            println!(
                                "sliced '{}' -> {} slices (warped_bpm={:?}, kit_track={:?})",
                                res.sample_id, res.slice_count, res.warped_to_bpm, res.kit_track_id
                            );
                        }
                    }
                    ForgeSampleCmd::PitchToMidi {
                        project_id,
                        sample_id,
                        pattern,
                        bpm,
                        subdiv,
                        microtiming,
                        json,
                    } => {
                        let opts = imaginarium_core::audio_sample_forge::HumToMidiOptions {
                            bpm: *bpm,
                            quantize_subdivision: *subdiv,
                            preserve_microtiming: *microtiming,
                            ..Default::default()
                        };
                        let res = imaginarium_core::pitch_to_midi_in_project(
                            &cfg, project_id, sample_id, pattern, &opts,
                        )?;
                        if *json {
                            println!("{}", serde_json::to_string_pretty(&res)?);
                        } else {
                            println!(
                                "pitch-to-MIDI '{}' -> pattern '{}' ({} notes: {:?})",
                                sample_id,
                                res.pattern.id,
                                res.pattern.events.len(),
                                res.note_names
                            );
                        }
                    }
                    ForgeSampleCmd::Bounce {
                        project_id,
                        target_sample_id,
                        tracks,
                        start_beat,
                        end_beat,
                        sampler_track,
                        json,
                    } => {
                        let source_tracks: Vec<String> = tracks
                            .as_deref()
                            .map(|s| {
                                s.split(',')
                                    .map(str::trim)
                                    .filter(|x| !x.is_empty())
                                    .map(str::to_string)
                                    .collect()
                            })
                            .unwrap_or_default();
                        let res = imaginarium_core::bounce_tracks_to_sample_in_project(
                            &cfg,
                            project_id,
                            target_sample_id,
                            source_tracks,
                            *start_beat,
                            *end_beat,
                            sampler_track.as_deref(),
                        )?;
                        if *json {
                            println!("{}", serde_json::to_string_pretty(&res)?);
                        } else {
                            println!(
                                "bounced '{}' dur={:.2}s root=MIDI {} sampler_track={:?}",
                                res.sample_id,
                                res.inspect.duration_s,
                                res.inspect.recommended_root_midi,
                                res.sampler_track_id
                            );
                        }
                    }
                },
                ForgeCmd::Synth { cmd: scmd } => match scmd {
                    ForgeSynthCmd::Models { json } => {
                        let models = imaginarium_core::audio_synths::list_synth_models();
                        if *json {
                            println!("{}", serde_json::to_string_pretty(&models)?);
                        } else {
                            for m in models {
                                println!(
                                    "{:<12} {:<28} poly={:<2} presets={:<2} {}",
                                    m.model_id,
                                    m.display_name,
                                    m.max_polyphony,
                                    m.preset_count,
                                    m.description
                                );
                            }
                        }
                    }
                    ForgeSynthCmd::Manifest { model_id } => {
                        let m = imaginarium_core::audio_synths::inspect_synth_manifest(model_id)
                            .ok_or_else(|| anyhow::anyhow!("unknown synth model '{model_id}'"))?;
                        println!("{}", serde_json::to_string_pretty(&m)?);
                    }
                    ForgeSynthCmd::Presets { model_id, json } => {
                        if model_id.eq_ignore_ascii_case("macro24") {
                            let engines = imaginarium_core::audio_synths::MACRO_ENGINE_NAMES;
                            if *json {
                                println!("{}", serde_json::to_string_pretty(&engines)?);
                            } else {
                                for (i, e) in engines.iter().enumerate() {
                                    println!("{i:02}  {e}");
                                }
                            }
                        } else if model_id.eq_ignore_ascii_case("fm_6op") {
                            let presets = imaginarium_core::audio_synths::FM6OP_PRESET_NAMES;
                            if *json {
                                println!("{}", serde_json::to_string_pretty(&presets)?);
                            } else {
                                for (i, p) in presets.iter().enumerate() {
                                    println!("{i:02}  {p}");
                                }
                            }
                        } else if model_id.eq_ignore_ascii_case("hyper_matrix") {
                            let presets = imaginarium_core::audio_synths::HYPER_MATRIX_PRESETS;
                            if *json {
                                println!("{}", serde_json::to_string_pretty(&presets)?);
                            } else {
                                for (i, p) in presets.iter().enumerate() {
                                    println!("{i:02}  {p}");
                                }
                            }
                        } else if model_id.eq_ignore_ascii_case("chimera_splice") {
                            let presets = imaginarium_core::audio_synths::CHIMERA_PRESETS;
                            if *json {
                                println!("{}", serde_json::to_string_pretty(&presets)?);
                            } else {
                                for (i, p) in presets.iter().enumerate() {
                                    println!("{i:02}  {p}");
                                }
                            }
                        } else {
                            let presets = imaginarium_core::audio_synths::list_forge37_presets();
                            if *json {
                                println!("{}", serde_json::to_string_pretty(&presets)?);
                            } else {
                                for p in presets {
                                    println!("{:<22} [{:<5}]  {}", p.id, p.category, p.description);
                                }
                            }
                        }
                    }
                    ForgeSynthCmd::Morph {
                        project_id,
                        track_id,
                        preset_a,
                        preset_b,
                        alpha,
                        json,
                    } => {
                        let morphed = imaginarium_core::morph_forge37_into_track(
                            &cfg, project_id, track_id, preset_a, preset_b, *alpha,
                        )?;
                        if *json {
                            println!("{}", serde_json::to_string_pretty(&morphed)?);
                        } else {
                            println!(
                                "morphed '{preset_a}' -> '{preset_b}' ({:.0}%) onto track '{track_id}' (cutoff={:.0}Hz res={:.2} drive={:.2})",
                                alpha * 100.0,
                                morphed.cutoff_hz,
                                morphed.resonance,
                                morphed.multidrive
                            );
                        }
                    }
                    ForgeSynthCmd::EvalDsp {
                        project_id,
                        track_id,
                        script,
                        audition,
                        json,
                    } => {
                        let library = Library::new(cfg.library_dir());
                        let jobs = JobStore::open(&cfg.db_path())?;
                        let res = imaginarium_core::eval_live_dsp_on_track(
                            &cfg,
                            project_id,
                            track_id,
                            script,
                            Default::default(),
                            *audition,
                            &library,
                            &jobs,
                        )?;
                        if *json {
                            println!("{}", serde_json::to_string_pretty(&res)?);
                        } else {
                            println!(
                                "live_dsp track='{}' ast_nodes={} params={}",
                                res.track_id,
                                res.ast_nodes,
                                res.manifest.controls.len()
                            );
                            if let Some(a) = &res.audition {
                                println!(
                                    "  audition: {:.2}ms · {:.1} LUFS · centroid={:.0}Hz",
                                    a.elapsed_ms,
                                    a.analysis.integrated_lufs,
                                    a.analysis.spectral_centroid_hz
                                );
                            }
                        }
                    }
                },
                ForgeCmd::Clap { cmd: ccmd } => match ccmd {
                    ForgeClapCmd::Scan { dirs, json } => {
                        let report = imaginarium_core::clap_scan_plugins(dirs);
                        if *json {
                            println!("{}", serde_json::to_string_pretty(&report)?);
                        } else {
                            println!(
                                "scanned {} dirs -> {} CLAP plugins ({} errors)",
                                report.searched_dirs.len(),
                                report.plugins.len(),
                                report.errors.len()
                            );
                            for p in &report.plugins {
                                println!("  {:<36} {:<24} {}", p.plugin_id, p.name, p.path);
                            }
                        }
                    }
                    ForgeClapCmd::Inspect {
                        plugin_path,
                        plugin_id,
                    } => {
                        let info =
                            imaginarium_core::clap_inspect_plugin_params(plugin_path, plugin_id)?;
                        println!("{}", serde_json::to_string_pretty(&info)?);
                    }
                },
                ForgeCmd::Evolve {
                    generations,
                    population,
                    top_k,
                    centroid_min,
                    centroid_max,
                    harmonicity_min,
                    attack,
                    stereo_width,
                    shimmer_hz,
                    project_id,
                    mount_track_id,
                    json,
                } => {
                    let attack_sharpness = match attack.trim().to_ascii_lowercase().as_str() {
                        "percussive" => imaginarium_core::audio_synths::AttackProfile::Percussive,
                        "bowed" => imaginarium_core::audio_synths::AttackProfile::Bowed,
                        "pad" => imaginarium_core::audio_synths::AttackProfile::Pad,
                        _ => imaginarium_core::audio_synths::AttackProfile::Plucked,
                    };
                    let req = imaginarium_core::audio_synths::EvolveRequest {
                        generations: *generations,
                        population: *population,
                        return_top_k: *top_k,
                        target_profile: imaginarium_core::audio_synths::EvolveTarget {
                            spectral_centroid_hz: (*centroid_min, *centroid_max),
                            harmonicity_min: *harmonicity_min,
                            attack_sharpness,
                            stereo_width: *stereo_width,
                            shimmer_hz: *shimmer_hz,
                        },
                        ..Default::default()
                    };
                    let library = Library::new(cfg.library_dir());
                    let jobs = JobStore::open(&cfg.db_path())?;
                    let res = imaginarium_core::evolve_instrument_to_library(
                        &cfg,
                        &req,
                        project_id.as_deref(),
                        mount_track_id.as_deref(),
                        &library,
                        &jobs,
                    )?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&res)?);
                    } else {
                        println!(
                            "evolved {} candidates across {} gens ({} evals in {:.1} ms):",
                            res.candidates.len(),
                            res.generations,
                            res.total_evaluated,
                            res.elapsed_ms
                        );
                        for c in &res.candidates {
                            println!(
                                "  #{} {} fit={:.3} centroid={:.0}Hz harm={:.2} width={:.2} wav={}",
                                c.rank,
                                c.name,
                                c.fitness,
                                c.metrics.spectral_centroid_hz,
                                c.metrics.harmonicity,
                                c.metrics.stereo_width,
                                c.audio_library_ref
                            );
                        }
                    }
                }
                ForgeCmd::Chimera {
                    name,
                    transient_from,
                    pitch_from,
                    body_from,
                    overtones_from,
                    mutation_rate,
                    project_id,
                    mount_track_id,
                    json,
                } => {
                    let req = imaginarium_core::ForgeChimeraBreedRequest {
                        name: name.clone(),
                        transient_from: transient_from.clone(),
                        pitch_from: pitch_from.clone(),
                        body_from: body_from.clone(),
                        overtones_from: overtones_from.clone(),
                        mutation_rate: *mutation_rate,
                        seed: 0x4348_494D_0009,
                    };
                    let library = Library::new(cfg.library_dir());
                    let jobs = JobStore::open(&cfg.db_path())?;
                    let res = imaginarium_core::chimera_breed_to_library(
                        &cfg,
                        &req,
                        project_id.as_deref(),
                        mount_track_id.as_deref(),
                        &library,
                        &jobs,
                    )?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&res)?);
                    } else {
                        println!(
                            "chimera '{}' bred in {:.1} ms (attack={:.1}ms, rough={:.2}) wav={} donors={:?}",
                            res.name,
                            res.elapsed_ms,
                            res.attack_ms,
                            res.phase_roughness,
                            res.audio_library_ref,
                            res.donor_labels
                        );
                    }
                }
                ForgeCmd::Compare {
                    seed,
                    reference,
                    project_id,
                    model,
                    audio_weight,
                    notes,
                    no_log,
                    json,
                } => {
                    let req = imaginarium_core::ForgeCompareReferenceRequest {
                        seed_source: seed.clone(),
                        reference_source: reference.clone(),
                        metadata: imaginarium_core::audio_analyze::CalibrationMetadata {
                            seed_project_id: project_id.clone(),
                            seed_label: None,
                            reference_label: None,
                            target_model: model.clone(),
                            audio_weight: *audio_weight,
                            style_prompt: None,
                            notes: notes.clone(),
                        },
                        log_datapoint: !*no_log,
                    };
                    let library = Library::new(cfg.library_dir());
                    let jobs = JobStore::open(&cfg.db_path())?;
                    let rep = imaginarium_core::compare_audio_reference_and_log(
                        &cfg, &req, &library, &jobs,
                    )?;
                    if *json {
                        println!("{}", serde_json::to_string_pretty(&rep)?);
                    } else {
                        println!(
                            "Compare (model={}): LUFS {:+.2} dB | LRA {:+.1} LU | Width {:+.3} | Centroid {:+.0} Hz",
                            rep.metadata.target_model.as_deref().unwrap_or("n/a"),
                            rep.deltas.lufs_delta_db,
                            rep.deltas.lra_delta_lu,
                            rep.deltas.width_delta,
                            rep.deltas.centroid_delta_hz
                        );
                        println!(
                            "  Recommended eq3: low={:+.1} dB, mid={:+.1} dB, high={:+.1} dB | air_exciter={:.2} (room={:.0} dB)",
                            rep.recommended.eq3_low_db,
                            rep.recommended.eq3_mid_db,
                            rep.recommended.eq3_high_db,
                            rep.recommended.air_exciter_amount,
                            rep.recommended.room_air_db
                        );
                        for t in &rep.recommended.takeaways {
                            println!("  • {t}");
                        }
                    }
                }
            }
        }
        _ => unreachable!(),
    }
    Ok(())
}
