//! Shared domain types.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use ulid::Ulid;

use crate::error::{Error, Result};

/// Local primary job identifier (ULID string).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct JobId(pub String);

impl JobId {
    pub fn new() -> Self {
        Self(Ulid::new().to_string())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Default for JobId {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Display for JobId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AssetId(pub String);

impl AssetId {
    pub fn new() -> Self {
        Self(Ulid::new().to_string())
    }
}

impl Default for AssetId {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Display for AssetId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    Pending,
    Running,
    Done,
    Failed,
    Expired,
    Cancelled,
}

impl JobStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Running => "running",
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Expired => "expired",
            Self::Cancelled => "cancelled",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobMode {
    ImageGenerate,
    ImageEdit,
    VideoGenerate,
    VideoEdit,
    VideoExtend,
    /// Speech / Text-to-Speech synthesis.
    SpeechGenerate,
    /// Open-weight full-song / instrumental music generation.
    MusicGenerate,
    /// Open-weight sound effects, foley, risers & ambient beds.
    SfxGenerate,
    /// Local craft export / library import (no upstream).
    CraftExport,
}

impl JobMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ImageGenerate => "image_generate",
            Self::ImageEdit => "image_edit",
            Self::VideoGenerate => "video_generate",
            Self::VideoEdit => "video_edit",
            Self::VideoExtend => "video_extend",
            Self::SpeechGenerate => "speech_generate",
            Self::MusicGenerate => "music_generate",
            Self::SfxGenerate => "sfx_generate",
            Self::CraftExport => "craft_export",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssetKind {
    Image,
    Video,
    /// Imported audio (music beds, Sonus tracks) — never produced upstream.
    Audio,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Asset {
    pub id: AssetId,
    pub kind: AssetKind,
    /// Absolute path on the node filesystem (if downloaded).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_path: Option<String>,
    /// Node-relative HTTP path when served (`/v1/library/{id}/content`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content_url: Option<String>,
    /// Ephemeral upstream URL (may expire).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upstream_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub public_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsageInfo {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub estimated_usd: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upstream_ticks: Option<i64>,
}

/// Stable agent-facing response envelope.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobResult {
    pub ok: bool,
    pub job_id: JobId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upstream_request_id: Option<String>,
    pub status: JobStatus,
    pub mode: JobMode,
    pub model: String,
    #[serde(default)]
    pub assets: Vec<Asset>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<UsageInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_type: Option<String>,
    pub created_at: DateTime<Utc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<DateTime<Utc>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
}

impl JobResult {
    /// A freshly-accepted job that hasn't produced anything yet (the async
    /// craft flow returns this row immediately; the render task finalizes it).
    pub fn pending(
        job_id: JobId,
        mode: JobMode,
        model: impl Into<String>,
        prompt: Option<String>,
    ) -> Self {
        Self {
            ok: true,
            job_id,
            upstream_request_id: None,
            status: JobStatus::Pending,
            mode,
            model: model.into(),
            assets: vec![],
            usage: None,
            error: None,
            error_type: None,
            created_at: Utc::now(),
            completed_at: None,
            prompt,
        }
    }

    pub fn failure(
        job_id: JobId,
        mode: JobMode,
        model: impl Into<String>,
        error_type: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            ok: false,
            job_id,
            upstream_request_id: None,
            status: JobStatus::Failed,
            mode,
            model: model.into(),
            assets: vec![],
            usage: None,
            error: Some(message.into()),
            error_type: Some(error_type.into()),
            created_at: Utc::now(),
            completed_at: Some(Utc::now()),
            prompt: None,
        }
    }
}

/// Media input reference accepted by the core.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum MediaRef {
    Url {
        url: String,
    },
    FileId {
        file_id: String,
    },
    /// Local filesystem path (read + encode by the node).
    Path {
        path: String,
    },
}

impl MediaRef {
    pub fn from_user_input(s: &str) -> Self {
        let t = s.trim();
        if t.starts_with("file_") {
            Self::FileId {
                file_id: t.to_string(),
            }
        } else if t.starts_with("http://") || t.starts_with("https://") || t.starts_with("data:") {
            Self::Url { url: t.to_string() }
        } else {
            Self::Path {
                path: t.to_string(),
            }
        }
    }

