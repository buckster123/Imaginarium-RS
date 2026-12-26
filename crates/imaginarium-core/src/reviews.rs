//! Local LAN Screening Room — SQLite-backed human-in-the-loop review sessions.
//!
//! Stores review batches (audio takes, video cuts, images, markdown storyboards) in the
//! shared Imaginarium SQLite database so CLI, MCP, and `imaginarium-server` stay in lockstep
//! without external services or cloud APIs.

use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use chrono::{DateTime, Utc};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use ulid::Ulid;

use crate::error::{Error, Result};
use crate::library::{is_safe_asset_id, mime_for_ext, resolve_job_asset};

pub const REVIEW_LIST_DEFAULT: usize = 20;
pub const REVIEW_LIST_MAX: usize = 100;
const MAX_INLINE_TEXT_BYTES: usize = 512 * 1024;

/// Lifecycle state of a screening review session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewStatus {
    Pending,
    Approved,
    Revise,
    Rejected,
}

impl ReviewStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Approved => "approved",
            Self::Revise => "revise",
            Self::Rejected => "rejected",
        }
    }

    pub fn parse_verdict(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "approved" | "approve" | "go" => Ok(Self::Approved),
            "revise" | "changes" | "feedback" => Ok(Self::Revise),
            "rejected" | "reject" | "no_go" | "no-go" | "nogo" => Ok(Self::Rejected),
            "pending" => Ok(Self::Pending),
            other => Err(Error::invalid_mode(format!(
                "unknown review verdict '{other}' (expected approved, revise, or rejected)"
            ))),
        }
    }

    pub fn is_decided(&self) -> bool {
        !matches!(self, Self::Pending)
    }
}

/// Media/content kind of a single item in a screening batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewItemKind {
    Audio,
    Video,
    Image,
    Markdown,
    Text,
}

impl ReviewItemKind {
    pub fn sniff_from_path(path: &Path) -> Self {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        match ext.as_str() {
            "wav" | "mp3" | "flac" | "ogg" | "opus" | "m4a" | "aac" | "pcm" => Self::Audio,
            "mp4" | "webm" | "mov" | "mkv" | "m4v" => Self::Video,
            "png" | "jpg" | "jpeg" | "webp" | "gif" | "svg" | "bmp" => Self::Image,
            "md" | "markdown" => Self::Markdown,
            _ => Self::Text,
        }
    }

    pub fn parse(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "audio" | "music" | "sfx" | "speech" => Ok(Self::Audio),
            "video" | "clip" | "movie" => Ok(Self::Video),
            "image" | "img" | "photo" | "still" => Ok(Self::Image),
            "markdown" | "md" | "storyboard" | "script" => Ok(Self::Markdown),
            "text" | "txt" | "lyrics" | "note" => Ok(Self::Text),
            other => Err(Error::invalid_mode(format!(
                "unknown review item kind '{other}' (expected audio, video, image, markdown, or text)"
            ))),
        }
    }
}

/// Input specification for a single item when creating a screening review.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateReviewItem {
    /// Stable candidate identifier (auto-generated as `item-1`, `item-2`, ... if omitted).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Human-readable display title shown on the Screening Room card.
    pub label: String,
    /// Optional metadata line (e.g. "32 kHz · 3:00 · seed 200 · $0.09").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    /// Optional section group header (e.g. "Track 1: Glass Meridian").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// Explicit kind override; auto-detected from file extension or inline text when omitted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<ReviewItemKind>,
    /// Optional source: `library:{job_id}`, `library:{job_id}#N`, or absolute local file path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Optional inline markdown/lyrics/text body.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inline_text: Option<String>,
    /// Optional collapsible notes/lyrics/prompt text attached to a media item.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

/// Resolved, persisted screening item.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReviewItem {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    pub kind: ReviewItemKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library_ref: Option<String>,
    /// Resolved local filesystem path (never serialized over unauthenticated APIs when not needed;
    /// still kept in SQLite so the server streams ONLY explicitly registered paths).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inline_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

