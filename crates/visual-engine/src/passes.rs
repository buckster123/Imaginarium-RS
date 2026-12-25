//! Phase V4 Multi-Pass AI Video Bridge (`beauty`, `beauty_alpha` VP9 `.webm`,
//! `depth`, `edges`, and `flow` dense optical flow field).
//!
//! Pure-Rust zero-dependency frame transforms derived directly from the live `wgpu 30`
//! RGBA readback buffer — enabling simultaneous single-sweep multi-pass rendering into
//! `library:{job_id}` for `craft_video` alpha overlays, MiniMax H3 `Ref2VA`, and V2V!

use serde::{Deserialize, Serialize};

/// Render pass exported by `HeadlessVisualRenderer::render_clip_multipass`.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum RenderPassKind {
    /// Standard full-color H.264 High `yuv420p` `.mp4` (+ optional audio mux).
    #[default]
    Beauty,
    /// Transparent VP9 `yuva420p` `.webm` with smooth luma-keyed obsidian backdrop
    /// (preserves crisp `vello` overlays) — plugs straight into `craft_video` `image_overlays`!
    BeautyAlpha,
    /// High-contrast Sobel structural contour map (H.264 `.mp4`) for V2V / ControlNet / Ref2VA.
    Edges,
    /// Atmospheric pseudo-depth map (bright foreground energy/geometry, dark deep-space backdrop).
    Depth,
    /// Dense frame-to-frame optical flow color wheel (HSV hue = direction, value = velocity).
    Flow,
}

impl RenderPassKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Beauty => "beauty",
            Self::BeautyAlpha => "beauty_alpha",
            Self::Edges => "edges",
            Self::Depth => "depth",
            Self::Flow => "flow",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::BeautyAlpha => "webm",
            _ => "mp4",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "" | "beauty" | "mp4" => Some(Self::Beauty),
            "beauty_alpha" | "alpha" | "webm" | "transparent" => Some(Self::BeautyAlpha),
            "edges" | "edge" | "canny" | "sobel" => Some(Self::Edges),
            "depth" | "z" | "zdepth" => Some(Self::Depth),
            "flow" | "optical_flow" | "motion" => Some(Self::Flow),
            _ => None,
        }
    }
}

#[inline]
fn luma_u8(r: u8, g: u8, b: u8) -> f32 {
    (0.2126 * f32::from(r) + 0.7152 * f32::from(g) + 0.0722 * f32::from(b)) / 255.0
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0).max(1e-5)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Convert an opaque obsidian-backdrop RGBA frame into a clean straight-alpha RGBA frame
/// for VP9 `yuva420p` `.webm` compositing.
pub fn derive_beauty_alpha(rgba: &[u8], luma_threshold: f32) -> Vec<u8> {
    let low = luma_threshold.clamp(0.02, 0.35);
    let high = (low + 0.14).min(0.65);
    let mut out = rgba.to_vec();
    for px in out.as_chunks_mut::<4>().0 {
        let max_c = f32::from(px[0].max(px[1]).max(px[2])) / 255.0;
        let lum = luma_u8(px[0], px[1], px[2]);
        let energy = max_c.max(lum);
        let a = smoothstep(low, high, energy);
        px[3] = (a * 255.0).round().clamp(0.0, 255.0) as u8;
    }
    out
}

/// Compute a crisp Sobel gradient magnitude contour map (white structural edges on black).
pub fn derive_edges_rgba(rgba: &[u8], width: u32, height: u32) -> Vec<u8> {
    let w = width as usize;
    let h = height as usize;
    let mut lum = vec![0.0f32; w * h];
    for (i, px) in rgba.as_chunks::<4>().0.iter().enumerate() {
        lum[i] = luma_u8(px[0], px[1], px[2]);
    }
    let mut out = vec![0u8; w * h * 4];
    for y in 0..h {
        let ym = y.saturating_sub(1);
        let yp = (y + 1).min(h - 1);
        for x in 0..w {
            let xm = x.saturating_sub(1);
            let xp = (x + 1).min(w - 1);
            let tl = lum[ym * w + xm];
            let tc = lum[ym * w + x];
            let tr = lum[ym * w + xp];
            let ml = lum[y * w + xm];
            let mr = lum[y * w + xp];
            let bl = lum[yp * w + xm];
            let bc = lum[yp * w + x];
            let br = lum[yp * w + xp];

            let gx = -tl - 2.0 * ml - bl + tr + 2.0 * mr + br;
            let gy = -tl - 2.0 * tc - tr + bl + 2.0 * bc + br;
            let mag = (gx * gx + gy * gy).sqrt();
            // Boost structural lines cleanly while suppressing background grain
            let v = (smoothstep(0.04, 0.55, mag) * 255.0)
                .round()
                .clamp(0.0, 255.0) as u8;
            let o = (y * w + x) * 4;
            out[o] = v;
            out[o + 1] = v;
            out[o + 2] = v;
            out[o + 3] = 255;
        }
    }
    out
}