    /// Parse a media ref from a NETWORK or agent caller.
    ///
    /// Unlike `from_user_input`, this never yields a local-filesystem `Path`.
    /// Accepting a bare path from a remote / token-authenticated caller would let it
    /// read arbitrary node-local files (which the client then base64-encodes and
    /// ships upstream) — the highest-severity finding of the 2026-07-28 audit. Bare
    /// paths are rejected; callers must pass a `data:` URL, an `http(s):` URL, or an
    /// xAI `file_…` id. Keep `from_user_input` (which accepts local paths) for the
    /// local CLI only.
    pub fn from_remote_input(s: &str) -> Result<Self> {
        let t = s.trim();
        if t.is_empty() {
            return Err(Error::forbidden("empty media reference"));
        }
        if t.starts_with("file_") {
            Ok(Self::FileId {
                file_id: t.to_string(),
            })
        } else if t.starts_with("http://") || t.starts_with("https://") || t.starts_with("data:") {
            Ok(Self::Url { url: t.to_string() })
        } else {
            Err(Error::forbidden(format!(
                "local filesystem paths are not accepted from remote callers; \
                 use library:{{job_id}} for a node-library asset, a data: URL, \
                 an http(s) URL, or an xAI file_… id (got: {})",
                t.chars().take(40).collect::<String>()
            )))
        }
    }
}

/// Audio reference accepted on video generation requests.
///
/// Supports BOTH xAI Video 1.5 preset voice names (`eve`, `ara`, `leo`, …) AND
/// real audio media clips (`library:{job_id}`, `http(s)://…`, `data:…`, local files)
/// used by MiniMax H3 (`Ref2VA` & `Lip-Sync`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AudioReference {
    /// Preset voice identifier (xAI Video 1.5 `reference_audios`).
    VoiceId(String),
    /// Concrete audio clip reference (MiniMax H3 `Ref2VA` / `Lip-Sync`).
    Media(MediaRef),
}

impl AudioReference {
    /// Heuristic distinguishing a media reference (`library:`, URL, path, audio filename)
    /// from a bare preset voice slug (`eve`, `ara`, `leo`).
    pub fn looks_like_media(s: &str) -> bool {
        let t = s.trim();
        if t.starts_with("library:")
            || t.starts_with("http://")
            || t.starts_with("https://")
            || t.starts_with("data:")
            || t.starts_with("file_")
            || t.contains('/')
            || t.contains('\\')
        {
            return true;
        }
        if let Some((_, ext)) = t.rsplit_once('.') {
            let ext_l = ext.to_ascii_lowercase();
            return matches!(
                ext_l.as_str(),
                "wav" | "mp3" | "flac" | "ogg" | "m4a" | "aac" | "opus" | "mp4" | "webm" | "mov"
            );
        }
        false
    }

    /// Parse a local CLI / trusted user audio reference (local paths allowed).
    pub fn from_user_input(s: &str) -> Result<Self> {
        let t = s.trim();
        if t.is_empty() {
            return Err(Error::invalid_mode("audio reference must be non-empty"));
        }
        if Self::looks_like_media(t) {
            Ok(Self::Media(MediaRef::from_user_input(t)))
        } else {
            Ok(Self::VoiceId(crate::models::parse_voice_id(t)?))
        }
    }

    /// Parse a network / MCP caller audio reference (local filesystem paths forbidden).
    pub fn from_remote_input(s: &str) -> Result<Self> {
        let t = s.trim();
        if t.is_empty() {
            return Err(Error::invalid_mode("audio reference must be non-empty"));
        }
        if Self::looks_like_media(t) {
            Ok(Self::Media(MediaRef::from_remote_input(t)?))
        } else {
            Ok(Self::VoiceId(crate::models::parse_voice_id(t)?))
        }
    }