/// Request to create a new screening batch.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateReviewRequest {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question: Option<String>,
    #[serde(default = "default_true")]
    pub allow_multi_select: bool,
    pub items: Vec<CreateReviewItem>,
}

fn default_true() -> bool {
    true
}

/// Timestamped human feedback cue anchored to a playback position in a video or audio item.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimelineNote {
    /// Candidate item identifier (`ReviewItem.id`).
    #[serde(default)]
    pub item_id: String,
    /// Playback position in seconds (`>= 0.0`).
    #[serde(alias = "timestamp_s")]
    pub time_s: f64,
    /// Feedback text recorded at this timestamp.
    #[serde(alias = "note")]
    pub text: String,
}

/// Human verdict recorded from the Screening Room UI (or API).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReviewDecision {
    pub verdict: ReviewStatus,
    #[serde(default)]
    pub selected_ids: Vec<String>,
    /// Candidate items flagged "Save this shader / look to Rolodex" by the reviewer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub saved_shader_ids: Vec<String>,
    /// Timestamped playback cue notes recorded while auditioning video/audio items.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub timeline_notes: Vec<TimelineNote>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub decided_at: DateTime<Utc>,
}

/// Full screening session record.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReviewRecord {
    pub review_id: String,
    pub status: ReviewStatus,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question: Option<String>,
    pub allow_multi_select: bool,
    pub items: Vec<ReviewItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision: Option<ReviewDecision>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Lightweight change stamp used by SSE watchers to detect cross-process CLI/MCP writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewChangeStamp {
    pub count: i64,
    pub latest_updated_at: Option<String>,
}

/// Parse `library:{job_id}` or `library:{job_id}#N` into `(job_id, index)`.
pub fn parse_library_ref(raw: &str) -> Option<(String, u32)> {
    let rest = raw.trim().strip_prefix("library:")?;
    let (id, idx) = match rest.split_once('#') {
        Some((id, idx_str)) => (id, idx_str.parse::<u32>().ok()?),
        None => (rest, 0),
    };
    if !is_safe_asset_id(id) {
        return None;
    }
    Some((id.to_string(), idx))
}

/// Resolve a `CreateReviewItem` source into a `ReviewItem`.
fn resolve_item(
    review_id: &str,
    index: usize,
    item: CreateReviewItem,
    library_root: &Path,
) -> Result<ReviewItem> {
    let id = item
        .id
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("item-{}", index + 1));
    let label = item.label.trim().to_string();
    if label.is_empty() {
        return Err(Error::invalid_mode("review item label cannot be empty"));
    }

    let mut library_ref = None;
    let mut resolved_path: Option<PathBuf> = None;

    if let Some(src) = item
        .source
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if let Some((job_id, asset_idx)) = parse_library_ref(src) {
            let p = resolve_job_asset(library_root, &job_id, asset_idx).ok_or_else(|| {
                Error::invalid_mode(format!("review item '{id}': library ref not found: {src}"))
            })?;
            library_ref = Some(src.to_string());
            resolved_path = Some(p);
        } else {
            let p = PathBuf::from(src);
            if !p.exists() || !p.is_file() {
                return Err(Error::invalid_mode(format!(
                    "review item '{id}': local file not found: {src}"
                )));
            }
            let canon = std::fs::canonicalize(&p).unwrap_or(p);
            resolved_path = Some(canon);
        }
    }

    let kind = match (item.kind, &resolved_path) {
        (Some(k), _) => k,
        (None, Some(p)) => ReviewItemKind::sniff_from_path(p),
        (None, None) => ReviewItemKind::Markdown,
    };

    let mut inline_text = item.inline_text;
    if inline_text.is_none() && matches!(kind, ReviewItemKind::Markdown | ReviewItemKind::Text) {
        if let Some(ref p) = resolved_path {
            let meta = std::fs::metadata(p)?;
            if meta.len() as usize <= MAX_INLINE_TEXT_BYTES {
                inline_text = Some(std::fs::read_to_string(p)?);
            }
        }
    }

    if resolved_path.is_none() && inline_text.as_deref().unwrap_or("").trim().is_empty() {
        return Err(Error::invalid_mode(format!(
            "review item '{id}' must specify either source or inline_text"
        )));
    }

    let mime_type = resolved_path.as_ref().map(|p| {
        p.extension()
            .and_then(|e| e.to_str())
            .map(|e| mime_for_ext(&e.to_ascii_lowercase()).to_string())
            .unwrap_or_else(|| "application/octet-stream".to_string())
    });

    let content_url = resolved_path
        .as_ref()
        .map(|_| format!("/v1/reviews/{review_id}/items/{index}/content"));

    Ok(ReviewItem {
        id,
        label,
        subtitle: item.subtitle,
        group: item.group,
        kind,
        library_ref,
        file_path: resolved_path.map(|p| p.to_string_lossy().into_owned()),
        mime_type,
        content_url,
        inline_text,
        notes: item.notes,
    })
}

