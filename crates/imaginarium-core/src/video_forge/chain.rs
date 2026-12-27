//! Persistent Pure-Rust `Video-Forge` Multi-Clip Chain, 4-Strategy Seam Bridger & Screening Room Selective Reroll Engine.
//!
//! Clean-room MIT Rust port & architectural evolution of `ComfyUI-MiniMaxH3-Experiment/sampling/{clip_chain,segment_review,seam_refinement}.py`
//! (`Copyright (c) 2026 kentskooking`, MIT License), integrated directly with:
//! - Immutable `library:{job_id}` WAL SQLite assets (`D1`)
//! - `vLLM-Omni 0.34+` (`:8813`) & cloud providers (`ProviderRouter`)
//! - LAN Screening Room Co-Op v2 (`ReviewStore` + automatic `TimelineNote` timestamp-to-slot resolution)
//! - Zero-drift `craft_video` (`craft-segcache` content-addressed segment reuse).

use std::collections::{BTreeSet, HashMap};
use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use ulid::Ulid;

use crate::client::VideoGenerateRequest;
use crate::config::Config;
use crate::craft_video::{
    extract_frame, probe_media, render_timeline, AudioTrack, CraftStyle, FramePosition,
    SegmentKind, TimelineClip, TransitionSpec, VideoTimeline, TIMELINE_VERSION,
};
use crate::error::{Error, Result};
use crate::jobs::{tighten_private_file_permissions, JobStore};
use crate::library::{is_safe_asset_id, parse_library_ref, resolve_job_asset, Library};
use crate::models::ModelId;
use crate::provider::ProviderRouter;
use crate::reviews::{
    CreateReviewItem, CreateReviewRequest, ReviewItemKind, ReviewRecord, ReviewStore, TimelineNote,
};
use crate::types::{
    AudioReference, H3AudioMode, H3LatentSeamEdit, H3OmniOptions, MediaRef, TimelineGuide,
    VideoLoraSpec,
};
use crate::video_forge::h3_gemini_batch::{
    run_h3_gemini_autoprompt_batch, H3GeminiBatchReport, H3GeminiBatchRequest, TempWorkDir,
};
use crate::video_forge::h3_timeline::{
    fit_flow_context, floor_h3_frames, loop_closing_window, slice_h3_audio_stem_wav,
    H3SeamMaskSpec, H3SigmaPreset, H3_FPS,
};

static PROJECT_LOCKS: OnceLock<Mutex<HashMap<String, Arc<Mutex<()>>>>> = OnceLock::new();

fn project_mutex(project_id: &str) -> Arc<Mutex<()>> {
    let map_lock = PROJECT_LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = map_lock.lock().unwrap_or_else(|e| e.into_inner());
    guard
        .entry(project_id.to_string())
        .or_insert_with(|| Arc::new(Mutex::new(())))
        .clone()
}

/// Pluggable multi-clip seam bridging strategies over HTTP (`zero ComfyUI`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VideoForgeBridgeStrategy {
    /// Extract `last` frame of `S_k` (`snapped - 1`) & `first` frame of `S_{k+1}` (`0`), generate
    /// `B_k` via `image` + `last_frame` (`fl2va`), and trim 1 duplicate endpoint frame in `craft_video`.
    /// Works on `FastH3-Omni`, Base H3, `fal.ai`, `LTX-2.5`, `Wan2.2`, and `grok-imagine-video-1.5`.
    #[default]
    EndpointFl2va,
    /// Sequential `vLLM-Omni` VRAM-cached `extra_params.continue_from` (`22f` latent carry + auto-overlap trim).
    ContinueFromChain,
    /// Base `MiniMax-H3` (`quality="lossless"`): slice `22f` tail of `S_k` (`frame_index: 0`) and
    /// `22f` head of `S_{k+1}` (`frame_index: -22`) as `-F "guide_files=@..."`.
    TimelineGuideClips,
    /// Two-pass fractional `1/256` AdaLN seam refinement (`source_video` + pure-Rust cosine
    /// `video_noise_mask.json` & `audio_noise_mask.json`), supporting half-bridge non-cascading repairs!
    LatentMaskSeam,
}

impl VideoForgeBridgeStrategy {
    pub fn parse(raw: &str) -> Result<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "endpoint_fl2va" | "fl2va" | "flf" | "default" => Ok(Self::EndpointFl2va),
            "continue_from" | "continue_from_chain" | "continuation" => Ok(Self::ContinueFromChain),
            "timeline_guide_clips" | "guide_clips" | "timeline_guides" => {
                Ok(Self::TimelineGuideClips)
            }
            "latent_mask_seam" | "seam_mask" | "seam_refinement" => Ok(Self::LatentMaskSeam),
            other => Err(Error::invalid_mode(format!(
                "unknown Video-Forge bridge_strategy '{other}' (expected endpoint_fl2va, continue_from_chain, timeline_guide_clips, or latent_mask_seam)"
            ))),
        }
    }
}

/// Non-cascading dirty/repair lifecycle state of a source or bridge slot (`segment_review.py`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SegmentDirtyState {
    /// Active `library:{job_id}` take is valid and ready for assembly.
    Clean,
    /// Needs full regeneration (`editable_tail` / `editable_head` active on bridges).
    #[default]
    DirtyFull,
    /// Non-cascading half-bridge repair triggered when an adjacent `source:i` was rerolled
    /// (`editable_tail = 0, editable_head = 0` so repair never cascades into neighboring sources!).
    DirtyRepair {
        repair_left_a: bool,
        repair_right_b: bool,
    },
}

impl SegmentDirtyState {
    pub const fn is_dirty(self) -> bool {
        !matches!(self, Self::Clean)
    }
}

/// Immutable historical render take recorded on a source or bridge slot.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SegmentTake {
    pub take_index: usize,
    pub job_id: String,
    pub seed: u64,
    pub prompt: String,
    pub created_at: DateTime<Utc>,
    #[serde(default)]
    pub was_repair: bool,
}

/// Source segment `S_i` (`id = "source:{i}"`) in a [`VideoForgeProject`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoSourceSegment {
    pub id: String,
    pub index: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Optional opening plate / clip (`library:{job_id}`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor_media: Option<String>,
    /// Optional destination plate for `separate_pairs` source transitions (`I_{2i} -> I_{2i+1}`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_frame_media: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reference_images: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reference_videos: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reference_audios: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_guidance: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    /// Native H3 `5 + 17k` frame count (default `124` = `5.17s`).
    pub frames: usize,
    pub seed: u64,
    pub dirty: SegmentDirtyState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_job_id: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub takes: Vec<SegmentTake>,
}

/// Bridge segment `B_k` (`id = "bridge:{k}"`) joining `source:{from}` -> `source:{to}`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoBridgeSegment {
    pub id: String,
    pub index: usize,
    pub from_source_index: usize,
    pub to_source_index: usize,
    #[serde(default)]
    pub is_closing_loop: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_guidance: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    /// Native H3 `5 + 17k` bridge window frames (default `73` = `22f A + 29f gap + 22f B`).
    pub frames: usize,
    pub seed: u64,
    pub dirty: SegmentDirtyState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_job_id: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub takes: Vec<SegmentTake>,
}

/// Persistent Video-Forge multi-clip chain project (`{IMAGINARIUM_HOME}/video-forge/<id>/project.json`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoForgeProject {
    pub id: String,
    pub name: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub model: String,
    pub aspect_ratio: String,
    pub resolution: String,
    pub bridge_strategy: VideoForgeBridgeStrategy,
    #[serde(default)]
    pub loop_all: bool,
    pub window_frames: usize,
    pub bridge_frames: usize,
    pub context_frames: usize,
    pub editable_tail_frames: usize,
    pub editable_head_frames: usize,
    #[serde(default)]
    pub endpoint_inset_frames: i32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub loras: Vec<VideoLoraSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lora_trigger: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared_audio_prompt: Option<String>,
    /// Optional master song `library:{job_id}` used for 40 Hz stem locking & zero-drift `craft_video` muxing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub master_audio_job_id: Option<String>,
    #[serde(default)]
    pub song_start_seconds: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_mode: Option<H3AudioMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sigma_preset: Option<H3SigmaPreset>,
    pub sources: Vec<VideoSourceSegment>,
    pub bridges: Vec<VideoBridgeSegment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assembled_master_job_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_review_id: Option<String>,
    #[serde(default)]
    pub reroll_generation: u32,
}