    pub fn as_voice_id(&self) -> Option<&str> {
        match self {
            Self::VoiceId(v) => Some(v.as_str()),
            Self::Media(_) => None,
        }
    }

    pub fn as_media(&self) -> Option<&MediaRef> {
        match self {
            Self::Media(m) => Some(m),
            Self::VoiceId(_) => None,
        }
    }
}

/// Visual Forge Mk2 / ControlNet conditioning modality for open video models
/// (`wan-vace-14b` and `minimax-h3-omni` with `MiniMax-H3-Fun-Controlnet-Union`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ControlType {
    Canny,
    Edges,
    Depth,
    Flow,
    Pose,
    Inpaint,
}

impl ControlType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Canny => "canny",
            Self::Edges => "edges",
            Self::Depth => "depth",
            Self::Flow => "flow",
            Self::Pose => "pose",
            Self::Inpaint => "inpaint",
        }
    }

    pub fn parse(s: &str) -> crate::error::Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "canny" => Ok(Self::Canny),
            "edges" | "edge" | "sobel" | "hed" => Ok(Self::Edges),
            "depth" | "z" | "zdepth" | "z_depth" => Ok(Self::Depth),
            "flow" | "optical_flow" | "motion" => Ok(Self::Flow),
            "pose" | "openpose" | "skeleton" => Ok(Self::Pose),
            "inpaint" | "mask" => Ok(Self::Inpaint),
            other => Err(crate::error::Error::invalid_mode(format!(
                "unknown control_type '{other}' (expected canny, edges, depth, flow, pose, or inpaint)"
            ))),
        }
    }

    /// True when nearest-neighbor spatial/temporal resampling is required so sharp
    /// line contours or Z-depth silhouettes are never smeared by optical interpolation.
    pub fn prefers_nearest_sampling(self) -> bool {
        matches!(
            self,
            Self::Canny | Self::Edges | Self::Depth | Self::Inpaint
        )
    }
}

impl std::fmt::Display for ControlType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Unified Visual Forge Mk2 5-pass -> Open Video ControlBridge conditioning payload.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ControlConditioning {
    /// Conditioning modality (`canny`, `edges`, `depth`, `flow`, `pose`, `inpaint`).
    pub control_type: ControlType,
    /// `library:{job_id}` or path/URL pointing to a Visual Forge Mk2 pass or Blender guide.
    pub control_reference: MediaRef,
    /// Optional source video (e.g., Visual Forge `beauty.mp4`) for V2V restyle/inpaint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_reference: Option<MediaRef>,
    /// Optional static PNG or temporal mask video (supports `beauty_alpha.webm` auto-conversion).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mask_reference: Option<MediaRef>,
    /// Conditioning strength (`0.0` bypasses; default `1.0`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub control_context_scale: Option<f32>,
}

/// Maximum number of beat-pinned `timeline_guides` entries accepted by `vLLM-Omni` MiniMax H3.
pub const MAX_H3_TIMELINE_GUIDES: usize = 8;
/// Maximum zero-based `upload_index` for `vLLM-Omni` MiniMax H3 `timeline_guides` (16 uploads).
pub const MAX_H3_TIMELINE_UPLOADS: u32 = 16;
/// Maximum dynamic LoRA adapters stackable in a single `vLLM-Omni` `/v1/videos` request.
pub const MAX_H3_REQUEST_LORAS: usize = 8;

/// Zero-based index into attached `-F "guide_files=@..."` multipart uploads on `vLLM-Omni` H3.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimelineUploadSlot {
    pub upload_index: u32,
}

