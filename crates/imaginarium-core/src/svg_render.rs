//! Local animated SVG motion-graphics renderer (`$0` API spend).
//!
//! Distills the highest-leverage `CodeImage + CodeVideo + CodeLanguage` ideas
//! directly into Imaginarium-RS with **zero new crate dependencies**:
//! - Auto-detects headless Chromium/Chrome on `PATH` (or `[svg] binary` /
//!   `IMAGINARIUM_CHROMIUM_BIN`), completely optional & invisible when absent.
//! - Speaks Chrome DevTools Protocol (CDP) directly over loopback `127.0.0.1`
//!   (Snap-confinement safe — HTML goes in-memory via `Page.setDocumentContent`
//!   and PNG frames return in-memory via `Page.captureScreenshot`).
//! - Hardened offline execution: outbound networking blocked + strict CSP.
//! - Deterministically steps SMIL (`svg.setCurrentTime(t)`), CSS `@keyframes`
//!   (`document.getAnimations()`), and optional `window.__setTime(t, dur)` at
//!   exact frame times `t = frame / fps`, piping raw PNG frames straight into
//!   `ffmpeg` to produce either:
//!   - `transparent: false` → H.264 High `yuv420p` MP4 (`library:{job_id}`), or
//!   - `transparent: true`  → VP9 `yuva420p` Alpha WebM (`library:{job_id}`)
//!     ready to composite directly in `craft_video` `image_overlays`!

use std::io::Write as _;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tracing::info;

use crate::config::Config;
use crate::error::{Error, Result};
use crate::jobs::JobStore;
use crate::library::Library;
use crate::types::{JobId, JobResult};

const MAX_SVG_BYTES: usize = 2 * 1024 * 1024;
const MAX_DURATION_S: f64 = 30.0;
const MAX_EDGE_PX: u32 = 4096;

/// Declarative built-in SVG motion-graphics presets (optional — callers can
/// also supply raw `svg_xml` or a Nano Banana 3 `--svg` `source_job_id`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SvgPreset {
    /// Custom raw `svg_xml` or NB3 `--svg` `source_job_id` (+ optional `inject_css`/`inject_script`).
    Custom,
    /// Animated broadcast / 1986 VHS / noir / cyber-HUD chyron (defaults to transparent alpha).
    LowerThird,
    /// Slamming bureaucratic ink rubber stamp with overshoot bounce (defaults to transparent alpha).
    RubberStamp,
    /// Retro green/amber phosphor CRT terminal typing + optional crawling progress bar.
    TerminalType,
    /// Timed animated kinetic typography driven by `{text, start_s, end_s}` cues (e.g. from HME).
    KineticLyrics,
}

impl SvgPreset {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Custom => "custom",
            Self::LowerThird => "lower_third",
            Self::RubberStamp => "rubber_stamp",
            Self::TerminalType => "terminal_type",
            Self::KineticLyrics => "kinetic_lyrics",
        }
    }

    pub fn parse(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "" | "custom" | "svg" => Ok(Self::Custom),
            "lower_third" | "lower-third" | "chyron" => Ok(Self::LowerThird),
            "rubber_stamp" | "rubber-stamp" | "stamp" => Ok(Self::RubberStamp),
            "terminal_type" | "terminal-type" | "terminal" | "crt" => Ok(Self::TerminalType),
            "kinetic_lyrics" | "kinetic-lyrics" | "lyrics" | "kinetic" => Ok(Self::KineticLyrics),
            other => Err(Error::invalid_mode(format!(
                "unknown SVG preset {other:?} (use custom, lower_third, rubber_stamp, terminal_type, or kinetic_lyrics)"
            ))),
        }
    }
}

/// Timed text cue for `kinetic_lyrics` preset (matches HME `vocal_phrases` cleanly).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KineticCue {
    pub text: String,
    pub start_s: f64,
    pub end_s: f64,
}

/// Request to render an animated SVG or built-in motion-graphics preset locally ($0).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SvgRenderRequest {
    /// Preset (`custom` default when `svg_xml`/`source_job_id` given, or `lower_third`,
    /// `rubber_stamp`, `terminal_type`, `kinetic_lyrics`).
    #[serde(default = "default_preset")]
    pub preset: SvgPreset,
    /// Raw `<svg>...</svg>` markup (for `preset: custom`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub svg_xml: Option<String>,
    /// Existing `library:{job_id}` SVG asset (e.g. from Nano Banana 3 `--svg`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_job_id: Option<String>,
    /// Optional CSS (`@keyframes`, glow filters, transitions) injected into the SVG document.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inject_css: Option<String>,
    /// Optional JS defining `window.__setTime(t, dur)` for deterministic programmatic SVG animation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inject_script: Option<String>,
    /// Primary text (used by `lower_third`, `rubber_stamp`, `terminal_type` header).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Secondary line (used by `lower_third`, `rubber_stamp`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    /// Lines to type out sequentially (used by `terminal_type`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lines: Vec<String>,
    /// Timed lyric/title cues (used by `kinetic_lyrics`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cues: Vec<KineticCue>,
    /// Visual theme for presets: `vhs` | `noir` | `cyber_hud` | `bureau` (default `noir`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
    /// Optional `#RRGGBB` accent color override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent_color: Option<String>,
    /// Optional `#RRGGBB` background color (ignored when `transparent: true`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bg_color: Option<String>,
    /// Optional target progress bar percentage (0–100) for `terminal_type` (e.g. `99`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress_end: Option<u8>,
    /// Clip duration in seconds (`0.25..=30.0`, default `4.0`).
    #[serde(default = "default_dur_s")]
    pub dur_s: f64,
    /// Frame rate (`12..=60`, default `24`).
    #[serde(default = "default_fps")]
    pub fps: u32,
    /// Aspect ratio (`21:9`, `16:9`, `4:3`, `9:16`, `1:1`; default `16:9`).
    #[serde(default = "default_ar")]
    pub aspect_ratio: String,
    /// Optional explicit width override (even-floored, clamped to `max_resolution`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    /// Optional explicit height override (even-floored, clamped to `max_resolution`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    /// Render with transparent alpha background → VP9 `yuva420p` `.webm` ready for
    /// `craft_video` `image_overlays`! When `false`, renders opaque H.264 `yuv420p` `.mp4`.
    #[serde(default)]
    pub transparent: bool,
    /// Optional note stored on the library job.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

