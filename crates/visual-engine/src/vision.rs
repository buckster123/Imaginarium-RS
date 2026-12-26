//! Closed-Loop Vision Telemetry Critic (`analyze_rgba_frame`) + ITU-R BT.1702
//! luminance & red-saturation extraction for `PhotosensitivityGovernor`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisionTelemetry {
    pub width: u32,
    pub height: u32,
    pub mean_relative_luminance: f32,
    pub red_saturation_energy: f32,
    pub contrast_ratio: f32,
    /// 5-bucket luminance histogram (`[0..0.2, 0.2..0.4, 0.4..0.6, 0.6..0.8, 0.8..1.0]`).
    pub luminance_histogram_5: [f32; 5],
    /// Top 5 quantized dominant hex colors (`#RRGGBB`).
    pub dominant_palette_hex: Vec<String>,
    /// Normalized Sobel edge/clutter density (`0.0..=1.0`).
    pub edge_density: f32,
    pub gpu_frame_ms: f32,
}

/// Fast `4x4` spatial-tile luminance + saturated-red measurement used by
/// `PhotosensitivityGovernor::step_tiles` on every rendered frame so localized
/// partial-screen strobes (>= 1/16th screen area) cannot bypass whole-frame averaging.
pub fn measure_safety_tiles_4x4(rgba: &[u8], width: u32, height: u32) -> ([f32; 16], [f32; 16]) {
    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 || rgba.len() < w * h * 4 {
        return ([0.0; 16], [0.0; 16]);
    }
    let step = (w.min(h) / 96).max(1);
    let mut luma_acc = [0.0f64; 16];
    let mut red_acc = [0.0f64; 16];
    let mut counts = [0u64; 16];

    let mut y = 0;
    while y < h {
        let ty = ((y * 4) / h).min(3);
        let mut x = 0;
        while x < w {
            let tx = ((x * 4) / w).min(3);
            let tile = ty * 4 + tx;
            let idx = (y * w + x) * 4;
            let r = rgba[idx] as f32 / 255.0;
            let g = rgba[idx + 1] as f32 / 255.0;
            let b = rgba[idx + 2] as f32 / 255.0;
            let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            let red_sat = (r - g.max(b)).max(0.0);
            luma_acc[tile] += f64::from(luma);
            red_acc[tile] += f64::from(red_sat);
            counts[tile] += 1;
            x += step;
        }
        y += step;
    }

    let mut lumas = [0.0f32; 16];
    let mut reds = [0.0f32; 16];
    for i in 0..16 {
        if counts[i] > 0 {
            lumas[i] = (luma_acc[i] / counts[i] as f64) as f32;
            reds[i] = (red_acc[i] / counts[i] as f64) as f32;
        }
    }
    (lumas, reds)
}

/// Fast per-frame luminance + saturated-red measurement used by `PhotosensitivityGovernor`
/// on every rendered video frame (sub-millisecond strided sampling on 1080p!).
pub fn measure_safety_luma_red(rgba: &[u8], width: u32, height: u32) -> (f32, f32) {
    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 || rgba.len() < w * h * 4 {
        return (0.0, 0.0);
    }
    let step = (w.min(h) / 96).max(1);
    let mut luma_acc = 0.0f64;
    let mut red_acc = 0.0f64;
    let mut count = 0u64;

    let mut y = 0;
    while y < h {
        let mut x = 0;
        while x < w {
            let idx = (y * w + x) * 4;
            let r = rgba[idx] as f32 / 255.0;
            let g = rgba[idx + 1] as f32 / 255.0;
            let b = rgba[idx + 2] as f32 / 255.0;
            let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            let red_sat = (r - g.max(b)).max(0.0);
            luma_acc += f64::from(luma);
            red_acc += f64::from(red_sat);
            count += 1;
            x += step;
        }
        y += step;
    }
    if count == 0 {
        return (0.0, 0.0);
    }
    (
        (luma_acc / count as f64) as f32,
        (red_acc / count as f64) as f32,
    )
}