/// Compute a smooth atmospheric pseudo-depth map (bright near foreground geometry/plasma,
/// dark deep-space far background) with soft radial perspective & local contrast emphasis.
pub fn derive_depth_rgba(rgba: &[u8], width: u32, height: u32) -> Vec<u8> {
    let w = width as usize;
    let h = height as usize;
    let inv_w = 1.0 / (w.max(1) as f32);
    let inv_h = 1.0 / (h.max(1) as f32);
    let mut out = vec![0u8; w * h * 4];

    for y in 0..h {
        let ny = (y as f32 * inv_h - 0.5) * 2.0;
        for x in 0..w {
            let nx = (x as f32 * inv_w - 0.5) * 2.0;
            let i = (y * w + x) * 4;
            let r = f32::from(rgba[i]) / 255.0;
            let g = f32::from(rgba[i + 1]) / 255.0;
            let b = f32::from(rgba[i + 2]) / 255.0;
            let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            let chroma = r.max(g).max(b) - r.min(g).min(b);
            // Foreground glow/geometry sits closer; radial perspective gently curves edges forward
            let radial_near = (1.0 - (nx * nx + ny * ny).sqrt() * 0.22).clamp(0.55, 1.0);
            let depth = ((lum * 0.78 + chroma * 0.38) * radial_near)
                .powf(0.75)
                .clamp(0.0, 1.0);
            let v = (depth * 255.0).round() as u8;
            out[i] = v;
            out[i + 1] = v;
            out[i + 2] = v;
            out[i + 3] = 255;
        }
    }
    out
}

#[inline]
fn hsv_to_rgb_u8(h_rad: f32, s: f32, v: f32) -> (u8, u8, u8) {
    let h = (h_rad.rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU) * 6.0;
    let c = v * s;
    let x = c * (1.0 - ((h % 2.0) - 1.0).abs());
    let m = v - c;
    let (r1, g1, b1) = match h as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    (
        ((r1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((g1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((b1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
    )
}

/// Compute a dense spatiotemporal optical-flow visualization (Middlebury/RAFT HSV color wheel:
/// hue = flow direction angle, value = motion magnitude) between `prev_rgba` and `cur_rgba`.
pub fn derive_flow_rgba(
    prev_rgba: Option<&[u8]>,
    cur_rgba: &[u8],
    width: u32,
    height: u32,
) -> Vec<u8> {
    let w = width as usize;
    let h = height as usize;
    let mut out = vec![0u8; w * h * 4];
    for px in out.as_chunks_mut::<4>().0 {
        px[3] = 255;
    }
    let Some(prev) = prev_rgba else {
        return out;
    };
    if prev.len() != cur_rgba.len() {
        return out;
    }

    let mut l0 = vec![0.0f32; w * h];
    let mut l1 = vec![0.0f32; w * h];
    for i in 0..(w * h) {
        let p = i * 4;
        l0[i] = luma_u8(prev[p], prev[p + 1], prev[p + 2]);
        l1[i] = luma_u8(cur_rgba[p], cur_rgba[p + 1], cur_rgba[p + 2]);
    }

    // Lucas-Kanade local Horn-Schunck-style gradient flow (fast O(W*H) per frame!)
    let eps = 0.015f32;
    for y in 1..h.saturating_sub(1) {
        for x in 1..w.saturating_sub(1) {
            let idx = y * w + x;
            let ix = 0.25 * ((l0[idx + 1] - l0[idx - 1]) + (l1[idx + 1] - l1[idx - 1]));
            let iy = 0.25 * ((l0[idx + w] - l0[idx - w]) + (l1[idx + w] - l1[idx - w]));
            let it = l1[idx] - l0[idx];

            let denom = ix * ix + iy * iy + eps;
            let vx = -(ix * it) / denom;
            let vy = -(iy * it) / denom;
            let mag = (vx * vx + vy * vy).sqrt();
            let val = (mag * 1.85).clamp(0.0, 1.0);
            let ang = vy.atan2(vx);
            let (r, g, b) = hsv_to_rgb_u8(ang, 0.92, val);
            let o = idx * 4;
            out[o] = r;
            out[o + 1] = g;
            out[o + 2] = b;
            out[o + 3] = 255;
        }
    }
    out
}

/// Transform a beauty RGBA frame into the target `RenderPassKind` RGBA buffer.
pub fn derive_pass_frame(
    pass: RenderPassKind,
    prev_beauty: Option<&[u8]>,
    cur_beauty: &[u8],
    width: u32,
    height: u32,
    alpha_luma_threshold: f32,
) -> Vec<u8> {
    match pass {
        RenderPassKind::Beauty => cur_beauty.to_vec(),
        RenderPassKind::BeautyAlpha => derive_beauty_alpha(cur_beauty, alpha_luma_threshold),
        RenderPassKind::Edges => derive_edges_rgba(cur_beauty, width, height),
        RenderPassKind::Depth => derive_depth_rgba(cur_beauty, width, height),
        RenderPassKind::Flow => derive_flow_rgba(prev_beauty, cur_beauty, width, height),
    }
}
