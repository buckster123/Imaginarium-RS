//! Optional headless Blender 3D / procedural render engine (`local-blender`).
//!
//! Auto-detected from `PATH` (or `config.blender.binary`), disabled cleanly when
//! Blender is absent or `config.blender.enabled = false`. Exposes four curated,
//! declarative JSON-driven templates (`parallax_3d`, `motion_guide`,
//! `audio_reactive`, `emblem_3d`) with zero arbitrary Python execution over the
//! network, encoding H.264 `yuv420p` streams directly into `library:{job_id}` so
//! renders chain seamlessly into `video_edit`, `keyframes`, and `craft_video`.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use tracing::{info, warn};

use crate::config::Config;
use crate::error::{Error, Result};
use crate::jobs::JobStore;
use crate::library::{is_safe_asset_id, parse_library_ref, resolve_job_asset, Library};
use crate::types::{Asset, AssetId, AssetKind, JobId, JobMode, JobResult, JobStatus};

const TEMPLATE_COMMON: &str = include_str!("blender_templates/common.py");
const TEMPLATE_PARALLAX_3D: &str = include_str!("blender_templates/parallax_3d.py");
const TEMPLATE_MOTION_GUIDE: &str = include_str!("blender_templates/motion_guide.py");
const TEMPLATE_AUDIO_REACTIVE: &str = include_str!("blender_templates/audio_reactive.py");
const TEMPLATE_EMBLEM_3D: &str = include_str!("blender_templates/emblem_3d.py");

const MAX_PARALLAX_LAYERS: u32 = 16;

/// Process-wide mutex serializing headless `blender --background` renders (`D10`, `H-11`).
/// Acquired *before* starting the per-render timeout timer so queued requests never burn
/// their render timeout budget waiting on a sibling Blender job.
static BLENDER_LOCK: Mutex<()> = Mutex::new(());

struct BlenderWorkDirGuard(PathBuf);

impl Drop for BlenderWorkDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlenderPreset {
    Parallax3d,
    MotionGuide,
    AudioReactive,
    Emblem3d,
}