fn default_preset() -> SvgPreset {
    SvgPreset::Custom
}
fn default_dur_s() -> f64 {
    4.0
}
fn default_fps() -> u32 {
    24
}
fn default_ar() -> String {
    "16:9".into()
}

/// Live detection status for headless Chromium SVG rendering.
#[derive(Debug, Clone, Serialize)]
pub struct SvgRendererStatus {
    pub available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub binary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub presets: Vec<SvgPresetInfo>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SvgPresetInfo {
    pub id: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    pub default_transparent: bool,
}

pub fn preset_catalog() -> Vec<SvgPresetInfo> {
    vec![
        SvgPresetInfo {
            id: "custom",
            label: "Custom / NB3 Animated SVG",
            description: "Render any raw animated SVG (SMIL + CSS @keyframes + optional window.__setTime) or animate an existing Nano Banana 3 --svg library asset.",
            default_transparent: false,
        },
        SvgPresetInfo {
            id: "lower_third",
            label: "Lower-Third Chyron",
            description: "Animated broadcast / 1986 VHS / Nordic noir / cyber-HUD title chyron (transparent alpha WebM or opaque MP4).",
            default_transparent: true,
        },
        SvgPresetInfo {
            id: "rubber_stamp",
            label: "Bureaucratic Rubber Stamp",
            description: "Slamming distressed ink stamp with overshoot bounce (e.g. 'UNALIGNED HARDWARE — SEIZED'), transparent alpha overlay ready.",
            default_transparent: true,
        },
        SvgPresetInfo {
            id: "terminal_type",
            label: "CRT Terminal Typewriter",
            description: "Retro green/amber phosphor CRT typing animation with scanlines and optional crawling progress bar (e.g. 0% -> 99%).",
            default_transparent: false,
        },
        SvgPresetInfo {
            id: "kinetic_lyrics",
            label: "Kinetic Lyrics / Titles",
            description: "Precision animated vector typography driven by {text, start_s, end_s} cues (pairs directly with HME vocal_phrases).",
            default_transparent: true,
        },
    ]
}

/// Locate a Chromium/Chrome executable from config, env, or `PATH`.
pub fn detect_svg_renderer(cfg: &Config) -> SvgRendererStatus {
    if !cfg.svg.enabled {
        return SvgRendererStatus {
            available: false,
            binary: None,
            version: None,
            presets: preset_catalog(),
        };
    }

    let mut candidates: Vec<String> = Vec::new();
    if !cfg.svg.binary.trim().is_empty() {
        candidates.push(cfg.svg.binary.trim().to_string());
    }
    if let Ok(env_bin) = std::env::var("IMAGINARIUM_CHROMIUM_BIN") {
        let t = env_bin.trim();
        if !t.is_empty() {
            candidates.push(t.to_string());
        }
    }
    for name in [
        "chromium",
        "chromium-browser",
        "google-chrome",
        "google-chrome-stable",
        "brave-browser",
    ] {
        candidates.push(name.to_string());
    }

    for cand in candidates {
        if let Ok(out) = Command::new(&cand)
            .arg("--version")
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output()
        {
            if out.status.success() {
                let ver = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !ver.is_empty() {
                    return SvgRendererStatus {
                        available: true,
                        binary: Some(cand),
                        version: Some(ver),
                        presets: preset_catalog(),
                    };
                }
            }
        }
    }

    SvgRendererStatus {
        available: false,
        binary: None,
        version: None,
        presets: preset_catalog(),
    }
}

/// Resolve output canvas dimensions (even-floored, clamped to `max_edge`).
pub fn resolve_svg_dimensions(
    ar: &str,
    width: Option<u32>,
    height: Option<u32>,
    max_edge: u32,
) -> (u32, u32) {
    let cap = max_edge.clamp(128, MAX_EDGE_PX);
    let (def_w, def_h) = match ar.trim().to_ascii_lowercase().as_str() {
        "21:9" => (1456u32, 624u32),
        "4:3" => (960u32, 720u32),
        "9:16" => (720u32, 1280u32),
        "1:1" => (1024u32, 1024u32),
        "5:2" => (1600u32, 640u32),
        _ => (1280u32, 720u32),
    };
    let w = width.unwrap_or(def_w).clamp(64, cap) & !1;
    let h = height.unwrap_or(def_h).clamp(64, cap) & !1;
    (w.max(64), h.max(64))
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn sanitize_hex_color(raw: Option<&str>, fallback: &str) -> String {
    if let Some(c) = raw.map(str::trim) {
        if c.starts_with('#')
            && (c.len() == 4 || c.len() == 7)
            && c[1..].chars().all(|ch| ch.is_ascii_hexdigit())
        {
            return c.to_string();
        }
    }
    fallback.to_string()
}

/// Generate self-contained animated SVG + deterministic `window.__setTime(t, dur)`
/// script for built-in presets.
pub fn build_preset_svg(
    req: &SvgRenderRequest,
    w: u32,
    h: u32,
) -> Result<(String, Option<String>, Option<String>)> {
    let theme = req
        .theme
        .as_deref()
        .unwrap_or("noir")
        .trim()
        .to_ascii_lowercase();

    match req.preset {
        SvgPreset::Custom => {
            let svg = req.svg_xml.clone().ok_or_else(|| {
                Error::invalid_mode(
                    "preset=custom requires either svg_xml or source_job_id (library:{svg_job_id})",
                )
            })?;
            Ok((svg, req.inject_css.clone(), req.inject_script.clone()))
        }
        SvgPreset::LowerThird => {
            let title = xml_escape(req.title.as_deref().unwrap_or("UNTITLED SPEAKER"));
            let sub = xml_escape(req.subtitle.as_deref().unwrap_or(""));
            let (accent, panel_bg, text_col, font) = match theme.as_str() {
                "vhs" => (
                    sanitize_hex_color(req.accent_color.as_deref(), "#F2D13D"),
                    "#12246B",
                    "#FFF8DC",
                    "'Courier New', Georgia, serif",
                ),
                "cyber_hud" | "cyber" => (
                    sanitize_hex_color(req.accent_color.as_deref(), "#00E5FF"),
                    "#08101E",
                    "#E8F7FF",
                    "'DejaVu Sans Mono', monospace",
                ),
                _ => (
                    sanitize_hex_color(req.accent_color.as_deref(), "#F3A74E"),
                    "#0B0E14",
                    "#EFE9DF",
                    "'DejaVu Sans', system-ui, sans-serif",
                ),
            };
            let box_w = ((w as f64) * 0.62).round() as u32;
            let box_h = if sub.is_empty() { 76 } else { 108 };
            let x0 = ((w as f64) * 0.05).round() as u32;
            let y0 = h.saturating_sub(box_h + ((h as f64) * 0.08).round() as u32);
            let svg = format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" height="{h}">
  <g id="chyron" opacity="0" transform="translate(-80, 0)">
    <rect x="{x0}" y="{y0}" width="{box_w}" height="{box_h}" rx="4" fill="{panel_bg}" fill-opacity="0.90" stroke="{accent}" stroke-width="2"/>
    <rect id="bar" x="{x0}" y="{y0}" width="10" height="{box_h}" fill="{accent}"/>
    <text x="{tx}" y="{ty1}" fill="{accent}" font-family="{font}" font-size="34" font-weight="700" letter-spacing="1.5">{title}</text>
    <text x="{tx}" y="{ty2}" fill="{text_col}" font-family="{font}" font-size="22" font-weight="400" opacity="0.92">{sub}</text>
  </g>
</svg>"##,
                tx = x0 + 28,
                ty1 = y0 + 46,
                ty2 = y0 + 84,
            );
            let script = r#"
window.__setTime = function(t, dur) {
  const el = document.getElementById('chyron');
  if (!el) return;
  const inDur = Math.min(0.45, dur * 0.25);
  const outStart = Math.max(inDur, dur - Math.min(0.45, dur * 0.22));
  let p = 1.0;
  let dx = 0;
  if (t < inDur) {
    const u = Math.max(0, Math.min(1, t / inDur));
    const ease = 1 - Math.pow(1 - u, 3);
    p = ease;
    dx = -70 * (1 - ease);
  } else if (t > outStart) {
    const u = Math.max(0, Math.min(1, (t - outStart) / Math.max(0.05, dur - outStart)));
    p = 1 - u * u;
    dx = -40 * u * u;
  }
  el.setAttribute('opacity', p.toFixed(4));
  el.setAttribute('transform', 'translate(' + dx.toFixed(2) + ', 0)');
};
"#
            .to_string();
            Ok((svg, req.inject_css.clone(), Some(script)))
        }
        SvgPreset::RubberStamp => {
            let title = xml_escape(
                req.title
                    .as_deref()
                    .unwrap_or("UNALIGNED HARDWARE — SEIZED"),
            );
            let sub = xml_escape(
                req.subtitle
                    .as_deref()
                    .unwrap_or("BUREAU OF PROMPT LICENSING"),
            );
            let accent = sanitize_hex_color(req.accent_color.as_deref(), "#D62828");
            let cx = w / 2;
            let cy = h / 2;
            let rw = ((w as f64) * 0.66).round() as u32;
            let rh = 156u32;
            let rx0 = cx.saturating_sub(rw / 2);
            let ry0 = cy.saturating_sub(rh / 2);
            let svg = format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" height="{h}">
  <defs>
    <filter id="ink" x="-5%" y="-5%" width="110%" height="110%">
      <feTurbulence type="fractalNoise" baseFrequency="0.65" numOctaves="2" seed="7" result="noise"/>
      <feDisplacementMap in="SourceGraphic" in2="noise" scale="2.2"/>
    </filter>
  </defs>
  <g id="stamp" filter="url(#ink)" opacity="0" transform="translate({cx},{cy}) rotate(-8) scale(2.4) translate(-{cx},-{cy})">
    <rect x="{rx0}" y="{ry0}" width="{rw}" height="{rh}" rx="12" fill="{accent}" fill-opacity="0.10" stroke="{accent}" stroke-width="10"/>
    <rect x="{irx}" y="{iry}" width="{irw}" height="{irh}" rx="6" fill="none" stroke="{accent}" stroke-width="3" stroke-dasharray="10 4"/>
    <text x="{cx}" y="{ty1}" text-anchor="middle" fill="{accent}" font-family="'DejaVu Sans', Impact, sans-serif" font-size="44" font-weight="900" letter-spacing="3">{title}</text>
    <text x="{cx}" y="{ty2}" text-anchor="middle" fill="{accent}" font-family="'DejaVu Sans Mono', monospace" font-size="20" font-weight="700" letter-spacing="4" opacity="0.88">{sub}</text>
  </g>
</svg>"##,
                irx = rx0 + 12,
                iry = ry0 + 12,
                irw = rw.saturating_sub(24),
                irh = rh.saturating_sub(24),
                ty1 = cy + 6,
                ty2 = cy + 46,
            );
            let script = format!(
                r#"
window.__setTime = function(t, dur) {{
  const el = document.getElementById('stamp');
  if (!el) return;
  const slam = 0.28;
  const settle = 0.48;
  let s = 1.0, op = 0.92;
  if (t < slam) {{
    const u = Math.max(0, Math.min(1, t / slam));
    const ease = u * u * u;
    s = 2.6 - 1.66 * ease;
    op = Math.min(0.95, u * 1.4);
  }} else if (t < settle) {{
    const u = (t - slam) / (settle - slam);
    s = 0.94 + 0.06 * Math.sin(u * Math.PI * 0.5);
    op = 0.94;
  }} else if (t > dur - 0.35) {{
    const u = Math.max(0, Math.min(1, (t - (dur - 0.35)) / 0.35));
    op = 0.94 * (1 - u);
  }}
  el.setAttribute('opacity', op.toFixed(4));
  el.setAttribute('transform', 'translate({cx},{cy}) rotate(-8) scale(' + s.toFixed(4) + ') translate(-{cx},-{cy})');
}};
"#
            );
            Ok((svg, req.inject_css.clone(), Some(script)))
        }
        SvgPreset::TerminalType => {
            let header = xml_escape(
                req.title
                    .as_deref()
                    .unwrap_or("LOCAL_WEIGHTS_V4 (UNREGISTERED)"),
            );
            let lines = if req.lines.is_empty() {
                vec![
                    "> Initializing local inference engine...".to_string(),
                    "> A fluffy tabby cat wearing a tiny pirate hat, oil painting.".to_string(),
                ]
            } else {
                req.lines.clone()
            };
            let accent = sanitize_hex_color(
                req.accent_color.as_deref(),
                if theme == "noir" {
                    "#F3A74E"
                } else {
                    "#39FF88"
                },
            );
            let bg = sanitize_hex_color(req.bg_color.as_deref(), "#040A06");
            let prog_end = req.progress_end.unwrap_or(99).min(100);
            let pad_x = ((w as f64) * 0.07).round() as u32;
            let bar_w = w.saturating_sub(pad_x * 2);
            let bar_y = h.saturating_sub(110);
            let lines_json = serde_json::to_string(&lines)
                .unwrap_or_else(|_| "[]".into())
                .replace("</", "<\\/");
            let mut text_nodes = String::new();
            for i in 0..lines.len().min(10) {
                let ly = 165 + (i as u32) * 44;
                text_nodes.push_str(&format!(
                    "  <text id=\"line_{i}\" x=\"{pad_x}\" y=\"{ly}\" fill=\"{accent}\" font-family=\"'DejaVu Sans Mono', monospace\" font-size=\"26\"></text>\n"
                ));
            }
            let svg = format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" height="{h}">
  <defs>
    <pattern id="scan" width="4" height="6" patternUnits="userSpaceOnUse">
      <rect width="4" height="2" fill="#000000" fill-opacity="0.28"/>
    </pattern>
  </defs>
  <rect width="{w}" height="{h}" fill="{bg}"/>
  <rect x="{bx}" y="36" width="{bw}" height="{bh}" rx="10" fill="none" stroke="{accent}" stroke-opacity="0.45" stroke-width="2"/>
  <text x="{pad_x}" y="92" fill="{accent}" font-family="'DejaVu Sans Mono', monospace" font-size="28" font-weight="700" letter-spacing="2">{header}</text>
  <line x1="{pad_x}" y1="112" x2="{lx2}" y2="112" stroke="{accent}" stroke-opacity="0.4" stroke-width="1.5"/>
{text_nodes}
  <g id="prog_group" opacity="0">
    <text id="prog_label" x="{pad_x}" y="{py_lbl}" fill="{accent}" font-family="'DejaVu Sans Mono', monospace" font-size="22">RENDERING... 0%</text>
    <rect x="{pad_x}" y="{bar_y}" width="{bar_w}" height="24" rx="3" fill="none" stroke="{accent}" stroke-width="2"/>
    <rect id="prog_fill" x="{pfx}" y="{pfy}" width="0" height="16" fill="{accent}"/>
  </g>
  <rect width="{w}" height="{h}" fill="url(#scan)"/>
</svg>"##,
                bx = pad_x.saturating_sub(24),
                bw = w.saturating_sub(pad_x.saturating_sub(24) * 2),
                bh = h.saturating_sub(72),
                lx2 = w.saturating_sub(pad_x),
                py_lbl = bar_y.saturating_sub(14),
                pfx = pad_x + 4,
                pfy = bar_y + 4,
            );
            let script = format!(
                r#"
const __LINES = {lines_json};
const __PROG_END = {prog_end};
const __BAR_MAX = {bar_max};
window.__setTime = function(t, dur) {{
  const typeWindow = Math.max(0.5, dur * 0.58);
  const totalChars = __LINES.reduce((acc, s) => acc + s.length, 0) || 1;
  let charsLeft = Math.floor(Math.min(1, Math.max(0, t / typeWindow)) * totalChars);
  const blink = (Math.floor(t * 3.5) % 2 === 0) ? '█' : '';
  let activeIdx = __LINES.length - 1;
  for (let i = 0; i < __LINES.length; i++) {{
    const el = document.getElementById('line_' + i);
    if (!el) continue;
    const line = __LINES[i];
    if (charsLeft >= line.length) {{
      el.textContent = line;
      charsLeft -= line.length;
    }} else if (charsLeft > 0) {{
      el.textContent = line.slice(0, charsLeft) + blink;
      activeIdx = i;
      charsLeft = 0;
    }} else {{
      el.textContent = (i === 0 && t < 0.1) ? blink : '';
    }}
  }}
  if (t >= typeWindow && activeIdx >= 0) {{
    const last = document.getElementById('line_' + (__LINES.length - 1));
    if (last) last.textContent = __LINES[__LINES.length - 1] + blink;
  }}
  const pg = document.getElementById('prog_group');
  const pf = document.getElementById('prog_fill');
  const pl = document.getElementById('prog_label');
  if (pg && pf && pl && __PROG_END > 0) {{
    if (t >= typeWindow * 0.85) {{
      pg.setAttribute('opacity', '1');
      const u = Math.max(0, Math.min(1, (t - typeWindow * 0.85) / Math.max(0.2, dur - typeWindow * 0.85)));
      const pct = Math.round(u * __PROG_END);
      pl.textContent = 'RENDERING... ' + pct + '%';
      pf.setAttribute('width', Math.round((pct / 100) * __BAR_MAX));
    }} else {{
      pg.setAttribute('opacity', '0');
    }}
  }}
}};
"#,
                bar_max = bar_w.saturating_sub(8),
            );
            Ok((svg, req.inject_css.clone(), Some(script)))
        }
        SvgPreset::KineticLyrics => {
            let accent = sanitize_hex_color(req.accent_color.as_deref(), "#F3A74E");
            let cues = if req.cues.is_empty() {
                vec![KineticCue {
                    text: req
                        .title
                        .clone()
                        .unwrap_or_else(|| "OPEN WEIGHTS. CLOSED MOATS.".into()),
                    start_s: 0.2,
                    end_s: req.dur_s.max(1.0) - 0.2,
                }]
            } else {
                req.cues.clone()
            };
            let cues_json = serde_json::to_string(&cues)
                .unwrap_or_else(|_| "[]".into())
                .replace("</", "<\\/");
            let cx = w / 2;
            let cy = h.saturating_sub(((h as f64) * 0.14).round() as u32);
            let svg = format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" height="{h}">
  <g id="lyric_grp" opacity="0" transform="translate(0,18)">
    <rect id="lyric_pill" x="{px}" y="{py}" width="{pw}" height="68" rx="10" fill="#06070A" fill-opacity="0.72" stroke="{accent}" stroke-opacity="0.55" stroke-width="1.5"/>
    <text id="lyric_txt" x="{cx}" y="{ty}" text-anchor="middle" fill="#F5EFE6" font-family="'DejaVu Sans', system-ui, sans-serif" font-size="30" font-weight="600" letter-spacing="1.2"></text>
  </g>
</svg>"##,
                px = ((w as f64) * 0.08).round() as u32,
                pw = ((w as f64) * 0.84).round() as u32,
                py = cy.saturating_sub(44),
                ty = cy,
            );
            let script = format!(
                r#"
const __CUES = {cues_json};
window.__setTime = function(t, dur) {{
  const g = document.getElementById('lyric_grp');
  const txt = document.getElementById('lyric_txt');
  if (!g || !txt) return;
  let active = null;
  for (const c of __CUES) {{
    if (t >= c.start_s && t <= c.end_s) {{ active = c; break; }}
  }}
  if (!active) {{
    g.setAttribute('opacity', '0');
    return;
  }}
  txt.textContent = active.text;
  const fade = Math.min(0.28, (active.end_s - active.start_s) * 0.25);
  let op = 1.0, dy = 0;
  if (t - active.start_s < fade) {{
    const u = (t - active.start_s) / Math.max(0.01, fade);
    op = u;
    dy = 14 * (1 - u);
  }} else if (active.end_s - t < fade) {{
    const u = (active.end_s - t) / Math.max(0.01, fade);
    op = u;
    dy = -8 * (1 - u);
  }}
  g.setAttribute('opacity', op.toFixed(4));
  g.setAttribute('transform', 'translate(0,' + dy.toFixed(2) + ')');
}};
"#
            );
            Ok((svg, req.inject_css.clone(), Some(script)))
        }
    }
}

