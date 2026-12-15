//! Self-healing `naga 30` WGSL parser, validator, and dual-backend browser shader
//! bundle exporter (raw WGSL for native WebGPU + `naga::back::glsl` GLSL ES 3.00
//! for 60 fps WebGL2 on every plain-HTTP LAN device!).

use naga::back::glsl::{
    Options as GlslOptions, PipelineOptions as GlslPipelineOptions, Version as GlslVersion,
    Writer as GlslWriter, WriterFlags as GlslWriterFlags,
};
use naga::valid::{Capabilities, ValidationFlags, Validator};
use serde::{Deserialize, Serialize};
use visual_core::{extract_wgsl_manifest, VisualManifest};

use crate::uniforms::assemble_wgsl;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WgslDiagnostic {
    pub line: usize,
    pub col: usize,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WgslValidationResult {
    pub compiled: bool,
    pub entry_point: String,
    pub manifest: VisualManifest,
    pub diagnostics: Vec<WgslDiagnostic>,
}

/// Dual-backend browser shader bundle produced directly by `naga 30`:
/// - `wgsl`: full assembled WGSL for native browser WebGPU (`navigator.gpu`)
/// - `glsl_vs` / `glsl_fs`: `#version 300 es` WebGL2 vertex + fragment shaders
///   for locked 60 fps rendering on plain-HTTP LAN devices (Pi-5, TV, phones, Safari)
/// - `uniform_block_name` / `sampler_name`: exact GLSL uniform/sampler binding names
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowserShaderBundle {
    pub entry_point: String,
    pub wgsl: String,
    pub glsl_vs: String,
    pub glsl_fs: String,
    pub uniform_block_name: String,
    pub sampler_name: String,
    pub manifest: VisualManifest,
}

/// Validate agent-authored WGSL via `naga 30` (both parse and semantic validation)
/// and verify that the requested fragment `entry_point` exists.
pub fn validate_wgsl(user_code: &str, entry_point: &str) -> WgslValidationResult {
    let manifest = extract_wgsl_manifest(user_code);
    let (full_src, prelude_lines) = assemble_wgsl(user_code);

    let module = match naga::front::wgsl::parse_str(&full_src) {
        Ok(m) => m,
        Err(err) => {
            let (line, col) = err
                .location(&full_src)
                .map(|loc| {
                    let raw_line = loc.line_number as usize;
                    let adj_line = raw_line.saturating_sub(prelude_lines).max(1);
                    (adj_line, loc.line_position as usize)
                })
                .unwrap_or((1, 1));
            return WgslValidationResult {
                compiled: false,
                entry_point: entry_point.to_string(),
                manifest,
                diagnostics: vec![WgslDiagnostic {
                    line,
                    col,
                    message: err.message().to_string(),
                }],
            };
        }
    };

    // Semantic validation via naga Validator
    let mut validator = Validator::new(ValidationFlags::all(), Capabilities::default());
    if let Err(err) = validator.validate(&module) {
        let mut line = 1usize;
        let mut col = 1usize;
        if let Some((span, _)) = err.spans().next() {
            let loc = span.location(&full_src);
            line = (loc.line_number as usize)
                .saturating_sub(prelude_lines)
                .max(1);
            col = loc.line_position as usize;
        }
        return WgslValidationResult {
            compiled: false,
            entry_point: entry_point.to_string(),
            manifest,
            diagnostics: vec![WgslDiagnostic {
                line,
                col,
                message: err.emit_to_string(&full_src),
            }],
        };
    }

    // Confirm fragment entry point exists
    let has_fs = module
        .entry_points
        .iter()
        .any(|ep| ep.stage == naga::ShaderStage::Fragment && ep.name == entry_point);
    if !has_fs {
        return WgslValidationResult {
            compiled: false,
            entry_point: entry_point.to_string(),
            manifest,
            diagnostics: vec![WgslDiagnostic {
                line: 1,
                col: 1,
                message: format!(
                    "missing @fragment entry point '{entry_point}' (declare `@fragment fn {entry_point}(in: VsOut) -> @location(0) vec4<f32>`)"
                ),
            }],
        };
    }

    WgslValidationResult {
        compiled: true,
        entry_point: entry_point.to_string(),
        manifest,
        diagnostics: Vec::new(),
    }
}

/// Compile any Visual Forge WGSL shader into a dual-backend `BrowserShaderBundle`
/// (assembled WGSL for native WebGPU + `naga 30` GLSL ES 3.00 for WebGL2).
pub fn compile_browser_shader_bundle(
    user_code: &str,
    entry_point: &str,
) -> anyhow::Result<BrowserShaderBundle> {
    let manifest = extract_wgsl_manifest(user_code);
    let (full_src, _) = assemble_wgsl(user_code);
    let module = naga::front::wgsl::parse_str(&full_src)
        .map_err(|e| anyhow::anyhow!("WGSL parse failed: {}", e.emit_to_string(&full_src)))?;
    let mut validator = Validator::new(ValidationFlags::all(), Capabilities::default());
    let info = validator
        .validate(&module)
        .map_err(|e| anyhow::anyhow!("WGSL validation failed: {}", e.emit_to_string(&full_src)))?;

    let glsl_opts = GlslOptions {
        version: GlslVersion::Embedded {
            version: 300,
            is_webgl: true,
        },
        writer_flags: GlslWriterFlags::empty(),
        ..Default::default()
    };

    let mut glsl_vs = String::new();
    {
        let vs_pipe = GlslPipelineOptions {
            shader_stage: naga::ShaderStage::Vertex,
            entry_point: "vs_main".to_string(),
            multiview: None,
        };
        let mut writer = GlslWriter::new(
            &mut glsl_vs,
            &module,
            &info,
            &glsl_opts,
            &vs_pipe,
            naga::proc::BoundsCheckPolicies::default(),
        )
        .map_err(|e| anyhow::anyhow!("naga GLSL vertex writer init: {e:?}"))?;
        writer
            .write()
            .map_err(|e| anyhow::anyhow!("naga GLSL vertex write: {e:?}"))?;
    }

    let mut glsl_fs = String::new();
    let reflection = {
        let fs_pipe = GlslPipelineOptions {
            shader_stage: naga::ShaderStage::Fragment,
            entry_point: entry_point.to_string(),
            multiview: None,
        };
        let mut writer = GlslWriter::new(
            &mut glsl_fs,
            &module,
            &info,
            &glsl_opts,
            &fs_pipe,
            naga::proc::BoundsCheckPolicies::default(),
        )
        .map_err(|e| anyhow::anyhow!("naga GLSL fragment writer init: {e:?}"))?;
        writer
            .write()
            .map_err(|e| anyhow::anyhow!("naga GLSL fragment write: {e:?}"))?
    };

    // Detect emitted UBO block name (e.g. `layout(std140) uniform FrameUniforms_block_0Fragment {`)
    let uniform_block_name = glsl_fs
        .lines()
        .find_map(|l| {
            let t = l.trim();
            if let Some(idx) = t.find("FrameUniforms_block_") {
                let tail = &t[idx..];
                let name = tail
                    .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                    .next()
                    .unwrap_or("");
                if !name.is_empty() {
                    return Some(name.to_string());
                }
            }
            None
        })
        .unwrap_or_else(|| "FrameUniforms_block_0Fragment".to_string());

    let sampler_name = reflection
        .texture_mapping
        .keys()
        .next()
        .cloned()
        .unwrap_or_else(|| "prev_frame_prev_sampler".to_string());

    // Align WebGL2 FBO texture V-coordinate (bottom=0, top=1) with `in.uv` so ping-pong
    // `prev_frame` feedback trails sample the exact matching pixel without vertical flip!
    let glsl_vs = glsl_vs.replace("(0.5 - (p.y * 0.5))", "(0.5 + (p.y * 0.5))");

    Ok(BrowserShaderBundle {
        entry_point: entry_point.to_string(),
        wgsl: full_src,
        glsl_vs,
        glsl_fs,
        uniform_block_name,
        sampler_name,
        manifest,
    })
}
