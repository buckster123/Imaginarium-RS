//! Thin bridge connecting `audio-core` + `audio-analyze` (Imaginarium Audio Forge)
//! to Imaginarium's `Config`, `Library` (`library:{job_id}` zero-copy export), and `JobStore`.

use std::collections::BTreeMap;
use std::path::PathBuf;

use chrono::Utc;
use serde::{Deserialize, Serialize};

use audio_analyze::{
    analyze_render_buffers, analyze_wav_bytes, audition_track_patch, render_and_analyze_project,
    AuditionRequest, MasterAnalysis, RenderAnalysisReport,
};
use audio_core::{
    render_project_with_buffers, AudioForgeStore, AudioPluginFactory, DuplexEvent,
    LiveTelemetryFrame, RenderOptions,
};

use crate::config::Config;
use crate::error::{Error, Result};
use crate::jobs::JobStore;
use crate::library::{parse_library_ref, resolve_job_asset, Library};

/// Exported stem reference imported directly into the Imaginarium Library.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForgeStemExport {
    pub track_id: String,
    pub job_id: String,
    pub library_ref: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_path: Option<String>,
}

/// Complete library-backed render result returned by CLI, HTTP, and MCP.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForgeRenderLibraryResult {
    pub project_id: String,
    pub sha256: String,
    pub duration_s: f64,
    pub sample_rate: u32,
    pub total_frames: usize,
    pub master_job_id: String,
    pub master_library_ref: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub master_local_path: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub stems: BTreeMap<String, ForgeStemExport>,
    pub telemetry: LiveTelemetryFrame,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spectrogram_library_ref: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spectrogram_local_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub analysis: Option<RenderAnalysisReport>,
}

/// Result of a sub-50ms single-track patch audition (with optional library persistence).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForgeAuditionLibraryResult {
    pub project_id: String,
    pub track_id: String,
    pub elapsed_ms: f64,
    pub duration_sec: f64,
    pub sample_rate: u32,
    pub sha256: String,
    pub analysis: MasterAnalysis,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub probes: BTreeMap<String, Vec<f32>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_library_ref: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_local_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spectrogram_library_ref: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spectrogram_local_path: Option<String>,
}

/// Verify that a project-referenced audio asset (`.sfz`, `.sf2`, `.nam`, `.wav` IR, wavetable, `.syx`)
/// does not traverse via `..` and resolves inside `project_dir`, sibling `audio-forge`/`library` roots,
/// or standard system SoundFont directories (`/usr/share/sounds/sf2`, `/usr/share/soundfonts`).
pub fn validate_confined_audio_asset_path(
    project_dir: &std::path::Path,
    raw_path: &str,
) -> anyhow::Result<PathBuf> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        anyhow::bail!("empty audio asset path");
    }
    let p = PathBuf::from(trimmed);
    if p.components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        anyhow::bail!("audio asset path '{trimmed}' must not contain '..'");
    }
    let candidate = if p.is_absolute() {
        p
    } else {
        project_dir.join(p)
    };
    let canon = std::fs::canonicalize(&candidate).map_err(|e| {
        anyhow::anyhow!(
            "audio asset '{}' does not exist or cannot be resolved: {e}",
            candidate.display()
        )
    })?;

    let mut allowed_roots: Vec<PathBuf> = vec![project_dir.to_path_buf()];
    if let Some(forge_root) = project_dir.parent() {
        allowed_roots.push(forge_root.to_path_buf());
        if let Some(data_home) = forge_root.parent() {
            allowed_roots.push(data_home.join("library"));
            allowed_roots.push(data_home.join("assets"));
        }
    }
    allowed_roots.push(PathBuf::from("/usr/share/sounds/sf2"));
    allowed_roots.push(PathBuf::from("/usr/share/soundfonts"));

    let ok = allowed_roots.iter().any(|r| {
        std::fs::canonicalize(r)
            .map(|cr| canon.starts_with(&cr))
            .unwrap_or(false)
    });
    if !ok {
        anyhow::bail!(
            "refusing to read unconfined audio asset '{}' outside project/library directories",
            canon.display()
        );
    }
    Ok(canon)
}

/// Composite plugin factory combining `audio-synths` (Classic Fleet, Macro-24, Live DSP,
/// SoundFont, `fundsp` FX + sidechains) and `audio-clap` (offline `clack-host` CLAP plugins)
/// without introducing circular crate dependencies.
struct CompositePluginFactory;

impl audio_core::AudioPluginFactory for CompositePluginFactory {
    fn build_synth(
        &self,
        project: &audio_core::AudioProject,
        track: &audio_core::Track,
        project_dir: &std::path::Path,
    ) -> Option<anyhow::Result<Box<dyn audio_core::UniversalSynth>>> {
        if let audio_core::SoundSource::SfzInstrument { sfz_path, params } = &track.source {
            use audio_core::UniversalSynth as _;
            let full = match validate_confined_audio_asset_path(project_dir, sfz_path) {
                Ok(p) => p,
                Err(e) => return Some(Err(e)),
            };
            return Some(
                audio_sample_forge::SfzSamplerSynth::from_sfz_file(&full).map(|mut synth| {
                    for (k, &v) in params {
                        let _ = synth.set_param(k, &audio_core::ControlValue::Float { value: v });
                    }
                    Box::new(synth) as Box<dyn audio_core::UniversalSynth>
                }),
            );
        }
        if let audio_core::SoundSource::SoundFont { sf2_path, .. } = &track.source {
            if let Err(e) = validate_confined_audio_asset_path(project_dir, sf2_path) {
                return Some(Err(e));
            }
        }
        if let audio_core::SoundSource::NativeSynth {
            model_id,
            preset: Some(preset_str),
            params,
        } = &track.source
        {
            if model_id.eq_ignore_ascii_case("sfz_sampler") {
                use audio_core::UniversalSynth as _;
                let full = match validate_confined_audio_asset_path(project_dir, preset_str) {
                    Ok(p) => p,
                    Err(e) => return Some(Err(e)),
                };
                return Some(
                    audio_sample_forge::SfzSamplerSynth::from_sfz_file(&full).map(|mut synth| {
                        for (k, &v) in params {
                            let _ =
                                synth.set_param(k, &audio_core::ControlValue::Float { value: v });
                        }
                        Box::new(synth) as Box<dyn audio_core::UniversalSynth>
                    }),
                );
            }
            if let Some(syx_rel) = preset_str.strip_prefix("syx:") {
                if let Err(e) = validate_confined_audio_asset_path(project_dir, syx_rel) {
                    return Some(Err(e));
                }
            }
            if model_id.eq_ignore_ascii_case("wavetable_pro")
                && (preset_str.contains('/')
                    || preset_str.contains('\\')
                    || preset_str.ends_with(".wav"))
            {
                if let Err(e) = validate_confined_audio_asset_path(project_dir, preset_str) {
                    return Some(Err(e));
                }
            }
        }
        if let audio_core::SoundSource::ClapPlugin {
            plugin_path,
            plugin_id,
            state_b64,
            params,
        } = &track.source
        {
            return Some(audio_clap::build_clap_synth(
                project_dir,
                plugin_path,
                plugin_id,
                state_b64.as_deref(),
                params,
            ));
        }
        audio_synths::BuiltinSynthFactory.build_synth(project, track, project_dir)
    }