/// Beat-pinned or two-sided clip seam guide for self-hosted `vLLM-Omni 0.34+` MiniMax H3.
///
/// Upstream `vLLM-Omni` (`videos_api.md#minimax-h3-timeline-guides`) accepts signed 24 fps
/// `frame_index` values (e.g. `0`, `36`, or `-22` for tail clip anchoring) referencing
/// `-F "guide_files=@..."` uploads across `image`, `video`, and/or `audio` modalities.
/// Legacy `{ "frame_index": 48, "upload_index": 1 }` payloads are transparently promoted to `image`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimelineGuide {
    /// Signed target video frame index at 24 fps (negative anchors from end of window, e.g. `-22`).
    pub frame_index: i32,
    /// Legacy flat image upload index (auto-promoted to `image` when modality fields are omitted).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upload_index: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<TimelineUploadSlot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video: Option<TimelineUploadSlot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio: Option<TimelineUploadSlot>,
}

impl TimelineGuide {
    pub const fn image(frame_index: i32, upload_index: u32) -> Self {
        Self {
            frame_index,
            upload_index: None,
            image: Some(TimelineUploadSlot { upload_index }),
            video: None,
            audio: None,
        }
    }

    pub const fn video_audio(
        frame_index: i32,
        video_upload_index: u32,
        audio_upload_index: Option<u32>,
    ) -> Self {
        Self {
            frame_index,
            upload_index: None,
            image: None,
            video: Some(TimelineUploadSlot {
                upload_index: video_upload_index,
            }),
            audio: match audio_upload_index {
                Some(idx) => Some(TimelineUploadSlot { upload_index: idx }),
                None => None,
            },
        }
    }

    /// Normalize legacy `upload_index` into `image` and validate all `upload_index < 16` bounds.
    pub fn normalized(&self) -> Result<Self> {
        let mut out = *self;
        if out.image.is_none() && out.video.is_none() && out.audio.is_none() {
            if let Some(legacy) = out.upload_index {
                out.image = Some(TimelineUploadSlot {
                    upload_index: legacy,
                });
            }
        }
        out.upload_index = None;
        if out.image.is_none() && out.video.is_none() && out.audio.is_none() {
            return Err(Error::invalid_mode(format!(
                "timeline_guide at frame {} has no image, video, or audio upload slot",
                self.frame_index
            )));
        }
        for slot in [out.image, out.video, out.audio].into_iter().flatten() {
            if slot.upload_index >= MAX_H3_TIMELINE_UPLOADS {
                return Err(Error::invalid_mode(format!(
                    "timeline_guide upload_index {} exceeds vLLM-Omni H3 limit ({})",
                    slot.upload_index,
                    MAX_H3_TIMELINE_UPLOADS - 1
                )));
            }
        }
        Ok(out)
    }

    /// Maximum `upload_index` referenced across `image`, `video`, and `audio` slots.
    pub fn max_upload_index(&self) -> Option<u32> {
        [
            self.image,
            self.video,
            self.audio,
            self.upload_index
                .map(|u| TimelineUploadSlot { upload_index: u }),
        ]
        .into_iter()
        .flatten()
        .map(|s| s.upload_index)
        .max()
    }

    /// True if this guide references only `image` slots (no `video` or `audio` clip guides).
    pub fn is_image_only(&self) -> bool {
        self.video.is_none()
            && self.audio.is_none()
            && (self.image.is_some() || self.upload_index.is_some())
    }

    /// Serialize strictly to `vLLM-Omni 0.34+` wire format (`{"frame_index": i32, "image": {"upload_index": u32}, ...}`).
    pub fn to_vllm_omni_wire_json(&self) -> Result<serde_json::Value> {
        let norm = self.normalized()?;
        let mut map = serde_json::Map::new();
        map.insert("frame_index".into(), serde_json::json!(norm.frame_index));
        if let Some(img) = norm.image {
            map.insert(
                "image".into(),
                serde_json::json!({ "upload_index": img.upload_index }),
            );
        }
        if let Some(vid) = norm.video {
            map.insert(
                "video".into(),
                serde_json::json!({ "upload_index": vid.upload_index }),
            );
        }
        if let Some(aud) = norm.audio {
            map.insert(
                "audio".into(),
                serde_json::json!({ "upload_index": aud.upload_index }),
            );
        }
        Ok(serde_json::Value::Object(map))
    }