/// Input specification for creating a new [`VideoForgeProject`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoForgeCreateSourceInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor_media: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_frame_media: Option<String>,
    /// Optional pre-rendered `library:{job_id}` video clip (starts `Clean`!).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub existing_video_job_id: Option<String>,
    #[serde(default)]
    pub reference_images: Vec<String>,
    #[serde(default)]
    pub reference_videos: Vec<String>,
    #[serde(default)]
    pub reference_audios: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_guidance: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frames: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoForgeCreateRequest {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution: Option<String>,
    #[serde(default)]
    pub bridge_strategy: VideoForgeBridgeStrategy,
    #[serde(default)]
    pub loop_all: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_frames: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bridge_frames: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_frames: Option<usize>,
    #[serde(default)]
    pub endpoint_inset_frames: i32,
    #[serde(default)]
    pub loras: Vec<VideoLoraSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lora_trigger: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared_audio_prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub master_audio_job_id: Option<String>,
    #[serde(default)]
    pub song_start_seconds: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_mode: Option<H3AudioMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sigma_preset: Option<H3SigmaPreset>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_seed: Option<u64>,
    pub sources: Vec<VideoForgeCreateSourceInput>,
}

/// Summary entry for [`VideoForgeStore::list_projects`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoForgeProjectSummary {
    pub id: String,
    pub name: String,
    pub model: String,
    pub bridge_strategy: VideoForgeBridgeStrategy,
    pub source_count: usize,
    pub bridge_count: usize,
    pub dirty_count: usize,
    pub assembled_master_job_id: Option<String>,
    pub updated_at: DateTime<Utc>,
}

/// Metadata for a saved [`VideoForgeProject`] checkpoint.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoForgeCheckpointInfo {
    pub checkpoint_id: String,
    pub label: String,
    pub created_at: DateTime<Utc>,
}

/// Master-clock time span of a single assembled slot in [`build_master_video_timeline`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssembledSlotSpan {
    pub slot_id: String,
    pub job_id: String,
    pub master_start_s: f64,
    pub master_end_s: f64,
    pub clip_in_s: f64,
    pub clip_out_s: f64,
}

/// Report returned by [`plan_selective_reroll`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SelectiveRerollPlan {
    pub reroll_generation: u32,
    pub full_reroll_slots: Vec<String>,
    pub non_cascading_repair_bridges: Vec<String>,
    pub untouched_clean_slots: Vec<String>,
    pub resolved_timeline_notes: Vec<(f64, String, String)>,
}

/// Report returned by [`render_video_forge_project`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoForgeRenderReport {
    pub project_id: String,
    pub rendered_source_jobs: Vec<(String, String)>,
    pub rendered_bridge_jobs: Vec<(String, String)>,
    pub assembled_master_job_id: Option<String>,
    pub slot_spans: Vec<AssembledSlotSpan>,
}

/// Confined filesystem store for [`VideoForgeProject`] manifests & checkpoints.
#[derive(Debug, Clone)]
pub struct VideoForgeStore {
    root: PathBuf,
}

impl VideoForgeStore {
    pub fn open(root: PathBuf) -> Result<Self> {
        fs::create_dir_all(&root)?;
        Ok(Self { root })
    }

    fn validate_id(id: &str, kind: &str) -> Result<String> {
        let trimmed = id.trim();
        if !is_safe_asset_id(trimmed) {
            return Err(Error::invalid_mode(format!(
                "invalid Video-Forge {kind} id '{trimmed}'"
            )));
        }
        Ok(trimmed.to_string())
    }

    fn project_dir(&self, id: &str) -> Result<PathBuf> {
        let clean = Self::validate_id(id, "project")?;
        Ok(self.root.join(clean))
    }

    pub fn create_project(&self, req: VideoForgeCreateRequest) -> Result<VideoForgeProject> {
        let name = req.name.trim();
        if name.is_empty() {
            return Err(Error::invalid_mode(
                "Video-Forge project name cannot be empty",
            ));
        }
        if req.sources.is_empty() || req.sources.len() > 64 {
            return Err(Error::invalid_mode(format!(
                "Video-Forge project requires 1..=64 source slots (got {})",
                req.sources.len()
            )));
        }

        let window_frames = floor_h3_frames(req.window_frames.unwrap_or(124).max(22));
        let context_frames = fit_flow_context(req.context_frames.unwrap_or(22), window_frames)?;
        let min_bridge = (2 * context_frames + 29).max(56);
        let bridge_frames = floor_h3_frames(req.bridge_frames.unwrap_or(73).max(min_bridge));
        let base_seed = req.base_seed.unwrap_or(10_000);
        let now = Utc::now();
        let id = Ulid::new().to_string();

        let mut sources = Vec::with_capacity(req.sources.len());
        for (i, s) in req.sources.into_iter().enumerate() {
            let frames = floor_h3_frames(s.frames.unwrap_or(window_frames).max(22));
            let seed = s.seed.unwrap_or(base_seed + (i as u64) * 101);
            let existing = s
                .existing_video_job_id
                .as_deref()
                .map(normalize_bare_job_id)
                .transpose()?;
            let dirty = if existing.is_some() {
                SegmentDirtyState::Clean
            } else {
                SegmentDirtyState::DirtyFull
            };
            let mut takes = Vec::new();
            if let Some(ref jid) = existing {
                takes.push(SegmentTake {
                    take_index: 0,
                    job_id: jid.clone(),
                    seed,
                    prompt: s.prompt.clone().unwrap_or_default(),
                    created_at: now,
                    was_repair: false,
                });
            }
            sources.push(VideoSourceSegment {
                id: format!("source:{i}"),
                index: i,
                label: s.label,
                anchor_media: s.anchor_media,
                last_frame_media: s.last_frame_media,
                reference_images: s.reference_images,
                reference_videos: s.reference_videos,
                reference_audios: s.reference_audios,
                user_guidance: s.user_guidance,
                prompt: s.prompt,
                frames,
                seed,
                dirty,
                active_job_id: existing,
                takes,
            });
        }

        let mut bridges = Vec::new();
        if req.bridge_strategy != VideoForgeBridgeStrategy::ContinueFromChain && sources.len() >= 2
        {
            let bridge_count = if req.loop_all {
                sources.len()
            } else {
                sources.len() - 1
            };
            for k in 0..bridge_count {
                let is_closing = req.loop_all && (k + 1 == bridge_count);
                let to_idx = (k + 1) % sources.len();
                let b_frames = if is_closing {
                    loop_closing_window(bridge_frames, context_frames, 0)
                } else {
                    bridge_frames
                };
                bridges.push(VideoBridgeSegment {
                    id: format!("bridge:{k}"),
                    index: k,
                    from_source_index: k,
                    to_source_index: to_idx,
                    is_closing_loop: is_closing,
                    user_guidance: None,
                    prompt: None,
                    frames: b_frames,
                    seed: base_seed + 50_000 + (k as u64) * 103,
                    dirty: SegmentDirtyState::DirtyFull,
                    active_job_id: None,
                    takes: Vec::new(),
                });
            }
        }

        let project = VideoForgeProject {
            id,
            name: name.to_string(),
            created_at: now,
            updated_at: now,
            model: req
                .model
                .map(|m| m.trim().to_string())
                .filter(|m| !m.is_empty())
                .unwrap_or_else(|| "minimax-h3-omni".into()),
            aspect_ratio: req
                .aspect_ratio
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "16:9".into()),
            resolution: req
                .resolution
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "768p".into()),
            bridge_strategy: req.bridge_strategy,
            loop_all: req.loop_all,
            window_frames,
            bridge_frames,
            context_frames,
            editable_tail_frames: 17.min(context_frames.saturating_sub(5)),
            editable_head_frames: 17.min(context_frames.saturating_sub(5)),
            endpoint_inset_frames: req.endpoint_inset_frames,
            loras: req.loras,
            lora_trigger: req.lora_trigger,
            shared_audio_prompt: req.shared_audio_prompt,
            master_audio_job_id: req
                .master_audio_job_id
                .as_deref()
                .map(normalize_bare_job_id)
                .transpose()?,
            song_start_seconds: req.song_start_seconds.max(0.0),
            audio_mode: req.audio_mode,
            sigma_preset: req.sigma_preset,
            sources,
            bridges,
            assembled_master_job_id: None,
            active_review_id: None,
            reroll_generation: 0,
        };

        self.save_project(&project)?;
        Ok(project)
    }

    pub fn get_project(&self, id: &str) -> Result<VideoForgeProject> {
        let lock = project_mutex(id);
        let _g = lock.lock().unwrap_or_else(|e| e.into_inner());
        let path = self.project_dir(id)?.join("project.json");
        if !path.is_file() {
            return Err(Error::JobNotFound(format!(
                "Video-Forge project '{id}' not found"
            )));
        }
        let raw = fs::read_to_string(&path)?;
        serde_json::from_str(&raw).map_err(Error::from)
    }

    pub fn save_project(&self, project: &VideoForgeProject) -> Result<()> {
        let lock = project_mutex(&project.id);
        let _g = lock.lock().unwrap_or_else(|e| e.into_inner());
        let dir = self.project_dir(&project.id)?;
        fs::create_dir_all(&dir)?;
        write_json_atomic(&dir.join("project.json"), project)
    }

    pub fn list_projects(&self) -> Result<Vec<VideoForgeProjectSummary>> {
        if !self.root.exists() {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for ent in fs::read_dir(&self.root)? {
            let ent = ent?;
            let p_file = ent.path().join("project.json");
            if !p_file.is_file() {
                continue;
            }
            if let Ok(raw) = fs::read_to_string(&p_file) {
                if let Ok(p) = serde_json::from_str::<VideoForgeProject>(&raw) {
                    let dirty_count = p.sources.iter().filter(|s| s.dirty.is_dirty()).count()
                        + p.bridges.iter().filter(|b| b.dirty.is_dirty()).count();
                    out.push(VideoForgeProjectSummary {
                        id: p.id,
                        name: p.name,
                        model: p.model,
                        bridge_strategy: p.bridge_strategy,
                        source_count: p.sources.len(),
                        bridge_count: p.bridges.len(),
                        dirty_count,
                        assembled_master_job_id: p.assembled_master_job_id,
                        updated_at: p.updated_at,
                    });
                }
            }
        }
        out.sort_by_key(|b| std::cmp::Reverse(b.updated_at));
        Ok(out)
    }

    pub fn create_checkpoint(
        &self,
        project_id: &str,
        label: &str,
    ) -> Result<VideoForgeCheckpointInfo> {
        let project = self.get_project(project_id)?;
        let chk_id = Ulid::new().to_string();
        let now = Utc::now();
        let info = VideoForgeCheckpointInfo {
            checkpoint_id: chk_id.clone(),
            label: if label.trim().is_empty() {
                format!("gen-{}", project.reroll_generation)
            } else {
                label.trim().to_string()
            },
            created_at: now,
        };
        let chk_dir = self.project_dir(project_id)?.join("checkpoints");
        fs::create_dir_all(&chk_dir)?;
        let bundle = serde_json::json!({
            "info": info,
            "project": project,
        });
        write_json_atomic(&chk_dir.join(format!("{chk_id}.json")), &bundle)?;
        Ok(info)
    }

    pub fn list_checkpoints(&self, project_id: &str) -> Result<Vec<VideoForgeCheckpointInfo>> {
        let chk_dir = self.project_dir(project_id)?.join("checkpoints");
        if !chk_dir.exists() {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for ent in fs::read_dir(&chk_dir)? {
            let ent = ent?;
            if let Ok(raw) = fs::read_to_string(ent.path()) {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) {
                    if let Some(info_v) = v.get("info") {
                        if let Ok(info) =
                            serde_json::from_value::<VideoForgeCheckpointInfo>(info_v.clone())
                        {
                            out.push(info);
                        }
                    }
                }
            }
        }
        out.sort_by_key(|b| std::cmp::Reverse(b.created_at));
        Ok(out)
    }

    pub fn rollback_checkpoint(
        &self,
        project_id: &str,
        checkpoint_id: &str,
    ) -> Result<VideoForgeProject> {
        let clean_chk = Self::validate_id(checkpoint_id, "checkpoint")?;
        let chk_file = self
            .project_dir(project_id)?
            .join("checkpoints")
            .join(format!("{clean_chk}.json"));
        if !chk_file.is_file() {
            return Err(Error::JobNotFound(format!(
                "Video-Forge checkpoint '{clean_chk}' not found"
            )));
        }
        let raw = fs::read_to_string(&chk_file)?;
        let v: serde_json::Value = serde_json::from_str(&raw)?;
        let mut restored: VideoForgeProject = serde_json::from_value(
            v.get("project")
                .cloned()
                .ok_or_else(|| Error::other("corrupt checkpoint JSON"))?,
        )?;
        restored.updated_at = Utc::now();
        self.save_project(&restored)?;
        Ok(restored)
    }
}