/// Returns `true` strictly for loopback and RFC1918 private LAN addresses
/// (`127.0.0.0/8`, `192.168.0.0/16`, `10.0.0.0/8`, `172.16.0.0/12`, `::1`, or IPv4-mapped).
pub fn is_private_lan_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private(),
        IpAddr::V6(v6) => {
            if v6.is_loopback() {
                return true;
            }
            if let Some(v4) = v6.to_ipv4_mapped() {
                return v4.is_loopback() || v4.is_private();
            }
            false
        }
    }
}

/// SQLite-backed store for Screening Room reviews (lives alongside `jobs` in `cfg.db_path()`).
pub struct ReviewStore {
    conn: Mutex<Connection>,
}

impl ReviewStore {
    pub fn open(path: &Path) -> Result<Self> {
        let conn = crate::jobs::open_sqlite_wal(path)?;
        let store = Self {
            conn: Mutex::new(conn),
        };
        store.migrate()?;
        crate::jobs::tighten_private_file_permissions(path);
        Ok(store)
    }

    fn migrate(&self) -> Result<()> {
        let conn = self.conn.lock().map_err(|e| Error::Db(e.to_string()))?;
        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS reviews (
                review_id TEXT PRIMARY KEY,
                status TEXT NOT NULL,
                title TEXT NOT NULL,
                question TEXT,
                allow_multi_select INTEGER NOT NULL DEFAULT 1,
                items_json TEXT NOT NULL,
                decision_json TEXT,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_reviews_created ON reviews(created_at DESC);
            CREATE INDEX IF NOT EXISTS idx_reviews_updated ON reviews(updated_at DESC);
            "#,
        )?;
        Ok(())
    }

