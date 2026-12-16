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

/// Beat-pinned keyframe anchor for self-hosted `vLLM-Omni` MiniMax H3 (`extra_params.timeline_guides`).
///
/// Maps a 24 fps target `frame_index` to a 0-based `upload_index` inside attached `input_references`
/// (up to 8 entries / 16 uploads, compatible with `FastH3-Omni` 8-step `Ref2VA` with `quality=lossless`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimelineGuide {
    /// Zero-based target video frame index at 24 fps.
    pub frame_index: u32,
    /// Zero-based index into attached `input_references` uploads (`0..16`).
    pub upload_index: u32,
}

impl TimelineGuide {
    /// Parse CLI `frame_index:upload_index` (e.g. `48:1`).
    pub fn parse_spec(s: &str) -> Result<Self> {
        let (f_str, u_str) = s.trim().split_once(':').ok_or_else(|| {
            Error::invalid_mode(format!(
                "invalid timeline_guide '{s}' (expected 'frame_index:upload_index', e.g. '48:1')"
            ))
        })?;
        let frame_index = f_str.trim().parse::<u32>().map_err(|_| {
            Error::invalid_mode(format!("invalid timeline_guide frame_index in '{s}'"))
        })?;
        let upload_index = u_str.trim().parse::<u32>().map_err(|_| {
            Error::invalid_mode(format!("invalid timeline_guide upload_index in '{s}'"))
        })?;
        if upload_index >= MAX_H3_TIMELINE_UPLOADS {
            return Err(Error::invalid_mode(format!(
                "timeline_guide upload_index {} exceeds max ({})",
                upload_index,
                MAX_H3_TIMELINE_UPLOADS - 1
            )));
        }
        Ok(Self {
            frame_index,
            upload_index,
        })
    }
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
    fn timeline_guide_parses_and_enforces_upload_bounds() {
        let g = TimelineGuide::parse_spec("48:2").unwrap();
        assert_eq!(g.frame_index, 48);
        assert_eq!(g.upload_index, 2);
        assert!(TimelineGuide::parse_spec("48:16").is_err());
        assert!(TimelineGuide::parse_spec("bad").is_err());
    }
}