fn write_json_atomic<T: Serialize>(path: &Path, val: &T) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(val)?;
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let tmp = parent.join(format!(".vf.{}.tmp", Ulid::new()));
    {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(&bytes)?;
        f.sync_all()?;
    }
    tighten_private_file_permissions(&tmp);
    fs::rename(&tmp, path)?;
    tighten_private_file_permissions(path);
    Ok(())
}

fn normalize_bare_job_id(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    let candidate = parse_library_ref(trimmed)
        .map(|(id, _)| id)
        .unwrap_or_else(|| trimmed.to_string());
    if !is_safe_asset_id(&candidate) {
        return Err(Error::invalid_mode(format!(
            "invalid library job_id '{raw}'"
        )));
    }
    Ok(candidate)
}

fn deterministic_reroll_seed(request_salt: &str, slot_id: &str, prior_seed: u64) -> u64 {
    let mut h = Sha256::new();
    h.update(request_salt.as_bytes());
    h.update(b":");
    h.update(slot_id.as_bytes());
    let digest = h.finalize();
    let mut next =
        u64::from_le_bytes(digest[0..8].try_into().expect("8-byte seed")) & 0x7fff_ffff_ffff;
    if next == prior_seed {
        next = next.wrapping_add(1);
    }
    next
}

/// Compute the deterministic master-clock slot spans (even before rendering, using planned `frames / 24.0`
/// so Screening Room `TimelineNote` timestamps always map 1:1 to their owning `source:i` or `bridge:k`!).
pub fn compute_planned_slot_spans(project: &VideoForgeProject) -> Vec<AssembledSlotSpan> {
    let mut spans = Vec::new();
    let mut cursor_s = 0.0_f64;
    let ctx_s = project.context_frames as f64 / H3_FPS;
    let one_frame_s = 1.0 / H3_FPS;

    let trim_source_tail = matches!(
        project.bridge_strategy,
        VideoForgeBridgeStrategy::TimelineGuideClips | VideoForgeBridgeStrategy::LatentMaskSeam
    );

    for (i, src) in project.sources.iter().enumerate() {
        let dur_total_s = src.frames as f64 / H3_FPS;
        let mut in_s = 0.0;
        let mut out_s = dur_total_s;

        if (i == 0 && project.loop_all && !project.bridges.is_empty())
            || (i > 0 && trim_source_tail)
        {
            in_s = ctx_s.min(dur_total_s - one_frame_s);
        }

        let has_outgoing_bridge = project.bridges.iter().any(|b| b.from_source_index == i);
        if has_outgoing_bridge && trim_source_tail {
            out_s = (dur_total_s - ctx_s).max(in_s + one_frame_s);
        }

        let net_s = (out_s - in_s).max(one_frame_s);
        spans.push(AssembledSlotSpan {
            slot_id: src.id.clone(),
            job_id: src.active_job_id.clone().unwrap_or_default(),
            master_start_s: cursor_s,
            master_end_s: cursor_s + net_s,
            clip_in_s: in_s,
            clip_out_s: out_s,
        });
        cursor_s += net_s;

        if let Some(bridge) = project.bridges.iter().find(|b| b.from_source_index == i) {
            let b_total_s = bridge.frames as f64 / H3_FPS;
            let (b_in_s, b_out_s) = match project.bridge_strategy {
                VideoForgeBridgeStrategy::EndpointFl2va => {
                    // Trim 1 duplicate endpoint frame at each boundary so joins don't double-hold 1 frame.
                    let hi = (b_total_s - one_frame_s).max(2.0 * one_frame_s);
                    (one_frame_s, hi)
                }
                _ => (0.0, b_total_s),
            };
            let b_net_s = (b_out_s - b_in_s).max(one_frame_s);
            spans.push(AssembledSlotSpan {
                slot_id: bridge.id.clone(),
                job_id: bridge.active_job_id.clone().unwrap_or_default(),
                master_start_s: cursor_s,
                master_end_s: cursor_s + b_net_s,
                clip_in_s: b_in_s,
                clip_out_s: b_out_s,
            });
            cursor_s += b_net_s;
        }
    }
    spans
}