    fn build_fx(
        &self,
        slot: &audio_core::FxSlot,
        sample_rate: u32,
    ) -> Option<Box<dyn audio_core::TrackFx>> {
        if let Some(ref asset_p) = slot.asset_path {
            let p = std::path::Path::new(asset_p.trim());
            if p.components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
            {
                tracing::warn!(fx_id = %slot.id, path = %asset_p, "rejecting FX asset_path with parent traversal");
                return None;
            }
        }
        audio_synths::BuiltinSynthFactory.build_fx(slot, sample_rate)
    }
}

/// Open the Audio Forge project store under `{data_home}/audio-forge` and ensure
/// all Phase 4+5 built-in synths (Classic Fleet, `Macro-24`, `LiveDsp`, `SoundFont`),
/// `fundsp` FX + sidechains, and the offline `audio-clap` host are registered with `audio-core`.
pub fn open_forge_store(cfg: &Config) -> Result<AudioForgeStore> {
    audio_core::register_plugin_factory(Box::new(CompositePluginFactory));
    AudioForgeStore::open(cfg.data_home.join("audio-forge"))
        .map_err(|e| Error::other(format!("open audio-forge store: {e}")))
}

/// Scan default OS CLAP directories (`~/.clap`, `/usr/lib/clap`, `/usr/local/lib/clap`, `CLAP_PATH`)
/// or optional custom directories for installed `.clap` plugins.
pub fn clap_scan_plugins(extra_dirs: &[PathBuf]) -> audio_clap::ClapScanReport {
    audio_clap::scan_clap_plugins(extra_dirs)
}

/// Locate the `imaginarium` CLI executable for crash-isolated plugin sandbox probing/inspection.
fn resolve_plugin_worker_exe() -> Option<PathBuf> {
    let cur = std::env::current_exe().ok()?;
    let stem = cur.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    if stem == "imaginarium" {
        return Some(cur);
    }
    let sibling = cur.parent()?.join(if cfg!(windows) {
        "imaginarium.exe"
    } else {
        "imaginarium"
    });
    if sibling.is_file() {
        Some(sibling)
    } else {
        None
    }
}

/// Unified crash-isolated scan across installed `.clap` and `.vst3` plugins.
pub fn plugin_scan_external(
    extra_dirs: &[PathBuf],
    format_filter: Option<audio_clap::PluginFormat>,
) -> audio_clap::ExternalScanReport {
    let worker = resolve_plugin_worker_exe();
    audio_clap::scan_external_plugins(extra_dirs, format_filter, worker.as_deref())
}

/// Unified crash-isolated, paginated & search-filtered parameter inspection for `.clap` or `.vst3`.
pub fn plugin_inspect_external(
    plugin_path: &std::path::Path,
    plugin_id: &str,
    search: Option<&str>,
    offset: usize,
    limit: usize,
) -> Result<audio_clap::ExternalInspectResult> {
    let worker = resolve_plugin_worker_exe();
    audio_clap::inspect_external_plugin(
        plugin_path,
        plugin_id,
        search,
        offset,
        limit,
        worker.as_deref(),
    )
    .map_err(|e| Error::other(format!("inspect external plugin: {e}")))
}

/// Load a `.clap` or `.vst3` plugin onto an Audio Forge project track with optional state & params.
#[allow(clippy::too_many_arguments)]
pub fn plugin_load_track(
    cfg: &Config,
    project_id: &str,
    track_id: &str,
    name: Option<&str>,
    plugin_path: &str,
    plugin_id: &str,
    state_b64: Option<String>,
    params: BTreeMap<String, f64>,
    bus_id: Option<String>,
) -> Result<audio_core::AudioProject> {
    let (canon_plugin, _) =
        audio_clap::validate_confined_plugin_path(std::path::Path::new(plugin_path), &[])
            .map_err(|e| Error::Forbidden(format!("load plugin track: {e}")))?;
    let store = open_forge_store(cfg)?;
    let (project, _) = store
        .apply_commands(
            project_id,
            audio_core::Actor::Agent,
            vec![audio_core::AudioCommand::CreateTrack {
                track_id: track_id.to_string(),
                name: name.unwrap_or(track_id).to_string(),
                source: audio_core::SoundSource::ClapPlugin {
                    plugin_path: canon_plugin.to_string_lossy().into_owned(),
                    plugin_id: plugin_id.to_string(),
                    state_b64,
                    params,
                },
                bus_id,
            }],
        )
        .map_err(|e| Error::other(format!("load plugin track: {e}")))?;
    Ok(project)
}

