//! Pure-Rust Spatial Mask Profiler (`O(W*H)` 2D Euclidean Distance Transform) & 3-Panel Preview.
//!
//! Clean-room MIT Rust port adapted from `ComfyUI-MiniMaxH3-Experiment/masks/{mask_profile,mask_profile_preview}.py`
//! (`Copyright (c) 2026 kentskooking`, MIT License), replacing `scipy.ndimage.distance_transform_edt`
//! with an exact `O(W * H)` Felzenszwalb-Huttenlocher 1D lower-parabola-envelope transform.

use std::io::Cursor;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::video_forge::h3_audio_envelope::{draw_text_5x7, encode_rgb_png, fill_rect, set_px};
use crate::video_forge::h3_timeline::{video_latent_steps, H3_FRAME_PER_TOKEN};

/// Falloff curve used by `interior_gradient` and `outward_overlap`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum H3MaskCurve {
    Smoothstep,
    Linear,
}

impl H3MaskCurve {
    pub fn parse(raw: &str) -> Result<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "smoothstep" | "smooth" | "default" => Ok(Self::Smoothstep),
            "linear" => Ok(Self::Linear),
            other => Err(Error::invalid_mode(format!(
                "unknown H3 mask curve '{other}' (expected smoothstep or linear)"
            ))),
        }
    }

    #[inline]
    fn eval(self, x: f32) -> f32 {
        let t = x.clamp(0.0, 1.0);
        match self {
            Self::Smoothstep => t * t * (3.0 - 2.0 * t),
            Self::Linear => t,
        }
    }
}

/// Spatial mask profiling modes (`masks/mask_profile.py`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum H3MaskProfileMode {
    /// Pass-through (`mask_A = input`, `mask_B = 1 - mask_A`).
    Original,
    /// Separable mirror-reflected Gaussian feathering (`sigma = 0.15 * kernel + 0.35`).
    Gaussian,
    /// Euclidean-distance interior ramp + optional outward tail (`0.25` contour boundary weight when `outer_fade > 0`).
    #[default]
    InteriorGradient,
    /// Non-complementary zero-gap overlap (`mask_A + mask_B >= 1.0`).
    OutwardOverlap,
    /// 50/50 overlap inside white (`mask_A = 0.5 * input`, `mask_B = 1 - mask_A`).
    AverageInside,
}

impl H3MaskProfileMode {
    pub fn parse(raw: &str) -> Result<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "original" | "none" => Ok(Self::Original),
            "gaussian" | "blur" => Ok(Self::Gaussian),
            "interior_gradient" | "interior-gradient" | "default" => Ok(Self::InteriorGradient),
            "outward_overlap" | "outward-overlap" => Ok(Self::OutwardOverlap),
            "average_inside" | "average-inside" => Ok(Self::AverageInside),
            other => Err(Error::invalid_mode(format!(
                "unknown H3 mask profile mode '{other}' (expected original, gaussian, interior_gradient, outward_overlap, or average_inside)"
            ))),
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Original => "original",
            Self::Gaussian => "gaussian",
            Self::InteriorGradient => "interior_gradient",
            Self::OutwardOverlap => "outward_overlap",
            Self::AverageInside => "average_inside",
        }
    }
}

/// Configuration for [`profile_mask_2d`] and [`profile_png_mask_file`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct H3MaskProfileSpec {
    #[serde(default)]
    pub mode: H3MaskProfileMode,
    /// Gaussian kernel width (`0..=256`, default `32`; used in `Gaussian` mode).
    #[serde(default = "default_blur")]
    pub blur: u32,
    /// Inward distance in pixels from the `0.5` contour to pure `1.0` (default `96.0`).
    #[serde(default = "default_transition_width")]
    pub transition_width: f32,
    /// Outward fade distance in pixels outside the `0.5` contour to `0.0` (default `24.0`).
    #[serde(default = "default_outer_fade")]
    pub outer_fade: f32,
    /// Ramp curve (`Smoothstep` or `Linear`, default `Smoothstep`).
    #[serde(default = "default_curve")]
    pub curve: H3MaskCurve,
}