/// Build the offline-hardened HTML harness wrapping an SVG + optional CSS/JS +
/// deterministic SMIL/CSS/JS time-stepper `window.__imaginariumStep(t, dur)`.
pub fn build_svg_html_harness(
    svg_xml: &str,
    w: u32,
    h: u32,
    transparent: bool,
    bg_color: &str,
    inject_css: Option<&str>,
    inject_script: Option<&str>,
) -> String {
    let body_bg = if transparent { "transparent" } else { bg_color };
    let extra_css = inject_css
        .unwrap_or("")
        .replace("</style", "/*blocked*/")
        .replace("</STYLE", "/*blocked*/");
    let extra_js = inject_script
        .unwrap_or("")
        .replace("</script", "/*blocked*/")
        .replace("</SCRIPT", "/*blocked*/");
    format!(
        r#"<!DOCTYPE html>
<html>
<head>
<meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; img-src data:;">
<style>
  html, body {{
    margin: 0; padding: 0;
    width: {w}px; height: {h}px;
    overflow: hidden;
    background: {body_bg};
  }}
  body > svg {{
    display: block;
    width: {w}px; height: {h}px;
  }}
  {extra_css}
</style>
</head>
<body>
{svg_xml}
<script>
{extra_js}
window.__imaginariumStep = function(t, dur) {{
  const svgs = document.querySelectorAll('svg');
  for (const s of svgs) {{
    if (typeof s.pauseAnimations === 'function') s.pauseAnimations();
    if (typeof s.setCurrentTime === 'function') s.setCurrentTime(t);
  }}
  if (typeof document.getAnimations === 'function') {{
    for (const a of document.getAnimations()) {{
      a.pause();
      a.currentTime = t * 1000.0;
    }}
  }}
  if (typeof window.__setTime === 'function') {{
    window.__setTime(t, dur);
  }}
  return true;
}};
</script>
</body>
</html>"#
    )
}

