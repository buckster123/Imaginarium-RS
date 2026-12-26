//! Pure-Rust `vello 0.12` GPU 2D Vector Compositor sharing the `wgpu 30` Device!
//!
//! Renders crisp anti-aliased GPU 2D vector layers (`LayerSource::VectorOverlay`):
//! - `VectorNode::Oscilloscope` (live glowing waveform trace)
//! - `VectorNode::SpectrumBars` (14-bar interpolated perceptual spectrum analyzer)
//! - `VectorNode::RingPulse` (concentric audio-reactive geometric HUD rings)
//! - `VectorNode::TextBanner` (zero-font-dependency geometric vector stroke typography)

use std::num::NonZeroUsize;

use anyhow::{anyhow, Result};
use vello::kurbo::{Affine, BezPath, Cap, Circle, Join, Point, RoundedRect, Stroke};
use vello::peniko::{Color, Fill};
use vello::{AaConfig, AaSupport, RenderParams, Renderer, RendererOptions, Scene};
use visual_core::{
    sample_telemetry_signal, LayerSource, LiveTelemetryFrame, VectorNode, VisualProject,
};

fn parse_hex_color(hex: &str, alpha: f32) -> Color {
    let s = hex.trim().trim_start_matches('#');
    let (r, g, b) = if s.len() >= 6 {
        let r = u8::from_str_radix(&s[0..2], 16).unwrap_or(230);
        let g = u8::from_str_radix(&s[2..4], 16).unwrap_or(200);
        let b = u8::from_str_radix(&s[4..6], 16).unwrap_or(110);
        (r, g, b)
    } else {
        (224, 178, 81)
    };
    Color::from_rgba8(r, g, b, (alpha.clamp(0.0, 1.0) * 255.0).round() as u8)
}

fn lerp_color(a: Color, b: Color, t: f32, alpha: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    let ac = a.to_rgba8();
    let bc = b.to_rgba8();
    let r = (f32::from(ac.r) + (f32::from(bc.r) - f32::from(ac.r)) * t).round() as u8;
    let g = (f32::from(ac.g) + (f32::from(bc.g) - f32::from(ac.g)) * t).round() as u8;
    let bl = (f32::from(ac.b) + (f32::from(bc.b) - f32::from(ac.b)) * t).round() as u8;
    Color::from_rgba8(r, g, bl, (alpha.clamp(0.0, 1.0) * 255.0).round() as u8)
}

/// Reusable `vello 0.12` GPU 2D renderer sharing `HeadlessVisualRenderer`'s `wgpu 30` Device.
pub struct VelloOverlayCompositor {
    renderer: Renderer,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    staging_buf: wgpu::Buffer,
    width: u32,
    height: u32,
    padded_bytes_per_row: u32,
}

impl VelloOverlayCompositor {
    pub fn new(device: &wgpu::Device, width: u32, height: u32) -> Result<Self> {
        let renderer = Renderer::new(
            device,
            RendererOptions {
                use_cpu: false,
                antialiasing_support: AaSupport::area_only(),
                num_init_threads: NonZeroUsize::new(1),
                pipeline_cache: None,
            },
        )
        .map_err(|e| anyhow!("init vello 0.12 GPU renderer: {e:?}"))?;

        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vf_vello_overlay_tex"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());

        let unpadded = width * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_bytes_per_row = unpadded.div_ceil(align) * align;
        let staging_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("vf_vello_staging"),
            size: (padded_bytes_per_row as u64) * (height as u64),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        Ok(Self {
            renderer,
            texture,
            view,
            staging_buf,
            width,
            height,
            padded_bytes_per_row,
        })
    }

    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Returns `true` if `project` has at least one enabled non-empty `VectorOverlay` layer.
    pub fn has_vector_overlays(project: &VisualProject) -> bool {
        project.layers.iter().any(|l| {
            l.enabled
                && matches!(
                    &l.source,
                    LayerSource::VectorOverlay { elements } if !elements.is_empty()
                )
        })
    }

