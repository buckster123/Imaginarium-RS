//! Imaginarium Visual Forge (Mk2) GPU Render Engine (`wgpu 30` + `naga 30`).

pub mod anatomy;
pub mod evolve;
pub mod isf;
pub mod passes;
pub mod presets;
pub mod renderer;
pub mod uniforms;
pub mod validator;
pub mod vector_overlay;
pub mod vision;

pub use anatomy::{anatomy_wgsl, list_anatomy_presets, SynthAnatomyPresetInfo};
pub use evolve::{
    evolve_visual_look, VisualEvolveMetrics, VisualEvolveOutput, VisualEvolveRequest,
    VisualEvolveTarget, VisualEvolvedCandidate,
};
pub use isf::{
    builtin_isf_source, list_builtin_isf_shaders, parse_isf_header, transpile_isf_to_wgsl,
    BuiltinIsfShader, IsfInput, IsfMetadata, IsfTranspileResult,
};
pub use passes::{
    derive_beauty_alpha, derive_depth_rgba, derive_edges_rgba, derive_flow_rgba, derive_pass_frame,
    RenderPassKind,
};
pub use presets::{list_builtin_presets, preset_wgsl, BuiltinVisualPreset};
pub use renderer::{ClipRenderStats, FrameCaptureOutput, HeadlessVisualRenderer};
pub use uniforms::{assemble_wgsl, FrameUniforms, STANDARD_WGSL_PRELUDE};
pub use validator::{
    compile_browser_shader_bundle, validate_wgsl, BrowserShaderBundle, WgslDiagnostic,
    WgslValidationResult,
};
pub use vector_overlay::VelloOverlayCompositor;
pub use vision::{
    analyze_rgba_frame, encode_rgba_png, measure_safety_luma_red, measure_safety_tiles_4x4,
    VisionTelemetry,
};

#[cfg(test)]
mod tests {
    use super::*;
    use visual_core::{LayerSource, LiveTelemetryFrame, VisualCommand, VisualProject};

    #[test]
    fn all_four_builtin_wgsl_presets_pass_naga_validation() {
        let presets = list_builtin_presets();
        assert_eq!(presets.len(), 4);
        for p in presets {
            let src = preset_wgsl(&p.id).expect("preset WGSL missing");
            let res = validate_wgsl(src, "fs_main");
            assert!(
                res.compiled,
                "preset '{}' failed naga validation: {:?}",
                p.id, res.diagnostics
            );
            assert!(
                !res.manifest.params.is_empty(),
                "preset '{}' should expose @param knobs",
                p.id
            );
            let bundle = compile_browser_shader_bundle(src, "fs_main")
                .expect("naga GLSL ES 3.00 transpilation");
            assert!(bundle.glsl_vs.contains("#version 300 es"));
            assert!(bundle.glsl_fs.contains("#version 300 es"));
            assert!(
                bundle.glsl_fs.contains(&bundle.uniform_block_name),
                "UBO name '{}' missing in GLSL FS:\n{}",
                bundle.uniform_block_name,
                &bundle.glsl_fs[..bundle.glsl_fs.len().min(800)]
            );
            assert!(
                bundle.glsl_fs.contains(&bundle.sampler_name),
                "sampler name '{}' missing in GLSL FS",
                bundle.sampler_name
            );
        }
    }