fn default_blur() -> u32 {
    32
}
fn default_transition_width() -> f32 {
    96.0
}
fn default_outer_fade() -> f32 {
    24.0
}
fn default_curve() -> H3MaskCurve {
    H3MaskCurve::Smoothstep
}

impl Default for H3MaskProfileSpec {
    fn default() -> Self {
        Self {
            mode: H3MaskProfileMode::InteriorGradient,
            blur: 32,
            transition_width: 96.0,
            outer_fade: 24.0,
            curve: H3MaskCurve::Smoothstep,
        }
    }
}

/// Dual mask outputs `(mask_a, mask_b)` for a single `[height, width]` frame.
#[derive(Debug, Clone)]
pub struct H3ProfiledMask2d {
    pub width: usize,
    pub height: usize,
    pub mask_a: Vec<f32>,
    pub mask_b: Vec<f32>,
}

/// Exact `O(W * H)` 2D Euclidean Distance Transform matching `scipy.ndimage.distance_transform_edt(mask)`.
///
/// For every cell with `mask[y * w + x] == true`, returns the Euclidean distance in pixels to the
/// nearest `false` cell (`0.0` on `false` cells; `1.0` on 4-connected boundary `true` cells).
pub fn edt_2d(mask: &[bool], w: usize, h: usize) -> Vec<f32> {
    if w == 0 || h == 0 || mask.len() != w * h {
        return Vec::new();
    }
    const INF: f64 = 1e18;
    let mut grid: Vec<f64> = mask.iter().map(|&b| if b { INF } else { 0.0 }).collect();
    let max_dim = w.max(h);
    let mut buf_in = vec![0.0_f64; max_dim];
    let mut buf_out = vec![0.0_f64; max_dim];
    let mut v = vec![0usize; max_dim];
    let mut z = vec![0.0_f64; max_dim + 1];

    for x in 0..w {
        for y in 0..h {
            buf_in[y] = grid[y * w + x];
        }
        edt_1d_sq(&buf_in[..h], &mut buf_out[..h], &mut v, &mut z);
        for y in 0..h {
            grid[y * w + x] = buf_out[y];
        }
    }
    for y in 0..h {
        let row = &mut grid[y * w..(y + 1) * w];
        buf_in[..w].copy_from_slice(row);
        edt_1d_sq(&buf_in[..w], row, &mut v, &mut z);
    }

    grid.into_iter().map(|d| d.sqrt() as f32).collect()
}

fn edt_1d_sq(f: &[f64], out: &mut [f64], v: &mut [usize], z: &mut [f64]) {
    const INF: f64 = 1e18;
    let mut k = 0usize;
    let mut has_site = false;

    for (q, &fq) in f.iter().enumerate() {
        if fq >= INF {
            continue;
        }
        if !has_site {
            has_site = true;
            v[0] = q;
            z[0] = f64::NEG_INFINITY;
            z[1] = f64::INFINITY;
            continue;
        }
        loop {
            let vk = v[k];
            let s = ((fq + (q * q) as f64) - (f[vk] + (vk * vk) as f64))
                / (2.0 * (q as f64 - vk as f64));
            if s > z[k] {
                k += 1;
                v[k] = q;
                z[k] = s;
                z[k + 1] = f64::INFINITY;
                break;
            }
            if k == 0 {
                v[0] = q;
                z[0] = f64::NEG_INFINITY;
                z[1] = f64::INFINITY;
                break;
            }
            k -= 1;
        }
    }

    if !has_site {
        out.fill(INF);
        return;
    }

    let mut env_idx = 0usize;
    for (q, slot) in out.iter_mut().enumerate() {
        while z[env_idx + 1] < q as f64 {
            env_idx += 1;
        }
        let dx = q as f64 - v[env_idx] as f64;
        *slot = dx * dx + f[v[env_idx]];
    }
}