    pub fn create(&self, req: CreateReviewRequest, library_root: &Path) -> Result<ReviewRecord> {
        let title = req.title.trim().to_string();
        if title.is_empty() {
            return Err(Error::invalid_mode("review title cannot be empty"));
        }
        if req.items.is_empty() {
            return Err(Error::invalid_mode(
                "review must include at least one item to screen",
            ));
        }

        let review_id = Ulid::new().to_string();
        let mut items = Vec::with_capacity(req.items.len());
        for (idx, raw) in req.items.into_iter().enumerate() {
            items.push(resolve_item(&review_id, idx, raw, library_root)?);
        }

        let now = Utc::now();
        let record = ReviewRecord {
            review_id: review_id.clone(),
            status: ReviewStatus::Pending,
            title,
            question: req.question,
            allow_multi_select: req.allow_multi_select,
            items,
            decision: None,
            created_at: now,
            updated_at: now,
        };

        let items_json = serde_json::to_string(&record.items)?;
        let conn = self.conn.lock().map_err(|e| Error::Db(e.to_string()))?;
        conn.execute(
            r#"
            INSERT INTO reviews (review_id, status, title, question, allow_multi_select, items_json, decision_json, created_at, updated_at)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, ?7, ?8)
            "#,
            params![
                record.review_id,
                record.status.as_str(),
                record.title,
                record.question,
                if record.allow_multi_select { 1i64 } else { 0i64 },
                items_json,
                record.created_at.to_rfc3339(),
                record.updated_at.to_rfc3339(),
            ],
        )?;
        Ok(record)
    }

    pub fn get(&self, review_id: &str) -> Result<Option<ReviewRecord>> {
        let conn = self.conn.lock().map_err(|e| Error::Db(e.to_string()))?;
        let mut stmt = conn.prepare(
            r#"
            SELECT review_id, status, title, question, allow_multi_select, items_json, decision_json, created_at, updated_at
            FROM reviews
            WHERE review_id = ?1
            "#,
        )?;
        let mut rows = stmt.query(params![review_id])?;
        if let Some(row) = rows.next()? {
            Ok(Some(row_to_record(row)?))
        } else {
            Ok(None)
        }
    }

    pub fn list_recent(&self, limit: usize) -> Result<Vec<ReviewRecord>> {
        let limit = match limit {
            0 => REVIEW_LIST_DEFAULT,
            n => n.min(REVIEW_LIST_MAX),
        };
        let conn = self.conn.lock().map_err(|e| Error::Db(e.to_string()))?;
        let mut stmt = conn.prepare(
            r#"
            SELECT review_id, status, title, question, allow_multi_select, items_json, decision_json, created_at, updated_at
            FROM reviews
            ORDER BY created_at DESC
            LIMIT ?1
            "#,
        )?;
        let mut rows = stmt.query(params![limit as i64])?;
        let mut out = Vec::new();
        while let Some(row) = rows.next()? {
            out.push(row_to_record(row)?);
        }
        Ok(out)
    }

    pub fn decide(
        &self,
        review_id: &str,
        verdict: ReviewStatus,
        selected_ids: Vec<String>,
        note: Option<String>,
    ) -> Result<ReviewRecord> {
        self.decide_with_details(
            review_id,
            verdict,
            selected_ids,
            Vec::new(),
            Vec::new(),
            note,
        )
    }

    pub fn decide_with_details(
        &self,
        review_id: &str,
        verdict: ReviewStatus,
        selected_ids: Vec<String>,
        saved_shader_ids: Vec<String>,
        timeline_notes: Vec<TimelineNote>,
        note: Option<String>,
    ) -> Result<ReviewRecord> {
        self.decide_with_options(
            review_id,
            verdict,
            selected_ids,
            saved_shader_ids,
            timeline_notes,
            note,
            false,
        )
    }

    /// Record a Screening Room decision inside an atomic `BEGIN IMMEDIATE` SQLite transaction.
    /// When `merge_existing` is `true`, merges `selected_ids`, `saved_shader_ids`, and
    /// `timeline_notes` with any prior decision so concurrent LAN Co-Op reviewers never
    /// clobber each other's timestamped cues (`M-19`).
    #[allow(clippy::too_many_arguments)]
    pub fn decide_with_options(
        &self,
        review_id: &str,
        verdict: ReviewStatus,
        mut selected_ids: Vec<String>,
        mut saved_shader_ids: Vec<String>,
        mut timeline_notes: Vec<TimelineNote>,
        note: Option<String>,
        merge_existing: bool,
    ) -> Result<ReviewRecord> {
        let conn = self.conn.lock().map_err(|e| Error::Db(e.to_string()))?;
        conn.execute_batch("BEGIN IMMEDIATE;")?;
        let outcome = (|| -> Result<ReviewRecord> {
            let mut stmt = conn.prepare(
                r#"
                SELECT review_id, status, title, question, allow_multi_select, items_json, decision_json, created_at, updated_at
                FROM reviews
                WHERE review_id = ?1
                "#,
            )?;
            let mut rows = stmt.query(params![review_id])?;
            let Some(row) = rows.next()? else {
                return Err(Error::JobNotFound(format!("review not found: {review_id}")));
            };
            let mut rec = row_to_record(row)?;
            drop(rows);
            drop(stmt);

            let now = Utc::now();
            let mut cleaned_note = note.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());

            if merge_existing {
                if let Some(prev) = rec.decision.take() {
                    let mut merged_sel = prev.selected_ids;
                    for sid in selected_ids {
                        if !merged_sel.contains(&sid) {
                            merged_sel.push(sid);
                        }
                    }
                    selected_ids = if rec.allow_multi_select {
                        merged_sel
                    } else {
                        merged_sel.into_iter().last().into_iter().collect()
                    };

                    let mut merged_sh = prev.saved_shader_ids;
                    merged_sh.extend(saved_shader_ids);
                    saved_shader_ids = merged_sh;

                    let mut merged_notes = prev.timeline_notes;
                    merged_notes.extend(timeline_notes);
                    timeline_notes = merged_notes;

                    if let (Some(prev_n), Some(cur_n)) =
                        (prev.note.as_deref(), cleaned_note.as_deref())
                    {
                        if prev_n != cur_n && !cur_n.contains(prev_n) {
                            cleaned_note = Some(format!("{prev_n} | {cur_n}"));
                        }
                    } else if cleaned_note.is_none() {
                        cleaned_note = prev.note;
                    }
                }
            }

            let mut cleaned_selected: Vec<String> = Vec::new();
            for sid in selected_ids {
                let trimmed = sid.trim().to_string();
                if !trimmed.is_empty() && !cleaned_selected.contains(&trimmed) {
                    cleaned_selected.push(trimmed);
                }
            }

            let mut cleaned_shaders: Vec<String> = Vec::new();
            for sid in saved_shader_ids {
                let trimmed = sid.trim().to_string();
                if !trimmed.is_empty() && !cleaned_shaders.contains(&trimmed) {
                    cleaned_shaders.push(trimmed);
                }
            }

            let mut cleaned_timeline: Vec<TimelineNote> = Vec::new();
            for n in timeline_notes {
                let item_id = n.item_id.trim().to_string();
                let text = n.text.trim().to_string();
                if item_id.is_empty() || text.is_empty() || !n.time_s.is_finite() {
                    continue;
                }
                let time_s = (n.time_s.max(0.0) * 100.0).round() / 100.0;
                let cand = TimelineNote {
                    item_id,
                    time_s,
                    text,
                };
                if !cleaned_timeline.contains(&cand) {
                    cleaned_timeline.push(cand);
                }
            }
            cleaned_timeline.sort_by(|a, b| {
                a.item_id
                    .cmp(&b.item_id)
                    .then_with(|| a.time_s.total_cmp(&b.time_s))
            });

            let decision = if verdict == ReviewStatus::Pending {
                None
            } else {
                Some(ReviewDecision {
                    verdict,
                    selected_ids: cleaned_selected,
                    saved_shader_ids: cleaned_shaders,
                    timeline_notes: cleaned_timeline,
                    note: cleaned_note,
                    decided_at: now,
                })
            };
            let decision_json = decision.as_ref().map(serde_json::to_string).transpose()?;
            conn.execute(
                r#"
                UPDATE reviews
                SET status = ?1, decision_json = ?2, updated_at = ?3
                WHERE review_id = ?4
                "#,
                params![verdict.as_str(), decision_json, now.to_rfc3339(), review_id],
            )?;
            rec.status = verdict;
            rec.decision = decision;
            rec.updated_at = now;
            Ok(rec)
        })();

        match outcome {
            Ok(rec) => {
                conn.execute_batch("COMMIT;")?;
                Ok(rec)
            }
            Err(e) => {
                let _ = conn.execute_batch("ROLLBACK;");
                Err(e)
            }
        }
    }

    pub fn delete(&self, review_id: &str) -> Result<bool> {
        let conn = self.conn.lock().map_err(|e| Error::Db(e.to_string()))?;
        let n = conn.execute(
            "DELETE FROM reviews WHERE review_id = ?1",
            params![review_id],
        )?;
        Ok(n > 0)
    }

    pub fn change_stamp(&self) -> Result<ReviewChangeStamp> {
        let conn = self.conn.lock().map_err(|e| Error::Db(e.to_string()))?;
        let (count, latest): (i64, Option<String>) =
            conn.query_row("SELECT COUNT(*), MAX(updated_at) FROM reviews", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
        Ok(ReviewChangeStamp {
            count,
            latest_updated_at: latest,
        })
    }
}

