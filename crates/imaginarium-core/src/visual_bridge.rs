//! Visual Forge Mk2 5-Pass -> Open Video ControlBridge pass preparation (`ffmpeg`).
//!
//! Prepares high-frame-rate Visual Forge Mk2 GPU passes (`beauty.mp4`, `beauty_alpha.webm`,
//! `edges.mp4`, `depth.mp4`, `flow.mp4`) for open video conditioning models (`wan-vace-14b`,
//! `minimax-h3-omni` ControlNet Union):
//! - Downsamples 60 fps control videos cleanly to exact `24 fps` using crisp frame selection
//!   and nearest-neighbor scaling on `edges` / `depth` / `inpaint` passes so Sobel contours
//!   and Z-depth edges are never smeared.
//! - Automatically converts VP9 `yuva420p` alpha videos (`beauty_alpha.webm`) into opaque
//!   binary luminance mask MP4s (`white = regenerate`, `black = preserve`) when passed as
//!   `mask_reference`.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::error::{Error, Result};
use crate::types::ControlType;

/// Target frame rate for open video control passes (`Wan2.1-VACE`, `MiniMax-H3`).
pub const OPEN_VIDEO_CONTROL_FPS: u32 = 24;

/// Prepared local file output for a Visual Forge control or mask pass.
#[derive(Debug, Clone)]
pub struct PreparedPass {
    pub path: PathBuf,
    pub mime_type: String,
    pub filename: String,
    /// Temporary file created during prep (caller removes on drop/finish if desired).
    pub is_temp: bool,
}

/// Build the exact `ffmpeg -vf` filter string for downsampling & aligning a control video pass.
pub fn control_pass_vf(
    control_type: ControlType,
    target_w: u32,
    target_h: u32,
    fps: u32,
) -> String {
    let flags = if control_type.prefers_nearest_sampling() {
        "neighbor"
    } else {
        "lanczos"
    };
    format!(
        "fps={fps}:round=near,scale={target_w}:{target_h}:force_original_aspect_ratio=decrease:flags={flags},pad={target_w}:{target_h}:(ow-iw)/2:(oh-ih)/2:color=black,format=yuv420p"
    )
}

/// Build the `ffmpeg -vf` filter string that converts a transparent VP9/RGBA `beauty_alpha.webm`
/// into an opaque binary luminance mask (`white = foreground/regenerate`, `black = preserve`).
pub fn alpha_webm_to_luma_mask_vf(target_w: u32, target_h: u32, fps: u32) -> String {
    format!(
        "fps={fps}:round=near,format=rgba,alphaextract,scale={target_w}:{target_h}:force_original_aspect_ratio=decrease:flags=neighbor,pad={target_w}:{target_h}:(ow-iw)/2:(oh-ih)/2:color=black,geq=lum='if(gt(lum(X,Y),127),255,0)',format=yuv420p"
    )
}

fn has_alpha_pix_fmt(pix_fmt: &str) -> bool {
    let p = pix_fmt.trim().to_ascii_lowercase();
    p.starts_with("yuva")
        || p.starts_with("rgba")
        || p.starts_with("bgra")
        || p.starts_with("argb")
        || p.starts_with("abgr")
        || p.starts_with("gbrap")
        || p == "ya8"
        || p == "ya16le"
        || p == "ya16be"
        || p == "pal8"
}

/// True if `path` carries an alpha plane: probes actual `pix_fmt` via `ffprobe` when
/// `path` exists on disk (preventing opaque `yuv420p` `.webm` files from turning solid-white
/// under `alphaextract`), falling back to `.webm` / `*alpha*` path heuristics when synthetic.
pub fn is_alpha_webm_path(path: &Path) -> bool {
    let ext_webm = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.eq_ignore_ascii_case("webm"))
        .unwrap_or(false);
    let name_alpha = path
        .file_name()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase().contains("alpha"))
        .unwrap_or(false);
    if path.is_file() {
        if let Ok(out) = crate::subprocess::run_ffprobe_bounded(
            [
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=pix_fmt,tags",
                "-of",
                "default=nw=1:nk=1",
                &path.display().to_string(),
            ],
            Duration::from_secs(10),
        ) {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                // Check explicit alpha pixel format OR WebM VP9 `alpha_mode=1` stream tag
                let lines: Vec<&str> = text
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .collect();
                if let Some(first) = lines.first() {
                    if has_alpha_pix_fmt(first) || text.contains("alpha_mode") && text.contains('1')
                    {
                        return true;
                    }
                    return false;
                }
            }
        }
    }
    ext_webm || name_alpha
}

