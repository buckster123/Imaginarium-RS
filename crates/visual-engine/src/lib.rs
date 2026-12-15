//! Imaginarium Visual Forge (Mk2) GPU Render Engine (`wgpu 30` + `naga 30`).

pub mod anatomy;
pub mod isf;
pub mod presets;
pub mod renderer;
pub mod uniforms;
pub mod validator;
pub mod vector_overlay;
pub mod vision;

pub use anatomy::{anatomy_wgsl, list_anatomy_presets, SynthAnatomyPresetInfo};
pub use isf::{
    builtin_isf_source, list_builtin_isf_shaders, parse_isf_header, transpile_isf_to_wgsl,
    BuiltinIsfShader, IsfInput, IsfMetadata, IsfTranspileResult,
};
pub use presets::{list_builtin_presets, preset_wgsl, BuiltinVisualPreset};
pub use renderer::{ClipRenderStats, FrameCaptureOutput, HeadlessVisualRenderer};
pub use uniforms::{assemble_wgsl, FrameUniforms, STANDARD_WGSL_PRELUDE};
pub use validator::{
    compile_browser_shader_bundle, validate_wgsl, BrowserShaderBundle, WgslDiagnostic,
    WgslValidationResult,
};
pub use vector_overlay::VelloOverlayCompositor;
pub use vision::{analyze_rgba_frame, encode_rgba_png, measure_safety_luma_red, VisionTelemetry};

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
        assert!(
            res.diagnostics[0].line >= 4 && res.diagnostics[0].line <= 6,
            "expected user line ~5, got {:?}",
            res.diagnostics[0]
        );
    }

    #[test]
    fn headless_wgpu_renders_obsidian_meridian_and_produces_vision_telemetry() {
        let renderer = HeadlessVisualRenderer::new().expect("wgpu headless adapter");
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
        let cap = renderer
            .capture_frame(&proj, 2.5, &tf, Some(320), Some(180))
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
        let renderer = HeadlessVisualRenderer::new().expect("wgpu headless adapter");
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
        let cap = renderer
            .capture_frame(&proj, 1.5, &tf, Some(320), Some(180))
            .expect("V3 SynthAnatomy + Vello VectorOverlay GPU capture");
        assert!(cap.png_bytes.starts_with(&[137, 80, 78, 71]));
        assert!(cap.telemetry.mean_relative_luminance > 0.03);
    }
}