fn row_to_record(row: &rusqlite::Row<'_>) -> Result<ReviewRecord> {
    let review_id: String = row.get(0)?;
    let status_s: String = row.get(1)?;
    let title: String = row.get(2)?;
    let question: Option<String> = row.get(3)?;
    let allow_multi: i64 = row.get(4)?;
    let items_json: String = row.get(5)?;
    let decision_json: Option<String> = row.get(6)?;
    let created_s: String = row.get(7)?;
    let updated_s: String = row.get(8)?;

    let status = ReviewStatus::parse_verdict(&status_s).unwrap_or(ReviewStatus::Pending);
    let items: Vec<ReviewItem> = serde_json::from_str(&items_json)?;
    let decision: Option<ReviewDecision> = decision_json
        .as_deref()
        .map(serde_json::from_str)
        .transpose()?;
    let created_at = DateTime::parse_from_rfc3339(&created_s)
        .map(|t| t.with_timezone(&Utc))
        .unwrap_or_else(|_| Utc::now());
    let updated_at = DateTime::parse_from_rfc3339(&updated_s)
        .map(|t| t.with_timezone(&Utc))
        .unwrap_or(created_at);

    Ok(ReviewRecord {
        review_id,
        status,
        title,
        question,
        allow_multi_select: allow_multi != 0,
        items,
        decision,
        created_at,
        updated_at,
    })
}