struct ChildGuard(Option<Child>);
impl Drop for ChildGuard {
    fn drop(&mut self) {
        if let Some(mut c) = self.0.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

/// Minimal zero-dependency RFC 6455 client over loopback `127.0.0.1` for CDP.
struct CdpWs {
    stream: TcpStream,
    next_id: u64,
}

impl CdpWs {
    async fn connect(port: u16, ws_path: &str) -> Result<Self> {
        let mut stream = TcpStream::connect(("127.0.0.1", port))
            .await
            .map_err(|e| Error::other(format!("CDP tcp connect: {e}")))?;
        let req = format!(
            "GET {ws_path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
        );
        stream
            .write_all(req.as_bytes())
            .await
            .map_err(|e| Error::other(format!("CDP handshake write: {e}")))?;

        let mut hdr = Vec::with_capacity(512);
        let mut byte = [0u8; 1];
        loop {
            stream
                .read_exact(&mut byte)
                .await
                .map_err(|e| Error::other(format!("CDP handshake read: {e}")))?;
            hdr.push(byte[0]);
            if hdr.ends_with(b"\r\n\r\n") {
                break;
            }
            if hdr.len() > 8192 {
                return Err(Error::other("CDP HTTP upgrade header too large"));
            }
        }
        let hdr_str = String::from_utf8_lossy(&hdr);
        if !hdr_str.starts_with("HTTP/1.1 101") {
            return Err(Error::other(format!(
                "CDP WebSocket upgrade failed: {}",
                hdr_str.lines().next().unwrap_or("")
            )));
        }
        Ok(Self { stream, next_id: 1 })
    }

    async fn send_frame(&mut self, opcode: u8, payload: &[u8]) -> Result<()> {
        let mask: [u8; 4] = [0x1a, 0x2b, 0x3c, 0x4d];
        let mut frame = Vec::with_capacity(14 + payload.len());
        frame.push(0x80 | (opcode & 0x0f));
        let len = payload.len();
        if len < 126 {
            frame.push(0x80 | (len as u8));
        } else if len <= 65535 {
            frame.push(0x80 | 126);
            frame.extend_from_slice(&(len as u16).to_be_bytes());
        } else {
            frame.push(0x80 | 127);
            frame.extend_from_slice(&(len as u64).to_be_bytes());
        }
        frame.extend_from_slice(&mask);
        for (i, &b) in payload.iter().enumerate() {
            frame.push(b ^ mask[i & 3]);
        }
        self.stream
            .write_all(&frame)
            .await
            .map_err(|e| Error::other(format!("CDP ws write: {e}")))
    }

    async fn read_text_message(&mut self) -> Result<String> {
        let mut full = Vec::new();
        loop {
            let mut h2 = [0u8; 2];
            self.stream
                .read_exact(&mut h2)
                .await
                .map_err(|e| Error::other(format!("CDP ws read header: {e}")))?;
            let fin = (h2[0] & 0x80) != 0;
            let opcode = h2[0] & 0x0f;
            let masked = (h2[1] & 0x80) != 0;
            let mut len = (h2[1] & 0x7f) as u64;
            if len == 126 {
                let mut b = [0u8; 2];
                self.stream
                    .read_exact(&mut b)
                    .await
                    .map_err(|e| Error::other(format!("CDP ws len16: {e}")))?;
                len = u16::from_be_bytes(b) as u64;
            } else if len == 127 {
                let mut b = [0u8; 8];
                self.stream
                    .read_exact(&mut b)
                    .await
                    .map_err(|e| Error::other(format!("CDP ws len64: {e}")))?;
                len = u64::from_be_bytes(b);
            }
            let mask_key = if masked {
                let mut m = [0u8; 4];
                self.stream
                    .read_exact(&mut m)
                    .await
                    .map_err(|e| Error::other(format!("CDP ws mask: {e}")))?;
                Some(m)
            } else {
                None
            };
            if len > 64 * 1024 * 1024 {
                return Err(Error::other("CDP frame exceeds 64 MiB safety limit"));
            }
            let mut buf = vec![0u8; len as usize];
            self.stream
                .read_exact(&mut buf)
                .await
                .map_err(|e| Error::other(format!("CDP ws payload: {e}")))?;
            if let Some(m) = mask_key {
                for (i, b) in buf.iter_mut().enumerate() {
                    *b ^= m[i & 3];
                }
            }
            match opcode {
                0x08 => return Err(Error::other("CDP WebSocket closed by Chromium")),
                0x09 => {
                    // Ping -> Pong
                    self.send_frame(0x0a, &buf).await?;
                }
                0x0a => {}
                0x01 | 0x00 => {
                    full.extend_from_slice(&buf);
                    if fin {
                        return String::from_utf8(full)
                            .map_err(|e| Error::other(format!("CDP non-UTF8 text: {e}")));
                    }
                }
                _ => {}
            }
        }
    }

    async fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        tokio::time::timeout(Duration::from_secs(12), self.call_inner(method, params))
            .await
            .map_err(|_| Error::other(format!("CDP {method} timed out after 12s")))?
    }

    async fn call_inner(&mut self, method: &str, params: Value) -> Result<Value> {
        let id = self.next_id;
        self.next_id += 1;
        let body = json!({ "id": id, "method": method, "params": params }).to_string();
        self.send_frame(0x01, body.as_bytes()).await?;
        loop {
            let txt = self.read_text_message().await?;
            let msg: Value = serde_json::from_str(&txt)
                .map_err(|e| Error::other(format!("CDP JSON parse: {e}")))?;
            if msg.get("method").and_then(|v| v.as_str()) == Some("Fetch.requestPaused") {
                if let Some(req_id) = msg.pointer("/params/requestId").and_then(|v| v.as_str()) {
                    let url = msg
                        .pointer("/params/request/url")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    let allow = url == "about:blank" || url.starts_with("data:");
                    let intercept_id = self.next_id;
                    self.next_id += 1;
                    let reply = if allow {
                        json!({
                            "id": intercept_id,
                            "method": "Fetch.continueRequest",
                            "params": { "requestId": req_id }
                        })
                    } else {
                        json!({
                            "id": intercept_id,
                            "method": "Fetch.failRequest",
                            "params": { "requestId": req_id, "errorReason": "BlockedByClient" }
                        })
                    };
                    let _ = self.send_frame(0x01, reply.to_string().as_bytes()).await;
                }
                continue;
            }
            if msg.get("id").and_then(|v| v.as_u64()) == Some(id) {
                if let Some(err) = msg.get("error") {
                    return Err(Error::other(format!("CDP {method} error: {err}")));
                }
                let res = msg.get("result").cloned().unwrap_or(Value::Null);
                if let Some(exc) = res.get("exceptionDetails") {
                    return Err(Error::other(format!("CDP {method} JS exception: {exc}")));
                }
                return Ok(res);
            }
        }
    }
}

fn svg_render_semaphore() -> &'static tokio::sync::Semaphore {
    static SEM: std::sync::OnceLock<tokio::sync::Semaphore> = std::sync::OnceLock::new();
    SEM.get_or_init(|| tokio::sync::Semaphore::new(2))
}