/// Pure-Rust port of `segment_review.py`'s **non-cascading** selective reroll planner +
/// automatic Screening Room `TimelineNote` timestamp-to-slot resolver!
///
/// - Selecting `source:i` marks `source:i` as `DirtyFull` and marks unselected adjacent
///   `bridge:{i-1}` (`repair_right_b = true`) and `bridge:i` (`repair_left_a = true`) as
///   `DirtyRepair` (`editable_tail = editable_head = 0` so repairs **never cascade** into
///   `source:{i-1}` or `source:{i+1}`!).
/// - Selecting `bridge:k` marks only `bridge:k` as `DirtyFull` (100% isolated single-bridge reroll!).
pub fn plan_selective_reroll(
    project: &mut VideoForgeProject,
    explicit_slot_ids: &[String],
    timeline_notes: &[TimelineNote],
    request_salt: &str,
) -> Result<SelectiveRerollPlan> {
    let spans = compute_planned_slot_spans(project);
    let mut selected_set: BTreeSet<String> = BTreeSet::new();
    let mut resolved_notes: Vec<(f64, String, String)> = Vec::new();

    for raw_id in explicit_slot_ids {
        let trimmed = raw_id.trim();
        if trimmed.is_empty() || trimmed == "master" {
            continue;
        }
        let exists = project.sources.iter().any(|s| s.id == trimmed)
            || project.bridges.iter().any(|b| b.id == trimmed);
        if !exists {
            return Err(Error::invalid_mode(format!(
                "unknown Video-Forge slot id '{trimmed}' in reroll selection"
            )));
        }
        selected_set.insert(trimmed.to_string());
    }

    for note in timeline_notes {
        let target_slot = if note.item_id == "master" || note.item_id.is_empty() {
            spans
                .iter()
                .find(|sp| note.time_s >= sp.master_start_s && note.time_s < sp.master_end_s)
                .or_else(|| spans.last())
                .map(|sp| sp.slot_id.clone())
        } else if project.sources.iter().any(|s| s.id == note.item_id)
            || project.bridges.iter().any(|b| b.id == note.item_id)
        {
            Some(note.item_id.clone())
        } else {
            None
        };

        if let Some(slot_id) = target_slot {
            selected_set.insert(slot_id.clone());
            let clean_text = note.text.trim();
            if !clean_text.is_empty() {
                resolved_notes.push((note.time_s, slot_id.clone(), clean_text.to_string()));
                append_slot_guidance_note(project, &slot_id, clean_text);
            }
        }
    }

    if selected_set.is_empty() {
        return Err(Error::invalid_mode(
            "selective reroll resolved 0 dirty slots (select at least one source/bridge slot or add a timestamped TimelineNote)",
        ));
    }

    project.reroll_generation = project.reroll_generation.saturating_add(1);
    let salt = if request_salt.trim().is_empty() {
        format!("{}:gen:{}", project.id, project.reroll_generation)
    } else {
        request_salt.to_string()
    };

    // 1. Mark explicitly selected sources & bridges as DirtyFull with fresh deterministic seeds
    let mut rerolled_source_indices = BTreeSet::new();
    for src in &mut project.sources {
        if selected_set.contains(&src.id) {
            src.seed = deterministic_reroll_seed(&salt, &src.id, src.seed);
            src.dirty = SegmentDirtyState::DirtyFull;
            rerolled_source_indices.insert(src.index);
        }
    }

    // In `ContinueFromChain` linear mode, rerolling `source:i` invalidates downstream `source:(i+1)..`
    if project.bridge_strategy == VideoForgeBridgeStrategy::ContinueFromChain {
        if let Some(&first_idx) = rerolled_source_indices.first() {
            for src in project.sources.iter_mut().skip(first_idx + 1) {
                if !selected_set.contains(&src.id) {
                    src.dirty = SegmentDirtyState::DirtyFull;
                }
            }
        }
    }

    for bridge in &mut project.bridges {
        if selected_set.contains(&bridge.id) {
            bridge.seed = deterministic_reroll_seed(&salt, &bridge.id, bridge.seed);
            bridge.dirty = SegmentDirtyState::DirtyFull;
        }
    }

    // 2. Non-cascading half-bridge repairs (`affected_joins` + `repair_window`):
    //    Any UNSELECTED bridge touching a rerolled source repairs ONLY the affected side(s)!
    let mut repair_bridges = Vec::new();
    for bridge in &mut project.bridges {
        if selected_set.contains(&bridge.id) || matches!(bridge.dirty, SegmentDirtyState::DirtyFull)
        {
            continue;
        }
        let left_changed = rerolled_source_indices.contains(&bridge.from_source_index);
        let right_changed = rerolled_source_indices.contains(&bridge.to_source_index);
        if left_changed || right_changed {
            let (prev_l, prev_r) = match bridge.dirty {
                SegmentDirtyState::DirtyRepair {
                    repair_left_a,
                    repair_right_b,
                } => (repair_left_a, repair_right_b),
                _ => (false, false),
            };
            bridge.seed = deterministic_reroll_seed(&salt, &bridge.id, bridge.seed);
            bridge.dirty = SegmentDirtyState::DirtyRepair {
                repair_left_a: prev_l || left_changed,
                repair_right_b: prev_r || right_changed,
            };
            repair_bridges.push(bridge.id.clone());
        }
    }

    project.assembled_master_job_id = None;
    project.updated_at = Utc::now();

    let mut full_reroll_slots = Vec::new();
    let mut untouched_clean_slots = Vec::new();
    for s in &project.sources {
        match s.dirty {
            SegmentDirtyState::DirtyFull => full_reroll_slots.push(s.id.clone()),
            SegmentDirtyState::Clean => untouched_clean_slots.push(s.id.clone()),
            SegmentDirtyState::DirtyRepair { .. } => {}
        }
    }
    for b in &project.bridges {
        match b.dirty {
            SegmentDirtyState::DirtyFull => full_reroll_slots.push(b.id.clone()),
            SegmentDirtyState::Clean => untouched_clean_slots.push(b.id.clone()),
            SegmentDirtyState::DirtyRepair { .. } => {}
        }
    }

    Ok(SelectiveRerollPlan {
        reroll_generation: project.reroll_generation,
        full_reroll_slots,
        non_cascading_repair_bridges: repair_bridges,
        untouched_clean_slots,
        resolved_timeline_notes: resolved_notes,
    })
}

fn append_slot_guidance_note(project: &mut VideoForgeProject, slot_id: &str, note: &str) {
    if let Some(src) = project.sources.iter_mut().find(|s| s.id == slot_id) {
        src.user_guidance = Some(match src.user_guidance.take() {
            Some(prev) if !prev.trim().is_empty() => {
                format!("{} | Revision note: {note}", prev.trim())
            }
            _ => note.to_string(),
        });
        return;
    }
    if let Some(b) = project.bridges.iter_mut().find(|b| b.id == slot_id) {
        b.user_guidance = Some(match b.user_guidance.take() {
            Some(prev) if !prev.trim().is_empty() => {
                format!("{} | Revision note: {note}", prev.trim())
            }
            _ => note.to_string(),
        });
    }
}

/// Build a zero-drift [`VideoTimeline`] (`craft_video` v1) across all active source & bridge takes.
pub fn build_master_video_timeline(
    project: &VideoForgeProject,
) -> Result<(VideoTimeline, Vec<AssembledSlotSpan>)> {
    for src in &project.sources {
        if src.active_job_id.is_none() {
            return Err(Error::invalid_mode(format!(
                "cannot assemble master cut: '{}' has not been rendered yet",
                src.id
            )));
        }
    }
    for bridge in &project.bridges {
        if bridge.active_job_id.is_none() {
            return Err(Error::invalid_mode(format!(
                "cannot assemble master cut: '{}' has not been rendered yet",
                bridge.id
            )));
        }
    }

    let spans = compute_planned_slot_spans(project);
    let mute_clips = project.master_audio_job_id.is_some();
    let clip_gain_db = if mute_clips { -96.0 } else { 0.0 };

    let clips: Vec<TimelineClip> = spans
        .iter()
        .map(|sp| TimelineClip {
            kind: SegmentKind::Clip,
            job_id: sp.job_id.clone(),
            in_s: sp.clip_in_s,
            out_s: sp.clip_out_s,
            gain_db: clip_gain_db,
            speed: 1.0,
            dur_s: 0.0,
            zoom_from: 1.0,
            zoom_to: 1.0,
            card_color: String::new(),
            captions: Vec::new(),
            transition: Some(TransitionSpec {
                kind: "cut".into(),
                dur_s: 0.0,
            }),
            fx: None,
        })
        .collect();

    let total_dur_s = spans.last().map_or(0.0, |s| s.master_end_s);
    let music = project.master_audio_job_id.as_ref().map(|jid| AudioTrack {
        job_id: jid.clone(),
        in_s: project.song_start_seconds,
        dur_s: total_dur_s,
        start_s: 0.0,
        gain_db: 0.0,
        fade_in_s: 0.0,
        fade_out_s: 0.0,
    });

    let timeline = VideoTimeline {
        version: TIMELINE_VERSION,
        clips,
        audio_fade_in_s: 0.0,
        audio_fade_out_s: 0.0,
        video_fade_in_s: 0.0,
        video_fade_out_s: 0.0,
        overlays: Vec::new(),
        image_overlays: Vec::new(),
        music,
        audio_tracks: Vec::new(),
        style: Some(CraftStyle {
            loudnorm: mute_clips,
            ..Default::default()
        }),
        width: 0,
        height: 0,
        fps: 24,
        auto_pad_xfade: false,
        note: Some(format!(
            "Video-Forge master cut: {} (gen {})",
            project.name, project.reroll_generation
        )),
    };

    Ok((timeline, spans))
}

