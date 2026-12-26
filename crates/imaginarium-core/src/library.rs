//! Local asset library helpers (download + layout + craft import).

use std::path::{Path, PathBuf};

use chrono::Utc;
use tracing::info;

use crate::error::{Error, Result};
use crate::jobs::JobStore;
use crate::types::{Asset, AssetId, AssetKind, JobId, JobMode, JobResult, JobStatus, MediaRef};

#[derive(Debug, Clone)]
pub struct Library {
    /// Root of the library tree (…/library).
    pub root: PathBuf,
}

impl Library {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// `library/YYYY/MM/DD/<job_id>/`
    pub fn ensure_job_dir(&self, job_id: &JobId) -> Result<PathBuf> {
        let when = Utc::now();
        let dir = self
            .root
            .join(when.format("%Y").to_string())
            .join(when.format("%m").to_string())
            .join(when.format("%d").to_string())
            .join(job_id.as_str());
        std::fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    pub fn write_meta(&self, job_dir: &Path, meta: &impl serde::Serialize) -> Result<PathBuf> {
        let path = job_dir.join("meta.json");
        let body = serde_json::to_vec_pretty(meta)?;
        std::fs::write(&path, body)?;
        Ok(path)
    }

    pub fn write_prompt(&self, job_dir: &Path, prompt: &str) -> Result<PathBuf> {
        let path = job_dir.join("prompt.txt");
        std::fs::write(&path, prompt)?;
        Ok(path)
    }

    /// Node-relative HTTP path for a job asset (`/v1/library/{id}/content`, `?i=` for n>0).
    pub fn content_url(job_id: &JobId, index: usize) -> String {
        if index == 0 {
            format!("/v1/library/{}/content", job_id.as_str())
        } else {
            format!("/v1/library/{}/content?i={index}", job_id.as_str())
        }
    }

    /// Import raw bytes as a new completed library job (Studio+ craft / upload).
    /// `provenance` (when given) is stored under `meta.json`'s `provenance` key —
    /// craft renders record their full timeline + engine/tool versions there.
    #[allow(clippy::too_many_arguments)]
    pub fn import_bytes(
        &self,
        jobs: &JobStore,
        bytes: &[u8],
        filename_hint: &str,
        note: Option<&str>,
        source_job_id: Option<&str>,
        provenance: Option<&serde_json::Value>,
    ) -> Result<JobResult> {
        self.import_bytes_as(
            jobs,
            JobId::new(),
            bytes,
            filename_hint,
            note,
            source_job_id,
            provenance,
        )
    }

    /// `import_bytes` under a caller-supplied job id — the async craft flow
    /// finalizes the pending row it already handed out.
    #[allow(clippy::too_many_arguments)]
    pub fn import_bytes_as(
        &self,
        jobs: &JobStore,
        job_id: JobId,
        bytes: &[u8],
        filename_hint: &str,
        note: Option<&str>,
        source_job_id: Option<&str>,
        provenance: Option<&serde_json::Value>,
    ) -> Result<JobResult> {
        let ext = match extension_from_name(filename_hint)
            .or_else(|| sniff_ext(bytes).map(str::to_string))
        {
            Some(e) => e,
            None => {
                return Err(Error::invalid_mode(format!(
                    "unsupported or unrecognized media format for '{filename_hint}' (allowed: png, jpg, jpeg, webp, gif, svg, mp4, webm, mov, mkv, mp3, wav, flac, ogg, m4a, opus)"
                )));
            }
        };
        let kind = match ext.as_str() {
            "mp4" | "webm" | "mov" | "mkv" => AssetKind::Video,
            "mp3" | "wav" | "flac" | "ogg" | "m4a" | "opus" => AssetKind::Audio,
            _ => AssetKind::Image,
        };
        let dir = self.ensure_job_dir(&job_id)?;
        let file_name = format!("00.{ext}");
        let path = dir.join(&file_name);
        std::fs::write(&path, bytes)?;
        if matches!(kind, AssetKind::Image | AssetKind::Video) && ext != "svg" {
            // Best-effort poster beside the asset; the /thumb route re-tries
            // lazily if this misses (no ffmpeg, malformed bytes, ...).
            let _ = crate::craft_video::generate_thumb(&path, &dir.join("thumb.jpg"));
        }

        let note = note.unwrap_or("craft import");
        let _ = self.write_prompt(&dir, note);
        let mut meta = serde_json::json!({
            "source": "library_import",
            "filename_hint": filename_hint,
            "source_job_id": source_job_id,
            "bytes": bytes.len(),
        });
        if let Some(p) = provenance {
            meta["provenance"] = p.clone();
        }
        let _ = self.write_meta(&dir, &meta);

        let content_url = format!("/v1/library/{}/content", job_id.as_str());
        let result = JobResult {
            ok: true,
            job_id: job_id.clone(),
            upstream_request_id: None,
            status: JobStatus::Done,
            mode: JobMode::CraftExport,
            model: "local-craft".into(),
            assets: vec![Asset {
                id: AssetId::new(),
                kind,
                local_path: Some(path.display().to_string()),
                content_url: Some(content_url),
                upstream_url: None,
                file_id: None,
                public_url: None,
                mime_type: Some(mime_for_ext(&ext).into()),
            }],
            usage: None,
            error: None,
            error_type: None,
            created_at: Utc::now(),
            completed_at: Some(Utc::now()),
            prompt: Some(note.into()),
        };
        jobs.upsert_result(&result)?;
        info!(job_id = %job_id, path = %path.display(), "library import");
        Ok(result)
    }
}

/// True if `id` is a safe library path segment (a job/asset id): non-empty, bounded,
/// and composed only of `[A-Za-z0-9_-]`. Used to guard every `…/{id}/…` filesystem
/// join against path traversal (`..`, `/`, `\`, percent-encoded separators). ULIDs
/// (Crockford base32) satisfy this.
pub fn is_safe_asset_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Parse a `library:{job_id}` / `library:{job_id}#{n}` chain reference — the
/// first-class way for clients (native UI, MCP agents, chained edits) to feed a
/// node-library asset back into generation without downloading + re-encoding it
/// as a data URL. Returns `(job_id, asset_index)`; None when it isn't a library
/// ref at all OR the id/index is malformed (an unsafe id never resolves).
pub fn parse_library_ref(s: &str) -> Option<(String, u32)> {
    let rest = s.trim().strip_prefix("library:")?;
    let (id, idx) = match rest.split_once('#') {
        Some((id, n)) => (id, n.parse::<u32>().ok()?),
        None => (rest, 0),
    };
    if !is_safe_asset_id(id) {
        return None;
    }
    Some((id.to_string(), idx))
}

/// Media extensions the library serves / resolves, preference-ordered
/// (video first — matches the historic first-file behavior; mov/mkv cover
/// craft imports; audio last so mixed dirs keep resolving their visual asset).
const MEDIA_EXTS: &[&str] = &[
    "mp4", "webm", "mov", "mkv", "png", "jpg", "jpeg", "webp", "gif", "svg", "mp3", "wav", "flac",
    "ogg", "m4a", "opus",
];

/// Resolve the `index`-th media asset of a job under the library root
/// (`YYYY/MM/DD/{job_id}/`). Index 0 keeps the historic first-file behavior
/// (incl. the legacy `0.*` names); higher indices address `{index:02}.*` so an
/// n>1 image batch is fully reachable. Traversal-guarded by `is_safe_asset_id`.
pub fn resolve_job_asset(library_root: &Path, job_id: &str, index: u32) -> Option<PathBuf> {
    if !is_safe_asset_id(job_id) {
        return None;
    }
    if !library_root.is_dir() {
        return None;
    }
    for year in std::fs::read_dir(library_root).ok()? {
        let year = year.ok()?.path();
        if !year.is_dir() {
            continue;
        }
        let Ok(months) = std::fs::read_dir(&year) else {
            continue;
        };
        for month in months {
            let Ok(month_entry) = month else {
                continue;
            };
            let month = month_entry.path();
            if !month.is_dir() {
                continue;
            }
            let Ok(days) = std::fs::read_dir(&month) else {
                continue;
            };
            for day in days {
                let Ok(day_entry) = day else {
                    continue;
                };
                let day = day_entry.path();
                if !day.is_dir() {
                    continue;
                }
                let job_dir = day.join(job_id);
                if !job_dir.is_dir() {
                    continue;
                }
                // Exact names first: NN.ext (+ the legacy 0.* forms at index 0).
                for ext in MEDIA_EXTS {
                    let p = job_dir.join(format!("{index:02}.{ext}"));
                    if p.is_file() {
                        return Some(p);
                    }
                }
                if index == 0 {
                    for name in ["0.mp4", "0.png"] {
                        let p = job_dir.join(name);
                        if p.is_file() {
                            return Some(p);
                        }
                    }
                }
                // Fallback: the index-th media file in name order (imports with
                // arbitrary names stay addressable).
                let mut media: Vec<PathBuf> = std::fs::read_dir(&job_dir)
                    .ok()?
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| {
                        p.is_file()
                            // the poster sidecar is never an addressable asset
                            && p.file_name().and_then(|n| n.to_str()) != Some("thumb.jpg")
                            && p.extension()
                                .and_then(|e| e.to_str())
                                .map(|e| MEDIA_EXTS.contains(&e.to_ascii_lowercase().as_str()))
                                .unwrap_or(false)
                    })
                    .collect();
                media.sort();
                return media.into_iter().nth(index as usize);
            }
        }
    }
    None
}