/// Apply [`H3MaskProfileSpec`] to a single 2D `[height, width]` `f32` mask (`[0.0, 1.0]`).
pub fn profile_mask_2d(
    frame: &[f32],
    width: usize,
    height: usize,
    spec: &H3MaskProfileSpec,
) -> Result<H3ProfiledMask2d> {
    if width == 0 || height == 0 || frame.len() != width * height {
        return Err(Error::invalid_mode(format!(
            "mask buffer length {} does not match {}x{}",
            frame.len(),
            width,
            height
        )));
    }
    let clamped: Vec<f32> = frame
        .iter()
        .map(|&v| {
            if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                0.0
            }
        })
        .collect();

    let (mask_a, mask_b) = match spec.mode {
        H3MaskProfileMode::Original => {
            let b: Vec<f32> = clamped.iter().map(|&a| 1.0 - a).collect();
            (clamped, b)
        }
        H3MaskProfileMode::AverageInside => {
            let a: Vec<f32> = clamped.iter().map(|&v| 0.5 * v).collect();
            let b: Vec<f32> = a.iter().map(|&v| 1.0 - v).collect();
            (a, b)
        }
        H3MaskProfileMode::Gaussian => {
            let blur = spec.blur.min(256);
            let a = if blur == 0 {
                clamped
            } else {
                gaussian_blur_mirror_2d(&clamped, width, height, blur)
            };
            let b: Vec<f32> = a.iter().map(|&v| (1.0 - v).clamp(0.0, 1.0)).collect();
            (a, b)
        }
        H3MaskProfileMode::InteriorGradient => {
            let inside: Vec<bool> = clamped.iter().map(|&v| v >= 0.5).collect();
            let all_true = inside.iter().all(|&b| b);
            let all_false = inside.iter().all(|&b| !b);
            if all_true {
                (vec![1.0; width * height], vec![0.0; width * height])
            } else if all_false {
                (vec![0.0; width * height], vec![1.0; width * height])
            } else {
                let tw = spec.transition_width.max(0.0);
                let of = spec.outer_fade.max(0.0);
                let edge_weight = if of > 0.0 { 0.25_f32 } else { 0.0_f32 };
                let dist_in = if tw > 0.0 {
                    Some(edt_2d(&inside, width, height))
                } else {
                    None
                };
                let outside: Vec<bool> = inside.iter().map(|&b| !b).collect();
                let dist_out = if of > 0.0 {
                    Some(edt_2d(&outside, width, height))
                } else {
                    None
                };

                let mut a = Vec::with_capacity(width * height);
                for idx in 0..(width * height) {
                    let val = if inside[idx] {
                        if let Some(ref di) = dist_in {
                            let d = (di[idx] - 0.5).max(0.0);
                            edge_weight + (1.0 - edge_weight) * spec.curve.eval(d / tw)
                        } else {
                            1.0
                        }
                    } else if let Some(ref do_buf) = dist_out {
                        let d = (do_buf[idx] - 0.5).max(0.0);
                        edge_weight * spec.curve.eval(1.0 - d / of)
                    } else {
                        0.0
                    };
                    a.push(val.clamp(0.0, 1.0));
                }
                let b: Vec<f32> = a.iter().map(|&v| 1.0 - v).collect();
                (a, b)
            }
        }
        H3MaskProfileMode::OutwardOverlap => {
            let inside: Vec<bool> = clamped.iter().map(|&v| v >= 0.5).collect();
            let all_true = inside.iter().all(|&b| b);
            let all_false = inside.iter().all(|&b| !b);
            if all_true {
                (vec![1.0; width * height], vec![0.0; width * height])
            } else if all_false {
                (vec![0.0; width * height], vec![1.0; width * height])
            } else {
                let of = spec.outer_fade.max(0.0);
                if of <= 0.0 {
                    let a: Vec<f32> = inside.iter().map(|&b| if b { 1.0 } else { 0.0 }).collect();
                    let b: Vec<f32> = inside.iter().map(|&b| if b { 0.0 } else { 1.0 }).collect();
                    (a, b)
                } else {
                    let outside: Vec<bool> = inside.iter().map(|&b| !b).collect();
                    let dist_out_a = edt_2d(&outside, width, height);
                    let dist_out_b = edt_2d(&inside, width, height);
                    let mut a = Vec::with_capacity(width * height);
                    let mut b = Vec::with_capacity(width * height);
                    for idx in 0..(width * height) {
                        if inside[idx] {
                            a.push(1.0);
                            let db = (dist_out_b[idx] - 0.5).max(0.0);
                            b.push(spec.curve.eval(1.0 - db / of));
                        } else {
                            let da = (dist_out_a[idx] - 0.5).max(0.0);
                            a.push(spec.curve.eval(1.0 - da / of));
                            b.push(1.0);
                        }
                    }
                    (a, b)
                }
            }
        }
    };

    Ok(H3ProfiledMask2d {
        width,
        height,
        mask_a,
        mask_b,
    })
}