    /// Parse CLI `frame_index:spec` (e.g. `48:1`, `-22:1`, `-22:video=1,audio=2`, or `0:v0,a1`).
    pub fn parse_spec(s: &str) -> Result<Self> {
        let (f_str, rest) = s.trim().split_once(':').ok_or_else(|| {
            Error::invalid_mode(format!(
                "invalid timeline_guide '{s}' (expected 'frame_index:upload_index' or 'frame_index:video=0,audio=1')"
            ))
        })?;
        let frame_index = f_str.trim().parse::<i32>().map_err(|_| {
            Error::invalid_mode(format!("invalid timeline_guide frame_index in '{s}'"))
        })?;
        let rhs = rest.trim();
        if let Ok(idx) = rhs.parse::<u32>() {
            return Self::image(frame_index, idx).normalized();
        }

        let mut image = None;
        let mut video = None;
        let mut audio = None;
        for part in rhs.split([',', '+']) {
            let tok = part.trim();
            if tok.is_empty() {
                continue;
            }
            let (kind, idx_str) = if let Some((k, v)) = tok.split_once('=') {
                (k.trim().to_ascii_lowercase(), v.trim())
            } else if tok.len() >= 2 {
                let (k, v) = tok.split_at(1);
                (k.to_ascii_lowercase(), v.trim())
            } else {
                return Err(Error::invalid_mode(format!(
                    "invalid timeline_guide modality binding '{tok}' in '{s}'"
                )));
            };
            let idx = idx_str.parse::<u32>().map_err(|_| {
                Error::invalid_mode(format!(
                    "invalid timeline_guide upload_index '{idx_str}' in '{s}'"
                ))
            })?;
            match kind.as_str() {
                "i" | "img" | "image" => image = Some(TimelineUploadSlot { upload_index: idx }),
                "v" | "vid" | "video" => video = Some(TimelineUploadSlot { upload_index: idx }),
                "a" | "aud" | "audio" => audio = Some(TimelineUploadSlot { upload_index: idx }),
                _ => {
                    return Err(Error::invalid_mode(format!(
                        "unknown timeline_guide modality '{kind}' in '{s}' (expected image, video, or audio)"
                    )))
                }
            }
        }
        (Self {
            frame_index,
            upload_index: None,
            image,
            video,
            audio,
        })
        .normalized()
    }
}

fn default_one_f32() -> f32 {
    1.0
}

/// Request-time dynamic LoRA adapter specification for `vLLM-Omni` (`-F 'lora=[...]'`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VideoLoraSpec {
    /// Logical adapter slot name (e.g. `"late_mlp"`).
    pub name: String,
    /// Confined leaf `.safetensors` filename inside `{IMAGINARIUM_HOME}/loras/` (or `[minimax_omni] remote_lora_dir`).
    pub filename: String,
    /// Raw adapter scale (`delta = scale * (alpha / rank) * B @ A`; default `1.0`).
    #[serde(default = "default_one_f32")]
    pub scale: f32,
}

impl VideoLoraSpec {
    /// Parse CLI `[name=]filename.safetensors[:scale]` (e.g. `"late_mlp=refiner_2k.safetensors:0.6"` or `"anim2d.safetensors:0.8"`).
    pub fn parse_spec(raw: &str) -> Result<Self> {
        let s = raw.trim();
        if s.is_empty() {
            return Err(Error::invalid_mode("empty LoRA spec"));
        }
        let (left, scale) = if let Some((l, sc_s)) = s.rsplit_once(':') {
            let sc = sc_s.trim().parse::<f32>().map_err(|_| {
                Error::invalid_mode(format!("invalid LoRA scale '{sc_s}' in '{s}'"))
            })?;
            if !sc.is_finite() {
                return Err(Error::invalid_mode("LoRA scale must be finite"));
            }
            (l.trim(), sc)
        } else {
            (s, 1.0)
        };
        let (name, filename) = if let Some((n, f)) = left.split_once('=') {
            (n.trim().to_string(), f.trim().to_string())
        } else {
            let stem = left
                .trim_end_matches(".safetensors")
                .trim_end_matches(".SAFETENSORS");
            (stem.to_string(), left.to_string())
        };
        if name.is_empty() {
            return Err(Error::invalid_mode(format!(
                "LoRA adapter name cannot be empty in '{s}'"
            )));
        }
        let clean_file = crate::video_forge::validate_safe_lora_filename(&filename)?;
        Ok(Self {
            name,
            filename: clean_file,
            scale,
        })
    }
}