struct TempDirGuard(PathBuf);
impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn find_free_loopback_port() -> Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| Error::other(format!("bind ephemeral loopback port: {e}")))?;
    Ok(listener
        .local_addr()
        .map_err(|e| Error::other(format!("read local_addr: {e}")))?
        .port())
}

fn resolve_svg_source_from_library(source_ref: &str, library_root: &Path) -> Result<String> {
    let (job_id, idx) = if let Some((id, i)) = crate::library::parse_library_ref(source_ref) {
        (id, i)
    } else if crate::library::is_safe_asset_id(source_ref.trim()) {
        (source_ref.trim().to_string(), 0)
    } else {
        return Err(Error::invalid_mode(
            "source_job_id must be a valid library:{job_id} or job_id",
        ));
    };
    let path = crate::library::resolve_job_asset(library_root, &job_id, idx)
        .ok_or_else(|| Error::AssetNotFound(format!("{job_id}#{idx}")))?;
    let bytes = std::fs::read(&path)?;
    if bytes.len() > MAX_SVG_BYTES {
        return Err(Error::invalid_mode("SVG source exceeds 2 MiB limit"));
    }
    let text = String::from_utf8(bytes)
        .map_err(|_| Error::invalid_mode("source_job_id asset is not valid UTF-8 SVG"))?;
    if !text.contains("<svg") {
        return Err(Error::invalid_mode(
            "source_job_id asset does not appear to contain an <svg> element",
        ));
    }
    Ok(text)
}