/// Build a MediaRef from a NODE-SIDE input: `library:{job_id}[#n]` resolves to
/// the asset's local path (validated + confined by `resolve_job_asset`), and
/// everything else passes through the strict remote gate (`from_remote_input` —
/// bare filesystem paths stay rejected). This is what the HTTP routes and the
/// MCP local backend call: the ONLY way a remote-supplied string becomes a
/// `MediaRef::Path` is via a validated library id.
pub fn media_from_node_input(s: &str, library_root: &Path) -> Result<MediaRef> {
    if let Some((job_id, idx)) = parse_library_ref(s) {
        let path = resolve_job_asset(library_root, &job_id, idx).ok_or_else(|| {
            Error::other(format!(
                "library asset not found: {job_id}#{idx} (is the job id right, and does it have media?)"
            ))
        })?;
        return Ok(MediaRef::Path {
            path: path.to_string_lossy().into_owned(),
        });
    }
    MediaRef::from_remote_input(s)
}

/// CLI-side variant: `library:` refs resolve exactly like the node input, and
/// anything else keeps the permissive local behavior (bare paths allowed —
/// `from_user_input` is the local CLI's privilege).
pub fn media_from_local_input(s: &str, library_root: &Path) -> MediaRef {
    if let Some((job_id, idx)) = parse_library_ref(s) {
        if let Some(path) = resolve_job_asset(library_root, &job_id, idx) {
            return MediaRef::Path {
                path: path.to_string_lossy().into_owned(),
            };
        }
    }
    MediaRef::from_user_input(s)
}