/// Pool a sequence of `24 fps` spatial masks (`[num_frames][H * W]`) onto H3's `(1, 4, 4, 4, 4)`
/// temporal grid and bilinearly/box-average down to `(patch_w, patch_h)` DiT patch tokens
/// (`patch_w = video_w / 32`, `patch_h = video_h / 32`), ready for `vLLM-Omni` `video_noise_mask.json`.
pub fn pool_masks_to_h3_latent_patches(
    frames: &[Vec<f32>],
    src_w: usize,
    src_h: usize,
    target_frames: usize,
    patch_w: usize,
    patch_h: usize,
) -> Result<Vec<Vec<Vec<f32>>>> {
    if frames.is_empty() || src_w == 0 || src_h == 0 || patch_w == 0 || patch_h == 0 {
        return Err(Error::invalid_mode("empty mask frames or zero dimensions"));
    }
    for f in frames {
        if f.len() != src_w * src_h {
            return Err(Error::invalid_mode(
                "inconsistent frame dimensions in mask sequence",
            ));
        }
    }

    let t_lat = video_latent_steps(target_frames.max(5));
    let mut out = Vec::with_capacity(t_lat);
    let mut offset = 0usize;

    for k in 0..t_lat {
        let span = H3_FRAME_PER_TOKEN[k % 5];
        let mut pooled_2d = vec![0.0_f32; src_w * src_h];
        for s in 0..span {
            let f_idx = (offset + s).min(frames.len() - 1);
            for (dst, &val) in pooled_2d.iter_mut().zip(frames[f_idx].iter()) {
                *dst += val / (span as f32);
            }
        }
        offset += span;

        // Area-average onto `[patch_h][patch_w]`
        let mut grid = vec![vec![0.0_f32; patch_w]; patch_h];
        for (py, row) in grid.iter_mut().enumerate() {
            let y0 = (py * src_h) / patch_h;
            let y1 = (((py + 1) * src_h) / patch_h).max(y0 + 1).min(src_h);
            for (px, cell) in row.iter_mut().enumerate() {
                let x0 = (px * src_w) / patch_w;
                let x1 = (((px + 1) * src_w) / patch_w).max(x0 + 1).min(src_w);
                let mut sum = 0.0_f32;
                let mut count = 0usize;
                for y in y0..y1 {
                    for x in x0..x1 {
                        sum += pooled_2d[y * src_w + x];
                        count += 1;
                    }
                }
                *cell = (sum / (count.max(1) as f32)).clamp(0.0, 1.0);
            }
        }
        out.push(grid);
    }

    Ok(out)
}