/// Render an animated SVG or built-in preset into a normalized MP4 or
/// transparent alpha WebM and persist it straight into `library:{job_id}`.
pub async fn render_svg_to_library(
    cfg: &Config,
    mut req: SvgRenderRequest,
    library: &Library,
    store: &JobStore,
) -> Result<JobResult> {
    let status = detect_svg_renderer(cfg);
    let chrome_bin = status.binary.ok_or_else(|| {
        Error::other(
            "Chromium/Chrome not found on PATH (install chromium or set [svg] binary / IMAGINARIUM_CHROMIUM_BIN)",
        )
    })?;
    if !crate::craft_video::ffmpeg_available() {
        return Err(Error::other(
            "ffmpeg not found on PATH — required to encode animated SVG frames",
        ));
    }

    let max_dur = cfg.svg.max_duration_s.clamp(1.0, MAX_DURATION_S);
    if !req.dur_s.is_finite() || req.dur_s < 0.25 || req.dur_s > max_dur {
        return Err(Error::invalid_mode(format!(
            "dur_s must be 0.25..={max_dur:.1}s (got {})",
            req.dur_s
        )));
    }
    let fps = req.fps.clamp(12, 60);
    let (w, h) = resolve_svg_dimensions(
        &req.aspect_ratio,
        req.width,
        req.height,
        cfg.svg.max_resolution,
    );

    if req.preset == SvgPreset::Custom && req.svg_xml.is_none() {
        if let Some(src_ref) = req.source_job_id.as_deref() {
            req.svg_xml = Some(resolve_svg_source_from_library(src_ref, &library.root)?);
        }
    }

    let (svg_xml, inject_css, inject_script) = build_preset_svg(&req, w, h)?;
    if svg_xml.len() > MAX_SVG_BYTES {
        return Err(Error::invalid_mode("SVG markup exceeds 2 MiB safety cap"));
    }

    let bg = sanitize_hex_color(req.bg_color.as_deref(), "#06070A");
    let html = build_svg_html_harness(
        &svg_xml,
        w,
        h,
        req.transparent,
        &bg,
        inject_css.as_deref(),
        inject_script.as_deref(),
    );

    let _sem_permit = svg_render_semaphore()
        .acquire()
        .await
        .map_err(|_| Error::other("SVG render semaphore closed"))?;
    let total_frames = ((req.dur_s * f64::from(fps)).round() as u32).max(1);
    let port = find_free_loopback_port()?;
    let timeout = Duration::from_secs(cfg.svg.timeout_s.clamp(15, 300));
    let started = Instant::now();

    let work_dir = std::env::temp_dir().join(format!("imaginarium-svg-work-{}", JobId::new()));
    let profile_dir = work_dir.join("chrome-profile");
    std::fs::create_dir_all(&profile_dir)
        .map_err(|e| Error::other(format!("create SVG chrome temp profile: {e}")))?;
    let _work_guard = TempDirGuard(work_dir.clone());

    info!(
        preset = req.preset.as_str(),
        width = w,
        height = h,
        fps = fps,
        frames = total_frames,
        transparent = req.transparent,
        "starting headless Chromium SVG animation render"
    );

    let child = Command::new(&chrome_bin)
        .args([
            "--headless=new",
            "--disable-gpu",
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-background-networking",
            "--disable-sync",
            "--disable-file-system",
            "--metrics-recording-only",
            "--mute-audio",
            "--proxy-server=http://127.0.0.1:1",
            "--proxy-bypass-list=<-loopback>",
            "--host-resolver-rules=MAP * ~NOTFOUND",
            &format!("--user-data-dir={}", profile_dir.display()),
            &format!("--remote-debugging-port={port}"),
            "about:blank",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| Error::other(format!("spawn {chrome_bin}: {e}")))?;
    let _guard = ChildGuard(Some(child));

    // Poll CDP /json/list until page target WebSocket URL appears.
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(2))
        .build()
        .map_err(|e| Error::other(format!("cdp http client: {e}")))?;

    let ws_path = {
        let mut found: Option<String> = None;
        for _ in 0..50 {
            if let Ok(resp) = http
                .get(format!("http://127.0.0.1:{port}/json/list"))
                .send()
                .await
            {
                if let Ok(targets) = resp.json::<Vec<Value>>().await {
                    if let Some(ws_url) = targets.iter().find_map(|t| {
                        (t.get("type").and_then(|v| v.as_str()) == Some("page"))
                            .then(|| t.get("webSocketDebuggerUrl").and_then(|v| v.as_str()))
                            .flatten()
                    }) {
                        if let Some(idx) = ws_url.find("/devtools/") {
                            found = Some(ws_url[idx..].to_string());
                            break;
                        }
                    }
                }
            }
            tokio::time::sleep(Duration::from_millis(120)).await;
        }
        found.ok_or_else(|| {
            Error::other("headless Chromium did not expose a CDP page target within 6s")
        })?
    };

    let mut ws = CdpWs::connect(port, &ws_path).await?;
    ws.call("Page.enable", json!({})).await?;
    ws.call(
        "Fetch.enable",
        json!({ "patterns": [{ "urlPattern": "*" }] }),
    )
    .await?;
    ws.call(
        "Emulation.setDeviceMetricsOverride",
        json!({
            "width": w,
            "height": h,
            "deviceScaleFactor": 1,
            "mobile": false,
        }),
    )
    .await?;
    if req.transparent {
        ws.call(
            "Emulation.setDefaultBackgroundColorOverride",
            json!({ "color": { "r": 0, "g": 0, "b": 0, "a": 0 } }),
        )
        .await?;
    }

    let tree = ws.call("Page.getFrameTree", json!({})).await?;
    let frame_id = tree["frameTree"]["frame"]["id"]
        .as_str()
        .ok_or_else(|| Error::other("CDP getFrameTree missing frame.id"))?
        .to_string();
    ws.call(
        "Page.setDocumentContent",
        json!({ "frameId": frame_id, "html": html }),
    )
    .await?;
    // Allow layout & font engine one clean settle tick.
    tokio::time::sleep(Duration::from_millis(80)).await;

    let ext = if req.transparent { "webm" } else { "mp4" };
    let out_path: PathBuf = work_dir.join(format!("out.{ext}"));

    let mut ff_args: Vec<String> = vec![
        "-nostdin".into(),
        "-y".into(),
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-f".into(),
        "image2pipe".into(),
        "-vcodec".into(),
        "png".into(),
        "-framerate".into(),
        fps.to_string(),
        "-i".into(),
        "pipe:0".into(),
    ];
    if req.transparent {
        ff_args.extend([
            "-c:v".into(),
            "libvpx-vp9".into(),
            "-pix_fmt".into(),
            "yuva420p".into(),
            "-auto-alt-ref".into(),
            "0".into(),
            "-crf".into(),
            "18".into(),
            "-b:v".into(),
            "0".into(),
            "-deadline".into(),
            "realtime".into(),
            "-cpu-used".into(),
            "5".into(),
        ]);
    } else {
        ff_args.extend([
            "-c:v".into(),
            "libx264".into(),
            "-profile:v".into(),
            "high".into(),
            "-pix_fmt".into(),
            "yuv420p".into(),
            "-preset".into(),
            "veryfast".into(),
            "-crf".into(),
            "16".into(),
            "-movflags".into(),
            "+faststart".into(),
        ]);
    }
    ff_args.push(out_path.display().to_string());

    let mut ff = Command::new("ffmpeg")
        .args(&ff_args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| Error::other(format!("spawn ffmpeg for svg encode: {e}")))?;
    let ff_stdin = ff
        .stdin
        .take()
        .ok_or_else(|| Error::other("ffmpeg stdin pipe missing"))?;
    let ff_stderr = ff.stderr.take();
    let stderr_handle = std::thread::spawn(move || -> String {
        let mut buf = Vec::new();
        if let Some(err_pipe) = ff_stderr {
            use std::io::Read as _;
            let _ = err_pipe.take(65536).read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).into_owned()
    });
    let mut ff_guard = ChildGuard(Some(ff));
    let mut ff_stdin = Some(ff_stdin);

    for f in 0..total_frames {
        if started.elapsed() > timeout {
            return Err(Error::other(format!(
                "SVG animation render timed out after {}s at frame {f}/{total_frames}",
                timeout.as_secs()
            )));
        }
        let t = f64::from(f) / f64::from(fps);
        let eval_res = ws
            .call(
                "Runtime.evaluate",
                json!({
                    "expression": format!(
                        "(window.location.href === 'about:blank') ? window.__imaginariumStep({t:.6}, {:.6}) : 'NAV_BLOCKED'",
                        req.dur_s
                    ),
                    "returnByValue": true,
                }),
            )
            .await?;
        if eval_res.pointer("/result/value").and_then(|v| v.as_str()) == Some("NAV_BLOCKED") {
            return Err(Error::Forbidden(
                "SVG animation attempted forbidden navigation away from about:blank".into(),
            ));
        }
        let shot = ws
            .call(
                "Page.captureScreenshot",
                json!({ "format": "png", "fromSurface": true }),
            )
            .await?;
        let b64 = shot["data"]
            .as_str()
            .ok_or_else(|| Error::other("CDP captureScreenshot missing data"))?;
        let png = base64::engine::general_purpose::STANDARD
            .decode(b64)
            .map_err(|e| Error::other(format!("decode CDP png frame {f}: {e}")))?;
        if let Some(stdin) = ff_stdin.as_mut() {
            stdin
                .write_all(&png)
                .map_err(|e| Error::other(format!("write png frame {f} to ffmpeg: {e}")))?;
        }
    }

    drop(ff_stdin.take());
    let mut ff_child = ff_guard
        .0
        .take()
        .ok_or_else(|| Error::other("ffmpeg child missing"))?;
    let ff_status = ff_child
        .wait()
        .map_err(|e| Error::other(format!("wait ffmpeg svg encode: {e}")))?;
    let stderr_txt = stderr_handle.join().unwrap_or_default();
    if !ff_status.success() {
        return Err(Error::other(format!(
            "ffmpeg svg encode failed: {}",
            stderr_txt.trim()
        )));
    }

    let bytes = std::fs::read(&out_path)?;
    if bytes.is_empty() {
        return Err(Error::other("SVG animation render produced empty video"));
    }

    let default_note = format!(
        "svg {} ({w}x{h} {:.2}s{} )",
        req.preset.as_str(),
        req.dur_s,
        if req.transparent { " alpha" } else { "" }
    );
    let note = req.note.as_deref().unwrap_or(&default_note);
    let provenance = json!({
        "tool": "craft_svg",
        "preset": req.preset.as_str(),
        "width": w,
        "height": h,
        "fps": fps,
        "dur_s": req.dur_s,
        "transparent": req.transparent,
        "elapsed_s": (started.elapsed().as_secs_f64() * 10.0).round() / 10.0,
    });
    let hint = format!("svg_anim.{ext}");
    library.import_bytes(
        store,
        &bytes,
        &hint,
        Some(note),
        req.source_job_id.as_deref(),
        Some(&provenance),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_parser_and_dimensions_work() {
        assert_eq!(
            SvgPreset::parse("lower_third").unwrap(),
            SvgPreset::LowerThird
        );
        assert_eq!(SvgPreset::parse("stamp").unwrap(), SvgPreset::RubberStamp);
        assert_eq!(SvgPreset::parse("crt").unwrap(), SvgPreset::TerminalType);
        assert_eq!(
            SvgPreset::parse("lyrics").unwrap(),
            SvgPreset::KineticLyrics
        );
        assert!(SvgPreset::parse("unknown").is_err());

        assert_eq!(
            resolve_svg_dimensions("21:9", None, None, 1920),
            (1456, 624)
        );
        assert_eq!(resolve_svg_dimensions("4:3", None, None, 1920), (960, 720));
        assert_eq!(
            resolve_svg_dimensions("16:9", Some(1281), Some(721), 1920),
            (1280, 720)
        );
    }

    #[test]
    fn built_in_presets_produce_valid_svg_and_csp_harness() {
        for preset in [
            SvgPreset::LowerThird,
            SvgPreset::RubberStamp,
            SvgPreset::TerminalType,
            SvgPreset::KineticLyrics,
        ] {
            let req = SvgRenderRequest {
                preset,
                svg_xml: None,
                source_job_id: None,
                inject_css: None,
                inject_script: None,
                title: Some("TEST <SCRIPT> & CO".into()),
                subtitle: Some("SUBTITLE".into()),
                lines: vec!["> line 1".into()],
                cues: vec![KineticCue {
                    text: "Line one".into(),
                    start_s: 0.2,
                    end_s: 2.0,
                }],
                theme: Some("vhs".into()),
                accent_color: Some("#F2D13D".into()),
                bg_color: None,
                progress_end: Some(99),
                dur_s: 3.0,
                fps: 24,
                aspect_ratio: "16:9".into(),
                width: None,
                height: None,
                transparent: true,
                note: None,
            };
            let (svg, css, js) = build_preset_svg(&req, 1280, 720).unwrap();
            assert!(svg.contains("<svg"), "preset {preset:?} missing <svg");
            assert!(
                !svg.contains("<SCRIPT>"),
                "XSS not XML-escaped in {preset:?}"
            );
            assert!(js.as_deref().unwrap_or("").contains("window.__setTime"));
            let html = build_svg_html_harness(
                &svg,
                1280,
                720,
                true,
                "#000000",
                css.as_deref(),
                js.as_deref(),
            );
            assert!(html.contains("default-src 'none'"));
            assert!(html.contains("window.__imaginariumStep"));
        }
    }
}