/// Resolve an audio reference from a network / MCP caller:
/// - `library:{job_id}` / `http(s)://` / `data:` / `file_…` → `AudioReference::Media` (bare paths rejected!)
/// - bare preset voice slug (`eve`, `ara`, `leo`, …) → `AudioReference::VoiceId`
pub fn audio_from_node_input(s: &str, library_root: &Path) -> Result<crate::types::AudioReference> {
    let t = s.trim();
    if t.is_empty() {
        return Err(Error::invalid_mode("audio reference must be non-empty"));
    }
    if crate::types::AudioReference::looks_like_media(t) {
        Ok(crate::types::AudioReference::Media(media_from_node_input(
            t,
            library_root,
        )?))
    } else {
        Ok(crate::types::AudioReference::VoiceId(
            crate::models::parse_voice_id(t)?,
        ))
    }
}

/// CLI-side variant of [`audio_from_node_input`] (allows local audio file paths).
pub fn audio_from_local_input(
    s: &str,
    library_root: &Path,
) -> Result<crate::types::AudioReference> {
    let t = s.trim();
    if t.is_empty() {
        return Err(Error::invalid_mode("audio reference must be non-empty"));
    }
    if crate::types::AudioReference::looks_like_media(t) {
        Ok(crate::types::AudioReference::Media(media_from_local_input(
            t,
            library_root,
        )))
    } else {
        Ok(crate::types::AudioReference::VoiceId(
            crate::models::parse_voice_id(t)?,
        ))
    }
}