/// Auto-populate missing (or dirty) transition/clip prompts on a [`VideoForgeProject`] using
/// [`run_h3_gemini_autoprompt_batch`] (`Img2Vid` for standalone source plates, `FFLF` across bridge pairs).
pub async fn autoprompt_video_forge_project(
    cfg: &Config,
    job_store: &JobStore,
    library: &Library,
    project: &mut VideoForgeProject,
    model_override: Option<String>,
    thinking_level: Option<String>,
    force_refresh: bool,
) -> Result<H3GeminiBatchReport> {
    let anchors: Vec<MediaRef> = project
        .sources
        .iter()
        .map(|s| {
            let raw = s
                .active_job_id
                .as_ref()
                .map(|j| format!("library:{j}"))
                .or_else(|| s.anchor_media.clone())
                .ok_or_else(|| {
                    Error::invalid_mode(format!(
                        "{} has neither anchor_media nor active_job_id for Gemini autoprompt",
                        s.id
                    ))
                })?;
            Ok(MediaRef::Path { path: raw })
        })
        .collect::<Result<Vec<_>>>()?;

    let is_h3 = ModelId::parse(&project.model)
        .map(ModelId::is_minimax_h3)
        .unwrap_or(true);

    if anchors.len() == 1 || project.bridges.is_empty() {
        // Populate source prompts individually (`Img2Vid` for single, `FFLF` if `last_frame_media` set)
        let mut total_hits = 0usize;
        let mut total_misses = 0usize;
        let mut total_toks = 0u64;
        let mut total_usd = 0.0_f64;
        let mut all_prompts = Vec::new();
        let mut used_model = String::new();

        for (i, src) in project.sources.iter_mut().enumerate() {
            let mut slot_anchors = vec![anchors[i].clone()];
            if let Some(ref last) = src.last_frame_media {
                slot_anchors.push(MediaRef::Path { path: last.clone() });
            }
            let wrap_dur = if is_h3 {
                Some(src.frames as f64 / H3_FPS)
            } else {
                None
            };
            let rep = run_h3_gemini_autoprompt_batch(
                cfg,
                job_store,
                library,
                &H3GeminiBatchRequest {
                    anchors: slot_anchors,
                    loop_all: false,
                    preset: None,
                    use_shared_guidance: false,
                    shared_guidance: None,
                    pair_guidances: vec![src.user_guidance.clone().unwrap_or_default()],
                    loop_guidance: None,
                    lora_trigger: project.lora_trigger.clone(),
                    shared_audio_prompt: project.shared_audio_prompt.clone(),
                    wrap_h3_fl2va_duration_s: wrap_dur,
                    model: model_override.clone(),
                    thinking_level: thinking_level.clone(),
                    seed: Some(src.seed),
                    force_refresh,
                },
            )
            .await?;
            used_model = rep.model.clone();
            total_hits += rep.cache_hits;
            total_misses += rep.cache_misses;
            total_toks += rep.total_tokens_billed;
            total_usd += rep.estimated_usd;
            if let Some(first_p) = rep.prompts.first() {
                src.prompt = Some(first_p.final_h3_prompt.clone());
                all_prompts.push(first_p.clone());
            }
        }
        project.updated_at = Utc::now();
        return Ok(H3GeminiBatchReport {
            model: used_model,
            cache_hits: total_hits,
            cache_misses: total_misses,
            total_tokens_billed: total_toks,
            estimated_usd: total_usd,
            prompts: all_prompts,
        });
    }

    // Multi-anchor bridge batch (`anchor[0] -> anchor[1]`, ..., optional `N-1 -> 0` loop)
    let mut pair_guidances = Vec::new();
    let mut loop_guidance = None;
    for b in &project.bridges {
        if b.is_closing_loop {
            loop_guidance = b.user_guidance.clone();
        } else {
            pair_guidances.push(b.user_guidance.clone().unwrap_or_default());
        }
    }
    let wrap_dur = if is_h3 {
        Some(project.bridge_frames as f64 / H3_FPS)
    } else {
        None
    };

    let rep = run_h3_gemini_autoprompt_batch(
        cfg,
        job_store,
        library,
        &H3GeminiBatchRequest {
            anchors,
            loop_all: project.loop_all,
            preset: None,
            use_shared_guidance: false,
            shared_guidance: None,
            pair_guidances,
            loop_guidance,
            lora_trigger: project.lora_trigger.clone(),
            shared_audio_prompt: project.shared_audio_prompt.clone(),
            wrap_h3_fl2va_duration_s: wrap_dur,
            model: model_override,
            thinking_level,
            seed: None,
            force_refresh,
        },
    )
    .await?;

    for p in &rep.prompts {
        if let Some(b) = project.bridges.get_mut(p.pair_index) {
            b.prompt = Some(p.final_h3_prompt.clone());
        }
    }
    project.updated_at = Utc::now();
    Ok(rep)
}

/// Publish a [`VideoForgeProject`]'s master cut + individual `source:i` / `bridge:k` takes to
/// **LAN Screening Room Co-Op v2** (`ReviewStore`).
pub fn publish_project_to_screening_room(
    project: &mut VideoForgeProject,
    review_store: &ReviewStore,
    library: &Library,
    question: Option<String>,
) -> Result<ReviewRecord> {
    let mut items = Vec::new();
    if let Some(ref master_id) = project.assembled_master_job_id {
        items.push(CreateReviewItem {
            id: Some("master".into()),
            label: format!("Master Cut · {} (Gen {})", project.name, project.reroll_generation),
            subtitle: Some(format!(
                "{} sources · {} bridges · {:?}",
                project.sources.len(),
                project.bridges.len(),
                project.bridge_strategy
            )),
            group: Some("Master Assembled Cut".into()),
            kind: Some(ReviewItemKind::Video),
            source: Some(format!("library:{master_id}")),
            inline_text: None,
            notes: Some(
                "Drop timestamped cues anywhere on the Master Cut — Video-Forge automatically maps each cue timestamp to its owning source or bridge slot for non-cascading reroll!"
                    .into(),
            ),
        });
    }

    let spans = compute_planned_slot_spans(project);
    for sp in &spans {
        if sp.job_id.is_empty() {
            continue;
        }
        let prompt_note = project
            .sources
            .iter()
            .find(|s| s.id == sp.slot_id)
            .and_then(|s| s.prompt.clone())
            .or_else(|| {
                project
                    .bridges
                    .iter()
                    .find(|b| b.id == sp.slot_id)
                    .and_then(|b| b.prompt.clone())
            });
        items.push(CreateReviewItem {
            id: Some(sp.slot_id.clone()),
            label: format!(
                "{} ({:.2}s – {:.2}s)",
                sp.slot_id, sp.master_start_s, sp.master_end_s
            ),
            subtitle: Some(format!("library:{}", sp.job_id)),
            group: Some("Chain Segments".into()),
            kind: Some(ReviewItemKind::Video),
            source: Some(format!("library:{}", sp.job_id)),
            inline_text: None,
            notes: prompt_note,
        });
    }

    if items.is_empty() {
        return Err(Error::invalid_mode(
            "render at least one source/master clip before publishing to Screening Room",
        ));
    }

    let rec = review_store.create(
        CreateReviewRequest {
            title: format!("Video-Forge · {}", project.name),
            question: Some(question.unwrap_or_else(|| {
                "Select any segments to reroll (or drop timestamp cues on the Master Cut) and submit Revise, or Approve to ship!"
                    .into()
            })),
            allow_multi_select: true,
            items,
        },
        &library.root,
    )?;

    project.active_review_id = Some(rec.review_id.clone());
    project.updated_at = Utc::now();
    Ok(rec)
}

/// Ingest a human `ReviewDecision` (`selected_ids` + `timeline_notes`) from `ReviewStore` directly
/// into [`plan_selective_reroll`].
pub fn ingest_screening_verdict_for_project(
    project: &mut VideoForgeProject,
    review_store: &ReviewStore,
    review_id: Option<&str>,
) -> Result<SelectiveRerollPlan> {
    let rid = review_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(project.active_review_id.as_deref())
        .ok_or_else(|| {
            Error::invalid_mode("project has no active_review_id (pass review_id explicitly)")
        })?
        .to_string();

    let rec = review_store
        .get(&rid)?
        .ok_or_else(|| Error::JobNotFound(format!("Screening Room review '{rid}' not found")))?;
    let decision = rec.decision.ok_or_else(|| {
        Error::invalid_mode(format!(
            "Screening Room review '{rid}' is still pending a human verdict"
        ))
    })?;

    let salt = format!("review:{rid}:{}", decision.decided_at.timestamp_millis());
    plan_selective_reroll(
        project,
        &decision.selected_ids,
        &decision.timeline_notes,
        &salt,
    )
}