/// `vLLM-Omni` MiniMax H3 audio conditioning mode (`extra_params.audio_mode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum H3AudioMode {
    Auto,
    /// Lock uploaded soundtrack latent at clean timestep `1.0` so motion synchronizes to the beat.
    LockSource,
}

impl H3AudioMode {
    pub fn parse(raw: &str) -> Result<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "auto" | "default" => Ok(Self::Auto),
            "lock_source" | "lock-source" | "locked" => Ok(Self::LockSource),
            other => Err(Error::invalid_mode(format!(
                "unknown H3 audio_mode '{other}' (expected auto or lock_source)"
            ))),
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::LockSource => "lock_source",
        }
    }
}

/// `vLLM-Omni` MiniMax H3 ODE solver (`extra_params.sampler`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum H3SamplerKind {
    Euler,
    ResMultistep,
    Heun,
}

impl H3SamplerKind {
    pub fn parse(raw: &str) -> Result<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "euler" | "default" => Ok(Self::Euler),
            "res_multistep" | "res-multistep" => Ok(Self::ResMultistep),
            "heun" => Ok(Self::Heun),
            other => Err(Error::invalid_mode(format!(
                "unknown H3 sampler '{other}' (expected euler, res_multistep, or heun)"
            ))),
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Euler => "euler",
            Self::ResMultistep => "res_multistep",
            Self::Heun => "heun",
        }
    }
}

/// Two-pass fractional `1/256` per-token AdaLN latent-mask seam refinement payload for `vLLM-Omni` H3.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct H3LatentSeamEdit {
    /// Pre-concatenated seam window MP4 (`-F "source_video=@..."`).
    pub source_video: MediaRef,
    /// Optional time-aligned audio WAV (`-F "source_audio=@..."`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_audio: Option<MediaRef>,
    /// Automatic pure-Rust `(1,4,4,4,4)` + `40 Hz` cosine seam ramp specification.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seam_mask_spec: Option<crate::video_forge::H3SeamMaskSpec>,
    /// Optional explicit `[T_v][H_p][W_p]` video noise mask override (`0.0` = preserve, `1.0` = generate).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_video_noise_mask: Option<Vec<Vec<Vec<f32>>>>,
    /// Optional explicit `[T_a]` 40 Hz audio noise mask override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_audio_noise_mask: Option<Vec<f32>>,
}

