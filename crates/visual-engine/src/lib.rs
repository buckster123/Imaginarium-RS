//! Imaginarium Visual Forge (Mk2) GPU Render Engine (`wgpu 30` + `naga 30`).

pub mod presets;
pub mod renderer;
pub mod uniforms;
pub mod validator;
pub mod vision;

pub use presets::{list_builtin_presets, preset_wgsl, BuiltinVisualPreset};
pub use renderer::{ClipRenderStats, FrameCaptureOutput, HeadlessVisualRenderer};
pub use uniforms::{assemble_wgsl, FrameUniforms, STANDARD_WGSL_PRELUDE};
pub use validator::{
    compile_browser_shader_bundle, validate_wgsl, BrowserShaderBundle, WgslDiagnostic,
    WgslValidationResult,
};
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
}