/// Render all dirty `source:i` and `bridge:k` slots in a [`VideoForgeProject`], saving progress
/// after each clip and optionally assembling the zero-drift master MP4 via `craft_video`.
pub async fn render_video_forge_project(
    _cfg: &Config,
    router: &ProviderRouter,
    job_store: &JobStore,
    library: &Library,
    forge_store: &VideoForgeStore,
    project_id: &str,
    assemble_master: bool,
) -> Result<VideoForgeRenderReport> {
    let mut project = forge_store.get_project(project_id)?;
    let model = ModelId::parse(&project.model)?;
    let tmp_work = TempWorkDir::new("imaginarium-vf-render")?;
    let master_audio_path = project
        .master_audio_job_id
        .as_deref()
        .and_then(|jid| resolve_job_asset(&library.root, jid, 0));

    let mut rendered_sources = Vec::new();
    let mut rendered_bridges = Vec::new();
    let mut running_frame_cursor = 0usize;

    // 1. Render all dirty `source:i` segments
    for i in 0..project.sources.len() {
        let s_frames = project.sources[i].frames;
        if !project.sources[i].dirty.is_dirty() {
            running_frame_cursor += s_frames.saturating_sub(project.context_frames);
            continue;
        }

        let src_snapshot = project.sources[i].clone();
        let dur_s = ((src_snapshot.frames as f64) / H3_FPS)
            .round()
            .clamp(4.0, 15.0) as u32;
        let image = src_snapshot
            .anchor_media
            .as_deref()
            .map(|p| resolve_chain_media_ref(p, &library.root))
            .transpose()?;
        let last_frame = src_snapshot
            .last_frame_media
            .as_deref()
            .map(|p| resolve_chain_media_ref(p, &library.root))
            .transpose()?;
        let ref_imgs: Vec<MediaRef> = src_snapshot
            .reference_images
            .iter()
            .map(|p| resolve_chain_media_ref(p, &library.root))
            .collect::<Result<Vec<_>>>()?;
        let ref_vids: Vec<MediaRef> = src_snapshot
            .reference_videos
            .iter()
            .map(|p| resolve_chain_media_ref(p, &library.root))
            .collect::<Result<Vec<_>>>()?;
        let mut ref_auds: Vec<AudioReference> = src_snapshot
            .reference_audios
            .iter()
            .map(|p| resolve_chain_audio_ref(p, &library.root))
            .collect::<Result<Vec<_>>>()?;

        // Auto-slice time-aligned 40 Hz stem when master song is attached and audio_mode == LockSource
        if ref_auds.is_empty() && project.audio_mode == Some(H3AudioMode::LockSource) {
            if let Some(ref song_path) = master_audio_path {
                let stem_wav = tmp_work.path().join(format!("src_{i}_stem.wav"));
                slice_h3_audio_stem_wav(
                    song_path,
                    project.song_start_seconds,
                    running_frame_cursor,
                    src_snapshot.frames,
                    &stem_wav,
                )?;
                ref_auds.push(AudioReference::Media(MediaRef::Path {
                    path: stem_wav.display().to_string(),
                }));
            }
        }

        let continue_from =
            if project.bridge_strategy == VideoForgeBridgeStrategy::ContinueFromChain && i > 0 {
                project.sources[i - 1]
                    .active_job_id
                    .as_ref()
                    .map(|j| format!("library:{j}"))
            } else {
                None
            };

        let prompt_str = src_snapshot
            .prompt
            .clone()
            .or_else(|| src_snapshot.user_guidance.clone())
            .unwrap_or_else(|| "Continuous cinematic camera motion.".into());

        let job = router
            .video_generate(
                VideoGenerateRequest {
                    prompt: Some(prompt_str.clone()),
                    model: Some(model),
                    explicit_model: true,
                    image,
                    last_frame,
                    keyframes: Vec::new(),
                    reference_images: ref_imgs,
                    reference_videos: ref_vids,
                    reference_audios: ref_auds,
                    duration: Some(dur_s),
                    aspect_ratio: Some(project.aspect_ratio.clone()),
                    resolution: Some(project.resolution.clone()),
                    seed: Some(src_snapshot.seed),
                    enable_transcription: None,
                    control: None,
                    timeline_guides: Vec::new(),
                    h3_omni: Some(H3OmniOptions {
                        loras: project.loras.clone(),
                        continue_from,
                        continue_overlap_frames: Some(project.context_frames as u32),
                        audio_mode: project.audio_mode,
                        sigma_preset: project.sigma_preset,
                        ..Default::default()
                    }),
                },
                library,
                Some(job_store),
                true,
            )
            .await?;

        if !job.ok {
            return Err(Error::other(format!(
                "rendering {} failed: {}",
                src_snapshot.id,
                job.error.unwrap_or_else(|| "upstream failure".into())
            )));
        }

        let jid = job.job_id.0.clone();
        let slot = &mut project.sources[i];
        let take_idx = slot.takes.len();
        slot.takes.push(SegmentTake {
            take_index: take_idx,
            job_id: jid.clone(),
            seed: slot.seed,
            prompt: prompt_str,
            created_at: Utc::now(),
            was_repair: false,
        });
        slot.active_job_id = Some(jid.clone());
        slot.dirty = SegmentDirtyState::Clean;
        project.updated_at = Utc::now();
        forge_store.save_project(&project)?;
        rendered_sources.push((project.sources[i].id.clone(), jid));
        running_frame_cursor += s_frames.saturating_sub(project.context_frames);
    }

    // 2. Render all dirty / repair `bridge:k` segments
    for k in 0..project.bridges.len() {
        let dirty_state = project.bridges[k].dirty;
        if !dirty_state.is_dirty() {
            continue;
        }
        let b_snap = project.bridges[k].clone();
        let was_repair = matches!(dirty_state, SegmentDirtyState::DirtyRepair { .. });

        let job_a = project.sources[b_snap.from_source_index]
            .active_job_id
            .clone()
            .ok_or_else(|| Error::invalid_mode("bridge source A missing active_job_id"))?;
        let job_b = project.sources[b_snap.to_source_index]
            .active_job_id
            .clone()
            .ok_or_else(|| Error::invalid_mode("bridge source B missing active_job_id"))?;

        let path_a = resolve_job_asset(&library.root, &job_a, 0)
            .ok_or_else(|| Error::JobNotFound(format!("asset not found for {job_a}")))?;
        let path_b = resolve_job_asset(&library.root, &job_b, 0)
            .ok_or_else(|| Error::JobNotFound(format!("asset not found for {job_b}")))?;

        let dur_s = ((b_snap.frames as f64) / H3_FPS).round().clamp(4.0, 15.0) as u32;
        let prompt_str = b_snap
            .prompt
            .clone()
            .or_else(|| b_snap.user_guidance.clone())
            .unwrap_or_else(|| "The camera transitions smoothly from the outgoing composition into the incoming frame.".into());

        let gen_req = match project.bridge_strategy {
            VideoForgeBridgeStrategy::EndpointFl2va
            | VideoForgeBridgeStrategy::ContinueFromChain => {
                let probe_a = probe_media(&path_a)?;
                let frames_a =
                    floor_h3_frames(((probe_a.duration_s * H3_FPS).round() as usize).max(5));
                let tail_t = ((frames_a - 1) as f64) / H3_FPS;
                let frame_a_job = extract_frame(
                    library,
                    job_store,
                    &path_a,
                    FramePosition::Timestamp(tail_t),
                    Some("Video-Forge bridge outgoing frame"),
                    Some(&job_a),
                )?;
                let frame_b_job = extract_frame(
                    library,
                    job_store,
                    &path_b,
                    FramePosition::First,
                    Some("Video-Forge bridge incoming frame"),
                    Some(&job_b),
                )?;
                let fa = frame_a_job.assets[0].local_path.clone().unwrap_or_default();
                let fb = frame_b_job.assets[0].local_path.clone().unwrap_or_default();

                VideoGenerateRequest {
                    prompt: Some(prompt_str.clone()),
                    model: Some(model),
                    explicit_model: true,
                    image: Some(MediaRef::Path { path: fa }),
                    last_frame: Some(MediaRef::Path { path: fb }),
                    duration: Some(dur_s),
                    aspect_ratio: Some(project.aspect_ratio.clone()),
                    resolution: Some(project.resolution.clone()),
                    seed: Some(b_snap.seed),
                    h3_omni: Some(H3OmniOptions {
                        loras: project.loras.clone(),
                        audio_mode: project.audio_mode,
                        sigma_preset: project.sigma_preset,
                        ..Default::default()
                    }),
                    ..Default::default()
                }
            }
            VideoForgeBridgeStrategy::TimelineGuideClips => {
                let ctx_s = project.context_frames as f64 / H3_FPS;
                let tail_clip = tmp_work.path().join(format!("bridge_{k}_tail.mp4"));
                let head_clip = tmp_work.path().join(format!("bridge_{k}_head.mp4"));
                slice_video_clip_mp4(&path_a, Some(-ctx_s), ctx_s, &tail_clip)?;
                slice_video_clip_mp4(&path_b, Some(0.0), ctx_s, &head_clip)?;

                VideoGenerateRequest {
                    prompt: Some(prompt_str.clone()),
                    model: Some(model),
                    explicit_model: true,
                    duration: Some(dur_s),
                    aspect_ratio: Some(project.aspect_ratio.clone()),
                    resolution: Some(project.resolution.clone()),
                    seed: Some(b_snap.seed),
                    timeline_guides: vec![
                        TimelineGuide::video_audio(0, 0, None),
                        TimelineGuide::video_audio(-(project.context_frames as i32), 1, None),
                    ],
                    h3_omni: Some(H3OmniOptions {
                        guide_files: vec![
                            MediaRef::Path {
                                path: tail_clip.display().to_string(),
                            },
                            MediaRef::Path {
                                path: head_clip.display().to_string(),
                            },
                        ],
                        audio_mode: project.audio_mode,
                        sigma_preset: project.sigma_preset,
                        ..Default::default()
                    }),
                    ..Default::default()
                }
            }
            VideoForgeBridgeStrategy::LatentMaskSeam => {
                // Build a pre-concatenated seam window MP4 and apply full or non-cascading half-bridge `1/256` cosine masks!
                let half_s = (dur_s as f64) * 0.5;
                let seam_mp4 = tmp_work.path().join(format!("bridge_{k}_seam_src.mp4"));
                if was_repair {
                    if let Some(ref existing_b) = b_snap.active_job_id {
                        if let Some(p_b) = resolve_job_asset(&library.root, existing_b, 0) {
                            std::fs::copy(&p_b, &seam_mp4)?;
                        }
                    }
                }
                if !seam_mp4.is_file() {
                    concat_two_half_clips_mp4(&path_a, &path_b, half_s, &seam_mp4)?;
                }

                let mask_spec = build_bridge_seam_mask_spec(
                    b_snap.frames,
                    project.editable_tail_frames,
                    project.editable_head_frames,
                    dirty_state,
                    project.audio_mode == Some(H3AudioMode::LockSource),
                );

                VideoGenerateRequest {
                    prompt: Some(prompt_str.clone()),
                    model: Some(model),
                    explicit_model: true,
                    duration: Some(dur_s),
                    aspect_ratio: Some(project.aspect_ratio.clone()),
                    resolution: Some(project.resolution.clone()),
                    seed: Some(b_snap.seed),
                    h3_omni: Some(H3OmniOptions {
                        loras: project.loras.clone(),
                        audio_mode: project.audio_mode,
                        sigma_preset: project.sigma_preset,
                        seam_edit: Some(H3LatentSeamEdit {
                            source_video: MediaRef::Path {
                                path: seam_mp4.display().to_string(),
                            },
                            source_audio: None,
                            seam_mask_spec: Some(mask_spec),
                            custom_video_noise_mask: None,
                            custom_audio_noise_mask: None,
                        }),
                        ..Default::default()
                    }),
                    ..Default::default()
                }
            }
        };

        let job = router
            .video_generate(gen_req, library, Some(job_store), true)
            .await?;
        if !job.ok {
            return Err(Error::other(format!(
                "rendering {} failed: {}",
                b_snap.id,
                job.error.unwrap_or_else(|| "upstream failure".into())
            )));
        }

        let jid = job.job_id.0.clone();
        let b_slot = &mut project.bridges[k];
        let take_idx = b_slot.takes.len();
        b_slot.takes.push(SegmentTake {
            take_index: take_idx,
            job_id: jid.clone(),
            seed: b_slot.seed,
            prompt: prompt_str,
            created_at: Utc::now(),
            was_repair,
        });
        b_slot.active_job_id = Some(jid.clone());
        b_slot.dirty = SegmentDirtyState::Clean;
        project.updated_at = Utc::now();
        forge_store.save_project(&project)?;
        rendered_bridges.push((project.bridges[k].id.clone(), jid));
    }

    // 3. Optionally assemble zero-drift master cut via `craft_video` (`craft-segcache` reuses all untouched takes!)
    let (timeline, slot_spans) = build_master_video_timeline(&project)?;
    let assembled_master_job_id = if assemble_master {
        let master_job = render_timeline(library, job_store, &library.root, &timeline, None)?;
        let mid = master_job.job_id.0;
        project.assembled_master_job_id = Some(mid.clone());
        project.updated_at = Utc::now();
        forge_store.save_project(&project)?;
        Some(mid)
    } else {
        project.assembled_master_job_id.clone()
    };

    Ok(VideoForgeRenderReport {
        project_id: project.id,
        rendered_source_jobs: rendered_sources,
        rendered_bridge_jobs: rendered_bridges,
        assembled_master_job_id,
        slot_spans,
    })
}