    /// Render all enabled `VectorOverlay` layers via `vello` on the GPU and alpha-composite
    /// them straight onto `dst_rgba` (in-place, `width * height * 4` bytes).
    pub fn composite_onto(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        project: &VisualProject,
        time_sec: f32,
        telemetry: &LiveTelemetryFrame,
        dst_rgba: &mut [u8],
    ) -> Result<()> {
        let mut scene = Scene::new();
        let w = self.width as f64;
        let h = self.height as f64;

        for layer in &project.layers {
            if !layer.enabled {
                continue;
            }
            let LayerSource::VectorOverlay { elements } = &layer.source else {
                continue;
            };
            let op = layer.opacity.clamp(0.0, 1.0);
            if op <= 0.001 {
                continue;
            }
            for node in elements {
                draw_vector_node(&mut scene, node, w, h, time_sec, telemetry, op);
            }
        }

        self.renderer
            .render_to_texture(
                device,
                queue,
                &scene,
                &self.view,
                &RenderParams {
                    base_color: Color::TRANSPARENT,
                    width: self.width,
                    height: self.height,
                    antialiasing_method: AaConfig::Area,
                },
            )
            .map_err(|e| anyhow!("vello render_to_texture failed: {e:?}"))?;

        // Copy vello overlay texture to staging readback buffer
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("vf_vello_copy"),
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &self.staging_buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.padded_bytes_per_row),
                    rows_per_image: Some(self.height),
                },
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );
        queue.submit(Some(encoder.finish()));

        let slice = self.staging_buf.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        let _ = device.poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(std::time::Duration::from_secs(5)),
        });
        rx.recv_timeout(std::time::Duration::from_secs(5))
            .map_err(|e| anyhow!("vello map_async channel timeout/error: {e}"))?
            .map_err(|e| anyhow!("vello map_async buffer error: {e}"))?;

        let data = slice
            .get_mapped_range()
            .map_err(|e| anyhow!("vello get_mapped_range failed: {e}"))?;
        let row_bytes = (self.width * 4) as usize;
        let stride = self.padded_bytes_per_row as usize;

        // Vello outputs premultiplied RGBA8: `out = src_premul + dst * (1 - src_a)`
        for y in 0..self.height as usize {
            let src_row = &data[y * stride..y * stride + row_bytes];
            let dst_row = &mut dst_rgba[y * row_bytes..(y + 1) * row_bytes];
            for px in 0..self.width as usize {
                let i = px * 4;
                let sa = src_row[i + 3] as u32;
                if sa == 0 {
                    continue;
                }
                if sa == 255 {
                    dst_row[i] = src_row[i];
                    dst_row[i + 1] = src_row[i + 1];
                    dst_row[i + 2] = src_row[i + 2];
                } else {
                    let inv = 255 - sa;
                    dst_row[i] =
                        (src_row[i] as u32 + (dst_row[i] as u32 * inv + 127) / 255).min(255) as u8;
                    dst_row[i + 1] = (src_row[i + 1] as u32
                        + (dst_row[i + 1] as u32 * inv + 127) / 255)
                        .min(255) as u8;
                    dst_row[i + 2] = (src_row[i + 2] as u32
                        + (dst_row[i + 2] as u32 * inv + 127) / 255)
                        .min(255) as u8;
                }
            }
        }
        drop(data);
        self.staging_buf.unmap();
        Ok(())
    }
}