/// Read a PNG mask file, apply [`H3MaskProfileSpec`], write grayscale `mask_a` PNG (plus optional
/// 3-panel side-by-side comparison preview PNG).
pub fn profile_png_mask_file(
    input_png: &Path,
    spec: &H3MaskProfileSpec,
    output_mask_a_png: &Path,
    output_preview_png: Option<&Path>,
) -> Result<(usize, usize)> {
    let bytes = std::fs::read(input_png)
        .map_err(|e| Error::other(format!("read PNG mask {}: {e}", input_png.display())))?;
    let (w, h, gray) = decode_png_to_luma_f32(&bytes)?;
    let profiled = profile_mask_2d(&gray, w, h, spec)?;

    if let Some(parent) = output_mask_a_png
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent)?;
    }
    let mask_a_png = encode_luma_png(&profiled.mask_a, w as u32, h as u32)?;
    std::fs::write(output_mask_a_png, mask_a_png)?;

    if let Some(prev_path) = output_preview_png {
        if let Some(parent) = prev_path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        let preview_bytes = render_mask_profile_preview_png(&gray, &profiled, spec, 0, 1)?;
        std::fs::write(prev_path, preview_bytes)?;
    }

    Ok((w, h))
}

/// Render the 3-panel side-by-side `Original | A - altered | B - complement` RGB PNG preview
/// (`masks/mask_profile_preview.py`).
pub fn render_mask_profile_preview_png(
    original: &[f32],
    profiled: &H3ProfiledMask2d,
    spec: &H3MaskProfileSpec,
    frame_index: usize,
    total_frames: usize,
) -> Result<Vec<u8>> {
    let w = profiled.width;
    let h = profiled.height;
    let canvas_w = 3 * w;
    let canvas_h = h + 64;
    let mut rgb = vec![0u8; canvas_w * canvas_h * 3];
    fill_rect(
        &mut rgb,
        canvas_w,
        canvas_h,
        0,
        0,
        canvas_w,
        canvas_h,
        [32, 32, 32],
    );

    for y in 0..h {
        for x in 0..w {
            let idx = y * w + x;
            let o = (original[idx].clamp(0.0, 1.0) * 255.0).round() as u8;
            let a = (profiled.mask_a[idx].clamp(0.0, 1.0) * 255.0).round() as u8;
            let b = (profiled.mask_b[idx].clamp(0.0, 1.0) * 255.0).round() as u8;
            set_px(&mut rgb, canvas_w, canvas_h, x, 32 + y, [o, o, o]);
            set_px(&mut rgb, canvas_w, canvas_h, w + x, 32 + y, [a, a, a]);
            set_px(&mut rgb, canvas_w, canvas_h, 2 * w + x, 32 + y, [b, b, b]);
        }
    }

    let b_title = if spec.mode == H3MaskProfileMode::OutwardOverlap {
        "B - OUTWARD OVERLAP"
    } else {
        "B - COMPLEMENT"
    };
    draw_text_5x7(
        &mut rgb,
        canvas_w,
        canvas_h,
        8,
        12,
        "ORIGINAL",
        [245, 245, 245],
    );
    draw_text_5x7(
        &mut rgb,
        canvas_w,
        canvas_h,
        w + 8,
        12,
        "A - ALTERED",
        [245, 245, 245],
    );
    draw_text_5x7(
        &mut rgb,
        canvas_w,
        canvas_h,
        2 * w + 8,
        12,
        b_title,
        [245, 245, 245],
    );

    let footer = format!(
        "FRAME {}/{} (INDEX {}) | {}X{} | {} | BLACK=0 WHITE=1",
        frame_index + 1,
        total_frames.max(1),
        frame_index,
        w,
        h,
        spec.mode.as_str().to_ascii_uppercase()
    );
    draw_text_5x7(
        &mut rgb,
        canvas_w,
        canvas_h,
        8,
        h + 44,
        &footer,
        [220, 220, 220],
    );

    encode_rgb_png(&rgb, canvas_w as u32, canvas_h as u32)
}

fn mirror_index(mut p: isize, n: usize) -> usize {
    if n <= 1 {
        return 0;
    }
    let max_i = (n - 1) as isize;
    let period = 2 * max_i;
    p = p.rem_euclid(period);
    if p > max_i {
        (period - p) as usize
    } else {
        p as usize
    }
}