const SAFE_IMPORT_EXTS: &[&str] = &[
    "png", "jpg", "jpeg", "webp", "gif", "svg", "mp4", "webm", "mov", "mkv", "mp3", "wav", "flac",
    "ogg", "m4a", "opus",
];

fn extension_from_name(name: &str) -> Option<String> {
    let ext = Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())?;
    if SAFE_IMPORT_EXTS.contains(&ext.as_str()) {
        Some(ext)
    } else {
        None
    }
}

pub fn sniff_ext(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() >= 8 && &bytes[0..8] == b"\x89PNG\r\n\x1a\n" {
        return Some("png");
    }
    if bytes.len() >= 3 && bytes[0] == 0xff && bytes[1] == 0xd8 && bytes[2] == 0xff {
        return Some("jpg");
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("webp");
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE" {
        return Some("wav");
    }
    if bytes.starts_with(b"GIF8") {
        return Some("gif");
    }
    if bytes.starts_with(b"fLaC") {
        return Some("flac");
    }
    if bytes.starts_with(b"OggS") {
        return Some("ogg");
    }
    // mp3: ID3 tag or a bare MPEG frame sync (11 set bits); jpeg's 0xFFD8 is
    // checked above and its second byte fails the 0xE0 mask, so no collision.
    if bytes.starts_with(b"ID3") {
        return Some("mp3");
    }
    if bytes.len() >= 2 && bytes[0] == 0xff && bytes[1] & 0xe0 == 0xe0 {
        return Some("mp3");
    }
    if bytes.windows(4).any(|w| w == b"ftyp") {
        return Some("mp4");
    }
    let trimmed = bytes
        .iter()
        .copied()
        .skip_while(|b| b.is_ascii_whitespace())
        .take(64)
        .collect::<Vec<u8>>();
    if trimmed.starts_with(b"<svg")
        || (trimmed.starts_with(b"<?xml") && bytes.windows(4).any(|w| w == b"<svg"))
    {
        return Some("svg");
    }
    None
}

/// Read `(width, height)` from a lossless PNG IHDR chunk (zero external crates).
/// Returns `None` if `bytes` is not a valid PNG header.
pub fn png_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    const SIG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    if bytes.len() < 24 || bytes[..8] != SIG || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    if w == 0 || h == 0 {
        return None;
    }
    Some((w, h))
}

/// Content type for a library asset extension — the single map shared by
/// imports and the HTTP content route.
pub fn mime_for_ext(ext: &str) -> &'static str {
    match ext {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "mkv" => "video/x-matroska",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "flac" => "audio/flac",
        "ogg" => "audio/ogg",
        "m4a" => "audio/mp4",
        "opus" => "audio/opus",
        _ => "application/octet-stream",
    }
}

/// Maximum bytes streamed when downloading an upstream media URL (`256 MiB`).
pub const DOWNLOAD_URL_MAX_BYTES: usize = 256 * 1024 * 1024;

fn is_disallowed_ssrf_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => {
            let o = v4.octets();
            let is_cgnat = o[0] == 100 && (64..=127).contains(&o[1]);
            let is_benchmark = o[0] == 198 && (o[1] == 18 || o[1] == 19);
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                || v4.is_documentation()
                || o[0] == 0
                || is_cgnat
                || is_benchmark
        }
        std::net::IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_disallowed_ssrf_ip(std::net::IpAddr::V4(v4));
            }
            let seg0 = v6.segments()[0];
            let is_ula = (seg0 & 0xfe00) == 0xfc00;
            let is_link_local = (seg0 & 0xffc0) == 0xfe80;
            v6.is_loopback() || v6.is_unspecified() || v6.is_multicast() || is_ula || is_link_local
        }
    }
}