fn draw_vector_node(
    scene: &mut Scene,
    node: &VectorNode,
    w: f64,
    h: f64,
    time_sec: f32,
    tf: &LiveTelemetryFrame,
    opacity: f32,
) {
    match node {
        VectorNode::Oscilloscope {
            source_signal,
            color_hex,
            y_norm,
            height_norm,
            stroke_px,
        } => {
            let sig = sample_telemetry_signal(tf, source_signal).max(0.15);
            let sub = tf.master_bands_7[0];
            let bass = tf.master_bands_7[1];
            let mid = tf.master_bands_7[3];
            let pres = tf.master_bands_7[5];
            let air = tf.master_bands_7[6];

            let cy = f64::from(y_norm.clamp(0.05, 0.95)) * h;
            let amp = f64::from(height_norm.clamp(0.02, 0.45)) * h * 0.5;
            let margin = w * 0.05;
            let span_w = w - margin * 2.0;
            let steps = 96usize;
            let mut path = BezPath::new();
            for i in 0..=steps {
                let u = i as f64 / steps as f64;
                let x = margin + u * span_w;
                let env = (u * std::f64::consts::PI).sin().powf(0.6);
                let w1 =
                    (u * 12.566 + f64::from(time_sec) * 6.0).sin() * f64::from(sub + bass) * 0.5;
                let w2 = (u * 31.415 - f64::from(time_sec) * 11.0).sin() * f64::from(mid) * 0.45;
                let w3 =
                    (u * 62.83 + f64::from(time_sec) * 19.0).cos() * f64::from(pres + air) * 0.25;
                let y = cy + (w1 + w2 + w3) * amp * env * f64::from(0.5 + 0.8 * sig);
                let pt = Point::new(x, y);
                if i == 0 {
                    path.move_to(pt);
                } else {
                    path.line_to(pt);
                }
            }
            let sw = f64::from(stroke_px.clamp(1.0, 14.0)) * (w / 1280.0).max(0.6);
            // Soft outer neon halo + crisp inner core
            let halo_stroke = Stroke::new(sw * 2.8)
                .with_caps(Cap::Round)
                .with_join(Join::Round);
            scene.stroke(
                &halo_stroke,
                Affine::IDENTITY,
                parse_hex_color(color_hex, 0.28 * opacity),
                None,
                &path,
            );
            let core_stroke = Stroke::new(sw).with_caps(Cap::Round).with_join(Join::Round);
            scene.stroke(
                &core_stroke,
                Affine::IDENTITY,
                parse_hex_color(color_hex, 0.94 * opacity),
                None,
                &path,
            );
        }
        VectorNode::SpectrumBars {
            color_low,
            color_high,
            y_norm,
            height_norm,
        } => {
            let c_lo = parse_hex_color(color_low, 1.0);
            let c_hi = parse_hex_color(color_high, 1.0);
            let base_y = f64::from(y_norm.clamp(0.15, 0.98)) * h;
            let max_h = f64::from(height_norm.clamp(0.04, 0.45)) * h;
            let n_bars = 14usize;
            let total_w = w * 0.36;
            let start_x = w * 0.045;
            let gap = total_w / n_bars as f64;
            let bar_w = gap * 0.62;

            for i in 0..n_bars {
                let bf = (i as f32 / (n_bars - 1) as f32) * 6.0;
                let lo = (bf.floor() as usize).min(6);
                let hi = (lo + 1).min(6);
                let frac = bf - bf.floor();
                let val = (tf.master_bands_7[lo] * (1.0 - frac) + tf.master_bands_7[hi] * frac)
                    .clamp(0.05, 1.0);
                let bh = f64::from(val) * max_h;
                let x = start_x + i as f64 * gap;
                let rect = RoundedRect::new(x, base_y - bh, x + bar_w, base_y, bar_w * 0.35);
                let col = lerp_color(c_lo, c_hi, i as f32 / (n_bars - 1) as f32, 0.88 * opacity);
                scene.fill(Fill::NonZero, Affine::IDENTITY, col, None, &rect);
            }
        }
        VectorNode::RingPulse {
            source_signal,
            cx_norm,
            cy_norm,
            radius_norm,
            color_hex,
        } => {
            let val = sample_telemetry_signal(tf, source_signal);
            let cx = f64::from(cx_norm.clamp(0.0, 1.0)) * w;
            let cy = f64::from(cy_norm.clamp(0.0, 1.0)) * h;
            let base_r = f64::from(radius_norm.clamp(0.02, 0.48)) * h.min(w);
            let r = base_r * (0.85 + 0.38 * f64::from(val));

            let sw = (2.5 + 3.0 * f64::from(val)) * (w / 1280.0).max(0.6);
            let c1 = Circle::new((cx, cy), r);
            scene.stroke(
                &Stroke::new(sw * 2.4),
                Affine::IDENTITY,
                parse_hex_color(color_hex, 0.22 * opacity),
                None,
                &c1,
            );
            scene.stroke(
                &Stroke::new(sw),
                Affine::IDENTITY,
                parse_hex_color(color_hex, 0.90 * opacity),
                None,
                &c1,
            );

            // Outer hairline radar ticks
            let c2 = Circle::new((cx, cy), r * 1.14);
            scene.stroke(
                &Stroke::new(1.2 * (w / 1280.0).max(0.6)),
                Affine::IDENTITY,
                parse_hex_color(color_hex, 0.45 * opacity),
                None,
                &c2,
            );
        }
        VectorNode::TextBanner {
            text,
            x_norm,
            y_norm,
            size_px,
            color_hex,
        } => {
            let up = text.trim().to_ascii_uppercase();
            if up.is_empty() {
                return;
            }
            let scale = (w / 1280.0).max(0.5);
            let ch_h = f64::from(size_px.clamp(12.0, 120.0)) * scale;
            let ch_w = ch_h * 0.62;
            let gap = ch_h * 0.24;
            let total_w = up.chars().count() as f64 * (ch_w + gap) - gap;
            let x0 = f64::from(x_norm.clamp(0.02, 0.95)) * w;
            let y0 = f64::from(y_norm.clamp(0.05, 0.95)) * h;

            // Subtle obsidian glass backdrop pill behind vector title
            let pad_x = ch_h * 0.48;
            let pad_y = ch_h * 0.34;
            let pill = RoundedRect::new(
                x0 - pad_x,
                y0 - pad_y,
                x0 + total_w + pad_x,
                y0 + ch_h + pad_y,
                ch_h * 0.26,
            );
            scene.fill(
                Fill::NonZero,
                Affine::IDENTITY,
                Color::from_rgba8(8, 12, 20, (0.68 * opacity * 255.0) as u8),
                None,
                &pill,
            );
            scene.stroke(
                &Stroke::new(1.4 * scale),
                Affine::IDENTITY,
                parse_hex_color(color_hex, 0.45 * opacity),
                None,
                &pill,
            );

            let mut path = BezPath::new();
            for (idx, ch) in up.chars().enumerate() {
                let gx = x0 + idx as f64 * (ch_w + gap);
                append_vector_glyph(&mut path, ch, gx, y0, ch_w, ch_h);
            }
            let sw = (ch_h * 0.11).clamp(1.6, 8.0);
            let stroke = Stroke::new(sw).with_caps(Cap::Round).with_join(Join::Round);
            scene.stroke(
                &stroke,
                Affine::IDENTITY,
                parse_hex_color(color_hex, 0.96 * opacity),
                None,
                &path,
            );
        }
    }
}