/// Advanced self-hosted `vLLM-Omni 0.34+` (`:8813`) options for MiniMax H3 & open-video pipelines.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct H3OmniOptions {
    /// Dynamic request-time LoRA stack (`-F 'lora=[...]'`, max 8 entries).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub loras: Vec<VideoLoraSpec>,
    /// Dedicated `-F "guide_files=@..."` media uploads referenced by `timeline_guides`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub guide_files: Vec<MediaRef>,
    /// Continue from a prior `vLLM-Omni` job (`library:{job_id}`, local `job_id`, or raw upstream `video_id`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continue_from: Option<String>,
    /// Continuation overlap frames (`5 + 17k`, default `22`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continue_overlap_frames: Option<u32>,
    /// Audio conditioning mode (`"lock_source"` locks uploaded soundtrack at clean timestep `1.0`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_mode: Option<H3AudioMode>,
    /// Optional per-request `flow_shift` override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flow_shift: Option<f32>,
    /// Optional per-request `audio_flow_shift` override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_flow_shift: Option<f32>,
    /// Optional curated `H3SigmaPreset` (sets `(flow_shift, audio_flow_shift)` when explicit overrides are unset).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sigma_preset: Option<crate::video_forge::H3SigmaPreset>,
    /// Optional explicit `num_inference_steps` override (`1..=100`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub num_inference_steps: Option<u32>,
    /// Optional ODE solver (`euler`, `res_multistep`, `heun`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sampler: Option<H3SamplerKind>,
    /// Optional two-pass fractional `1/256` AdaLN latent-mask seam refinement (`source_video` + `video_noise_mask.json`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seam_edit: Option<H3LatentSeamEdit>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_input_rejects_local_paths() {
        assert!(MediaRef::from_remote_input("/etc/shadow").is_err());
        assert!(MediaRef::from_remote_input("relative/thing.png").is_err());
        assert!(MediaRef::from_remote_input("thing.png").is_err());
        assert!(MediaRef::from_remote_input("   ").is_err());
    }

    #[test]
    fn remote_input_allows_url_data_fileid() {
        assert!(matches!(
            MediaRef::from_remote_input("https://x/y.png"),
            Ok(MediaRef::Url { .. })
        ));
        assert!(matches!(
            MediaRef::from_remote_input("data:image/png;base64,AAAA"),
            Ok(MediaRef::Url { .. })
        ));
        assert!(matches!(
            MediaRef::from_remote_input("file_abc123"),
            Ok(MediaRef::FileId { .. })
        ));
    }

    #[test]
    fn user_input_still_accepts_local_paths() {
        assert!(matches!(
            MediaRef::from_user_input("/tmp/a.png"),
            MediaRef::Path { .. }
        ));
    }

    #[test]
    fn audio_reference_distinguishes_voices_and_media() {
        assert_eq!(
            AudioReference::from_user_input("Eve").unwrap(),
            AudioReference::VoiceId("eve".into())
        );
        assert!(matches!(
            AudioReference::from_remote_input("https://example.com/vox.wav").unwrap(),
            AudioReference::Media(MediaRef::Url { .. })
        ));
        assert!(matches!(
            AudioReference::from_user_input("/tmp/chorus.wav").unwrap(),
            AudioReference::Media(MediaRef::Path { .. })
        ));
        assert!(AudioReference::from_remote_input("/etc/passwd").is_err());
        assert!(AudioReference::from_remote_input("chorus.wav").is_err());
    }

    #[test]
    fn timeline_guide_parses_signed_frames_modalities_and_upload_bounds() {
        let g = TimelineGuide::parse_spec("48:2").unwrap();
        assert_eq!(g.frame_index, 48);
        assert_eq!(g.image.unwrap().upload_index, 2);

        let neg = TimelineGuide::parse_spec("-22:video=1,audio=2").unwrap();
        assert_eq!(neg.frame_index, -22);
        assert_eq!(neg.video.unwrap().upload_index, 1);
        assert_eq!(neg.audio.unwrap().upload_index, 2);
        let wire = neg.to_vllm_omni_wire_json().unwrap();
        assert_eq!(wire["frame_index"], -22);
        assert_eq!(wire["video"]["upload_index"], 1);
        assert_eq!(wire["audio"]["upload_index"], 2);
        assert!(wire.get("upload_index").is_none());

        assert!(TimelineGuide::parse_spec("48:16").is_err());
        assert!(TimelineGuide::parse_spec("bad").is_err());

        let lora = VideoLoraSpec::parse_spec("late_mlp=refiner_2k.safetensors:0.6").unwrap();
        assert_eq!(lora.name, "late_mlp");
        assert_eq!(lora.filename, "refiner_2k.safetensors");
        assert!((lora.scale - 0.6).abs() < 1e-6);
        assert!(VideoLoraSpec::parse_spec("../escape.safetensors:1.0").is_err());
    }
}