/// Fetch a caller-supplied `data:` or external `http(s):` media URL safely on the host:
/// - Decodes `data:` URLs inline (capped at `max_bytes`).
/// - Rejects loopback, RFC1918 private LAN, link-local / cloud metadata (`169.254.0.0/16`),
///   CGNAT, and multicast targets, pins resolved `SocketAddr`s with redirects disabled so
///   DNS rebinding and `302 -> 127.0.0.1` SSRF cannot reach local colony services, and
///   streams response chunks up to `max_bytes`.
pub async fn fetch_safe_external_media_url(
    url_str: &str,
    fallback_mime: &str,
    max_bytes: usize,
) -> Result<(Vec<u8>, String)> {
    let trimmed = url_str.trim();
    if trimmed.starts_with("data:") {
        if estimate_b64_decoded_len(trimmed) > max_bytes {
            return Err(Error::invalid_mode(format!(
                "data URL exceeds maximum size ({max_bytes} bytes)"
            )));
        }
        let (bytes, ext) = decode_data_url_or_b64(trimmed)?;
        if bytes.len() > max_bytes {
            return Err(Error::invalid_mode(format!(
                "decoded data URL exceeds maximum size ({max_bytes} bytes)"
            )));
        }
        return Ok((bytes, mime_for_ext(&ext).to_string()));
    }

    let parsed = reqwest::Url::parse(trimmed)
        .map_err(|e| Error::invalid_mode(format!("invalid media URL '{trimmed}': {e}")))?;
    match parsed.scheme() {
        "http" | "https" => {}
        other => {
            return Err(Error::invalid_mode(format!(
                "unsupported media URL scheme '{other}' (expected http, https, data:, or library:{{job_id}})"
            )));
        }
    }
    let host_str = parsed
        .host_str()
        .ok_or_else(|| Error::invalid_mode("media URL missing host"))?
        .to_string();
    let port = parsed
        .port_or_known_default()
        .ok_or_else(|| Error::invalid_mode("media URL missing port"))?;

    let lookup_host = host_str.trim_matches(|c| c == '[' || c == ']').to_string();
    let addrs: Vec<std::net::SocketAddr> = tokio::net::lookup_host((lookup_host.as_str(), port))
        .await
        .map_err(|e| Error::other(format!("resolve media URL host '{lookup_host}': {e}")))?
        .collect();
    if addrs.is_empty() {
        return Err(Error::other(format!(
            "media URL host '{lookup_host}' resolved to zero addresses"
        )));
    }
    for sa in &addrs {
        if is_disallowed_ssrf_ip(sa.ip()) {
            return Err(Error::Forbidden(format!(
                "refusing node-side fetch of internal/private IP '{}' for media URL (import local assets via library:{{job_id}} instead)",
                sa.ip()
            )));
        }
    }

    let mut builder = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(std::time::Duration::from_secs(10))
        .timeout(std::time::Duration::from_secs(90));
    if lookup_host.parse::<std::net::IpAddr>().is_err() {
        builder = builder.resolve_to_addrs(&lookup_host, &addrs);
    }
    let pinned_client = builder
        .build()
        .map_err(|e| Error::other(format!("build SSRF-guarded HTTP client: {e}")))?;

    let mut resp = pinned_client.get(parsed).send().await?;
    if !resp.status().is_success() {
        return Err(Error::Upstream {
            status: resp.status().as_u16(),
            body: format!(
                "failed to fetch external media URL (HTTP {})",
                resp.status()
            ),
        });
    }
    if let Some(cl) = resp.content_length() {
        if cl as usize > max_bytes {
            return Err(Error::invalid_mode(format!(
                "remote media Content-Length ({cl} bytes) exceeds maximum ({max_bytes} bytes)"
            )));
        }
    }
    let mime = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(';').next())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback_mime)
        .to_string();

    let mut buf = Vec::new();
    while let Some(chunk) = resp.chunk().await? {
        if buf.len().saturating_add(chunk.len()) > max_bytes {
            return Err(Error::invalid_mode(format!(
                "remote media response exceeded maximum size ({max_bytes} bytes)"
            )));
        }
        buf.extend_from_slice(&chunk);
    }
    if buf.is_empty() {
        return Err(Error::Upstream {
            status: 200,
            body: "remote media URL returned 0 bytes".into(),
        });
    }
    Ok((buf, mime))
}