/// Prepare a Visual Forge Mk2 control pass (`edges`, `depth`, `flow`, `canny`, etc.) for
/// open video conditioning: resamples cleanly to `fps` (`24 fps`) and aligns to `(target_w, target_h)`.
pub fn prepare_control_video(
    src: &Path,
    control_type: ControlType,
    target_w: u32,
    target_h: u32,
    fps: u32,
    max_duration_s: Option<f64>,
) -> Result<PreparedPass> {
    if !src.exists() {
        return Err(Error::other(format!(
            "control reference file does not exist: {}",
            src.display()
        )));
    }
    let out_path = std::env::temp_dir().join(format!(
        "imaginarium_ctrl_{}_{}.mp4",
        control_type.as_str(),
        ulid::Ulid::new()
    ));
    let vf = control_pass_vf(control_type, target_w, target_h, fps.max(1));
    let mut args: Vec<OsString> = ["-nostdin", "-y", "-hide_banner", "-loglevel", "error", "-i"]
        .into_iter()
        .map(OsString::from)
        .collect();
    args.push(src.as_os_str().to_os_string());
    if let Some(dur) = max_duration_s.filter(|d| *d > 0.1) {
        args.push(OsString::from("-t"));
        args.push(OsString::from(format!("{dur:.3}")));
    }
    args.extend(
        [
            "-an",
            "-vf",
            &vf,
            "-c:v",
            "libx264",
            "-preset",
            "fast",
            "-crf",
            "14",
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
        ]
        .into_iter()
        .map(OsString::from),
    );
    args.push(out_path.as_os_str().to_os_string());

    let out = crate::subprocess::run_ffmpeg_bounded(
        args,
        Duration::from_secs(180),
        crate::subprocess::DEFAULT_MAX_STDOUT_BYTES,
    )?;
    if !out.status.success() {
        let _ = std::fs::remove_file(&out_path);
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(Error::other(format!(
            "ffmpeg control pass prep failed for {}: {}",
            src.display(),
            stderr.trim()
        )));
    }
    Ok(PreparedPass {
        filename: format!("control_{}.mp4", control_type.as_str()),
        mime_type: "video/mp4".into(),
        path: out_path,
        is_temp: true,
    })
}

/// Convert a Visual Forge Mk2 `beauty_alpha.webm` (VP9 `yuva420p`) into an opaque binary
/// luminance mask video (`yuv420p`) aligned to `(target_w, target_h)` at `fps`.
///
/// Static PNG masks are returned untouched (zero re-encoding).
pub fn prepare_mask_reference(
    src: &Path,
    target_w: u32,
    target_h: u32,
    fps: u32,
    max_duration_s: Option<f64>,
) -> Result<PreparedPass> {
    if !src.exists() {
        return Err(Error::other(format!(
            "mask reference file does not exist: {}",
            src.display()
        )));
    }
    let ext = src
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp") {
        let mime = match ext.as_str() {
            "jpg" | "jpeg" => "image/jpeg",
            "webp" => "image/webp",
            _ => "image/png",
        };
        return Ok(PreparedPass {
            path: src.to_path_buf(),
            mime_type: mime.into(),
            filename: src
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("mask.png")
                .to_string(),
            is_temp: false,
        });
    }

    let out_path = std::env::temp_dir().join(format!("imaginarium_mask_{}.mp4", ulid::Ulid::new()));
    let vf = if is_alpha_webm_path(src) {
        alpha_webm_to_luma_mask_vf(target_w, target_h, fps.max(1))
    } else {
        control_pass_vf(ControlType::Inpaint, target_w, target_h, fps.max(1))
    };

    let mut args: Vec<OsString> = ["-nostdin", "-y", "-hide_banner", "-loglevel", "error"]
        .into_iter()
        .map(OsString::from)
        .collect();
    if ext == "webm" {
        // Explicit libvpx-vp9 decoder guarantees alpha plane decoding on VP9 yuva420p WebM.
        args.push(OsString::from("-c:v"));
        args.push(OsString::from("libvpx-vp9"));
    }
    args.push(OsString::from("-i"));
    args.push(src.as_os_str().to_os_string());
    if let Some(dur) = max_duration_s.filter(|d| *d > 0.1) {
        args.push(OsString::from("-t"));
        args.push(OsString::from(format!("{dur:.3}")));
    }
    args.extend(
        [
            "-an",
            "-vf",
            &vf,
            "-c:v",
            "libx264",
            "-preset",
            "fast",
            "-crf",
            "12",
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
        ]
        .into_iter()
        .map(OsString::from),
    );
    args.push(out_path.as_os_str().to_os_string());

    let out = crate::subprocess::run_ffmpeg_bounded(
        args,
        Duration::from_secs(180),
        crate::subprocess::DEFAULT_MAX_STDOUT_BYTES,
    )?;
    if !out.status.success() {
        let _ = std::fs::remove_file(&out_path);
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(Error::other(format!(
            "ffmpeg mask prep failed for {}: {}",
            src.display(),
            stderr.trim()
        )));
    }
    Ok(PreparedPass {
        path: out_path,
        mime_type: "video/mp4".into(),
        filename: "mask_luma.mp4".into(),
        is_temp: true,
    })
}