impl BlenderPreset {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Parallax3d => "parallax_3d",
            Self::MotionGuide => "motion_guide",
            Self::AudioReactive => "audio_reactive",
            Self::Emblem3d => "emblem_3d",
        }
    }

    pub fn parse(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "parallax_3d" | "parallax3d" | "parallax" => Ok(Self::Parallax3d),
            "motion_guide" | "motionguide" | "guide" => Ok(Self::MotionGuide),
            "audio_reactive" | "audioreactive" | "audio" => Ok(Self::AudioReactive),
            "emblem_3d" | "emblem3d" | "emblem" => Ok(Self::Emblem3d),
            other => Err(Error::other(format!(
                "unknown blender preset '{other}'; expected parallax_3d | motion_guide | audio_reactive | emblem_3d"
            ))),
        }
    }

    fn script_source(self) -> (&'static str, &'static str) {
        match self {
            Self::Parallax3d => ("parallax_3d.py", TEMPLATE_PARALLAX_3D),
            Self::MotionGuide => ("motion_guide.py", TEMPLATE_MOTION_GUIDE),
            Self::AudioReactive => ("audio_reactive.py", TEMPLATE_AUDIO_REACTIVE),
            Self::Emblem3d => ("emblem_3d.py", TEMPLATE_EMBLEM_3D),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlenderPresetInfo {
    pub id: String,
    pub label: String,
    pub description: String,
    pub requires_source: bool,
    pub requires_audio: bool,
    pub scenes: Vec<String>,
    pub camera_moves: Vec<String>,
    pub styles: Vec<String>,
    pub materials: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choreo_motions: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlenderStatus {
    pub available: bool,
    pub enabled: bool,
    pub ready: bool,
    pub binary: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub default_engine: String,
    pub presets: Vec<BlenderPresetInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlenderRenderRequest {
    /// Preset: `parallax_3d` | `motion_guide` | `audio_reactive` | `emblem_3d`.
    pub preset: BlenderPreset,
    /// Library job ref (`library:{id}` or `{id}`) for `parallax_3d` (NB3 decompose)
    /// or `emblem_3d` (transparent RGBA PNG or SVG).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_job_id: Option<String>,
    /// Library audio job ref for `audio_reactive`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_job_id: Option<String>,
    /// Scene template name for `motion_guide` or `audio_reactive`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scene: Option<String>,
    /// Camera move (`push_in`, `pull_back`, `arc_left`, `arc_right`, `crane_up`, `drift`, `reveal_orbit`, `slow_push`, `tilt_rise`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera_move: Option<String>,
    /// Visual style for `motion_guide`: `shaded` | `clay` | `wireframe` | `silhouette`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    /// Material preset for `emblem_3d`: `brushed_copper` | `obsidian_glass` | `chrome` | `matte_gold`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
    /// Color palette (`obsidian_copper` | `nordic_slate` | `monochrome` | `emerald_abyss` | `solar_ember`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub palette: Option<String>,
    /// Optional hex `#RRGGBB` background override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bg_color: Option<String>,
    /// Optional hex `#RRGGBB` accent override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent_color: Option<String>,
    /// Render engine override: `eevee` | `workbench` | `cycles`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engine: Option<String>,
    /// Particles for `parallax_3d`: `none` | `embers` | `dust` | `snow`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub particles: Option<String>,
    /// Aspect ratio shorthand (`21:9`, `16:9`, `9:16`, `1:1`, `4:3`, `5:2`) when `width`/`height` are omitted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<String>,
    /// Output width (0 = derive from `aspect_ratio`, default 1456 for 21:9 / 1280 for 16:9).
    #[serde(default)]
    pub width: u32,
    /// Output height (0 = derive from `aspect_ratio`).
    #[serde(default)]
    pub height: u32,
    /// Output frame rate (default 24, range 12..=60).
    #[serde(default = "default_fps")]
    pub fps: u32,
    /// Clip duration in seconds (default 6.0, capped by `config.blender.max_duration_s`).
    #[serde(default = "default_dur_s")]
    pub dur_s: f64,
    /// Start offset in seconds when sampling `audio_job_id` for `audio_reactive`.
    #[serde(default)]
    pub in_s: f64,
    /// Motion/audio intensity multiplier (0.1..=3.0, default 1.0).
    #[serde(default = "default_one")]
    pub intensity: f64,
    /// Speed multiplier for `motion_guide` (0.2..=3.0, default 1.0).
    #[serde(default = "default_one")]
    pub speed: f64,
    /// Depth spread in meters for `parallax_3d` (1.0..=14.0, default 7.5).
    #[serde(default = "default_depth_spread")]
    pub depth_spread_m: f64,
    /// Optional shallow depth-of-field f-stop for `parallax_3d` (0 = disabled).
    #[serde(default)]
    pub dof_fstop: f64,
    /// Extrusion depth for `emblem_3d` (default 0.14).
    #[serde(default = "default_extrude")]
    pub extrude_depth: f64,
    /// Optional deterministic seed (default 42).
    #[serde(default = "default_seed")]
    pub seed: u32,
    /// Render samples (0 = preset default 16–24, max 128).
    #[serde(default)]
    pub samples: u32,
    /// Optional extra passes to export alongside beauty (`["depth", "normal"]`).
    /// Stored as indexed multi-asset files (`#0` beauty, `#1` depth, `#2` normal).
    #[serde(default)]
    pub export_passes: Vec<String>,
    /// Spawn a grounded 1.75m articulated clay/shaded humanoid mannequin at world origin (`z=0`)
    /// in `motion_guide` for MiniMax H3 `Ref2VA` full-body dance, singing, and orbital guides.
    #[serde(default)]
    pub subject_proxy: bool,
    /// Optional beat-synced procedural choreography for `motion_guide` (implies `subject_proxy: true`):
    /// `stage_sway_sing` | `groove_step` | `spin_360` | `walk_forward` | `walk_away_ots` | `dj_deck_groove` |
    /// `club_shuffle` | `liquid_arms` | `drop_headnod_deck` | `vinyl_cue_lean` | `crowd_hands_up` |
    /// `slow_trance_sway` | `shoulder_groove_turn`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choreo_motion: Option<String>,
    /// Optional directional key-light azimuth in degrees for `motion_guide`
    /// (`-45.0` = camera-left, `45.0` = camera-right, `0.0` = frontal).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_light_azimuth_deg: Option<f32>,
    /// Optional camera focal length in mm for `motion_guide` (default `35.0`, clamped `14.0..=135.0`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lens_mm: Option<f32>,
    /// When `subject_proxy` is enabled on `motion_guide`, frame the full 1.75m mannequin inside
    /// the middle ~78% vertical band of a `16:9` render so center-cropping to `21:9` (`1456x624`)
    /// never clips head or boots.
    #[serde(default)]
    pub safe_zone_21_9: bool,
    /// Optional note / prompt label stored on the resulting library job.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

fn default_fps() -> u32 {
    24
}
fn default_dur_s() -> f64 {
    6.0
}
fn default_one() -> f64 {
    1.0
}
fn default_depth_spread() -> f64 {
    7.5
}
fn default_extrude() -> f64 {
    0.14
}
fn default_seed() -> u32 {
    42
}

pub fn presets_catalog() -> Vec<BlenderPresetInfo> {
    vec![
        BlenderPresetInfo {
            id: "parallax_3d".into(),
            label: "3D Layer Parallax".into(),
            description: "Projects NB3 decomposed RGBA layers onto real 3D Z-planes with a 35mm camera move, optional depth-of-field, and floating 3D embers/mist ($0 API cost).".into(),
            requires_source: true,
            requires_audio: false,
            scenes: vec![],
            camera_moves: vec!["push_in".into(), "pull_back".into(), "arc_left".into(), "arc_right".into(), "crane_up".into(), "drift".into()],
            styles: vec![],
            materials: vec![],
            choreo_motions: vec![],
        },
        BlenderPresetInfo {
            id: "motion_guide".into(),
            label: "3D Motion & Choreography Guide (for V2V / H3 Ref2VA)".into(),
            description: "Renders deterministic full-viewport 3D camera choreography with optional articulated 1.75m humanoid subject_proxy, beat-synced choreo_motion (driven by audio_job_id), 21:9 safe-zone framing, and depth/normal passes.".into(),
            requires_source: false,
            requires_audio: false,
            scenes: vec![
                "vortex_corridor".into(),
                "cathedral_orbit".into(),
                "monolith_rise".into(),
                "orbital_spheres".into(),
                "falling_shards".into(),
                "wave_horizon".into(),
            ],
            camera_moves: vec![],
            styles: vec!["shaded".into(), "clay".into(), "wireframe".into(), "silhouette".into()],
            materials: vec![],
            choreo_motions: CHOREO_MOTIONS.iter().map(|s| (*s).into()).collect(),
        },
        BlenderPresetInfo {
            id: "audio_reactive".into(),
            label: "Audio-Reactive 3D".into(),
            description: "Drives procedural 3D Chladni grids, copper filaments, orbital rings, and monoliths directly from an analyzed library audio track's beat & energy curves ($0 API cost).".into(),
            requires_source: false,
            requires_audio: true,
            scenes: vec![
                "chladni_grid".into(),
                "copper_filaments".into(),
                "orbital_rings".into(),
                "obsidian_monolith".into(),
                "star_tunnel".into(),
            ],
            camera_moves: vec![],
            styles: vec![],
            materials: vec![],
            choreo_motions: vec![],
        },
        BlenderPresetInfo {
            id: "emblem_3d".into(),
            label: "3D Metallic Emblem".into(),
            description: "Turns a transparent RGBA PNG or layered SVG from the library into a studio-lit 3D metallic emblem reveal with sweeping tungsten rim lights.".into(),
            requires_source: true,
            requires_audio: false,
            scenes: vec![],
            camera_moves: vec!["reveal_orbit".into(), "slow_push".into(), "tilt_rise".into()],
            styles: vec![],
            materials: vec!["brushed_copper".into(), "obsidian_glass".into(), "chrome".into(), "matte_gold".into()],
            choreo_motions: vec![],
        },
    ]
}

/// Probe `blender --version` without failing if Blender is absent.
pub fn probe_version(binary: &str) -> Option<String> {
    let out = crate::subprocess::run_command_bounded(
        binary,
        ["--version"],
        Duration::from_secs(10),
        64 * 1024,
        64 * 1024,
    )
    .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let first = text.lines().next()?.trim();
    if first.is_empty() {
        return None;
    }
    Some(first.strip_prefix("Blender ").unwrap_or(first).to_string())
}

pub fn probe_status(cfg: &Config) -> BlenderStatus {
    let enabled = cfg.resolve_blender_enabled();
    let binary = cfg.resolve_blender_binary();
    let version = probe_version(&binary);
    let available = version.is_some();
    BlenderStatus {
        available,
        enabled,
        ready: available && enabled,
        binary,
        version,
        default_engine: cfg.resolve_blender_engine(),
        presets: presets_catalog(),
    }
}

/// Resolve output `(width, height)` from explicit dims or `aspect_ratio`, clamped to `max_edge`
/// and floored to even numbers (required for H.264 `yuv420p`).
pub fn resolve_dimensions(
    width: u32,
    height: u32,
    aspect_ratio: Option<&str>,
    max_edge: u32,
) -> (u32, u32) {
    let cap = max_edge.clamp(256, 4096);
    let (mut w, mut h) = if width > 0 && height > 0 {
        (width, height)
    } else {
        match aspect_ratio
            .unwrap_or("21:9")
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "16:9" => (1280, 720),
            "9:16" => (720, 1280),
            "1:1" => (1024, 1024),
            "4:3" => (1024, 768),
            "3:4" => (768, 1024),
            "3:2" => (1200, 800),
            "2:3" => (800, 1200),
            "5:2" => (1600, 640),
            _ => (1456, 624), // 21:9 anamorphic default (matches Grok Video 1.5 720p 21:9!)
        }
    };
    let longest = w.max(h);
    if longest > cap {
        let scale = cap as f64 / longest as f64;
        w = (w as f64 * scale).round() as u32;
        h = (h as f64 * scale).round() as u32;
    }
    w = (w.max(64) / 2) * 2;
    h = (h.max(64) / 2) * 2;
    (w, h)
}

fn clean_lib_ref(raw: &str) -> Result<(String, u32)> {
    let trimmed = raw.trim();
    if let Some((id, idx)) = parse_library_ref(trimmed) {
        return Ok((id, idx));
    }
    let bare = trimmed.strip_prefix("library:").unwrap_or(trimmed);
    if let Some((id, idx_str)) = bare.split_once('#') {
        if !is_safe_asset_id(id) {
            return Err(Error::forbidden(format!("invalid library job_id: {raw}")));
        }
        let idx = idx_str
            .parse::<u32>()
            .map_err(|_| Error::other(format!("invalid asset index in {raw}")))?;
        return Ok((id.to_string(), idx));
    }
    if !is_safe_asset_id(bare) {
        return Err(Error::forbidden(format!("invalid library job_id: {raw}")));
    }
    Ok((bare.to_string(), 0))
}

pub const CHOREO_MOTIONS: &[&str] = &[
    "stage_sway_sing",
    "groove_step",
    "spin_360",
    "walk_forward",
    "walk_away_ots",
    "dj_deck_groove",
    "club_shuffle",
    "liquid_arms",
    "drop_headnod_deck",
    "vinyl_cue_lean",
    "crowd_hands_up",
    "slow_trance_sway",
    "shoulder_groove_turn",
];

/// Validate optional `choreo_motion` preset name for `motion_guide`.
pub fn validate_choreo_motion(raw: Option<&str>) -> Result<Option<String>> {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let norm = s.to_ascii_lowercase();
    if CHOREO_MOTIONS.contains(&norm.as_str()) {
        Ok(Some(norm))
    } else {
        Err(Error::other(format!(
            "unknown choreo_motion '{s}'; allowed: {}",
            CHOREO_MOTIONS.join(", ")
        )))
    }
}

fn validate_passes(passes: &[String]) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for p in passes {
        let low = p.trim().to_ascii_lowercase();
        if low.is_empty() || low == "beauty" {
            continue;
        }
        if !matches!(low.as_str(), "depth" | "normal") {
            return Err(Error::other(format!(
                "unsupported blender pass '{p}'; allowed: beauty, depth, normal"
            )));
        }
        if !out.contains(&low) {
            out.push(low);
        }
    }
    Ok(out)
}

/// Render a declarative Blender 3D preset directly into the local library + job store.
pub fn render_to_library(
    cfg: &Config,
    library: &Library,
    jobs: &JobStore,
    req: &BlenderRenderRequest,
    as_job: Option<JobId>,
) -> Result<JobResult> {
    if !cfg.resolve_blender_enabled() {
        return Err(Error::other(
            "Blender engine is disabled in config (set blender.enabled = true or IMAGINARIUM_BLENDER_ENABLED=1)",
        ));
    }
    let binary = cfg.resolve_blender_binary();
    let version = probe_version(&binary).ok_or_else(|| {
        Error::other(format!(
            "Blender binary '{binary}' not found on PATH; install Blender 4.2+ / 5.2 LTS or configure blender.binary"
        ))
    })?;
    if !crate::craft_video::ffmpeg_available() {
        return Err(Error::other(
            "ffmpeg is required to encode Blender render output into H.264 MP4",
        ));
    }

    if !req.dur_s.is_finite() || req.dur_s < 0.25 || req.dur_s > cfg.blender.max_duration_s {
        return Err(Error::other(format!(
            "dur_s must be in 0.25..={:.1} (got {:.2})",
            cfg.blender.max_duration_s, req.dur_s
        )));
    }
    let fps = req.fps.clamp(12, 60);
    let (width, height) = resolve_dimensions(
        req.width,
        req.height,
        req.aspect_ratio.as_deref(),
        cfg.blender.max_resolution,
    );
    let extra_passes = validate_passes(&req.export_passes)?;
    let choreo_motion = validate_choreo_motion(req.choreo_motion.as_deref())?;
    let subject_proxy = req.subject_proxy || choreo_motion.is_some();
    if let Some(az) = req.key_light_azimuth_deg {
        if !az.is_finite() {
            return Err(Error::other("key_light_azimuth_deg must be finite"));
        }
    }
    let lens_mm = match req.lens_mm {
        Some(mm) if !mm.is_finite() => {
            return Err(Error::other("lens_mm must be finite"));
        }
        Some(mm) => Some(mm.clamp(14.0, 135.0)),
        None => None,
    };

    let library_root = &library.root;
    let mut layer_paths: Vec<String> = Vec::new();
    let mut source_path: Option<String> = None;
    let mut source_job_id_clean: Option<String> = None;
    let mut energy_per_sec: Vec<f64> = Vec::new();
    let mut downbeats_s: Vec<f64> = Vec::new();
    let mut bpm: f64 = 110.0;

    match req.preset {
        BlenderPreset::Parallax3d => {
            let raw = req.source_job_id.as_deref().ok_or_else(|| {
                Error::other("parallax_3d requires source_job_id (e.g. an NB3 decompose job)")
            })?;
            let (jid, start_idx) = clean_lib_ref(raw)?;
            source_job_id_clean = Some(jid.clone());
            // Collect all layers #0..#N (or single explicit asset if user specified #idx > 0)
            if raw.contains('#') {
                let p = resolve_job_asset(library_root, &jid, start_idx)
                    .ok_or_else(|| Error::other(format!("no local asset found for {raw}")))?;
                layer_paths.push(p.display().to_string());
            } else {
                for idx in 0..MAX_PARALLAX_LAYERS {
                    if let Some(p) = resolve_job_asset(library_root, &jid, idx) {
                        layer_paths.push(p.display().to_string());
                    } else {
                        break;
                    }
                }
            }
            if layer_paths.is_empty() {
                return Err(Error::other(format!(
                    "no local image layers found for source_job_id '{raw}'"
                )));
            }
        }
        BlenderPreset::Emblem3d => {
            let raw = req.source_job_id.as_deref().ok_or_else(|| {
                Error::other("emblem_3d requires source_job_id (transparent PNG or SVG)")
            })?;
            let (jid, idx) = clean_lib_ref(raw)?;
            source_job_id_clean = Some(jid.clone());
            let p = resolve_job_asset(library_root, &jid, idx)
                .ok_or_else(|| Error::other(format!("no local image/SVG asset found for {raw}")))?;
            source_path = Some(p.display().to_string());
        }
        BlenderPreset::AudioReactive | BlenderPreset::MotionGuide => {
            if let Some(raw) = req.audio_job_id.as_deref().filter(|s| !s.trim().is_empty()) {
                let (jid, idx) = clean_lib_ref(raw)?;
                source_job_id_clean = Some(jid.clone());
                let p = resolve_job_asset(library_root, &jid, idx)
                    .ok_or_else(|| Error::other(format!("no local audio asset found for {raw}")))?;
                let analysis = crate::audio_analysis::analyze_audio_file(
                    &p,
                    &crate::audio_analysis::AudioAnalysisOptions::default(),
                )?;
                energy_per_sec = analysis.energy_per_sec;
                downbeats_s = analysis.downbeats_s;
                bpm = analysis.bpm;
            }
        }
    }

    let work = std::env::temp_dir().join(format!("imaginarium-blender-{}", ulid::Ulid::new()));
    let _work_guard = BlenderWorkDirGuard(work.clone());
    let beauty_dir = work.join("beauty");
    let depth_dir = work.join("depth");
    let normal_dir = work.join("normal");
    std::fs::create_dir_all(&beauty_dir)?;

    let result = (|| -> Result<JobResult> {
        let common_path = work.join("common.py");
        let (script_name, script_src) = req.preset.script_source();
        let script_path = work.join(script_name);
        std::fs::write(&common_path, TEMPLATE_COMMON)?;
        std::fs::write(&script_path, script_src)?;

        let engine = req
            .engine
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.trim().to_ascii_lowercase())
            .unwrap_or_else(|| cfg.resolve_blender_engine());

        let mut params = serde_json::json!({
            "preset": req.preset.as_str(),
            "width": width,
            "height": height,
            "fps": fps,
            "dur_s": req.dur_s,
            "engine": engine,
            "scene": req.scene,
            "camera_move": req.camera_move,
            "style": req.style,
            "material": req.material,
            "palette": req.palette,
            "bg_color": req.bg_color,
            "accent_color": req.accent_color,
            "particles": req.particles,
            "in_s": req.in_s,
            "intensity": req.intensity.clamp(0.1, 3.0),
            "speed": req.speed.clamp(0.2, 3.0),
            "depth_spread_m": req.depth_spread_m.clamp(1.0, 14.0),
            "dof_fstop": req.dof_fstop.max(0.0),
            "extrude_depth": req.extrude_depth.clamp(0.02, 0.5),
            "seed": req.seed,
            "layer_paths": layer_paths,
            "source_path": source_path,
            "energy_per_sec": energy_per_sec,
            "downbeats_s": downbeats_s,
            "bpm": bpm,
            "beauty_dir": beauty_dir.display().to_string(),
            "export_passes": extra_passes,
            "subject_proxy": subject_proxy,
            "choreo_motion": choreo_motion,
            "key_light_azimuth_deg": req.key_light_azimuth_deg,
            "lens_mm": lens_mm,
            "safe_zone_21_9": req.safe_zone_21_9,
        });
        if req.samples > 0 {
            params["samples"] = serde_json::json!(req.samples.clamp(4, 128));
        }
        if extra_passes.iter().any(|p| p == "depth") {
            params["depth_dir"] = serde_json::json!(depth_dir.display().to_string());
        }
        if extra_passes.iter().any(|p| p == "normal") {
            params["normal_dir"] = serde_json::json!(normal_dir.display().to_string());
        }

        let params_path = work.join("params.json");
        std::fs::write(&params_path, serde_json::to_vec_pretty(&params)?)?;

        // Serialize headless Blender renders (`D10`) BEFORE starting the timeout clock!
        let _blender_guard = BLENDER_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let timeout = Duration::from_secs(cfg.blender.timeout_s.max(30));
        info!(
            preset = req.preset.as_str(),
            width,
            height,
            fps,
            dur_s = req.dur_s,
            blender = %version,
            "launching headless Blender render"
        );
        run_blender(&binary, &script_path, &params_path, timeout)?;
        drop(_blender_guard);

        // Encode beauty + any extra passes into normalized H.264 yuv420p MP4s
        let mut encoded_files: Vec<(String, PathBuf)> = Vec::new();
        let beauty_mp4 = work.join("beauty.mp4");
        encode_png_seq(&beauty_dir, fps, &beauty_mp4)?;
        encoded_files.push(("beauty".into(), beauty_mp4));

        for pass in &extra_passes {
            let pass_dir = if pass == "depth" {
                &depth_dir
            } else {
                &normal_dir
            };
            if has_png_frames(pass_dir) {
                let pass_mp4 = work.join(format!("{pass}.mp4"));
                encode_png_seq(pass_dir, fps, &pass_mp4)?;
                encoded_files.push((pass.clone(), pass_mp4));
            } else {
                warn!(pass = %pass, "Blender did not emit PNG frames for optional pass; skipping");
            }
        }

        // Persist as multi-asset library job (`00.mp4`, optional `01.mp4`, `02.mp4`)
        let job_id = as_job.unwrap_or_default();
        let dir = library.ensure_job_dir(&job_id)?;
        let mut assets = Vec::with_capacity(encoded_files.len());
        let mut pass_names = Vec::with_capacity(encoded_files.len());

        for (idx, (pass_name, src_mp4)) in encoded_files.iter().enumerate() {
            let file_name = format!("{idx:02}.mp4");
            let dest = dir.join(&file_name);
            std::fs::copy(src_mp4, &dest)?;
            if idx == 0 {
                let _ = crate::craft_video::generate_thumb(&dest, &dir.join("thumb.jpg"));
            }
            pass_names.push(pass_name.clone());
            assets.push(Asset {
                id: AssetId::new(),
                kind: AssetKind::Video,
                local_path: Some(dest.display().to_string()),
                content_url: Some(Library::content_url(&job_id, idx)),
                upstream_url: None,
                file_id: None,
                public_url: None,
                mime_type: Some("video/mp4".into()),
            });
        }

        let note = req.note.clone().unwrap_or_else(|| {
            format!(
                "blender {} ({}x{} @ {}fps, {:.1}s)",
                req.preset.as_str(),
                width,
                height,
                fps,
                req.dur_s
            )
        });
        let _ = library.write_prompt(&dir, &note);
        let meta = serde_json::json!({
            "source": "blender_craft",
            "blender_version": version,
            "preset": req.preset.as_str(),
            "passes": pass_names,
            "source_job_id": source_job_id_clean,
            "request": req,
        });
        let _ = library.write_meta(&dir, &meta);

        let job = JobResult {
            ok: true,
            job_id: job_id.clone(),
            upstream_request_id: None,
            status: JobStatus::Done,
            mode: JobMode::CraftExport,
            model: "local-blender".into(),
            assets,
            usage: None,
            error: None,
            error_type: None,
            created_at: Utc::now(),
            completed_at: Some(Utc::now()),
            prompt: Some(note),
        };
        jobs.upsert_result(&job)?;
        info!(job_id = %job_id, passes = ?pass_names, "Blender render saved to library");
        Ok(job)
    })();

    result
}

fn has_png_frames(dir: &Path) -> bool {
    std::fs::read_dir(dir)
        .ok()
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .any(|e| e.path().extension().and_then(|s| s.to_str()) == Some("png"))
        })
        .unwrap_or(false)
}