fn resolve_chain_media_ref(raw: &str, library_root: &Path) -> Result<MediaRef> {
    let trimmed = raw.trim();
    if let Some((job_id, idx)) = parse_library_ref(trimmed) {
        let path = resolve_job_asset(library_root, &job_id, idx).ok_or_else(|| {
            Error::JobNotFound(format!(
                "Video-Forge library asset not found: {job_id}#{idx}"
            ))
        })?;
        return Ok(MediaRef::Path {
            path: path.to_string_lossy().into_owned(),
        });
    }
    if trimmed.starts_with("library:") {
        return Err(Error::invalid_mode(format!(
            "invalid library reference in Video-Forge project: '{trimmed}'"
        )));
    }
    Ok(MediaRef::from_user_input(trimmed))
}

fn resolve_chain_audio_ref(raw: &str, library_root: &Path) -> Result<AudioReference> {
    let trimmed = raw.trim();
    if AudioReference::looks_like_media(trimmed) {
        Ok(AudioReference::Media(resolve_chain_media_ref(
            trimmed,
            library_root,
        )?))
    } else {
        Ok(AudioReference::VoiceId(trimmed.to_string()))
    }
}

fn build_bridge_seam_mask_spec(
    window_frames: usize,
    editable_tail: usize,
    editable_head: usize,
    dirty: SegmentDirtyState,
    lock_all_audio: bool,
) -> H3SeamMaskSpec {
    let w = floor_h3_frames(window_frames);
    let half = w / 2;
    match dirty {
        // Non-cascading half-bridge repair: lock the untouched half completely (`editable_tail = editable_head = 0`)!
        SegmentDirtyState::DirtyRepair {
            repair_left_a: true,
            repair_right_b: false,
        } => H3SeamMaskSpec {
            window_frames: w,
            locked_prefix_frames: 5,
            ramp_prefix_frames: 12,
            locked_suffix_frames: half.saturating_sub(8),
            ramp_suffix_frames: 8,
            lock_all_audio,
        },
        SegmentDirtyState::DirtyRepair {
            repair_left_a: false,
            repair_right_b: true,
        } => H3SeamMaskSpec {
            window_frames: w,
            locked_prefix_frames: half.saturating_sub(8),
            ramp_prefix_frames: 8,
            locked_suffix_frames: 5,
            ramp_suffix_frames: 12,
            lock_all_audio,
        },
        _ => H3SeamMaskSpec {
            window_frames: w,
            locked_prefix_frames: 5,
            ramp_prefix_frames: editable_tail.clamp(4, 22),
            locked_suffix_frames: 5,
            ramp_suffix_frames: editable_head.clamp(4, 22),
            lock_all_audio,
        },
    }
}