/// Set one or more parameters (and/or restore `state_b64`) on a mounted `.clap`/`.vst3` plugin track.
pub fn plugin_set_params(
    cfg: &Config,
    project_id: &str,
    track_id: &str,
    params: &BTreeMap<String, f64>,
    state_b64: Option<&str>,
) -> Result<audio_core::AudioProject> {
    let store = open_forge_store(cfg)?;
    let mut cmds: Vec<audio_core::AudioCommand> = params
        .iter()
        .map(|(k, &v)| audio_core::AudioCommand::SetParam {
            target: format!("track.{track_id}.inst.{k}"),
            value: v,
        })
        .collect();
    if let Some(b64) = state_b64 {
        let proj = store
            .load_project(project_id)
            .map_err(|e| Error::other(format!("load project: {e}")))?;
        let tr = proj
            .tracks
            .get(track_id)
            .ok_or_else(|| Error::other(format!("track '{track_id}' not found")))?;
        if let audio_core::SoundSource::ClapPlugin {
            plugin_path,
            plugin_id,
            params: existing_params,
            ..
        } = &tr.source
        {
            let mut merged = existing_params.clone();
            for (k, &v) in params {
                merged.insert(k.clone(), v);
            }
            cmds.clear();
            cmds.push(audio_core::AudioCommand::CreateTrack {
                track_id: track_id.to_string(),
                name: tr.name.clone(),
                source: audio_core::SoundSource::ClapPlugin {
                    plugin_path: plugin_path.clone(),
                    plugin_id: plugin_id.clone(),
                    state_b64: Some(b64.to_string()),
                    params: merged,
                },
                bus_id: tr.bus_id.clone(),
            });
        }
    }
    let (project, _) = store
        .apply_commands(project_id, audio_core::Actor::Agent, cmds)
        .map_err(|e| Error::other(format!("set plugin params: {e}")))?;
    Ok(project)
}