/// Crisp geometric vector stroke glyphs (0 external font files, infinite resolution!).
fn append_vector_glyph(p: &mut BezPath, ch: char, x: f64, y: f64, w: f64, h: f64) {
    let seg = |p: &mut BezPath, x0: f64, y0: f64, x1: f64, y1: f64| {
        p.move_to(Point::new(x + x0 * w, y + y0 * h));
        p.line_to(Point::new(x + x1 * w, y + y1 * h));
    };
    match ch {
        'A' => {
            seg(p, 0.0, 1.0, 0.5, 0.0);
            seg(p, 0.5, 0.0, 1.0, 1.0);
            seg(p, 0.2, 0.66, 0.8, 0.66);
        }
        'B' => {
            seg(p, 0.0, 0.0, 0.0, 1.0);
            seg(p, 0.0, 0.0, 0.78, 0.0);
            seg(p, 0.78, 0.0, 0.95, 0.22);
            seg(p, 0.95, 0.22, 0.78, 0.48);
            seg(p, 0.0, 0.48, 0.82, 0.48);
            seg(p, 0.82, 0.48, 1.0, 0.74);
            seg(p, 1.0, 0.74, 0.82, 1.0);
            seg(p, 0.82, 1.0, 0.0, 1.0);
        }
        'C' => {
            seg(p, 1.0, 0.16, 0.75, 0.0);
            seg(p, 0.75, 0.0, 0.22, 0.0);
            seg(p, 0.22, 0.0, 0.0, 0.22);
            seg(p, 0.0, 0.22, 0.0, 0.78);
            seg(p, 0.0, 0.78, 0.22, 1.0);
            seg(p, 0.22, 1.0, 0.75, 1.0);
            seg(p, 0.75, 1.0, 1.0, 0.84);
        }
        'D' => {
            seg(p, 0.0, 0.0, 0.0, 1.0);
            seg(p, 0.0, 0.0, 0.68, 0.0);
            seg(p, 0.68, 0.0, 1.0, 0.26);
            seg(p, 1.0, 0.26, 1.0, 0.74);
            seg(p, 1.0, 0.74, 0.68, 1.0);
            seg(p, 0.68, 1.0, 0.0, 1.0);
        }
        'E' => {
            seg(p, 1.0, 0.0, 0.0, 0.0);
            seg(p, 0.0, 0.0, 0.0, 1.0);
            seg(p, 0.0, 1.0, 1.0, 1.0);
            seg(p, 0.0, 0.5, 0.78, 0.5);
        }
        'F' => {
            seg(p, 1.0, 0.0, 0.0, 0.0);
            seg(p, 0.0, 0.0, 0.0, 1.0);
            seg(p, 0.0, 0.5, 0.78, 0.5);
        }
        'G' => {
            seg(p, 1.0, 0.16, 0.75, 0.0);
            seg(p, 0.75, 0.0, 0.2, 0.0);
            seg(p, 0.2, 0.0, 0.0, 0.22);
            seg(p, 0.0, 0.22, 0.0, 0.78);
            seg(p, 0.0, 0.78, 0.2, 1.0);
            seg(p, 0.2, 1.0, 0.85, 1.0);
            seg(p, 0.85, 1.0, 1.0, 0.8);
            seg(p, 1.0, 0.8, 1.0, 0.52);
            seg(p, 1.0, 0.52, 0.55, 0.52);
        }
        'H' => {
            seg(p, 0.0, 0.0, 0.0, 1.0);
            seg(p, 1.0, 0.0, 1.0, 1.0);
            seg(p, 0.0, 0.5, 1.0, 0.5);
        }
        'I' => {
            seg(p, 0.2, 0.0, 0.8, 0.0);
            seg(p, 0.5, 0.0, 0.5, 1.0);
            seg(p, 0.2, 1.0, 0.8, 1.0);
        }
        'J' => {
            seg(p, 0.85, 0.0, 0.85, 0.78);
            seg(p, 0.85, 0.78, 0.62, 1.0);
            seg(p, 0.62, 1.0, 0.22, 1.0);
            seg(p, 0.22, 1.0, 0.0, 0.78);
        }
        'K' => {
            seg(p, 0.0, 0.0, 0.0, 1.0);
            seg(p, 1.0, 0.0, 0.0, 0.52);
            seg(p, 0.28, 0.38, 1.0, 1.0);
        }
        'L' => {
            seg(p, 0.0, 0.0, 0.0, 1.0);
            seg(p, 0.0, 1.0, 1.0, 1.0);
        }
        'M' => {
            seg(p, 0.0, 1.0, 0.0, 0.0);
            seg(p, 0.0, 0.0, 0.5, 0.58);
            seg(p, 0.5, 0.58, 1.0, 0.0);
            seg(p, 1.0, 0.0, 1.0, 1.0);
        }
        'N' => {
            seg(p, 0.0, 1.0, 0.0, 0.0);
            seg(p, 0.0, 0.0, 1.0, 1.0);
            seg(p, 1.0, 1.0, 1.0, 0.0);
        }
        'O' | '0' => {
            seg(p, 0.22, 0.0, 0.78, 0.0);
            seg(p, 0.78, 0.0, 1.0, 0.22);
            seg(p, 1.0, 0.22, 1.0, 0.78);
            seg(p, 1.0, 0.78, 0.78, 1.0);
            seg(p, 0.78, 1.0, 0.22, 1.0);
            seg(p, 0.22, 1.0, 0.0, 0.78);
            seg(p, 0.0, 0.78, 0.0, 0.22);
            seg(p, 0.0, 0.22, 0.22, 0.0);
        }
        'P' => {
            seg(p, 0.0, 1.0, 0.0, 0.0);
            seg(p, 0.0, 0.0, 0.78, 0.0);
            seg(p, 0.78, 0.0, 1.0, 0.22);
            seg(p, 1.0, 0.22, 0.78, 0.52);
            seg(p, 0.78, 0.52, 0.0, 0.52);
        }
        'Q' => {
            append_vector_glyph(p, 'O', x, y, w, h);
            seg(p, 0.62, 0.68, 1.04, 1.06);
        }
        'R' => {
            append_vector_glyph(p, 'P', x, y, w, h);
            seg(p, 0.55, 0.52, 1.0, 1.0);
        }
        'S' | '5' => {
            seg(p, 1.0, 0.14, 0.76, 0.0);
            seg(p, 0.76, 0.0, 0.22, 0.0);
            seg(p, 0.22, 0.0, 0.0, 0.22);
            seg(p, 0.0, 0.22, 0.2, 0.48);
            seg(p, 0.2, 0.48, 0.8, 0.52);
            seg(p, 0.8, 0.52, 1.0, 0.76);
            seg(p, 1.0, 0.76, 0.78, 1.0);
            seg(p, 0.78, 1.0, 0.2, 1.0);
            seg(p, 0.2, 1.0, 0.0, 0.84);
        }
        'T' => {
            seg(p, 0.0, 0.0, 1.0, 0.0);
            seg(p, 0.5, 0.0, 0.5, 1.0);
        }
        'U' => {
            seg(p, 0.0, 0.0, 0.0, 0.78);
            seg(p, 0.0, 0.78, 0.22, 1.0);
            seg(p, 0.22, 1.0, 0.78, 1.0);
            seg(p, 0.78, 1.0, 1.0, 0.78);
            seg(p, 1.0, 0.78, 1.0, 0.0);
        }
        'V' => {
            seg(p, 0.0, 0.0, 0.5, 1.0);
            seg(p, 0.5, 1.0, 1.0, 0.0);
        }
        'W' => {
            seg(p, 0.0, 0.0, 0.22, 1.0);
            seg(p, 0.22, 1.0, 0.5, 0.45);
            seg(p, 0.5, 0.45, 0.78, 1.0);
            seg(p, 0.78, 1.0, 1.0, 0.0);
        }
        'X' => {
            seg(p, 0.0, 0.0, 1.0, 1.0);
            seg(p, 1.0, 0.0, 0.0, 1.0);
        }
        'Y' => {
            seg(p, 0.0, 0.0, 0.5, 0.52);
            seg(p, 1.0, 0.0, 0.5, 0.52);
            seg(p, 0.5, 0.52, 0.5, 1.0);
        }
        'Z' => {
            seg(p, 0.0, 0.0, 1.0, 0.0);
            seg(p, 1.0, 0.0, 0.0, 1.0);
            seg(p, 0.0, 1.0, 1.0, 1.0);
        }
        '1' => {
            seg(p, 0.25, 0.2, 0.55, 0.0);
            seg(p, 0.55, 0.0, 0.55, 1.0);
            seg(p, 0.2, 1.0, 0.9, 1.0);
        }
        '2' => {
            seg(p, 0.05, 0.22, 0.28, 0.0);
            seg(p, 0.28, 0.0, 0.78, 0.0);
            seg(p, 0.78, 0.0, 1.0, 0.24);
            seg(p, 1.0, 0.24, 0.0, 1.0);
            seg(p, 0.0, 1.0, 1.0, 1.0);
        }
        '3' => {
            seg(p, 0.05, 0.0, 0.85, 0.0);
            seg(p, 0.85, 0.0, 1.0, 0.24);
            seg(p, 1.0, 0.24, 0.78, 0.48);
            seg(p, 0.35, 0.48, 0.78, 0.48);
            seg(p, 0.78, 0.48, 1.0, 0.74);
            seg(p, 1.0, 0.74, 0.82, 1.0);
            seg(p, 0.82, 1.0, 0.05, 1.0);
        }
        '4' => {
            seg(p, 0.78, 1.0, 0.78, 0.0);
            seg(p, 0.78, 0.0, 0.0, 0.68);
            seg(p, 0.0, 0.68, 1.0, 0.68);
        }
        '6' => {
            seg(p, 0.88, 0.0, 0.25, 0.0);
            seg(p, 0.25, 0.0, 0.0, 0.3);
            seg(p, 0.0, 0.3, 0.0, 0.8);
            seg(p, 0.0, 0.8, 0.22, 1.0);
            seg(p, 0.22, 1.0, 0.8, 1.0);
            seg(p, 0.8, 1.0, 1.0, 0.76);
            seg(p, 1.0, 0.76, 0.8, 0.5);
            seg(p, 0.8, 0.5, 0.0, 0.5);
        }
        '7' => {
            seg(p, 0.0, 0.0, 1.0, 0.0);
            seg(p, 1.0, 0.0, 0.35, 1.0);
        }
        '8' => {
            append_vector_glyph(p, 'O', x, y, w, h);
            seg(p, 0.05, 0.5, 0.95, 0.5);
        }
        '9' => {
            seg(p, 1.0, 0.5, 0.2, 0.5);
            seg(p, 0.2, 0.5, 0.0, 0.26);
            seg(p, 0.0, 0.26, 0.22, 0.0);
            seg(p, 0.22, 0.0, 0.8, 0.0);
            seg(p, 0.8, 0.0, 1.0, 0.24);
            seg(p, 1.0, 0.24, 1.0, 0.8);
            seg(p, 1.0, 0.8, 0.75, 1.0);
            seg(p, 0.75, 1.0, 0.15, 1.0);
        }
        '-' | '—' => seg(p, 0.15, 0.5, 0.85, 0.5),
        '.' | '·' => seg(p, 0.45, 0.88, 0.55, 0.88),
        ':' => {
            seg(p, 0.45, 0.3, 0.55, 0.3);
            seg(p, 0.45, 0.75, 0.55, 0.75);
        }
        '/' => seg(p, 0.15, 1.0, 0.85, 0.0),
        '!' => {
            seg(p, 0.5, 0.0, 0.5, 0.68);
            seg(p, 0.5, 0.88, 0.5, 0.95);
        }
        '#' => {
            seg(p, 0.3, 0.05, 0.22, 0.95);
            seg(p, 0.78, 0.05, 0.7, 0.95);
            seg(p, 0.05, 0.35, 0.95, 0.35);
            seg(p, 0.05, 0.68, 0.95, 0.68);
        }
        _ => {}
    }
}