fn slice_video_clip_mp4(
    src: &Path,
    start_or_sseof_s: Option<f64>,
    dur_s: f64,
    out_mp4: &Path,
) -> Result<()> {
    let mut args: Vec<OsString> = ["-nostdin", "-y", "-hide_banner", "-loglevel", "error"]
        .into_iter()
        .map(OsString::from)
        .collect();
    if let Some(s) = start_or_sseof_s {
        if s < 0.0 {
            args.push(OsString::from("-sseof"));
            args.push(OsString::from(format!("{s:.4}")));
        } else if s > 0.0 {
            args.push(OsString::from("-ss"));
            args.push(OsString::from(format!("{s:.4}")));
        }
    }
    args.push(OsString::from("-i"));
    args.push(src.as_os_str().to_os_string());
    args.extend(
        [
            "-t",
            &format!("{dur_s:.4}"),
            "-c:v",
            "libx264",
            "-preset",
            "fast",
            "-crf",
            "14",
            "-pix_fmt",
            "yuv420p",
            "-an",
        ]
        .into_iter()
        .map(OsString::from),
    );
    args.push(out_mp4.as_os_str().to_os_string());
    let out = crate::subprocess::run_ffmpeg_bounded(
        args,
        Duration::from_secs(120),
        crate::subprocess::DEFAULT_MAX_STDOUT_BYTES,
    )?;
    if !out.status.success() {
        return Err(Error::other(format!(
            "ffmpeg clip slice failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    Ok(())
}

fn concat_two_half_clips_mp4(
    path_a: &Path,
    path_b: &Path,
    half_s: f64,
    out_mp4: &Path,
) -> Result<()> {
    let filter = "[0:v]fps=24,format=yuv420p[va];[1:v]fps=24,scale=rw:rh,format=yuv420p[vb];[va][vb]concat=n=2:v=1:a=0[vout]";
    // Probe A dimensions so B scales cleanly to match A
    let probe_a = probe_media(path_a)?;
    let w = probe_a.width.max(64);
    let h = probe_a.height.max(64);
    let filter_exact = filter.replace("rw:rh", &format!("{w}:{h}"));
    let args: Vec<OsString> = vec![
        OsString::from("-nostdin"),
        OsString::from("-y"),
        OsString::from("-hide_banner"),
        OsString::from("-loglevel"),
        OsString::from("error"),
        OsString::from("-sseof"),
        OsString::from(format!("-{half_s:.4}")),
        OsString::from("-t"),
        OsString::from(format!("{half_s:.4}")),
        OsString::from("-i"),
        path_a.as_os_str().to_os_string(),
        OsString::from("-t"),
        OsString::from(format!("{half_s:.4}")),
        OsString::from("-i"),
        path_b.as_os_str().to_os_string(),
        OsString::from("-filter_complex"),
        OsString::from(filter_exact),
        OsString::from("-map"),
        OsString::from("[vout]"),
        OsString::from("-c:v"),
        OsString::from("libx264"),
        OsString::from("-preset"),
        OsString::from("fast"),
        OsString::from("-crf"),
        OsString::from("14"),
        out_mp4.as_os_str().to_os_string(),
    ];
    let out = crate::subprocess::run_ffmpeg_bounded(
        args,
        Duration::from_secs(120),
        crate::subprocess::DEFAULT_MAX_STDOUT_BYTES,
    )?;
    if !out.status.success() {
        return Err(Error::other(format!(
            "ffmpeg seam window concat failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seed_clean_3_clip_project(store: &VideoForgeStore) -> VideoForgeProject {
        let mut p = store
            .create_project(VideoForgeCreateRequest {
                name: "Neon Cathedral".into(),
                model: Some("minimax-h3-omni".into()),
                aspect_ratio: Some("16:9".into()),
                resolution: Some("768p".into()),
                bridge_strategy: VideoForgeBridgeStrategy::LatentMaskSeam,
                loop_all: false,
                window_frames: Some(124),
                bridge_frames: Some(73),
                context_frames: Some(22),
                endpoint_inset_frames: 0,
                loras: Vec::new(),
                lora_trigger: None,
                shared_audio_prompt: None,
                master_audio_job_id: Some("01JSONGMASTER0000000000000".into()),
                song_start_seconds: 12.0,
                audio_mode: Some(H3AudioMode::LockSource),
                sigma_preset: None,
                base_seed: Some(1000),
                sources: (0..3)
                    .map(|i| VideoForgeCreateSourceInput {
                        label: Some(format!("Shot {}", i + 1)),
                        anchor_media: None,
                        last_frame_media: None,
                        existing_video_job_id: Some(format!("01JSRC0000000000000000000{i}")),
                        reference_images: Vec::new(),
                        reference_videos: Vec::new(),
                        reference_audios: Vec::new(),
                        user_guidance: Some(format!("Original guidance {i}")),
                        prompt: Some(format!("Prompt {i}")),
                        frames: Some(124),
                        seed: Some(1000 + i as u64),
                    })
                    .collect(),
            })
            .unwrap();

        for (k, b) in p.bridges.iter_mut().enumerate() {
            b.active_job_id = Some(format!("01JBRG0000000000000000000{k}"));
            b.dirty = SegmentDirtyState::Clean;
        }
        p.assembled_master_job_id = Some("01JMASTER00000000000000000".into());
        store.save_project(&p).unwrap();
        p
    }

    #[test]
    fn selective_reroll_repairs_only_neighbor_half_bridges_without_cascading_and_maps_timeline_notes(
    ) {
        let dir = tempfile::tempdir().unwrap();
        let store = VideoForgeStore::open(dir.path().join("vf")).unwrap();
        let mut p = seed_clean_3_clip_project(&store);

        let spans = compute_planned_slot_spans(&p);
        assert_eq!(spans.len(), 5); // source:0, bridge:0, source:1, bridge:1, source:2
                                    // Locate midpoint of source:1 on master clock!
        let s1_span = spans.iter().find(|s| s.slot_id == "source:1").unwrap();
        let cue_time = 0.5 * (s1_span.master_start_s + s1_span.master_end_s);

        let old_s1_seed = p.sources[1].seed;
        let plan = plan_selective_reroll(
            &mut p,
            &[],
            &[TimelineNote {
                item_id: "master".into(),
                time_s: cue_time,
                text: "tighten hand silhouette on copper rail".into(),
            }],
            "screening-rev-1",
        )
        .expect("plan_selective_reroll");

        // Only source:1 is DirtyFull!
        assert_eq!(plan.full_reroll_slots, vec!["source:1".to_string()]);
        assert_ne!(p.sources[1].seed, old_s1_seed);
        assert!(p.sources[1]
            .user_guidance
            .as_deref()
            .unwrap()
            .contains("tighten hand silhouette"));

        // Neighboring source:0 and source:2 MUST remain 100% Clean (ZERO cascade!)
        assert_eq!(p.sources[0].dirty, SegmentDirtyState::Clean);
        assert_eq!(p.sources[2].dirty, SegmentDirtyState::Clean);
        assert_eq!(
            plan.untouched_clean_slots,
            vec!["source:0".to_string(), "source:2".to_string()]
        );

        // bridge:0 repairs ONLY its right ("b") side; bridge:1 repairs ONLY its left ("a") side!
        assert_eq!(
            p.bridges[0].dirty,
            SegmentDirtyState::DirtyRepair {
                repair_left_a: false,
                repair_right_b: true,
            }
        );
        assert_eq!(
            p.bridges[1].dirty,
            SegmentDirtyState::DirtyRepair {
                repair_left_a: true,
                repair_right_b: false,
            }
        );
    }

    #[test]
    fn single_bridge_reroll_is_100_percent_isolated_and_checkpoints_rollback_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let store = VideoForgeStore::open(dir.path().join("vf")).unwrap();
        let mut p = seed_clean_3_clip_project(&store);
        let chk = store
            .create_checkpoint(&p.id, "before-bridge-reroll")
            .unwrap();

        let plan = plan_selective_reroll(&mut p, &["bridge:0".into()], &[], "salt-b0").unwrap();
        assert_eq!(plan.full_reroll_slots, vec!["bridge:0".to_string()]);
        assert!(plan.non_cascading_repair_bridges.is_empty());
        assert_eq!(p.sources[0].dirty, SegmentDirtyState::Clean);
        assert_eq!(p.sources[1].dirty, SegmentDirtyState::Clean);
        assert_eq!(p.bridges[1].dirty, SegmentDirtyState::Clean);
        store.save_project(&p).unwrap();

        let rolled_back = store
            .rollback_checkpoint(&p.id, &chk.checkpoint_id)
            .unwrap();
        assert_eq!(rolled_back.bridges[0].dirty, SegmentDirtyState::Clean);
        assert_eq!(
            rolled_back.assembled_master_job_id.as_deref(),
            Some("01JMASTER00000000000000000")
        );

        // Verify master VideoTimeline generation mutes clip audio when master_audio_job_id is set!
        let (tl, _) = build_master_video_timeline(&rolled_back).unwrap();
        assert_eq!(tl.clips.len(), 5);
        assert!(tl.clips.iter().all(|c| c.gain_db == -96.0));
        assert_eq!(
            tl.music.as_ref().unwrap().job_id,
            "01JSONGMASTER0000000000000"
        );
        assert_eq!(tl.music.as_ref().unwrap().in_s, 12.0);
    }

    #[test]
    fn resolve_chain_media_ref_expands_library_refs_and_rejects_missing_library_jobs() {
        let dir = tempfile::tempdir().unwrap();
        let asset_dir = dir.path().join("2026/12/26/01MASV7XQ8Z0YJ67TDF5ZVV36C");
        std::fs::create_dir_all(&asset_dir).unwrap();
        let png = asset_dir.join("00.png");
        std::fs::write(&png, b"png").unwrap();

        let resolved =
            resolve_chain_media_ref("library:01MASV7XQ8Z0YJ67TDF5ZVV36C", dir.path()).unwrap();
        assert_eq!(
            resolved,
            MediaRef::Path {
                path: png.to_string_lossy().into_owned(),
            }
        );

        let aud =
            resolve_chain_audio_ref("library:01MASV7XQ8Z0YJ67TDF5ZVV36C#0", dir.path()).unwrap();
        assert_eq!(
            aud,
            AudioReference::Media(MediaRef::Path {
                path: png.to_string_lossy().into_owned(),
            })
        );

        assert!(resolve_chain_media_ref("library:01MISSINGJOB0000000000000", dir.path()).is_err());
        assert!(resolve_chain_media_ref("library:../escape", dir.path()).is_err());
    }
}