/// Download a provider asset URL to `dest` with a bounded streaming byte ceiling (`256 MiB`).
pub async fn download_url(client: &reqwest::Client, url: &str, dest: &Path) -> Result<u64> {
    use std::io::Write as _;
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut resp = client.get(url).send().await?.error_for_status()?;
    if let Some(cl) = resp.content_length() {
        if cl as usize > DOWNLOAD_URL_MAX_BYTES {
            return Err(Error::other(format!(
                "upstream download Content-Length ({cl} bytes) exceeds {} MiB limit",
                DOWNLOAD_URL_MAX_BYTES / (1024 * 1024)
            )));
        }
    }
    let mut f = std::fs::File::create(dest)?;
    let mut total: usize = 0;
    while let Some(chunk) = resp.chunk().await? {
        total = total.saturating_add(chunk.len());
        if total > DOWNLOAD_URL_MAX_BYTES {
            let _ = std::fs::remove_file(dest);
            return Err(Error::other(format!(
                "upstream download exceeded {} MiB safety limit",
                DOWNLOAD_URL_MAX_BYTES / (1024 * 1024)
            )));
        }
        f.write_all(&chunk)?;
    }
    let len = total as u64;
    info!(path = %dest.display(), bytes = len, "downloaded asset");
    Ok(len)
}

/// Decoded import cap — matches the HTTP handler (body limit is 64 MB).
pub const IMPORT_MAX_BYTES: usize = 40 * 1024 * 1024;

/// Rough decoded size of a data-URL or raw base64 payload (before allocation).
pub fn estimate_b64_decoded_len(input: &str) -> usize {
    let input = input.trim();
    let b64 = if let Some(rest) = input.strip_prefix("data:") {
        rest.split_once(',').map(|(_, b)| b).unwrap_or("")
    } else {
        input
    };
    let n = b64.bytes().filter(|b| !b.is_ascii_whitespace()).count();
    n.saturating_mul(3) / 4
}

/// Decode `data:image/png;base64,...` or raw base64 into bytes + suggested ext.
pub fn decode_data_url_or_b64(input: &str) -> Result<(Vec<u8>, String)> {
    if estimate_b64_decoded_len(input) > IMPORT_MAX_BYTES {
        return Err(Error::other("import exceeds 40MB"));
    }
    let input = input.trim();
    if let Some(rest) = input.strip_prefix("data:") {
        let (meta, b64) = rest
            .split_once(',')
            .ok_or_else(|| Error::other("malformed data URL"))?;
        let mime = meta.split(';').next().unwrap_or("application/octet-stream");
        let ext = match mime {
            "image/png" => "png",
            "image/jpeg" | "image/jpg" => "jpg",
            "image/webp" => "webp",
            "image/gif" => "gif",
            "image/svg+xml" => "svg",
            "video/mp4" => "mp4",
            "video/webm" => "webm",
            "audio/mpeg" | "audio/mp3" => "mp3",
            "audio/wav" | "audio/x-wav" | "audio/wave" => "wav",
            "audio/flac" | "audio/x-flac" => "flac",
            "audio/ogg" => "ogg",
            "audio/mp4" | "audio/m4a" | "audio/x-m4a" => "m4a",
            "audio/opus" => "opus",
            _ => "bin",
        };
        use base64::Engine as _;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(b64.trim())
            .map_err(|e| Error::other(format!("base64: {e}")))?;
        return Ok((bytes, ext.into()));
    }
    use base64::Engine as _;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(input)
        .map_err(|e| Error::other(format!("base64: {e}")))?;
    let ext = sniff_ext(&bytes).unwrap_or("bin").to_string();
    Ok((bytes, ext))
}