fn gaussian_blur_mirror_2d(src: &[f32], w: usize, h: usize, blur: u32) -> Vec<f32> {
    let kernel_len = (if blur.is_multiple_of(2) {
        blur + 1
    } else {
        blur
    }) as usize;
    let sigma = (kernel_len as f32) * 0.15 + 0.35;
    let radius = (kernel_len / 2) as isize;
    let mut weights = Vec::with_capacity(kernel_len);
    let mut w_sum = 0.0_f32;
    for d in -radius..=radius {
        let g = (-((d * d) as f32) / (2.0 * sigma * sigma)).exp();
        weights.push(g);
        w_sum += g;
    }
    for g in &mut weights {
        *g /= w_sum;
    }

    let mut tmp = vec![0.0_f32; w * h];
    for y in 0..h {
        let row_off = y * w;
        for x in 0..w {
            let mut acc = 0.0_f32;
            for (ki, &kw) in weights.iter().enumerate() {
                let dx = (ki as isize) - radius;
                let sx = mirror_index((x as isize) + dx, w);
                acc += src[row_off + sx] * kw;
            }
            tmp[row_off + x] = acc;
        }
    }

    let mut out = vec![0.0_f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut acc = 0.0_f32;
            for (ki, &kw) in weights.iter().enumerate() {
                let dy = (ki as isize) - radius;
                let sy = mirror_index((y as isize) + dy, h);
                acc += tmp[sy * w + x] * kw;
            }
            out[y * w + x] = acc.clamp(0.0, 1.0);
        }
    }
    out
}

pub(crate) fn decode_png_to_luma_f32(bytes: &[u8]) -> Result<(usize, usize, Vec<f32>)> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder
        .read_info()
        .map_err(|e| Error::invalid_mode(format!("decode PNG mask header: {e}")))?;
    let buf_size = reader
        .output_buffer_size()
        .ok_or_else(|| Error::invalid_mode("PNG mask output buffer size overflow"))?;
    let mut buf = vec![0u8; buf_size];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| Error::invalid_mode(format!("decode PNG mask pixels: {e}")))?;
    let w = info.width as usize;
    let h = info.height as usize;
    let raw = &buf[..info.buffer_size()];

    let mut luma = Vec::with_capacity(w * h);
    match info.color_type {
        png::ColorType::Grayscale => {
            for &g in raw.iter().take(w * h) {
                luma.push(f32::from(g) / 255.0);
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for &[g, a] in raw.as_chunks::<2>().0.iter().take(w * h) {
                luma.push((f32::from(g) / 255.0) * (f32::from(a) / 255.0));
            }
        }
        png::ColorType::Rgb => {
            for &[r, g, b] in raw.as_chunks::<3>().0.iter().take(w * h) {
                let y = 0.2126 * f32::from(r) + 0.7152 * f32::from(g) + 0.0722 * f32::from(b);
                luma.push((y / 255.0).clamp(0.0, 1.0));
            }
        }
        png::ColorType::Rgba => {
            for &[r, g, b, a] in raw.as_chunks::<4>().0.iter().take(w * h) {
                // If painted as opaque RGB white-on-black mask, use luma; if transparent alpha mask, weight by alpha
                let y =
                    (0.2126 * f32::from(r) + 0.7152 * f32::from(g) + 0.0722 * f32::from(b)) / 255.0;
                let alpha = f32::from(a) / 255.0;
                luma.push((y * alpha).clamp(0.0, 1.0));
            }
        }
        other => {
            return Err(Error::invalid_mode(format!(
                "unsupported PNG mask color type: {other:?}"
            )));
        }
    }

    if luma.len() != w * h {
        return Err(Error::invalid_mode(
            "decoded PNG pixel count did not match width * height",
        ));
    }
    Ok((w, h, luma))
}

