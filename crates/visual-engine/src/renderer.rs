//! Headless `wgpu 30` GPU Renderer (Hardware Vulkan / Metal / D3D12 with automatic
//! `llvmpipe` fallback), ping-pong feedback textures, `PhotosensitivityGovernor`
//! enforcement, single-frame PNG + Vision Telemetry capture, and stdin-piped 60 fps
//! `ffmpeg` MP4 clip rendering!

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use visual_core::{
    LayerSource, LiveTelemetryFrame, PhotosensitivityGovernor, SafetyDecision,
    SignalBindingEvaluator, VisualLayer, VisualProject,
};

use crate::anatomy::anatomy_wgsl;
use crate::isf::{builtin_isf_source, transpile_isf_to_wgsl};
use crate::passes::{derive_pass_frame, RenderPassKind};
use crate::presets::{preset_wgsl, WGSL_OBSIDIAN_MERIDIAN};
use crate::uniforms::{assemble_wgsl, FrameUniforms};
use crate::validator::validate_wgsl;
use crate::vector_overlay::VelloOverlayCompositor;
use crate::vision::{
    analyze_rgba_frame, encode_rgba_png, measure_safety_luma_red, VisionTelemetry,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FrameCaptureOutput {
    pub adapter_name: String,
    pub backend: String,
    pub png_bytes: Vec<u8>,
    pub telemetry: VisionTelemetry,
    pub safety: SafetyDecision,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClipRenderStats {
    pub adapter_name: String,
    pub backend: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub frames_rendered: u32,
    pub duration_s: f64,
    pub avg_gpu_frame_ms: f32,
    pub wall_time_s: f64,
    pub safety_clamps_triggered: u64,
    pub last_frame_telemetry: VisionTelemetry,
}

/// Reusable headless `wgpu 30` GPU context.
pub struct HeadlessVisualRenderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pub adapter_name: String,
    pub backend: String,
}

static SHARED_GPU: OnceLock<Mutex<HeadlessVisualRenderer>> = OnceLock::new();

impl HeadlessVisualRenderer {
    /// Run a closure against the process-wide shared headless `wgpu 30` Vulkan/Metal/DX12
    /// device (avoids redundant GPU init AND eliminates Mesa RADV parallel Instance teardown races).
    pub fn with_shared<T, F>(f: F) -> Result<T>
    where
        F: FnOnce(&HeadlessVisualRenderer) -> Result<T>,
    {
        if let Some(m) = SHARED_GPU.get() {
            let guard = m
                .lock()
                .map_err(|_| anyhow!("shared wgpu renderer mutex poisoned"))?;
            return f(&guard);
        }
        static INIT_GUARD: Mutex<()> = Mutex::new(());
        let _init_lock = INIT_GUARD
            .lock()
            .map_err(|_| anyhow!("wgpu init mutex poisoned"))?;
        if let Some(m) = SHARED_GPU.get() {
            let guard = m
                .lock()
                .map_err(|_| anyhow!("shared wgpu renderer mutex poisoned"))?;
            return f(&guard);
        }
        let renderer = Self::new()?;
        let _ = SHARED_GPU.set(Mutex::new(renderer));
        let guard = SHARED_GPU
            .get()
            .ok_or_else(|| anyhow!("shared wgpu renderer unavailable"))?
            .lock()
            .map_err(|_| anyhow!("shared wgpu renderer mutex poisoned"))?;
        f(&guard)
    }

    /// Initialize a headless `wgpu 30` GPU device (prefers hardware Vulkan/Metal/DX12,
    /// falling back automatically to software `llvmpipe` when no hardware GPU is present).
    pub fn new() -> Result<Self> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .or_else(|_| {
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: None,
                force_fallback_adapter: true,
                apply_limit_buckets: false,
            }))
        })
        .map_err(|e| {
            anyhow!("no wgpu adapter available (neither hardware GPU nor llvmpipe): {e}")
        })?;

        let info = adapter.get_info();
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("visual_forge_headless"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::default().using_resolution(adapter.limits()),
            memory_hints: wgpu::MemoryHints::Performance,
            trace: wgpu::Trace::Off,
            experimental_features: wgpu::ExperimentalFeatures::disabled(),
        }))
        .context("wgpu request_device failed")?;

        Ok(Self {
            device,
            queue,
            adapter_name: info.name,
            backend: format!("{:?}", info.backend),
        })
    }

    fn resolve_active_layer(project: &VisualProject) -> (VisualLayer, String, String) {
        if let Some(layer) = project
            .layers
            .iter()
            .find(|l| l.enabled && !matches!(l.source, LayerSource::VectorOverlay { .. }))
        {
            let (code, entry) = match &layer.source {
                LayerSource::LiveWgsl {
                    code, entry_point, ..
                } => (code.clone(), entry_point.clone()),
                LayerSource::BuiltinPreset { preset_id, .. } => (
                    preset_wgsl(preset_id)
                        .unwrap_or(WGSL_OBSIDIAN_MERIDIAN)
                        .to_string(),
                    "fs_main".to_string(),
                ),
                LayerSource::SynthAnatomy { mode, .. } => {
                    (anatomy_wgsl(*mode).to_string(), "fs_main".to_string())
                }
                LayerSource::IsfShader { isf_path, .. } => {
                    let src_opt = builtin_isf_source(isf_path)
                        .map(str::to_string)
                        .or_else(|| std::fs::read_to_string(isf_path).ok());
                    if let Some(raw_isf) = src_opt {
                        if let Ok(tr) = transpile_isf_to_wgsl(&raw_isf) {
                            (tr.wgsl, "fs_main".to_string())
                        } else {
                            (WGSL_OBSIDIAN_MERIDIAN.to_string(), "fs_main".to_string())
                        }
                    } else {
                        (WGSL_OBSIDIAN_MERIDIAN.to_string(), "fs_main".to_string())
                    }
                }
                _ => (WGSL_OBSIDIAN_MERIDIAN.to_string(), "fs_main".to_string()),
            };
            let mut l = layer.clone();
            if l.manifest.params.is_empty() {
                l.manifest = visual_core::extract_wgsl_manifest(&code);
            }
            return (l, code, entry);
        }
        // Fallback showcase preset if project has zero layers yet
        let code = WGSL_OBSIDIAN_MERIDIAN.to_string();
        let layer = VisualLayer {
            id: "default".into(),
            name: "Obsidian Meridian".into(),
            enabled: true,
            opacity: 1.0,
            blend_mode: visual_core::BlendMode::Normal,
            camera: Default::default(),
            source: LayerSource::BuiltinPreset {
                preset_id: "obsidian_meridian".into(),
                uniforms: Default::default(),
            },
            manifest: visual_core::extract_wgsl_manifest(&code),
        };
        (layer, code, "fs_main".into())
    }

    fn build_pipeline(
        &self,
        user_code: &str,
        entry_point: &str,
    ) -> Result<(wgpu::RenderPipeline, wgpu::BindGroupLayout)> {
        let check = validate_wgsl(user_code, entry_point);
        if !check.compiled {
            let msg = check
                .diagnostics
                .iter()
                .map(|d| format!("line {}:{} — {}", d.line, d.col, d.message))
                .collect::<Vec<_>>()
                .join("; ");
            bail!("WGSL validation failed: {msg}");
        }
        let (full_src, _) = assemble_wgsl(user_code);
        let shader = self
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("visual_forge_wgsl"),
                source: wgpu::ShaderSource::Wgsl(full_src.into()),
            });

        let bgl = self
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("vf_bgl"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            });

        let layout = self
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("vf_pipeline_layout"),
                bind_group_layouts: &[Some(&bgl)],
                immediate_size: 0,
            });

        let pipeline = self
            .device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("vf_render_pipeline"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(entry_point),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        blend: Some(wgpu::BlendState::REPLACE),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            });
        Ok((pipeline, bgl))
    }

    /// Render a single headless frame at `time_sec` and return PNG bytes + `VisionTelemetry`.
    pub fn capture_frame(
        &self,
        project: &VisualProject,
        time_sec: f32,
        telemetry: &LiveTelemetryFrame,
        width_override: Option<u32>,
        height_override: Option<u32>,
    ) -> Result<FrameCaptureOutput> {
        let w = (width_override
            .unwrap_or(project.resolution.0)
            .clamp(64, 3840))
            & !1;
        let h = (height_override
            .unwrap_or(project.resolution.1)
            .clamp(64, 2160))
            & !1;
        let (layer, code, entry) = Self::resolve_active_layer(project);
        let (pipeline, bgl) = self.build_pipeline(&code, &entry)?;

        let mut rt = PingPongRenderTarget::new(&self.device, &bgl, w, h);
        let mut vello = if VelloOverlayCompositor::has_vector_overlays(project) {
            Some(VelloOverlayCompositor::new(&self.device, w, h)?)
        } else {
            None
        };
        let mut binding_eval = SignalBindingEvaluator::default();
        let mut gov = PhotosensitivityGovernor::new(project.safety.clone());
        let dt_ms = 1000.0 / project.target_fps.max(12) as f32;

        // Warm 2 ping-pong frames if feedback_taps > 0 so trails are populated on capture!
        let warmup = match layer.source {
            LayerSource::LiveWgsl { feedback_taps, .. } if feedback_taps > 0 => 2,
            LayerSource::BuiltinPreset { .. }
            | LayerSource::SynthAnatomy { .. }
            | LayerSource::IsfShader { .. } => 2,
            _ => 1,
        };
        let mut last_rgba = Vec::new();
        let mut last_ms = 0.0f32;
        let mut last_safety = SafetyDecision {
            exposure_gain: 1.0,
            clamped: false,
            general_flashes_1s: 0,
            red_flashes_1s: 0,
        };
        for step in 0..warmup {
            let t = (time_sec - (warmup - 1 - step) as f32 * (dt_ms / 1000.0)).max(0.0);
            let overrides = binding_eval.evaluate(project, telemetry, dt_ms);
            let u = FrameUniforms::from_telemetry(
                t,
                w,
                h,
                last_safety.exposure_gain,
                telemetry,
                &layer,
                &overrides,
            );
            let t0 = Instant::now();
            last_rgba = rt.render_and_readback(&self.device, &self.queue, &pipeline, &u)?;
            if step + 1 == warmup {
                if let Some(ref mut vc) = vello {
                    vc.composite_onto(
                        &self.device,
                        &self.queue,
                        project,
                        t,
                        telemetry,
                        &mut last_rgba,
                    )?;
                }
            }
            last_ms = t0.elapsed().as_secs_f32() * 1000.0;
            let (luma, red) = measure_safety_luma_red(&last_rgba, w, h);
            last_safety = gov.step(luma, red, dt_ms as f64 / 1000.0);
        }

        let vision = analyze_rgba_frame(&last_rgba, w, h, last_ms);
        let png_bytes = encode_rgba_png(&last_rgba, w, h)?;

        Ok(FrameCaptureOutput {
            adapter_name: self.adapter_name.clone(),
            backend: self.backend.clone(),
            png_bytes,
            telemetry: vision,
            safety: last_safety,
        })
    }

    pub(crate) fn resolve_active_layer_pub(
        project: &VisualProject,
    ) -> (VisualLayer, String, String) {
        Self::resolve_active_layer(project)
    }

    pub(crate) fn build_pipeline_pub(
        &self,
        user_code: &str,
        entry_point: &str,
    ) -> Result<(wgpu::RenderPipeline, wgpu::BindGroupLayout)> {
        self.build_pipeline(user_code, entry_point)
    }

    pub(crate) fn new_target_pub(
        &self,
        bgl: &wgpu::BindGroupLayout,
        width: u32,
        height: u32,
    ) -> PingPongRenderTarget {
        PingPongRenderTarget::new(&self.device, bgl, width, height)
    }

    pub(crate) fn render_on_target_pub(
        &self,
        rt: &mut PingPongRenderTarget,
        pipeline: &wgpu::RenderPipeline,
        uniforms: &FrameUniforms,
    ) -> Result<Vec<u8>> {
        rt.render_and_readback(&self.device, &self.queue, pipeline, uniforms)
    }

    /// Render one or more `RenderPassKind` outputs (`beauty` H.264 MP4, `beauty_alpha` VP9
    /// `yuva420p` transparent WebM, `edges` MP4, `depth` MP4, `flow` optical-flow MP4) in a
    /// SINGLE GPU render sweep!
    #[allow(clippy::too_many_arguments)]
    pub fn render_clip_multipass(
        &self,
        project: &VisualProject,
        frames: &[LiveTelemetryFrame],
        pass_outputs: &[(RenderPassKind, PathBuf)],
        audio_path: Option<&Path>,
        audio_start_s: f64,
        width_override: Option<u32>,
        height_override: Option<u32>,
        fps_override: Option<u32>,
        alpha_luma_threshold: f32,
    ) -> Result<ClipRenderStats> {
        if frames.is_empty() {
            bail!("cannot render visual clip with 0 telemetry frames");
        }
        if pass_outputs.is_empty() {
            bail!("render_clip_multipass requires at least one output pass");
        }
        let w = (width_override
            .unwrap_or(project.resolution.0)
            .clamp(64, 3840))
            & !1;
        let h = (height_override
            .unwrap_or(project.resolution.1)
            .clamp(64, 2160))
            & !1;
        let fps = fps_override.unwrap_or(project.target_fps).clamp(12, 120);

        let (layer, code, entry) = Self::resolve_active_layer(project);
        let (pipeline, bgl) = self.build_pipeline(&code, &entry)?;
        let mut rt = PingPongRenderTarget::new(&self.device, &bgl, w, h);
        let mut vello = if VelloOverlayCompositor::has_vector_overlays(project) {
            Some(VelloOverlayCompositor::new(&self.device, w, h)?)
        } else {
            None
        };
        let mut binding_eval = SignalBindingEvaluator::default();
        let mut gov = PhotosensitivityGovernor::new(project.safety.clone());

        let size_arg = format!("{w}x{h}");
        let fps_arg = fps.to_string();

        let mut encoders: Vec<(RenderPassKind, Child, Option<ChildStdin>)> =
            Vec::with_capacity(pass_outputs.len());
        for (pass, out_path) in pass_outputs {
            if let Some(parent) = out_path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut cmd = Command::new("ffmpeg");
            cmd.args([
                "-nostdin",
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "rawvideo",
                "-vcodec",
                "rawvideo",
                "-s",
                &size_arg,
                "-pix_fmt",
                "rgba",
                "-r",
                &fps_arg,
                "-i",
                "pipe:0",
            ]);
            let mux_audio = audio_path.is_some() && *pass != RenderPassKind::BeautyAlpha;
            if mux_audio {
                if let Some(ap) = audio_path {
                    if audio_start_s > 0.001 {
                        cmd.args(["-ss", &format!("{audio_start_s:.3}")]);
                    }
                    cmd.arg("-i").arg(ap);
                }
            }
            if *pass == RenderPassKind::BeautyAlpha {
                cmd.args([
                    "-c:v",
                    "libvpx-vp9",
                    "-pix_fmt",
                    "yuva420p",
                    "-auto-alt-ref",
                    "0",
                    "-crf",
                    "24",
                    "-b:v",
                    "0",
                    "-deadline",
                    "realtime",
                    "-cpu-used",
                    "6",
                    "-an",
                ]);
            } else {
                cmd.args([
                    "-c:v",
                    "libx264",
                    "-preset",
                    "medium",
                    "-crf",
                    "16",
                    "-pix_fmt",
                    "yuv420p",
                    "-profile:v",
                    "high",
                    "-movflags",
                    "+faststart",
                ]);
                if mux_audio {
                    cmd.args(["-c:a", "aac", "-b:a", "192k", "-shortest"]);
                } else {
                    cmd.arg("-an");
                }
            }
            cmd.arg(out_path)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::piped());

            let mut child = cmd
                .spawn()
                .with_context(|| format!("spawn ffmpeg for pass {}", pass.as_str()))?;
            let stdin = child
                .stdin
                .take()
                .ok_or_else(|| anyhow!("failed to open ffmpeg stdin for {}", pass.as_str()))?;
            encoders.push((*pass, child, Some(stdin)));
        }

        let wall_t0 = Instant::now();
        let dt_s = 1.0 / fps as f64;
        let dt_ms = (dt_s * 1000.0) as f32;
        let mut exposure_gain = 1.0f32;
        let mut gpu_ms_acc = 0.0f64;
        let mut prev_beauty: Option<Vec<u8>> = None;
        let mut last_rgba = Vec::new();
        let mut last_gpu_ms = 0.0f32;
        let need_prev = pass_outputs.iter().any(|(p, _)| *p == RenderPassKind::Flow);

        for (idx, tf) in frames.iter().enumerate() {
            let t_sec = idx as f32 / fps as f32;
            let overrides = binding_eval.evaluate(project, tf, dt_ms);
            let u =
                FrameUniforms::from_telemetry(t_sec, w, h, exposure_gain, tf, &layer, &overrides);
            let ft0 = Instant::now();
            let mut rgba = rt.render_and_readback(&self.device, &self.queue, &pipeline, &u)?;
            if let Some(ref mut vc) = vello {
                vc.composite_onto(&self.device, &self.queue, project, t_sec, tf, &mut rgba)?;
            }
            let fms = ft0.elapsed().as_secs_f32() * 1000.0;
            gpu_ms_acc += f64::from(fms);
            last_gpu_ms = fms;

            let (luma, red) = measure_safety_luma_red(&rgba, w, h);
            let safety = gov.step(luma, red, dt_s);
            exposure_gain = safety.exposure_gain;

            let mut derived_cache: BTreeMap<RenderPassKind, Vec<u8>> = BTreeMap::new();
            for (pass, _, stdin_opt) in &mut encoders {
                let bytes: &[u8] = if *pass == RenderPassKind::Beauty {
                    &rgba
                } else {
                    derived_cache
                        .entry(*pass)
                        .or_insert_with(|| {
                            derive_pass_frame(
                                *pass,
                                prev_beauty.as_deref(),
                                &rgba,
                                w,
                                h,
                                alpha_luma_threshold,
                            )
                        })
                        .as_slice()
                };
                if let Some(stdin) = stdin_opt.as_mut() {
                    stdin
                        .write_all(bytes)
                        .with_context(|| format!("write RGBA frame to {} pipe", pass.as_str()))?;
                }
            }

            if idx + 1 == frames.len() {
                last_rgba = rgba;
            } else if need_prev {
                prev_beauty = Some(rgba);
            }
        }

        for (pass, child, mut stdin_opt) in encoders {
            drop(stdin_opt.take());
            let status = child.wait_with_output()?;
            if !status.status.success() {
                bail!(
                    "ffmpeg pass '{}' failed: {}",
                    pass.as_str(),
                    String::from_utf8_lossy(&status.stderr)
                );
            }
        }

        let last_frame_telemetry = analyze_rgba_frame(&last_rgba, w, h, last_gpu_ms);
        let n_frames = frames.len() as u32;
        Ok(ClipRenderStats {
            adapter_name: self.adapter_name.clone(),
            backend: self.backend.clone(),
            width: w,
            height: h,
            fps,
            frames_rendered: n_frames,
            duration_s: (n_frames as f64 / fps as f64 * 1000.0).round() / 1000.0,
            avg_gpu_frame_ms: ((gpu_ms_acc / n_frames.max(1) as f64) as f32 * 100.0).round()
                / 100.0,
            wall_time_s: (wall_t0.elapsed().as_secs_f64() * 100.0).round() / 100.0,
            safety_clamps_triggered: gov.total_clamps,
            last_frame_telemetry,
        })
    }

    /// Deterministically render a full sequence of `LiveTelemetryFrame`s on the GPU
    /// and stream raw RGBA bytes directly into `ffmpeg` stdin -> H.264 High `yuv420p` MP4!
    #[allow(clippy::too_many_arguments)]
    pub fn render_clip_to_mp4(
        &self,
        project: &VisualProject,
        frames: &[LiveTelemetryFrame],
        out_mp4: &Path,
        audio_path: Option<&Path>,
        audio_start_s: f64,
        width_override: Option<u32>,
        height_override: Option<u32>,
        fps_override: Option<u32>,
    ) -> Result<ClipRenderStats> {
        if frames.is_empty() {
            bail!("cannot render visual clip with 0 telemetry frames");
        }
        let w = (width_override
            .unwrap_or(project.resolution.0)
            .clamp(64, 3840))
            & !1;
        let h = (height_override
            .unwrap_or(project.resolution.1)
            .clamp(64, 2160))
            & !1;
        let fps = fps_override.unwrap_or(project.target_fps).clamp(12, 120);

        let (layer, code, entry) = Self::resolve_active_layer(project);
        let (pipeline, bgl) = self.build_pipeline(&code, &entry)?;
        let mut rt = PingPongRenderTarget::new(&self.device, &bgl, w, h);
        let mut vello = if VelloOverlayCompositor::has_vector_overlays(project) {
            Some(VelloOverlayCompositor::new(&self.device, w, h)?)
        } else {
            None
        };
        let mut binding_eval = SignalBindingEvaluator::default();
        let mut gov = PhotosensitivityGovernor::new(project.safety.clone());

        if let Some(parent) = out_mp4.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let size_arg = format!("{w}x{h}");
        let fps_arg = fps.to_string();
        let mut cmd = Command::new("ffmpeg");
        cmd.args([
            "-nostdin",
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "rawvideo",
            "-vcodec",
            "rawvideo",
            "-s",
            &size_arg,
            "-pix_fmt",
            "rgba",
            "-r",
            &fps_arg,
            "-i",
            "pipe:0",
        ]);
        if let Some(ap) = audio_path {
            if audio_start_s > 0.001 {
                cmd.args(["-ss", &format!("{audio_start_s:.3}")]);
            }
            cmd.arg("-i").arg(ap);
        }
        cmd.args([
            "-c:v",
            "libx264",
            "-preset",
            "medium",
            "-crf",
            "16",
            "-pix_fmt",
            "yuv420p",
            "-profile:v",
            "high",
            "-movflags",
            "+faststart",
        ]);
        if audio_path.is_some() {
            cmd.args(["-c:a", "aac", "-b:a", "192k", "-shortest"]);
        } else {
            cmd.arg("-an");
        }
        cmd.arg(out_mp4)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());

        let mut child = cmd.spawn().context("spawn ffmpeg for visual_render_clip")?;
        let mut stdin = child
            .stdin
            .take()
            .ok_or_else(|| anyhow!("failed to open ffmpeg stdin"))?;

        let wall_t0 = Instant::now();
        let dt_s = 1.0 / fps as f64;
        let dt_ms = (dt_s * 1000.0) as f32;
        let mut exposure_gain = 1.0f32;
        let mut gpu_ms_acc = 0.0f64;
        let mut last_rgba = Vec::new();
        let mut last_gpu_ms = 0.0f32;

        for (idx, tf) in frames.iter().enumerate() {
            let t_sec = idx as f32 / fps as f32;
            let overrides = binding_eval.evaluate(project, tf, dt_ms);
            let u =
                FrameUniforms::from_telemetry(t_sec, w, h, exposure_gain, tf, &layer, &overrides);
            let ft0 = Instant::now();
            let mut rgba = rt.render_and_readback(&self.device, &self.queue, &pipeline, &u)?;
            if let Some(ref mut vc) = vello {
                vc.composite_onto(&self.device, &self.queue, project, t_sec, tf, &mut rgba)?;
            }
            let fms = ft0.elapsed().as_secs_f32() * 1000.0;
            gpu_ms_acc += f64::from(fms);
            last_gpu_ms = fms;

            let (luma, red) = measure_safety_luma_red(&rgba, w, h);
            let safety = gov.step(luma, red, dt_s);
            exposure_gain = safety.exposure_gain;

            stdin
                .write_all(&rgba)
                .context("write RGBA frame to ffmpeg pipe")?;
            if idx + 1 == frames.len() {
                last_rgba = rgba;
            }
        }

        drop(stdin);
        let status = child.wait_with_output()?;
        if !status.status.success() {
            bail!(
                "ffmpeg visual_render_clip failed: {}",
                String::from_utf8_lossy(&status.stderr)
            );
        }

        let last_frame_telemetry = analyze_rgba_frame(&last_rgba, w, h, last_gpu_ms);
        let n_frames = frames.len() as u32;
        Ok(ClipRenderStats {
            adapter_name: self.adapter_name.clone(),
            backend: self.backend.clone(),
            width: w,
            height: h,
            fps,
            frames_rendered: n_frames,
            duration_s: (n_frames as f64 / fps as f64 * 1000.0).round() / 1000.0,
            avg_gpu_frame_ms: ((gpu_ms_acc / n_frames.max(1) as f64) as f32 * 100.0).round()
                / 100.0,
            wall_time_s: (wall_t0.elapsed().as_secs_f64() * 100.0).round() / 100.0,
            safety_clamps_triggered: gov.total_clamps,
            last_frame_telemetry,
        })
    }
}