fn run_blender(binary: &str, script: &Path, params: &Path, timeout: Duration) -> Result<()> {
    let args = vec![
        std::ffi::OsString::from("--background"),
        std::ffi::OsString::from("--factory-startup"),
        std::ffi::OsString::from("--python-exit-code"),
        std::ffi::OsString::from("1"),
        std::ffi::OsString::from("--python"),
        script.as_os_str().to_os_string(),
        std::ffi::OsString::from("--"),
        params.as_os_str().to_os_string(),
    ];
    let out = crate::subprocess::run_command_bounded(
        binary,
        args,
        timeout,
        crate::subprocess::DEFAULT_MAX_STDOUT_BYTES,
        crate::subprocess::DEFAULT_MAX_STDERR_BYTES,
    )?;
    if !out.status.success() {
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        let tail: String = stderr
            .lines()
            .chain(stdout.lines())
            .rev()
            .take(16)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join("\n");
        return Err(Error::other(format!(
            "blender exited with {}:\n{tail}",
            out.status
        )));
    }
    Ok(())
}

fn encode_png_seq(dir: &Path, fps: u32, out_mp4: &Path) -> Result<()> {
    // Sort PNG frames cleanly and pass via pattern (frame_0001.png) or glob
    let pattern = dir.join("frame_%04d.png");
    let use_pattern = dir.join("frame_0001.png").is_file();

    let mut args: Vec<std::ffi::OsString> = [
        "-nostdin",
        "-y",
        "-hide_banner",
        "-loglevel",
        "error",
        "-framerate",
    ]
    .into_iter()
    .map(std::ffi::OsString::from)
    .collect();
    args.push(std::ffi::OsString::from(fps.to_string()));
    if use_pattern {
        args.push(std::ffi::OsString::from("-i"));
        args.push(pattern.into_os_string());
    } else {
        args.push(std::ffi::OsString::from("-pattern_type"));
        args.push(std::ffi::OsString::from("glob"));
        args.push(std::ffi::OsString::from("-i"));
        args.push(dir.join("*.png").into_os_string());
    }
    args.extend(
        [
            "-c:v",
            "libx264",
            "-profile:v",
            "high",
            "-pix_fmt",
            "yuv420p",
            "-crf",
            "18",
            "-movflags",
            "+faststart",
            "-video_track_timescale",
            "90000",
        ]
        .into_iter()
        .map(std::ffi::OsString::from),
    );
    args.push(out_mp4.as_os_str().to_os_string());

    let out = crate::subprocess::run_ffmpeg_bounded(
        args,
        Duration::from_secs(180),
        crate::subprocess::DEFAULT_MAX_STDOUT_BYTES,
    )?;
    if !out.status.success() {
        let msg = String::from_utf8_lossy(&out.stderr);
        return Err(Error::other(format!(
            "ffmpeg blender encode failed: {}",
            msg.trim()
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_dimensions_preserves_aspect_and_clamps_even() {
        assert_eq!(resolve_dimensions(0, 0, Some("21:9"), 1920), (1456, 624));
        assert_eq!(resolve_dimensions(0, 0, Some("16:9"), 1920), (1280, 720));
        assert_eq!(resolve_dimensions(0, 0, Some("9:16"), 1920), (720, 1280));
        assert_eq!(resolve_dimensions(0, 0, Some("1:1"), 1920), (1024, 1024));
        let (w, h) = resolve_dimensions(3841, 2161, None, 1920);
        assert!(w <= 1920 && h <= 1920);
        assert_eq!(w % 2, 0);
        assert_eq!(h % 2, 0);
    }

    #[test]
    fn preset_parser_and_catalog_cover_all_four() {
        assert_eq!(
            BlenderPreset::parse("parallax_3d").unwrap(),
            BlenderPreset::Parallax3d
        );
        assert_eq!(
            BlenderPreset::parse("motion_guide").unwrap(),
            BlenderPreset::MotionGuide
        );
        assert_eq!(
            BlenderPreset::parse("audio_reactive").unwrap(),
            BlenderPreset::AudioReactive
        );
        assert_eq!(
            BlenderPreset::parse("emblem_3d").unwrap(),
            BlenderPreset::Emblem3d
        );
        assert!(BlenderPreset::parse("arbitrary_python").is_err());
        assert_eq!(presets_catalog().len(), 4);
    }

    #[test]
    fn validate_passes_blocks_unknown_pass_names() {
        assert_eq!(
            validate_passes(&[
                "beauty".into(),
                "depth".into(),
                "normal".into(),
                "depth".into()
            ])
            .unwrap(),
            vec!["depth", "normal"]
        );
        assert!(validate_passes(&["../etc/passwd".into()]).is_err());
    }

    #[test]
    fn clean_lib_ref_rejects_traversal() {
        assert_eq!(
            clean_lib_ref("library:01M9CCJVD17RVBA8519KAA8QX2#2").unwrap(),
            ("01M9CCJVD17RVBA8519KAA8QX2".into(), 2)
        );
        assert!(clean_lib_ref("../../etc/passwd").is_err());
    }

    #[test]
    fn choreo_motion_validation_and_backwards_compatible_serde() {
        for name in CHOREO_MOTIONS {
            assert_eq!(
                validate_choreo_motion(Some(name)).unwrap().as_deref(),
                Some(*name)
            );
        }
        assert_eq!(
            validate_choreo_motion(Some("  DJ_DECK_GROOVE "))
                .unwrap()
                .as_deref(),
            Some("dj_deck_groove")
        );
        assert_eq!(validate_choreo_motion(None).unwrap(), None);
        assert_eq!(validate_choreo_motion(Some("   ")).unwrap(), None);
        assert!(validate_choreo_motion(Some("arbitrary_mocap.fbx")).is_err());

        // Legacy minimal JSON without new fields deserializes cleanly with safe defaults
        let legacy: BlenderRenderRequest =
            serde_json::from_value(serde_json::json!({ "preset": "motion_guide" })).unwrap();
        assert!(!legacy.subject_proxy);
        assert!(legacy.choreo_motion.is_none());
        assert!(legacy.key_light_azimuth_deg.is_none());
        assert!(legacy.lens_mm.is_none());
        assert!(!legacy.safe_zone_21_9);

        // New fields roundtrip cleanly
        let upgraded: BlenderRenderRequest = serde_json::from_value(serde_json::json!({
            "preset": "motion_guide",
            "scene": "cathedral_orbit",
            "style": "clay",
            "subject_proxy": true,
            "choreo_motion": "groove_step",
            "key_light_azimuth_deg": -45.0,
            "lens_mm": 35.0,
            "safe_zone_21_9": true
        }))
        .unwrap();
        assert!(upgraded.subject_proxy);
        assert_eq!(upgraded.choreo_motion.as_deref(), Some("groove_step"));
        assert_eq!(upgraded.key_light_azimuth_deg, Some(-45.0));
        assert_eq!(upgraded.lens_mm, Some(35.0));
        assert!(upgraded.safe_zone_21_9);

        let mg = presets_catalog()
            .into_iter()
            .find(|p| p.id == "motion_guide")
            .unwrap();
        assert!(mg.choreo_motions.contains(&"dj_deck_groove".to_string()));
        assert_eq!(mg.choreo_motions.len(), CHOREO_MOTIONS.len());
    }
}