/// Introspect a `.clap` plugin's JSON parameter schema and `InstrumentManifest`.
pub fn clap_inspect_plugin_params(
    plugin_path: &std::path::Path,
    plugin_id: &str,
) -> Result<audio_clap::ClapInspectResult> {
    let (canon, _) = audio_clap::validate_confined_plugin_path(plugin_path, &[])
        .map_err(|e| Error::Forbidden(format!("inspect CLAP plugin: {e}")))?;
    audio_clap::inspect_clap_plugin_params(&canon, plugin_id)
        .map_err(|e| Error::other(format!("inspect CLAP plugin: {e}")))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForgeEvolveCandidateExport {
    pub rank: usize,
    pub name: String,
    pub fitness: f32,
    pub preset_spec: String,
    pub metrics: audio_synths::EvolveMetrics,
    pub audio_library_ref: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_local_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForgeEvolveLibraryResult {
    pub synth: String,
    pub generations: usize,
    pub population: usize,
    pub total_evaluated: usize,
    pub elapsed_ms: f64,
    pub target_profile: audio_synths::EvolveTarget,
    pub candidates: Vec<ForgeEvolveCandidateExport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mounted_track_id: Option<String>,
}

/// Phase 7 Post-Human Evolutionary Sound Discovery (`audio_evolve_instrument`):
/// runs parallel `rayon` breeding over `Hyper-Matrix` 16×16 circuits, imports the top-k
/// mutant WAV auditions into `Library` (`library:{job_id}`), and optionally mounts the #1 winner
/// straight onto a project track!
pub fn evolve_instrument_to_library(
    cfg: &Config,
    req: &audio_synths::EvolveRequest,
    mount_project_id: Option<&str>,
    mount_track_id: Option<&str>,
    library: &Library,
    jobs: &JobStore,
) -> Result<ForgeEvolveLibraryResult> {
    static EVOLVE_LOCK: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();
    let _evolve_guard = EVOLVE_LOCK
        .get_or_init(|| std::sync::Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let evolved = audio_synths::evolve_hyper_matrix(req)
        .map_err(|e| Error::other(format!("hyper_matrix evolve failed: {e}")))?;

    let mut exported = Vec::with_capacity(evolved.candidates.len());
    for cand in &evolved.candidates {
        let filename = format!(
            "hyper_matrix_{}_fit{:.0}.wav",
            cand.name,
            cand.fitness * 100.0
        );
        let note = format!(
            "Hyper-Matrix evolved {} (fitness={:.3}, centroid={:.0}Hz, harm={:.2}, width={:.2})",
            cand.name,
            cand.fitness,
            cand.metrics.spectral_centroid_hz,
            cand.metrics.harmonicity,
            cand.metrics.stereo_width
        );
        let job =
            library.import_bytes(jobs, &cand.audition_wav, &filename, Some(&note), None, None)?;
        let jid = job.job_id.to_string();
        let local_path = resolve_job_asset(&library.root, &jid, 0).map(|p| p.display().to_string());
        exported.push(ForgeEvolveCandidateExport {
            rank: cand.rank,
            name: cand.name.clone(),
            fitness: cand.fitness,
            preset_spec: cand.preset_spec.clone(),
            metrics: cand.metrics.clone(),
            audio_library_ref: format!("library:{jid}"),
            audio_local_path: local_path,
        });
    }

    let mut mounted = None;
    if let (Some(pid), Some(tid), Some(winner)) =
        (mount_project_id, mount_track_id, exported.first())
    {
        let store = open_forge_store(cfg)?;
        store
            .apply_commands(
                pid,
                audio_core::Actor::Agent,
                vec![audio_core::AudioCommand::CreateTrack {
                    track_id: tid.to_string(),
                    name: format!("Hyper-Matrix {}", winner.name),
                    source: audio_core::SoundSource::NativeSynth {
                        model_id: "hyper_matrix".into(),
                        preset: Some(winner.preset_spec.clone()),
                        params: BTreeMap::new(),
                    },
                    bus_id: None,
                }],
            )
            .map_err(|e| Error::other(format!("mount evolved winner onto '{tid}': {e}")))?;
        mounted = Some(tid.to_string());
    }

    Ok(ForgeEvolveLibraryResult {
        synth: evolved.synth,
        generations: evolved.generations,
        population: evolved.population,
        total_evaluated: evolved.total_evaluated,
        elapsed_ms: evolved.elapsed_ms,
        target_profile: evolved.target_profile,
        candidates: exported,
        mounted_track_id: mounted,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForgeChimeraBreedRequest {
    #[serde(default = "default_chimera_name")]
    pub name: String,
    /// Donor source for Gene 1 (Excitation / Residual transient): `"library:{job_id}"`, WAV path, or `"synth:<model_id>[:<preset>]"`.
    pub transient_from: String,
    /// Donor source for Gene 2 (Pitch & Micro-Vibrato Contour).
    pub pitch_from: String,
    /// Donor source for Gene 3 (32-band Cepstral Spectral Envelope / Resonant Body).
    pub body_from: String,
    /// Donor source for Gene 4 (24-partial Harmonic Structure & Phase Roughness).
    pub overtones_from: String,
    #[serde(default)]
    pub mutation_rate: f32,
    #[serde(default = "default_chimera_seed")]
    pub seed: u64,
}

fn default_chimera_name() -> String {
    "chimera_hybrid".into()
}

fn default_chimera_seed() -> u64 {
    0x4348_494D_0009
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForgeChimeraBreedResult {
    pub name: String,
    pub donor_labels: [String; 4],
    pub preset_spec: String,
    pub mutation_rate: f32,
    pub attack_ms: f32,
    pub phase_roughness: f32,
    pub elapsed_ms: f64,
    pub audio_library_ref: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_local_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mounted_track_id: Option<String>,
}

fn resolve_chimera_donor_mono(
    spec: &str,
    cfg: &Config,
    library: &Library,
    seed: u64,
) -> Result<(String, Vec<f32>)> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Err(Error::invalid_mode("empty Chimera donor source"));
    }
    let sr = audio_core::CANONICAL_SAMPLE_RATE;

    // 1. Live synth donor: "synth:<model_id>[:<preset>]"
    if let Some(rest) = trimmed.strip_prefix("synth:") {
        let mut parts = rest.splitn(2, ':');
        let model_id = parts.next().unwrap_or("").trim().to_string();
        let preset = parts
            .next()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let project = audio_core::AudioProject::new("chimera_donor", "chimera_donor", 120.0, seed);
        let track = audio_core::Track {
            id: "donor".into(),
            name: model_id.clone(),
            source: audio_core::SoundSource::NativeSynth {
                model_id: model_id.clone(),
                preset: preset.clone(),
                params: BTreeMap::new(),
            },
            bus_id: None,
            sends: Vec::new(),
            groove: None,
            gain_db: 0.0,
            pan: 0.0,
            mute: false,
            solo: false,
            fx: Vec::new(),
            clips: Vec::new(),
        };
        let mut synth = audio_synths::BuiltinSynthFactory
            .build_synth(&project, &track, &cfg.data_home)
            .ok_or_else(|| Error::invalid_mode(format!("unsupported donor synth '{model_id}'")))?
            .map_err(|e| Error::other(format!("init donor synth '{model_id}': {e}")))?;

        let total = sr as usize; // 1.0s clean analysis window
        let mut l = vec![0.0f32; total];
        let mut r = vec![0.0f32; total];
        synth.note_on(57, 0.88, seed);
        let mut pos = 0usize;
        let off_pos = (sr as f64 * 0.72) as usize;
        let mut released = false;
        while pos < total {
            let end = (pos + 256).min(total);
            if !released && pos >= off_pos {
                synth.note_off(57);
                released = true;
            }
            synth.process_block(sr, &mut l[pos..end], &mut r[pos..end]);
            pos = end;
        }
        let mono: Vec<f32> = l.iter().zip(&r).map(|(a, b)| 0.5 * (a + b)).collect();
        let label = match preset {
            Some(p) => format!("synth:{model_id}:{p}"),
            None => format!("synth:{model_id}"),
        };
        return Ok((label, mono));
    }

    // 2. Library ref: "library:{job_id}"
    let path = if let Some((jid, idx)) = parse_library_ref(trimmed) {
        resolve_job_asset(&library.root, &jid, idx)
            .ok_or_else(|| Error::invalid_mode(format!("library asset not found: {trimmed}")))?
    } else {
        PathBuf::from(trimmed)
    };
    let loaded = audio_core::load_wav_48k(&path)
        .map_err(|e| Error::other(format!("load Chimera donor '{}': {e}", path.display())))?;
    let max_len = (sr as usize * 3).min(loaded.left.len());
    let mono: Vec<f32> = loaded.left[..max_len]
        .iter()
        .zip(&loaded.right[..max_len])
        .map(|(a, b)| 0.5 * (a + b))
        .collect();
    Ok((trimmed.to_string(), mono))
}

/// Phase 9 Post-Human Sub-Acoustic DNA Cross-Breeding (`chimera_breed`):
/// decomposes 4 donor sources (library WAVs, local mic takes, or live native synths) into
/// orthogonal Excitation / Pitch / Cepstral Body / Overtone genes, cross-breeds them into
/// a unified `ChimeraGenome` (`preset: "chimera:<b64>"`), exports a melodic audition WAV to
/// `library:{job_id}`, and optionally mounts the playable `chimera_splice` track onto a project!
pub fn chimera_breed_to_library(
    cfg: &Config,
    req: &ForgeChimeraBreedRequest,
    mount_project_id: Option<&str>,
    mount_track_id: Option<&str>,
    library: &Library,
    jobs: &JobStore,
) -> Result<ForgeChimeraBreedResult> {
    let t0 = std::time::Instant::now();
    let sr = audio_core::CANONICAL_SAMPLE_RATE;

    let (l1, m1) = resolve_chimera_donor_mono(&req.transient_from, cfg, library, req.seed ^ 1)?;
    let (l2, m2) = resolve_chimera_donor_mono(&req.pitch_from, cfg, library, req.seed ^ 2)?;
    let (l3, m3) = resolve_chimera_donor_mono(&req.body_from, cfg, library, req.seed ^ 3)?;
    let (l4, m4) = resolve_chimera_donor_mono(&req.overtones_from, cfg, library, req.seed ^ 4)?;

    let dna1 = audio_synths::analyze_acoustic_dna(l1, &m1, sr);
    let dna2 = audio_synths::analyze_acoustic_dna(l2, &m2, sr);
    let dna3 = audio_synths::analyze_acoustic_dna(l3, &m3, sr);
    let dna4 = audio_synths::analyze_acoustic_dna(l4, &m4, sr);

    let genome = audio_synths::breed_chimera_genome(
        &req.name,
        &dna1,
        &dna2,
        &dna3,
        &dna4,
        req.mutation_rate,
        req.seed,
    );
    let b64 = genome
        .to_base64()
        .map_err(|e| Error::other(format!("encode Chimera genome: {e}")))?;
    let preset_spec = format!("chimera:{b64}");

    let wav_bytes = audio_synths::render_chimera_audition_wav(&genome, sr, req.seed)
        .map_err(|e| Error::other(format!("render Chimera audition WAV: {e}")))?;
    let filename = format!("chimera_{}.wav", genome.name.replace(' ', "_"));
    let note = format!(
        "Chimera-Splice '{}' [ex={}, pitch={}, body={}, ov={}]",
        genome.name,
        genome.donor_labels[0],
        genome.donor_labels[1],
        genome.donor_labels[2],
        genome.donor_labels[3]
    );
    let job = library.import_bytes(jobs, &wav_bytes, &filename, Some(&note), None, None)?;
    let jid = job.job_id.to_string();
    let local_path = resolve_job_asset(&library.root, &jid, 0).map(|p| p.display().to_string());

    let mut mounted = None;
    if let (Some(pid), Some(tid)) = (mount_project_id, mount_track_id) {
        let store = open_forge_store(cfg)?;
        store
            .apply_commands(
                pid,
                audio_core::Actor::Agent,
                vec![audio_core::AudioCommand::CreateTrack {
                    track_id: tid.to_string(),
                    name: format!("Chimera {}", genome.name),
                    source: audio_core::SoundSource::NativeSynth {
                        model_id: "chimera_splice".into(),
                        preset: Some(preset_spec.clone()),
                        params: BTreeMap::new(),
                    },
                    bus_id: None,
                }],
            )
            .map_err(|e| Error::other(format!("mount Chimera onto '{tid}': {e}")))?;
        mounted = Some(tid.to_string());
    }

    Ok(ForgeChimeraBreedResult {
        name: genome.name,
        donor_labels: genome.donor_labels,
        preset_spec,
        mutation_rate: genome.mutation_rate,
        attack_ms: genome.attack_ms,
        phase_roughness: genome.phase_roughness,
        elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
        audio_library_ref: format!("library:{jid}"),
        audio_local_path: local_path,
        mounted_track_id: mounted,
    })
}

/// Result of hot-evaluating a Live Runtime DSP script onto an Audio Forge track.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForgeLiveDspResult {
    pub project_id: String,
    pub track_id: String,
    pub script: String,
    pub ast_nodes: usize,
    pub manifest: audio_core::InstrumentManifest,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audition: Option<ForgeAuditionLibraryResult>,
}

/// Smoothly morph two named `Forge-37` presets (`alpha` in `0.0..=1.0`) and mount
/// the resulting `NativeSynth` patch onto `track_id`.
pub fn morph_forge37_into_track(
    cfg: &Config,
    project_id: &str,
    track_id: &str,
    preset_a: &str,
    preset_b: &str,
    alpha: f64,
) -> Result<audio_synths::Forge37Params> {
    let morphed =
        audio_synths::morph_forge37_presets(preset_a, preset_b, alpha).ok_or_else(|| {
            Error::invalid_mode(format!(
                "unknown Forge-37 preset in morph ('{preset_a}' -> '{preset_b}')"
            ))
        })?;
    let store = open_forge_store(cfg)?;
    store
        .apply_commands(
            project_id,
            audio_core::Actor::Agent,
            vec![audio_core::AudioCommand::CreateTrack {
                track_id: track_id.to_string(),
                name: format!("Forge-37 ({preset_a}->{preset_b} {:.0}%)", alpha * 100.0),
                source: audio_core::SoundSource::NativeSynth {
                    model_id: "forge37".into(),
                    preset: None,
                    params: morphed.to_param_map(),
                },
                bus_id: None,
            }],
        )
        .map_err(|e| Error::other(format!("mount morphed Forge-37 preset: {e}")))?;
    Ok(morphed)
}

/// Validate, compile, and mount a sandboxed Live Runtime DSP algebraic script onto
/// `track_id`, returning its auto-extracted `InstrumentManifest` and optional sub-50ms audition.
#[allow(clippy::too_many_arguments)]
pub fn eval_live_dsp_on_track(
    cfg: &Config,
    project_id: &str,
    track_id: &str,
    script: &str,
    params: BTreeMap<String, f64>,
    run_audition: bool,
    library: &Library,
    jobs: &JobStore,
) -> Result<ForgeLiveDspResult> {
    let compiled = audio_synths::compile_dsp_script(script)
        .map_err(|e| Error::invalid_mode(format!("live DSP script compile error: {e}")))?;
    let ast_nodes = compiled.node_count();
    let mut merged = compiled.params.clone();
    for (k, v) in params {
        merged.insert(k, v);
    }
    let synth = audio_synths::LiveDspSynth::compile(script, &merged, 42)
        .map_err(|e| Error::other(format!("init live DSP synth: {e}")))?;
    let manifest = audio_core::UniversalSynth::manifest(&synth);

    let store = open_forge_store(cfg)?;
    store
        .apply_commands(
            project_id,
            audio_core::Actor::Agent,
            vec![audio_core::AudioCommand::CreateTrack {
                track_id: track_id.to_string(),
                name: format!("Live DSP ({track_id})"),
                source: audio_core::SoundSource::LiveDsp {
                    script: script.trim().to_string(),
                    params: merged,
                },
                bus_id: None,
            }],
        )
        .map_err(|e| Error::other(format!("mount LiveDsp track '{track_id}': {e}")))?;

    let audition = if run_audition {
        Some(audition_track_to_library(
            cfg,
            project_id,
            track_id,
            &AuditionRequest::default(),
            false,
            library,
            jobs,
        )?)
    } else {
        None
    };

    Ok(ForgeLiveDspResult {
        project_id: project_id.to_string(),
        track_id: track_id.to_string(),
        script: script.trim().to_string(),
        ast_nodes,
        manifest,
        audition,
    })
}

/// Render an Audio Forge project deterministically at 48 kHz stereo 24-bit WAV and
/// import the master (and optional per-track stems) straight into the Imaginarium
/// `Library` as native `library:{job_id}` assets.
///
/// Always populates `telemetry.master_bands_7` via `audio-analyze`.
pub fn render_project_to_library(
    cfg: &Config,
    project_id: &str,
    opts: &RenderOptions,
    note: Option<&str>,
    library: &Library,
    jobs: &JobStore,
) -> Result<ForgeRenderLibraryResult> {
    render_project_to_library_with_analysis(
        cfg, project_id, opts, note, false, false, library, jobs,
    )
}

/// Render an Audio Forge project into `library:{job_id}` with optional full MIR
/// `RenderAnalysisReport` (including stem clash diagnostics) and spectrogram PNG export.
#[allow(clippy::too_many_arguments)]
pub fn render_project_to_library_with_analysis(
    cfg: &Config,
    project_id: &str,
    opts: &RenderOptions,
    note: Option<&str>,
    include_analysis: bool,
    include_spectrogram: bool,
    library: &Library,
    jobs: &JobStore,
) -> Result<ForgeRenderLibraryResult> {
    let store = open_forge_store(cfg)?;
    let proj = store
        .load_project(project_id)
        .map_err(|e| Error::other(e.to_string()))?;
    let proj_dir = store
        .project_dir(project_id)
        .map_err(|e| Error::other(e.to_string()))?;

    let want_analysis = include_analysis || include_spectrogram;
    let (mut out, report_opt, spec_png_opt) = if want_analysis {
        let (r_out, rep, png) =
            render_and_analyze_project(&proj, opts, &proj_dir, true, include_spectrogram)
                .map_err(|e| Error::other(format!("audio-forge render+analyze failed: {e}")))?;
        (r_out, Some(rep), png)
    } else {
        // Still populate LiveTelemetryFrame.master_bands_7 cheaply on every render!
        let (mut r_out, buffers) = render_project_with_buffers(&proj, opts, &proj_dir, false)
            .map_err(|e| Error::other(format!("audio-forge render failed: {e}")))?;
        let spec = audio_analyze::analyze_spectrum(
            &buffers.master_l,
            &buffers.master_r,
            buffers.sample_rate,
        );
        r_out.telemetry.master_bands_7 = spec.bands_7_norm;
        (r_out, None, None)
    };

    let slug = sanitize_filename(&proj.name);
    let master_filename = format!(
        "{slug}_beats_{}_{}.wav",
        opts.start_beat as u64, opts.end_beat as u64
    );
    let master_note = note.map(str::to_string).unwrap_or_else(|| {
        format!(
            "Audio Forge render: {} (beats {:.1}..{:.1}, sha256={})",
            proj.name,
            opts.start_beat,
            opts.end_beat,
            &out.sha256[..12]
        )
    });
    let master_job = library.import_bytes(
        jobs,
        &out.master_wav,
        &master_filename,
        Some(&master_note),
        None,
        None,
    )?;
    let master_job_id = master_job.job_id.to_string();
    let master_library_ref = format!("library:{master_job_id}");
    let master_local_path = master_job.assets.first().and_then(|a| a.local_path.clone());

    let mut stems = BTreeMap::new();
    for (tid, wav_bytes) in &out.stems_wav {
        let stem_filename = format!("{slug}_stem_{}.wav", sanitize_filename(tid));
        let stem_note = format!(
            "Audio Forge stem '{tid}': {} (beats {:.1}..{:.1})",
            proj.name, opts.start_beat, opts.end_beat
        );
        let sj = library.import_bytes(
            jobs,
            wav_bytes,
            &stem_filename,
            Some(&stem_note),
            None,
            None,
        )?;
        let sj_id = sj.job_id.to_string();
        stems.insert(
            tid.clone(),
            ForgeStemExport {
                track_id: tid.clone(),
                library_ref: format!("library:{sj_id}"),
                job_id: sj_id,
                local_path: sj.assets.first().and_then(|a| a.local_path.clone()),
            },
        );
    }

    let (spectrogram_library_ref, spectrogram_local_path) = if let Some(png_bytes) = spec_png_opt {
        let spec_filename = format!(
            "{slug}_beats_{}_{}_spec.png",
            opts.start_beat as u64, opts.end_beat as u64
        );
        let spec_note = format!(
            "Audio Forge spectrogram: {} (beats {:.1}..{:.1})",
            proj.name, opts.start_beat, opts.end_beat
        );
        let sj = library.import_bytes(
            jobs,
            &png_bytes,
            &spec_filename,
            Some(&spec_note),
            None,
            None,
        )?;
        let sref = format!("library:{}", sj.job_id);
        let spath = sj.assets.first().and_then(|a| a.local_path.clone());
        (Some(sref), spath)
    } else {
        (None, None)
    };

    let analysis = report_opt.map(|mut rep| {
        rep.render_ref = Some(master_library_ref.clone());
        rep.spectrogram_ref = spectrogram_library_ref.clone();
        rep
    });

    // Keep telemetry consistent if report exists
    if let Some(ref rep) = analysis {
        out.telemetry.master_bands_7 = rep.master.bands_7_norm;
    }

    let _ = store.append_events(
        project_id,
        &[DuplexEvent::RenderCompleted {
            at: Utc::now(),
            start_beat: opts.start_beat,
            end_beat: opts.end_beat,
            sha256: out.sha256.clone(),
            library_job_id: Some(master_job_id.clone()),
        }],
    );

    Ok(ForgeRenderLibraryResult {
        project_id: project_id.to_string(),
        sha256: out.sha256,
        duration_s: out.duration_s,
        sample_rate: out.sample_rate,
        total_frames: out.total_frames,
        master_job_id,
        master_library_ref,
        master_local_path,
        stems,
        telemetry: out.telemetry,
        spectrogram_library_ref,
        spectrogram_local_path,
        analysis,
    })
}

/// Analyze an Audio Forge project range `[start_beat, end_beat)` in memory (master +
/// per-track stems + clash diagnostics) without cluttering the library with WAVs,
/// optionally importing a spectrogram PNG into `library:{job_id}`.
pub fn analyze_project_to_library(
    cfg: &Config,
    project_id: &str,
    start_beat: f64,
    end_beat: f64,
    include_spectrogram: bool,
    library: &Library,
    jobs: &JobStore,
) -> Result<RenderAnalysisReport> {
    let store = open_forge_store(cfg)?;
    let proj = store
        .load_project(project_id)
        .map_err(|e| Error::other(e.to_string()))?;
    let proj_dir = store
        .project_dir(project_id)
        .map_err(|e| Error::other(e.to_string()))?;

    let opts = RenderOptions {
        start_beat,
        end_beat,
        render_stems: false,
    };
    let (_, buffers) = render_project_with_buffers(&proj, &opts, &proj_dir, true)
        .map_err(|e| Error::other(format!("audio-forge analyze render failed: {e}")))?;
    let (mut report, spec_png) =
        analyze_render_buffers(&proj, &opts, &buffers, include_spectrogram)
            .map_err(|e| Error::other(format!("audio-forge MIR analysis failed: {e}")))?;

    if let Some(png_bytes) = spec_png {
        let slug = sanitize_filename(&proj.name);
        let spec_filename = format!(
            "{slug}_analyze_{}_{}_spec.png",
            start_beat as u64, end_beat as u64
        );
        let spec_note = format!(
            "Audio Forge analysis spectrogram: {} (beats {:.1}..{:.1})",
            proj.name, start_beat, end_beat
        );
        let sj = library.import_bytes(
            jobs,
            &png_bytes,
            &spec_filename,
            Some(&spec_note),
            None,
            None,
        )?;
        report.spectrogram_ref = Some(format!("library:{}", sj.job_id));
    }

    Ok(report)
}

/// Analyze any standalone `library:{job_id}` or local audio file (WAV directly, or
/// MP3/FLAC/OGG/M4A via local `ffmpeg` decode to 48 kHz PCM WAV).
pub fn analyze_audio_source_to_library(
    cfg: &Config,
    source: &str,
    include_spectrogram: bool,
    library: &Library,
    jobs: &JobStore,
) -> Result<RenderAnalysisReport> {
    let resolved_path: PathBuf = if let Some((job_id, idx)) = parse_library_ref(source) {
        resolve_job_asset(&cfg.library_dir(), &job_id, idx).ok_or_else(|| {
            Error::invalid_mode(format!("library audio asset not found: {source}"))
        })?
    } else {
        let p = PathBuf::from(source);
        if !p.exists() {
            return Err(Error::invalid_mode(format!(
                "audio file not found: {}",
                p.display()
            )));
        }
        p
    };

    let raw = std::fs::read(&resolved_path)
        .map_err(|e| Error::other(format!("read audio file {}: {e}", resolved_path.display())))?;
    let wav_bytes = if raw.len() >= 12 && &raw[0..4] == b"RIFF" && &raw[8..12] == b"WAVE" {
        raw
    } else {
        decode_via_ffmpeg_wav(&resolved_path)?
    };

    let (mut report, spec_png) = analyze_wav_bytes(&wav_bytes, include_spectrogram)
        .map_err(|e| Error::other(format!("analyze audio failed: {e}")))?;
    report.render_ref = Some(source.to_string());

    if let Some(png_bytes) = spec_png {
        let stem = resolved_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("audio");
        let spec_filename = format!("{}_spec.png", sanitize_filename(stem));
        let sj = library.import_bytes(
            jobs,
            &png_bytes,
            &spec_filename,
            Some(&format!("Audio Forge spectrogram for {source}")),
            None,
            None,
        )?;
        report.spectrogram_ref = Some(format!("library:{}", sj.job_id));
    }

    Ok(report)
}

/// Run a sub-50ms single-track patch audition with optional temporary parameter overrides.
/// When `save_to_library` is true, imports the audition WAV (and optional spectrogram PNG)
/// into `library:{job_id}` so it can be sent straight to the Screening Room or ref-audio.
pub fn audition_track_to_library(
    cfg: &Config,
    project_id: &str,
    track_id: &str,
    req: &AuditionRequest,
    save_to_library: bool,
    library: &Library,
    jobs: &JobStore,
) -> Result<ForgeAuditionLibraryResult> {
    let store = open_forge_store(cfg)?;
    let proj = store
        .load_project(project_id)
        .map_err(|e| Error::other(e.to_string()))?;
    let proj_dir = store
        .project_dir(project_id)
        .map_err(|e| Error::other(e.to_string()))?;

    let mut effective_req = req.clone();
    if save_to_library {
        effective_req.include_wav = true;
    }

    let out = audition_track_patch(&proj, track_id, &effective_req, &proj_dir)
        .map_err(|e| Error::other(format!("audio-forge audition failed: {e}")))?;

    let slug = sanitize_filename(&proj.name);
    let tslug = sanitize_filename(track_id);

    let (audio_library_ref, audio_local_path) = if save_to_library {
        if let Some(ref wav) = out.wav_bytes {
            let fname = format!("{slug}_audition_{tslug}.wav");
            let note = format!(
                "Audio Forge audition: {} / track '{track_id}' (sha256={})",
                proj.name,
                &out.sha256[..12]
            );
            let aj = library.import_bytes(jobs, wav, &fname, Some(&note), None, None)?;
            (
                Some(format!("library:{}", aj.job_id)),
                aj.assets.first().and_then(|a| a.local_path.clone()),
            )
        } else {
            (None, None)
        }
    } else {
        (None, None)
    };

    let (spectrogram_library_ref, spectrogram_local_path) =
        if let Some(ref png) = out.spectrogram_png {
            let fname = format!("{slug}_audition_{tslug}_spec.png");
            let note = format!(
                "Audio Forge audition spectrogram: {} / track '{track_id}'",
                proj.name
            );
            let sj = library.import_bytes(jobs, png, &fname, Some(&note), None, None)?;
            (
                Some(format!("library:{}", sj.job_id)),
                sj.assets.first().and_then(|a| a.local_path.clone()),
            )
        } else {
            (None, None)
        };

    Ok(ForgeAuditionLibraryResult {
        project_id: out.project_id,
        track_id: out.track_id,
        elapsed_ms: out.elapsed_ms,
        duration_sec: out.duration_sec,
        sample_rate: out.sample_rate,
        sha256: out.sha256,
        analysis: out.analysis,
        probes: out.probes,
        audio_library_ref,
        audio_local_path,
        spectrogram_library_ref,
        spectrogram_local_path,
    })
}

fn decode_via_ffmpeg_wav(path: &std::path::Path) -> Result<Vec<u8>> {
    let mut args = vec![
        std::ffi::OsString::from("-nostdin"),
        std::ffi::OsString::from("-v"),
        std::ffi::OsString::from("error"),
        std::ffi::OsString::from("-i"),
        path.as_os_str().to_os_string(),
    ];
    args.extend(
        ["-ar", "48000", "-ac", "2", "-f", "wav", "pipe:1"]
            .into_iter()
            .map(std::ffi::OsString::from),
    );
    let output = crate::subprocess::run_ffmpeg_bounded(
        args,
        std::time::Duration::from_secs(120),
        crate::subprocess::PCM_MAX_STDOUT_BYTES,
    )?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(Error::other(format!(
            "ffmpeg decode failed for {}: {}",
            path.display(),
            stderr.trim()
        )));
    }
    Ok(output.stdout)
}

/// Parse an `AuditionPhrase` from either a shorthand string (`"bass_riff_c2"`,
/// `"chord_c3_maj"`, `"arp16th"`, `"single_note"`, `"drum_hit"`) or a full tagged JSON object.
pub fn parse_audition_phrase_value(
    val: &serde_json::Value,
) -> Result<audio_analyze::AuditionPhrase> {
    if val.is_null() {
        return Ok(audio_analyze::AuditionPhrase::BassRiffC2);
    }
    if let Some(s) = val.as_str() {
        return parse_audition_phrase_str(s);
    }
    serde_json::from_value(val.clone())
        .map_err(|e| Error::invalid_mode(format!("invalid audition phrase: {e}")))
}

/// Parse a shorthand phrase string for CLI / MCP / HTTP convenience.
pub fn parse_audition_phrase_str(s: &str) -> Result<audio_analyze::AuditionPhrase> {
    match s.trim().to_ascii_lowercase().as_str() {
        "" | "bass" | "bass_riff" | "bass_riff_c2" => Ok(audio_analyze::AuditionPhrase::BassRiffC2),
        "chord" | "chord_c3" | "chord_c3_maj" => Ok(audio_analyze::AuditionPhrase::ChordC3Maj),
        "arp" | "arp16" | "arp16th" | "arp_16th" => Ok(audio_analyze::AuditionPhrase::Arp16th),
        "note" | "single" | "single_note" => Ok(audio_analyze::AuditionPhrase::SingleNote {
            note: 48,
            duration_s: 0.8,
        }),
        "drum" | "hit" | "kick" | "drum_hit" => {
            Ok(audio_analyze::AuditionPhrase::DrumHit { note: 36 })
        }
        other => {
            if other.starts_with('{') {
                serde_json::from_str(other)
                    .map_err(|e| Error::invalid_mode(format!("invalid audition phrase JSON: {e}")))
            } else {
                Err(Error::invalid_mode(format!(
                    "unknown audition phrase '{s}' (use bass_riff_c2, chord_c3_maj, arp16th, single_note, drum_hit, or JSON)"
                )))
            }
        }
    }
}

fn sanitize_filename(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('_');
    if trimmed.is_empty() {
        "forge".to_string()
    } else {
        trimmed.chars().take(48).collect()
    }
}

/// Request to run a Mk1.2 Seed-vs-Reference Acoustic X-Ray & persist calibration metadata.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForgeCompareReferenceRequest {
    /// Audio Forge seed source (`library:{job_id}` or local WAV/MP3/FLAC path).
    pub seed_source: String,
    /// Reference / AI-cover source (`library:{job_id}` or local WAV/MP3/FLAC path).
    pub reference_source: String,
    #[serde(default)]
    pub metadata: audio_analyze::CalibrationMetadata,
    /// Persist this comparison datapoint into `{data_home}/audio-forge/calibration_log.jsonl` (default true).
    #[serde(default = "default_true_cmp")]
    pub log_datapoint: bool,
}

fn default_true_cmp() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForgeCalibrationHistory {
    pub log_path: String,
    pub total_entries: usize,
    pub by_model_count: BTreeMap<String, usize>,
    pub recent: Vec<audio_analyze::ReferenceComparisonReport>,
}

/// Mk1.2 Quantitative Seed-vs-Reference Acoustic X-Ray & Calibration Loop:
/// analyzes both `seed_source` and `reference_source` (WAV, MP3, FLAC, or `library:{job_id}`),
/// computes exact 7-band + LRA + stereo width + flatness transfer deltas, generates concrete
/// `eq3` / `air_exciter` mastering recommendations, and appends the datapoint with model
/// provenance metadata into `{data_home}/audio-forge/calibration_log.jsonl`.
pub fn compare_audio_reference_and_log(
    cfg: &Config,
    req: &ForgeCompareReferenceRequest,
    library: &Library,
    jobs: &JobStore,
) -> Result<audio_analyze::ReferenceComparisonReport> {
    let seed_rep = analyze_audio_source_to_library(cfg, &req.seed_source, false, library, jobs)?;
    let ref_rep =
        analyze_audio_source_to_library(cfg, &req.reference_source, false, library, jobs)?;

    let mut meta = req.metadata.clone();
    if meta.seed_label.is_none() {
        meta.seed_label = Some(req.seed_source.clone());
    }
    if meta.reference_label.is_none() {
        meta.reference_label = Some(req.reference_source.clone());
    }

    let report = audio_analyze::compare_master_analyses(seed_rep.master, ref_rep.master, meta);

    if req.log_datapoint {
        let dir = cfg.data_home.join("audio-forge");
        let _ = std::fs::create_dir_all(&dir);
        let log_path = dir.join("calibration_log.jsonl");
        if let Ok(line) = serde_json::to_string(&report) {
            use std::io::Write as _;
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&log_path)
            {
                let _ = writeln!(f, "{line}");
            }
        }
    }

    Ok(report)
}

/// Read recent Mk1.2 Seed-vs-Reference calibration datapoints from `{data_home}/audio-forge/calibration_log.jsonl`.
pub fn read_calibration_history(cfg: &Config, limit: usize) -> Result<ForgeCalibrationHistory> {
    let log_path = cfg
        .data_home
        .join("audio-forge")
        .join("calibration_log.jsonl");
    let mut all: Vec<audio_analyze::ReferenceComparisonReport> = Vec::new();
    let mut by_model_count: BTreeMap<String, usize> = BTreeMap::new();
    if let Ok(raw) = std::fs::read_to_string(&log_path) {
        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(item) =
                serde_json::from_str::<audio_analyze::ReferenceComparisonReport>(trimmed)
            {
                let mkey = item
                    .metadata
                    .target_model
                    .clone()
                    .unwrap_or_else(|| "unknown".into());
                *by_model_count.entry(mkey).or_insert(0) += 1;
                all.push(item);
            }
        }
    }
    let total_entries = all.len();
    let keep = limit.clamp(1, 100);
    let recent = if all.len() > keep {
        all.split_off(all.len() - keep)
    } else {
        all
    };
    Ok(ForgeCalibrationHistory {
        log_path: log_path.display().to_string(),
        total_entries,
        by_model_count,
        recent,
    })
}