pub(crate) struct PingPongRenderTarget {
    width: u32,
    height: u32,
    padded_bytes_per_row: u32,
    uniform_buf: wgpu::Buffer,
    textures: [wgpu::Texture; 2],
    views: [wgpu::TextureView; 2],
    bind_groups: [wgpu::BindGroup; 2],
    staging_buf: wgpu::Buffer,
    cur_dst: usize,
}

impl PingPongRenderTarget {
    fn new(device: &wgpu::Device, bgl: &wgpu::BindGroupLayout, width: u32, height: u32) -> Self {
        let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("vf_uniform_buf"),
            size: std::mem::size_of::<FrameUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("vf_prev_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let make_tex = |lbl: &str| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(lbl),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            })
        };
        let t0 = make_tex("vf_rt_0");
        let t1 = make_tex("vf_rt_1");
        let v0 = t0.create_view(&Default::default());
        let v1 = t1.create_view(&Default::default());

        // bind_groups[0] reads v1 (used when drawing into v0); bind_groups[1] reads v0 (drawing into v1)
        let make_bg = |lbl: &str, prev_view: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(lbl),
                layout: bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: uniform_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(prev_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&sampler),
                    },
                ],
            })
        };
        let bg0 = make_bg("vf_bg_0", &v1);
        let bg1 = make_bg("vf_bg_1", &v0);

        let unpadded = width * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_bytes_per_row = unpadded.div_ceil(align) * align;

        let staging_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("vf_staging_readback"),
            size: (padded_bytes_per_row as u64) * (height as u64),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        Self {
            width,
            height,
            padded_bytes_per_row,
            uniform_buf,
            textures: [t0, t1],
            views: [v0, v1],
            bind_groups: [bg0, bg1],
            staging_buf,
            cur_dst: 0,
        }
    }

    fn render_and_readback(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pipeline: &wgpu::RenderPipeline,
        uniforms: &FrameUniforms,
    ) -> Result<Vec<u8>> {
        queue.write_buffer(&self.uniform_buf, 0, bytemuck::bytes_of(uniforms));

        let dst_idx = self.cur_dst;
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("vf_frame_encoder"),
        });
        {
            let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("vf_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.views[dst_idx],
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: None,
                multiview_mask: None,
            });
            rp.set_pipeline(pipeline);
            rp.set_bind_group(0, &self.bind_groups[dst_idx], &[]);
            rp.draw(0..3, 0..1);
        }

        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.textures[dst_idx],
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
            timeout: None,
        });
        rx.recv()
            .map_err(|e| anyhow!("wgpu map_async channel error: {e}"))?
            .map_err(|e| anyhow!("wgpu map_async buffer error: {e}"))?;

        let data = slice
            .get_mapped_range()
            .map_err(|e| anyhow!("wgpu get_mapped_range failed: {e}"))?;
        let row_bytes = (self.width * 4) as usize;
        let stride = self.padded_bytes_per_row as usize;
        let mut rgba = vec![0u8; row_bytes * self.height as usize];
        for y in 0..self.height as usize {
            let src = &data[y * stride..y * stride + row_bytes];
            rgba[y * row_bytes..(y + 1) * row_bytes].copy_from_slice(src);
        }
        drop(data);
        self.staging_buf.unmap();

        self.cur_dst = 1 - dst_idx;
        Ok(rgba)
    }
}