/// Strip server-local filesystem paths before sending a review record to LAN browsers.
pub fn redact_for_client(mut rec: ReviewRecord) -> ReviewRecord {
    for item in &mut rec.items {
        item.file_path = None;
    }
    rec
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, Ipv6Addr};

    #[test]
    fn private_lan_ip_guard_blocks_public_addresses() {
        assert!(is_private_lan_ip(IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1))));
        assert!(is_private_lan_ip(IpAddr::V4(Ipv4Addr::new(
            192, 168, 0, 138
        ))));
        assert!(is_private_lan_ip(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 42))));
        assert!(is_private_lan_ip(IpAddr::V4(Ipv4Addr::new(172, 16, 5, 1))));
        assert!(is_private_lan_ip(IpAddr::V6(Ipv6Addr::LOCALHOST)));

        assert!(!is_private_lan_ip(IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8))));
        assert!(!is_private_lan_ip(IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1))));
        assert!(!is_private_lan_ip(IpAddr::V4(Ipv4Addr::new(172, 32, 0, 1))));
    }

    #[test]
    fn review_store_crud_and_decision_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("jobs.db");
        let lib = dir.path().join("library");
        std::fs::create_dir_all(&lib).unwrap();

        let wav = dir.path().join("take1.wav");
        std::fs::write(&wav, b"RIFF0000WAVE").unwrap();
        let md = dir.path().join("storyboard.md");
        std::fs::write(&md, "# Scene 1\nCastor looks at the stars.").unwrap();

        let store = ReviewStore::open(&db).unwrap();
        let created = store
            .create(
                CreateReviewRequest {
                    title: "Audio Shootout".into(),
                    question: Some("Pick the chills winner".into()),
                    allow_multi_select: true,
                    items: vec![
                        CreateReviewItem {
                            id: Some("m3-1".into()),
                            label: "MiniMax Take 1".into(),
                            subtitle: Some("32 kHz · 3:00".into()),
                            group: Some("Glass Meridian".into()),
                            kind: None,
                            source: Some(wav.to_string_lossy().into_owned()),
                            inline_text: None,
                            notes: Some("[Verse]\nCold silver morning".into()),
                        },
                        CreateReviewItem {
                            id: None,
                            label: "Storyboard".into(),
                            subtitle: None,
                            group: None,
                            kind: None,
                            source: Some(md.to_string_lossy().into_owned()),
                            inline_text: None,
                            notes: None,
                        },
                    ],
                },
                &lib,
            )
            .unwrap();

        assert_eq!(created.status, ReviewStatus::Pending);
        assert_eq!(created.items.len(), 2);
        assert_eq!(created.items[0].kind, ReviewItemKind::Audio);
        assert_eq!(created.items[1].kind, ReviewItemKind::Markdown);
        assert!(created.items[1]
            .inline_text
            .as_deref()
            .unwrap()
            .contains("Castor looks at the stars"));

        let decided = store
            .decide(
                &created.review_id,
                ReviewStatus::Approved,
                vec!["m3-1".into()],
                Some("Take 1 hits the chills!".into()),
            )
            .unwrap();
        assert_eq!(decided.status, ReviewStatus::Approved);
        assert_eq!(
            decided.decision.as_ref().unwrap().selected_ids,
            vec!["m3-1"]
        );
        assert_eq!(store.list_recent(10).unwrap().len(), 1);

        let redacted = redact_for_client(decided);
        assert!(redacted.items[0].file_path.is_none());
        assert!(redacted.items[0].content_url.is_some());

        // Round-trip saved_shader_ids + sorted timeline_notes
        let detailed = store
            .decide_with_details(
                &created.review_id,
                ReviewStatus::Revise,
                vec!["m3-1".into()],
                vec!["m3-1".into(), "m3-1".into()],
                vec![
                    TimelineNote {
                        item_id: "m3-1".into(),
                        time_s: 42.346,
                        text: "Kaleidoscope pop is killer here!".into(),
                    },
                    TimelineNote {
                        item_id: "m3-1".into(),
                        time_s: 3.1,
                        text: "Silver threads fade in nicely".into(),
                    },
                ],
                Some("Save shader & trim intro by 1s".into()),
            )
            .unwrap();
        let dec = detailed.decision.as_ref().unwrap();
        assert_eq!(dec.saved_shader_ids, vec!["m3-1"]);
        assert_eq!(dec.timeline_notes.len(), 2);
        assert!((dec.timeline_notes[0].time_s - 3.1).abs() < 1e-6);
        assert!((dec.timeline_notes[1].time_s - 42.35).abs() < 1e-6);

        // Legacy ReviewDecision JSON without new fields still deserializes cleanly
        let legacy_json = r#"{"verdict":"approved","selected_ids":["m3-1"],"note":"ok","decided_at":"2026-12-16T20:00:00Z"}"#;
        let parsed: ReviewDecision = serde_json::from_str(legacy_json).unwrap();
        assert!(parsed.saved_shader_ids.is_empty());
        assert!(parsed.timeline_notes.is_empty());

        // Atomic Co-Op merge preserves earlier reviewer cues & shader bookmarks (`M-19`)
        let merged = store
            .decide_with_options(
                &created.review_id,
                ReviewStatus::Approved,
                vec![],
                vec!["item-2".into()],
                vec![TimelineNote {
                    item_id: "m3-1".into(),
                    time_s: 12.5,
                    text: "Co-op listener #2 loves the chorus drop".into(),
                }],
                Some("Ship it".into()),
                true,
            )
            .unwrap();
        let mdec = merged.decision.as_ref().unwrap();
        assert_eq!(mdec.selected_ids, vec!["m3-1"]);
        assert_eq!(mdec.saved_shader_ids, vec!["m3-1", "item-2"]);
        assert_eq!(mdec.timeline_notes.len(), 3);
        assert!(mdec
            .note
            .as_deref()
            .unwrap_or("")
            .contains("Save shader & trim intro by 1s | Ship it"));
    }
}