    #[test]
    fn naga_validator_reports_exact_user_line_for_self_healing() {
        let broken = r#"
// @param(speed, 0.1, 2.0, 1.0)
@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let bad: vec3<f32> = 1.0; // intentional type mismatch on line 5!
    return vec4<f32>(bad, 1.0);
}
"#;
        let res = validate_wgsl(broken, "fs_main");
        assert!(!res.compiled);
        assert_eq!(res.diagnostics.len(), 1);
        assert_eq!(
            res.diagnostics[0].line, 5,
            "expected exact user line 5, got {:?}",
            res.diagnostics[0]
        );
    }

    #[test]
    fn post_compositor_bt1702_clamps_rogue_shader_ignoring_u_gain_and_isf_rejects_macro_injection()
    {
        // 1. Rogue shader ignores `u_gain()` completely and strobes full-white <-> black on every frame!
        let rogue_wgsl = r#"
@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let phase = floor(u_time() * 24.0);
    let flash = select(0.0, 1.0, (i32(phase) % 2) == 0);
    return vec4<f32>(flash, flash, flash, 1.0);
}
"#;
        let mut proj = VisualProject::new("Rogue Strobe Test", (128, 72), 24, 1);
        visual_core::apply_visual_command(
            &mut proj,
            visual_core::Actor::Agent,
            &VisualCommand::UpsertLayer {
                layer: visual_core::VisualLayer {
                    id: "rogue".into(),
                    name: "Rogue Strobe".into(),
                    enabled: true,
                    opacity: 1.0,
                    blend_mode: visual_core::BlendMode::Normal,
                    camera: Default::default(),
                    source: LayerSource::LiveWgsl {
                        code: rogue_wgsl.into(),
                        entry_point: "fs_main".into(),
                        uniforms: Default::default(),
                        feedback_taps: 0,
                    },
                    manifest: Default::default(),
                },
            },
        );
        let tf = LiveTelemetryFrame {
            project_id: "rogue".into(),
            beat_pos: 1.0,
            bpm: 120.0,
            master_peak_db: [-6.0, -6.0],
            master_bands_7: [0.5; 7],
            track_envelopes: Default::default(),
            synth_probes: Default::default(),
            lookahead: None,
        };
        let cap = HeadlessVisualRenderer::with_shared(|renderer| {
            // Capture on an even frame (`2.0 * 24 = 48`) where raw rogue shader outputs pure 1.0 white!
            renderer.capture_frame(&proj, 2.0, &tf, Some(128), Some(72))
        })
        .expect("rogue strobe capture");
        assert!(
            cap.safety.clamped,
            "BT.1702 governor must detect 12 Hz strobe"
        );
        assert!(
            cap.safety.exposure_gain < 0.75,
            "exposure_gain should damp below 0.75, got {}",
            cap.safety.exposure_gain
        );
        assert!(
            cap.telemetry.mean_relative_luminance < 0.75,
            "post-compositor framebuffer must physically damp pure-white strobe, got luma={}",
            cap.telemetry.mean_relative_luminance
        );

        // 2. ISF macro injection (`NAME: "foo) ...\n#define ..."`) must fail closed, while color/point2d succeed!
        let bad_isf = r#"/*{
            "INPUTS": [{ "NAME": "TIME", "TYPE": "float", "DEFAULT": 1.0 }]
        }*/
        void main() { gl_FragColor = vec4(1.0); }"#;
        assert!(transpile_isf_to_wgsl(bad_isf).is_err());

        let rich_isf = r#"/*{
            "INPUTS": [
                { "NAME": "tint", "TYPE": "color", "DEFAULT": [0.9, 0.5, 0.2, 1.0] },
                { "NAME": "center", "TYPE": "point2d", "DEFAULT": [0.5, 0.5], "MIN": [0.0, 0.0], "MAX": [1.0, 1.0] }
            ]
        }*/
        void main() {
            float d = length(isf_FragNormCoord - center);
            gl_FragColor = vec4(tint.rgb * (1.0 - d), 1.0);
        }"#;
        let tr = transpile_isf_to_wgsl(rich_isf).expect("ISF color + point2d transpile");
        assert_eq!(tr.manifest.params.len(), 6);
        assert!(validate_wgsl(&tr.wgsl, "fs_main").compiled);
    }

    #[test]
    fn headless_wgpu_renders_obsidian_meridian_and_produces_vision_telemetry() {
        let mut proj = VisualProject::new("GPU Smoke", (320, 180), 24, 42);
        visual_core::apply_visual_command(
            &mut proj,
            visual_core::Actor::Agent,
            &VisualCommand::UpsertLayer {
                layer: visual_core::VisualLayer {
                    id: "bg".into(),
                    name: "Obsidian Meridian".into(),
                    enabled: true,
                    opacity: 1.0,
                    blend_mode: visual_core::BlendMode::Normal,
                    camera: Default::default(),
                    source: LayerSource::BuiltinPreset {
                        preset_id: "obsidian_meridian".into(),
                        uniforms: Default::default(),
                    },
                    manifest: Default::default(),
                },
            },
        );
        let tf = LiveTelemetryFrame {
            project_id: "test".into(),
            beat_pos: 4.0,
            bpm: 120.0,
            master_peak_db: [-6.0, -6.0],
            master_bands_7: [0.85, 0.72, 0.45, 0.55, 0.4, 0.65, 0.5],
            track_envelopes: Default::default(),
            synth_probes: Default::default(),
            lookahead: None,
        };
        let cap = HeadlessVisualRenderer::with_shared(|renderer| {
            renderer.capture_frame(&proj, 2.5, &tf, Some(320), Some(180))
        })
        .expect("headless GPU capture");
        assert!(cap.png_bytes.starts_with(&[137, 80, 78, 71]));
        assert!(cap.telemetry.mean_relative_luminance > 0.02);
        assert!(!cap.telemetry.dominant_palette_hex.is_empty());
        eprintln!(
            "Rendered 320x180 on {} ({}) in {:.2}ms | luma={:.3} contrast={:.2} palette={:?}",
            cap.adapter_name,
            cap.backend,
            cap.telemetry.gpu_frame_ms,
            cap.telemetry.mean_relative_luminance,
            cap.telemetry.contrast_ratio,
            cap.telemetry.dominant_palette_hex
        );
    }

    #[test]
    fn isf_v2_transpiler_anatomy_modes_and_vello_vector_overlay_render_cleanly() {
        // 1. Both built-in MIT ISF v2.0 shaders transpile via naga glsl-in -> wgsl-out -> glsl-out!
        let isfs = list_builtin_isf_shaders();
        assert_eq!(isfs.len(), 2);
        for item in &isfs {
            let raw = builtin_isf_source(&item.id).expect("builtin ISF missing");
            let tr = transpile_isf_to_wgsl(raw).expect("ISF transpile");
            assert!(!tr.manifest.params.is_empty());
            let val = validate_wgsl(&tr.wgsl, "fs_main");
            assert!(
                val.compiled,
                "transpiled ISF '{}' failed validation: {:?}",
                item.id, val.diagnostics
            );
            let bundle = compile_browser_shader_bundle(&tr.wgsl, "fs_main")
                .expect("ISF browser GLSL ES 3.00 bundle");
            assert!(bundle.glsl_fs.contains("#version 300 es"));
        }

        // 2. All 4 Post-Human SynthAnatomy modes validate & compile to WebGPU + WebGL2!
        let anatomies = list_anatomy_presets();
        assert_eq!(anatomies.len(), 4);
        for a in &anatomies {
            let src = anatomy_wgsl(a.mode);
            let val = validate_wgsl(src, "fs_main");
            assert!(
                val.compiled,
                "anatomy '{}' failed validation: {:?}",
                a.id, val.diagnostics
            );
            let bundle = compile_browser_shader_bundle(src, "fs_main")
                .expect("anatomy browser GLSL ES 3.00 bundle");
            assert!(bundle.glsl_fs.contains("#version 300 es"));
        }

        // 3. Headless GPU multi-layer render: EigenHeightfield + vello 0.12 VectorOverlay!
        let mut proj = VisualProject::new("V3 Anatomy + Vello Proof", (320, 180), 24, 99);
        visual_core::apply_visual_command(
            &mut proj,
            visual_core::Actor::Agent,
            &VisualCommand::UpsertLayer {
                layer: visual_core::VisualLayer {
                    id: "bg".into(),
                    name: "Eigen Heightfield".into(),
                    enabled: true,
                    opacity: 1.0,
                    blend_mode: visual_core::BlendMode::Normal,
                    camera: Default::default(),
                    source: LayerSource::SynthAnatomy {
                        mode: visual_core::AnatomyVisualMode::EigenHeightfield,
                        source_track: "eigen".into(),
                        palette: [
                            "#070A11".into(),
                            "#EEBA58".into(),
                            "#F27A3E".into(),
                            "#48DAF4".into(),
                        ],
                        camera: Default::default(),
                    },
                    manifest: Default::default(),
                },
            },
        );
        visual_core::apply_visual_command(
            &mut proj,
            visual_core::Actor::Agent,
            &VisualCommand::UpsertLayer {
                layer: visual_core::VisualLayer {
                    id: "hud".into(),
                    name: "Vello Telemetry HUD".into(),
                    enabled: true,
                    opacity: 0.95,
                    blend_mode: visual_core::BlendMode::Normal,
                    camera: Default::default(),
                    source: LayerSource::VectorOverlay {
                        elements: vec![
                            visual_core::VectorNode::Oscilloscope {
                                source_signal: "audio.band.sub".into(),
                                color_hex: "#48DAF4".into(),
                                y_norm: 0.84,
                                height_norm: 0.16,
                                stroke_px: 2.5,
                            },
                            visual_core::VectorNode::SpectrumBars {
                                color_low: "#E0B251".into(),
                                color_high: "#48DAF4".into(),
                                y_norm: 0.94,
                                height_norm: 0.14,
                            },
                            visual_core::VectorNode::RingPulse {
                                source_signal: "audio.band.bass".into(),
                                cx_norm: 0.5,
                                cy_norm: 0.5,
                                radius_norm: 0.22,
                                color_hex: "#E0B251".into(),
                            },
                            visual_core::VectorNode::TextBanner {
                                text: "DJ MC LIVE".into(),
                                x_norm: 0.04,
                                y_norm: 0.06,
                                size_px: 24.0,
                                color_hex: "#E0B251".into(),
                            },
                        ],
                    },
                    manifest: Default::default(),
                },
            },
        );
        let mut probes = std::collections::BTreeMap::new();
        probes.insert("eigen_modes".into(), vec![0.9, 0.7, 0.5, 0.8]);
        let tf = LiveTelemetryFrame {
            project_id: "v3_test".into(),
            beat_pos: 2.5,
            bpm: 140.0,
            master_peak_db: [-4.0, -4.5],
            master_bands_7: [0.92, 0.80, 0.55, 0.65, 0.50, 0.78, 0.62],
            track_envelopes: Default::default(),
            synth_probes: probes,
            lookahead: None,
        };
        let cap = HeadlessVisualRenderer::with_shared(|renderer| {
            renderer.capture_frame(&proj, 1.5, &tf, Some(320), Some(180))
        })
        .expect("V3 SynthAnatomy + Vello VectorOverlay GPU capture");
        assert!(cap.png_bytes.starts_with(&[137, 80, 78, 71]));
        assert!(cap.telemetry.mean_relative_luminance > 0.03);
    }

    #[test]
    fn phase_v4_multipass_derivations_and_gpu_look_evolution() {
        // 1. Multi-pass transforms (beauty_alpha, edges, depth, flow)
        let w = 64u32;
        let h = 36u32;
        let mut frame_a = vec![0u8; (w * h * 4) as usize];
        let mut frame_b = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                let bright_a = (x as i32 - 20).abs() < 8 && (y as i32 - 18).abs() < 8;
                let bright_b = (x as i32 - 26).abs() < 8 && (y as i32 - 18).abs() < 8;
                let v_a = if bright_a { 240 } else { 8 };
                let v_b = if bright_b { 240 } else { 8 };
                frame_a[i..i + 4].copy_from_slice(&[v_a, v_a / 2, 12, 255]);
                frame_b[i..i + 4].copy_from_slice(&[v_b, v_b / 2, 12, 255]);
            }
        }
        let alpha = derive_beauty_alpha(&frame_a, 0.06);
        assert_eq!(alpha[3], 0, "obsidian backdrop should key to transparent");
        let fg_idx = ((18 * w + 20) * 4 + 3) as usize;
        assert!(
            alpha[fg_idx] > 230,
            "bright foreground should remain opaque"
        );

        let edges = derive_edges_rgba(&frame_a, w, h);
        assert!(edges.iter().step_by(4).any(|&v| v > 200));

        let depth = derive_depth_rgba(&frame_a, w, h);
        assert!(depth[(18 * w + 20) as usize * 4] > depth[0] + 100);

        let flow = derive_flow_rgba(Some(&frame_a), &frame_b, w, h);
        assert!(flow
            .as_chunks::<4>()
            .0
            .iter()
            .any(|px| px[0] > 40 || px[1] > 40 || px[2] > 40));

        // 2. Live headless GPU evolutionary look discovery (4 gens x 6 pop)
        let mut proj = VisualProject::new("V4 Evolve Proof", (640, 360), 24, 7);
        visual_core::apply_visual_command(
            &mut proj,
            visual_core::Actor::Agent,
            &VisualCommand::UpsertLayer {
                layer: visual_core::VisualLayer {
                    id: "bg".into(),
                    name: "Obsidian Meridian".into(),
                    enabled: true,
                    opacity: 1.0,
                    blend_mode: visual_core::BlendMode::Normal,
                    camera: Default::default(),
                    source: LayerSource::BuiltinPreset {
                        preset_id: "obsidian_meridian".into(),
                        uniforms: Default::default(),
                    },
                    manifest: Default::default(),
                },
            },
        );
        let req = VisualEvolveRequest {
            generations: 4,
            population: 6,
            return_top_k: 2,
            seed: 42,
            ..Default::default()
        };
        let evo = HeadlessVisualRenderer::with_shared(|renderer| {
            evolve_visual_look(renderer, &proj, &req)
        })
        .expect("GPU look evolution");
        assert_eq!(evo.total_evaluated, 24);
        assert!(!evo.candidates.is_empty());
        assert!(evo.candidates[0].fitness > 0.3);
        assert!(evo.candidates[0]
            .preview_png
            .starts_with(&[137, 80, 78, 71]));
        eprintln!(
            "Evolved {} genomes on {} in {:.1}ms | winner fitness={:.3} uniforms={:?}",
            evo.total_evaluated,
            evo.adapter_name,
            evo.elapsed_ms,
            evo.candidates[0].fitness,
            evo.candidates[0].uniforms
        );
    }
}