fn encode_luma_png(luma: &[f32], w: u32, h: u32) -> Result<Vec<u8>> {
    let gray: Vec<u8> = luma
        .iter()
        .map(|&v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
        .collect();
    let mut out = Vec::with_capacity(gray.len() / 2);
    {
        let mut cursor = Cursor::new(&mut out);
        let mut enc = png::Encoder::new(&mut cursor, w, h);
        enc.set_color(png::ColorType::Grayscale);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Fast);
        let mut writer = enc
            .write_header()
            .map_err(|e| Error::other(format!("mask PNG header: {e}")))?;
        writer
            .write_image_data(&gray)
            .map_err(|e| Error::other(format!("mask PNG data: {e}")))?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edt_2d_matches_exact_euclidean_distances_and_uniform_guards() {
        // 5x5 grid with a single `false` pixel in center (2, 2)
        let mut mask = vec![true; 25];
        mask[2 * 5 + 2] = false;
        let dist = edt_2d(&mask, 5, 5);
        assert_eq!(dist[2 * 5 + 2], 0.0);
        // 4-neighbors at distance 1.0
        assert!((dist[2 * 5 + 3] - 1.0).abs() < 1e-6);
        assert!((dist[5 + 2] - 1.0).abs() < 1e-6);
        // Corner (0, 0) at distance sqrt(4 + 4) = sqrt(8)
        assert!((dist[0] - 8.0_f32.sqrt()).abs() < 1e-5);

        // Uniform all-white frame must NOT fade at canvas edges!
        let all_white = vec![1.0_f32; 64 * 64];
        let prof = profile_mask_2d(&all_white, 64, 64, &H3MaskProfileSpec::default()).unwrap();
        assert!(prof.mask_a.iter().all(|&v| v == 1.0));
        assert!(prof.mask_b.iter().all(|&v| v == 0.0));
    }

    #[test]
    fn interior_gradient_outward_overlap_and_png_roundtrip() {
        let (w, h) = (80usize, 80usize);
        let mut square = vec![0.0_f32; w * h];
        for y in 20..60 {
            for x in 20..60 {
                square[y * w + x] = 1.0;
            }
        }

        // Interior gradient: center = 1.0, outer corners = 0.0, A + B == 1.0 everywhere
        let ig = profile_mask_2d(
            &square,
            w,
            h,
            &H3MaskProfileSpec {
                mode: H3MaskProfileMode::InteriorGradient,
                blur: 0,
                transition_width: 12.0,
                outer_fade: 8.0,
                curve: H3MaskCurve::Smoothstep,
            },
        )
        .unwrap();
        assert!((ig.mask_a[40 * w + 40] - 1.0).abs() < 1e-5);
        assert_eq!(ig.mask_a[0], 0.0);
        for (a, b) in ig.mask_a.iter().zip(ig.mask_b.iter()) {
            assert!((a + b - 1.0).abs() < 1e-5);
        }

        // Outward overlap: A + B >= 1.0 everywhere!
        let oo = profile_mask_2d(
            &square,
            w,
            h,
            &H3MaskProfileSpec {
                mode: H3MaskProfileMode::OutwardOverlap,
                blur: 0,
                transition_width: 12.0,
                outer_fade: 8.0,
                curve: H3MaskCurve::Smoothstep,
            },
        )
        .unwrap();
        for (a, b) in oo.mask_a.iter().zip(oo.mask_b.iter()) {
            assert!(*a + *b >= 1.0 - 1e-5);
        }

        // PNG mask file + 3-panel preview round-trip
        let dir = tempfile::tempdir().unwrap();
        let in_png = dir.path().join("in.png");
        let out_png = dir.path().join("out_a.png");
        let prev_png = dir.path().join("preview.png");
        std::fs::write(
            &in_png,
            encode_luma_png(&square, w as u32, h as u32).unwrap(),
        )
        .unwrap();

        let (rw, rh) = profile_png_mask_file(
            &in_png,
            &H3MaskProfileSpec::default(),
            &out_png,
            Some(&prev_png),
        )
        .expect("profile_png_mask_file");
        assert_eq!((rw, rh), (w, h));
        assert!(out_png.is_file());
        assert!(prev_png.is_file());
    }
}