/// Compute full `VisionTelemetry` (luminance histogram, dominant 5-color palette,
/// contrast ratio, edge density) from an RGBA8 frame buffer.
pub fn analyze_rgba_frame(
    rgba: &[u8],
    width: u32,
    height: u32,
    gpu_frame_ms: f32,
) -> VisionTelemetry {
    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 || rgba.len() < w * h * 4 {
        return VisionTelemetry {
            width,
            height,
            mean_relative_luminance: 0.0,
            red_saturation_energy: 0.0,
            contrast_ratio: 1.0,
            luminance_histogram_5: [1.0, 0.0, 0.0, 0.0, 0.0],
            dominant_palette_hex: vec!["#000000".to_string()],
            edge_density: 0.0,
            gpu_frame_ms,
        };
    }

    let step = (w.min(h) / 128).max(1);
    let mut luma_acc = 0.0f64;
    let mut red_acc = 0.0f64;
    let mut hist = [0u64; 5];
    let mut palette_bins: BTreeMap<(u8, u8, u8), u64> = BTreeMap::new();
    let mut lumas = Vec::new();
    let mut edge_acc = 0.0f64;
    let mut edge_n = 0u64;

    let luma_at = |px: usize, py: usize| -> f32 {
        let idx = (py * w + px) * 4;
        0.2126 * (rgba[idx] as f32 / 255.0)
            + 0.7152 * (rgba[idx + 1] as f32 / 255.0)
            + 0.0722 * (rgba[idx + 2] as f32 / 255.0)
    };

    let mut y = 0;
    while y < h {
        let mut x = 0;
        while x < w {
            let idx = (y * w + x) * 4;
            let r = rgba[idx];
            let g = rgba[idx + 1];
            let b = rgba[idx + 2];
            let rf = r as f32 / 255.0;
            let gf = g as f32 / 255.0;
            let bf = b as f32 / 255.0;
            let luma = 0.2126 * rf + 0.7152 * gf + 0.0722 * bf;
            luma_acc += f64::from(luma);
            red_acc += f64::from((rf - gf.max(bf)).max(0.0));
            lumas.push(luma);

            let bucket = ((luma * 5.0) as usize).min(4);
            hist[bucket] += 1;

            // Quantize to 32-level RGB buckets for crisp dominant palette
            let qr = (r / 16) * 16 + 8;
            let qg = (g / 16) * 16 + 8;
            let qb = (b / 16) * 16 + 8;
            *palette_bins.entry((qr, qg, qb)).or_insert(0) += 1;

            if x + step < w && y + step < h {
                let gx = (luma_at(x + step, y) - luma).abs();
                let gy = (luma_at(x, y + step) - luma).abs();
                edge_acc += f64::from((gx * gx + gy * gy).sqrt());
                edge_n += 1;
            }
            x += step;
        }
        y += step;
    }

    let count = lumas.len().max(1) as f64;
    let mut hist_norm = [0.0f32; 5];
    for i in 0..5 {
        hist_norm[i] = ((hist[i] as f64 / count) as f32 * 1000.0).round() / 1000.0;
    }

    lumas.sort_by(|a, b| a.total_cmp(b));
    let p05 = lumas[(lumas.len() as f32 * 0.05) as usize];
    let p95 = lumas[((lumas.len() as f32 * 0.95) as usize).min(lumas.len() - 1)];
    let contrast_ratio = (((p95 + 0.05) / (p05 + 0.05)) * 100.0).round() / 100.0;

    let mut ranked: Vec<((u8, u8, u8), u64)> = palette_bins.into_iter().collect();
    ranked.sort_by_key(|b| std::cmp::Reverse(b.1));
    let dominant_palette_hex = ranked
        .into_iter()
        .take(5)
        .map(|((r, g, b), _)| format!("#{r:02X}{g:02X}{b:02X}"))
        .collect();

    let edge_density = if edge_n > 0 {
        (((edge_acc / edge_n as f64) as f32) * 4.0).clamp(0.0, 1.0)
    } else {
        0.0
    };

    VisionTelemetry {
        width,
        height,
        mean_relative_luminance: ((luma_acc / count) as f32 * 1000.0).round() / 1000.0,
        red_saturation_energy: ((red_acc / count) as f32 * 1000.0).round() / 1000.0,
        contrast_ratio,
        luminance_histogram_5: hist_norm,
        dominant_palette_hex,
        edge_density: (edge_density * 1000.0).round() / 1000.0,
        gpu_frame_ms: (gpu_frame_ms * 100.0).round() / 100.0,
    }
}

/// Encode RGBA8 pixels into lossless PNG bytes.
pub fn encode_rgba_png(rgba: &[u8], width: u32, height: u32) -> anyhow::Result<Vec<u8>> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, width, height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header()?;
        writer.write_image_data(rgba)?;
    }
    Ok(out)
}