/// Apply pure-Rust Euclidean-distance / Gaussian spatial feathering ([`crate::video_forge::H3MaskProfileSpec`])
/// to a static PNG mask before sending to `vLLM-Omni` ControlNet Inpaint or `ImageCraft`.
pub fn prepare_profiled_png_mask(
    src_png: &Path,
    spec: &crate::video_forge::H3MaskProfileSpec,
) -> Result<PreparedPass> {
    if !src_png.is_file() {
        return Err(Error::other(format!(
            "PNG mask file does not exist: {}",
            src_png.display()
        )));
    }
    if spec.mode == crate::video_forge::H3MaskProfileMode::Original {
        return Ok(PreparedPass {
            path: src_png.to_path_buf(),
            mime_type: "image/png".into(),
            filename: src_png
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("mask.png")
                .to_string(),
            is_temp: false,
        });
    }
    let out_path = std::env::temp_dir().join(format!(
        "imaginarium_mask_profiled_{}.png",
        ulid::Ulid::new()
    ));
    crate::video_forge::profile_png_mask_file(src_png, spec, &out_path, None)?;
    Ok(PreparedPass {
        path: out_path,
        mime_type: "image/png".into(),
        filename: "mask_profiled.png".into(),
        is_temp: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges_and_depth_use_nearest_neighbor_flags() {
        let vf_edges = control_pass_vf(ControlType::Edges, 1280, 704, 24);
        assert!(vf_edges.contains("fps=24:round=near"));
        assert!(vf_edges.contains("flags=neighbor"));
        assert!(vf_edges.contains("scale=1280:704"));

        let vf_depth = control_pass_vf(ControlType::Depth, 1280, 704, 24);
        assert!(vf_depth.contains("flags=neighbor"));

        let vf_flow = control_pass_vf(ControlType::Flow, 1280, 704, 24);
        assert!(vf_flow.contains("flags=lanczos"));
    }

    #[test]
    fn alpha_webm_mask_vf_extracts_alpha_and_binarizes() {
        let vf = alpha_webm_to_luma_mask_vf(1344, 768, 24);
        assert!(vf.contains("alphaextract"));
        assert!(vf.contains("gt(lum(X,Y),127),255,0"));
        assert!(vf.contains("scale=1344:768"));
        assert!(vf.contains("format=yuv420p"));
    }

    #[test]
    fn detects_alpha_webm_paths() {
        assert!(is_alpha_webm_path(Path::new("/tmp/beauty_alpha.webm")));
        assert!(is_alpha_webm_path(Path::new("/tmp/overlay.WEBM")));
        assert!(!is_alpha_webm_path(Path::new("/tmp/mask_binary.mp4")));
    }
}
