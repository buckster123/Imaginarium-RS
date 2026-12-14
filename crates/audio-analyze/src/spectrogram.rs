//! Compact, deterministic pure-Rust log-frequency spectrogram PNG renderer (`png` crate).
//!
//! Designed for vision-LLM inspection and Screening Room / Vue Mix HUD overlays:
//! log-scaled `20 Hz .. 20 kHz` vertical axis, `-80 dB .. 0 dB` Inferno perceptual
//! colormap, subtle horizontal reference ticks at the 7 canonical band edges.

use std::io::Cursor;

use crate::spectral::SpectralAnalysis;
use crate::types::SevenBandsDb;

pub const DEFAULT_SPEC_WIDTH: u32 = 512;
pub const DEFAULT_SPEC_HEIGHT: u32 = 192;

/// Render a deterministic RGB PNG spectrogram from an existing `SpectralAnalysis`.
pub fn render_spectrogram_png(
    spec: &SpectralAnalysis,
    width: u32,
    height: u32,
) -> anyhow::Result<Vec<u8>> {
    let w = width.clamp(64, 2048);
    let h = height.clamp(48, 1024);
    let mut rgb = vec![0u8; (w as usize) * (h as usize) * 3];

    let n_frames = spec.frame_mags.len();
    let bins = spec.fft_size / 2 + 1;
    let sr = f64::from(spec.sample_rate.max(8_000));
    let f_min = 20.0f64;
    let f_max = (sr * 0.48).clamp(1_000.0, 20_000.0);
    let log_min = f_min.ln();
    let log_max = f_max.ln();

    // Precompute row -> fractional FFT bin + whether this row sits on a 7-band divider
    let mut row_bins = Vec::with_capacity(h as usize);
    let mut band_divider = vec![false; h as usize];
    for y in 0..h {
        let frac_from_bottom = 1.0 - (f64::from(y) / f64::from((h - 1).max(1)));
        let hz = (log_min + frac_from_bottom * (log_max - log_min)).exp();
        let bin_f = (hz * spec.fft_size as f64 / sr).clamp(0.0, (bins - 1) as f64);
        row_bins.push(bin_f);
    }
    for &(lo, _) in SevenBandsDb::EDGES_HZ.iter().skip(1) {
        let frac = ((f64::from(lo).ln() - log_min) / (log_max - log_min)).clamp(0.0, 1.0);
        let y = ((1.0 - frac) * f64::from(h - 1)).round() as usize;
        if y < band_divider.len() {
            band_divider[y] = true;
        }
    }

    if n_frames > 0 && bins > 1 {
        for x in 0..w {
            let f_pos = if w <= 1 {
                0.0
            } else {
                (f64::from(x) / f64::from(w - 1)) * (n_frames.saturating_sub(1)) as f64
            };
            let f0 = (f_pos.floor() as usize).min(n_frames - 1);
            let f1 = (f0 + 1).min(n_frames - 1);
            let ft = (f_pos - f0 as f64) as f32;

            let mags0 = &spec.frame_mags[f0];
            let mags1 = &spec.frame_mags[f1];

            for y in 0..h {
                let b_pos = row_bins[y as usize];
                let b0 = (b_pos.floor() as usize).min(bins - 1);
                let b1 = (b0 + 1).min(bins - 1);
                let bt = (b_pos - b0 as f64) as f32;

                let m0 = mags0[b0] * (1.0 - bt) + mags0[b1] * bt;
                let m1 = mags1[b0] * (1.0 - bt) + mags1[b1] * bt;
                let mag = m0 * (1.0 - ft) + m1 * ft;

                let db = if mag <= 1e-5 {
                    -80.0
                } else {
                    (20.0 * mag.log10()).clamp(-80.0, 0.0)
                };
                let t = ((db + 80.0) / 80.0).clamp(0.0, 1.0);
                let [mut r, mut g, mut b] = inferno_colormap(t);

                // Subtle dashed reference guide along canonical 7-band boundaries
                if band_divider[y as usize] && (x % 6 < 2) {
                    r = r.saturating_add(28);
                    g = g.saturating_add(34);
                    b = b.saturating_add(44);
                }

                let idx = ((y as usize) * (w as usize) + (x as usize)) * 3;
                rgb[idx] = r;
                rgb[idx + 1] = g;
                rgb[idx + 2] = b;
            }
        }
    }

    let mut out = Vec::with_capacity((w as usize) * (h as usize) / 2);
    {
        let mut cursor = Cursor::new(&mut out);
        let mut encoder = png::Encoder::new(&mut cursor, w, h);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&rgb)?;
    }
    Ok(out)
}

/// Perceptual 5-stop Inferno colormap (`t` in `0.0..=1.0`).
fn inferno_colormap(t: f32) -> [u8; 3] {
    const STOPS: [(f32, [f32; 3]); 6] = [
        (0.00, [8.0, 6.0, 18.0]),
        (0.22, [58.0, 15.0, 108.0]),
        (0.45, [147.0, 38.0, 103.0]),
        (0.68, [221.0, 81.0, 58.0]),
        (0.86, [252.0, 165.0, 10.0]),
        (1.00, [252.0, 255.0, 164.0]),
    ];
    let t = t.clamp(0.0, 1.0);
    for w in STOPS.windows(2) {
        let (t0, c0) = w[0];
        let (t1, c1) = w[1];
        if t <= t1 {
            let f = if (t1 - t0).abs() < 1e-6 {
                0.0
            } else {
                (t - t0) / (t1 - t0)
            };
            return [
                (c0[0] + (c1[0] - c0[0]) * f).round() as u8,
                (c0[1] + (c1[1] - c0[1]) * f).round() as u8,
                (c0[2] + (c1[2] - c0[2]) * f).round() as u8,
            ];
        }
    }
    [252, 255, 164]
}