/// Encode raw bytes as a `data:<mime>;base64,...` URL using the filename extension
/// (or magic-byte sniff fallback). Used by proxy clients uploading local files.
pub fn encode_bytes_to_data_url(bytes: &[u8], filename_hint: &str) -> String {
    let ext = extension_from_name(filename_hint)
        .unwrap_or_else(|| sniff_ext(bytes).unwrap_or("bin").to_string());
    let mime = mime_for_ext(&ext);
    use base64::Engine as _;
    let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
    format!("data:{mime};base64,{b64}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_asset_id_accepts_ids_rejects_traversal() {
        assert!(is_safe_asset_id("01KYMRHFX5GSSMTWF5W9RTCT9D"));
        assert!(is_safe_asset_id("craft-01_abc"));
        assert!(!is_safe_asset_id(""));
        assert!(!is_safe_asset_id("a/b"));
        assert!(!is_safe_asset_id("../../etc/passwd"));
        assert!(!is_safe_asset_id("..%2f..%2fetc"));
        assert!(!is_safe_asset_id("a\\b"));
        assert!(!is_safe_asset_id(&"x".repeat(65)));
    }

    #[test]
    fn library_ref_parses_and_guards() {
        assert_eq!(
            parse_library_ref("library:01ABC"),
            Some(("01ABC".into(), 0))
        );
        assert_eq!(
            parse_library_ref(" library:01ABC#2 "),
            Some(("01ABC".into(), 2))
        );
        // Not a library ref → None (falls through to the normal gates).
        assert_eq!(parse_library_ref("https://x/y.png"), None);
        assert_eq!(parse_library_ref("/etc/shadow"), None);
        // Traversal / malformed forms never resolve.
        assert_eq!(parse_library_ref("library:../etc"), None);
        assert_eq!(parse_library_ref("library:a/b"), None);
        assert_eq!(parse_library_ref("library:01ABC#x"), None);
        assert_eq!(parse_library_ref("library:"), None);
    }

    #[test]
    fn content_url_indexes_batches() {
        let id = JobId("01JOB".into());
        assert_eq!(Library::content_url(&id, 0), "/v1/library/01JOB/content");
        assert_eq!(
            Library::content_url(&id, 2),
            "/v1/library/01JOB/content?i=2"
        );
    }

    #[test]
    fn resolve_job_asset_addresses_batches() {
        let dir = tempfile::tempdir().unwrap();
        let job = dir.path().join("2026").join("07").join("29").join("01JOB");
        std::fs::create_dir_all(&job).unwrap();
        std::fs::write(job.join("00.png"), b"a").unwrap();
        std::fs::write(job.join("01.png"), b"b").unwrap();
        std::fs::write(job.join("meta.json"), b"{}").unwrap();

        // the poster sidecar must never shadow or extend the asset list
        std::fs::write(job.join("thumb.jpg"), b"poster").unwrap();

        let p0 = resolve_job_asset(dir.path(), "01JOB", 0).unwrap();
        let p1 = resolve_job_asset(dir.path(), "01JOB", 1).unwrap();
        assert!(p0.ends_with("00.png"));
        assert!(p1.ends_with("01.png"));
        assert!(resolve_job_asset(dir.path(), "01JOB", 2).is_none());
        // Out-of-range index and unknown job → None; meta.json never resolves.
        assert!(resolve_job_asset(dir.path(), "01JOB", 5).is_none());
        assert!(resolve_job_asset(dir.path(), "NOPE", 0).is_none());
        assert!(resolve_job_asset(dir.path(), "../01JOB", 0).is_none());
    }

    #[test]
    fn audio_sniffs_kinds_and_mimes() {
        // header sniffing for the music-bed formats
        assert_eq!(sniff_ext(b"RIFF\x00\x00\x00\x00WAVEfmt "), Some("wav"));
        assert_eq!(sniff_ext(b"fLaC\x00\x00\x00\x22"), Some("flac"));
        assert_eq!(sniff_ext(b"OggS\x00\x02"), Some("ogg"));
        assert_eq!(sniff_ext(b"ID3\x04\x00"), Some("mp3"));
        assert_eq!(sniff_ext(&[0xff, 0xfb, 0x90, 0x00]), Some("mp3"));
        // jpeg keeps winning over the mp3 frame-sync heuristic
        assert_eq!(sniff_ext(&[0xff, 0xd8, 0xff, 0xe0]), Some("jpg"));

        assert_eq!(mime_for_ext("mp3"), "audio/mpeg");
        assert_eq!(mime_for_ext("wav"), "audio/wav");
        assert_eq!(mime_for_ext("mov"), "video/quicktime");

        // data-URL audio imports map to audio extensions
        assert_eq!(estimate_b64_decoded_len("AAAA"), 3);
        assert!(estimate_b64_decoded_len("data:image/png;base64,AAAA") <= 3);
        let (bytes, ext) = decode_data_url_or_b64("data:audio/wav;base64,UklGRg==").unwrap();
        assert_eq!(ext, "wav");
        assert_eq!(&bytes[..4], b"RIFF");
    }

    #[test]
    fn import_kinds_cover_audio() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::new(dir.path().join("library"));
        let jobs = JobStore::open(&dir.path().join("jobs.sqlite")).unwrap();
        let wav = b"RIFF\x24\x00\x00\x00WAVEfmt ".to_vec();
        let r = library
            .import_bytes(&jobs, &wav, "sonus-track.wav", Some("a bed"), None, None)
            .unwrap();
        assert!(matches!(r.assets[0].kind, AssetKind::Audio));
        assert_eq!(r.assets[0].mime_type.as_deref(), Some("audio/wav"));
        // and the imported track resolves as a library asset (music job_id path)
        let p = resolve_job_asset(&library.root, r.job_id.as_str(), 0).unwrap();
        assert!(p.ends_with("00.wav"));
    }

    #[test]
    fn media_from_node_input_resolves_library_and_keeps_the_gate() {
        let dir = tempfile::tempdir().unwrap();
        let job = dir.path().join("2026").join("07").join("29").join("01JOB");
        std::fs::create_dir_all(&job).unwrap();
        std::fs::write(job.join("00.png"), b"a").unwrap();

        // library ref → Path, pointing inside the library tree.
        match media_from_node_input("library:01JOB", dir.path()).unwrap() {
            MediaRef::Path { path } => assert!(path.ends_with("00.png")),
            other => panic!("expected Path, got {other:?}"),
        }
        // Unknown job → a clear error, not a silent pass-through.
        assert!(media_from_node_input("library:GHOST", dir.path()).is_err());
        // The remote gate is unchanged: bare paths still rejected, URLs still pass.
        assert!(media_from_node_input("/etc/shadow", dir.path()).is_err());
        assert!(media_from_node_input("https://x/y.png", dir.path()).is_ok());
    }

    #[test]
    fn svg_assets_and_stray_year_month_files_resolve_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        // Stray non-directory files inside year/month folders must not abort directory scan.
        std::fs::create_dir_all(dir.path().join("2026").join("12")).unwrap();
        std::fs::write(dir.path().join("2026").join(".DS_Store"), b"junk").unwrap();
        std::fs::write(
            dir.path().join("2026").join("12").join("README.txt"),
            b"note",
        )
        .unwrap();
        let job_dir = dir
            .path()
            .join("2026")
            .join("12")
            .join("26")
            .join("01SVGJOB");
        std::fs::create_dir_all(&job_dir).unwrap();
        std::fs::write(job_dir.join("00.svg"), b"<svg></svg>").unwrap();
        std::fs::write(job_dir.join("01.png"), b"\x89PNG\r\n\x1a\n").unwrap();

        let a0 = resolve_job_asset(dir.path(), "01SVGJOB", 0).unwrap();
        let a1 = resolve_job_asset(dir.path(), "01SVGJOB", 1).unwrap();
        assert!(
            a0.ends_with("00.svg"),
            "index 0 must resolve 00.svg, got {a0:?}"
        );
        assert!(
            a1.ends_with("01.png"),
            "index 1 must resolve 01.png, got {a1:?}"
        );
    }
}
