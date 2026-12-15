//! Pure-Rust ISF v2.0 (Interactive Shader Format) Parser & `naga 30` GLSL -> WGSL Transpiler.
//!
//! Zero external unmaintained `isf` crate dependencies — parses the `/*{ ... }*/` ISF JSON
//! header, extracts `INPUTS` directly into Visual Forge's `VisualManifest` (`@param` knobs),
//! maps ISF GLSL conventions (`TIME`, `RENDERSIZE`, `isf_FragNormCoord`, `IMG_NORM_PIXEL`,
//! `IMG_THIS_NORM_PIXEL`, `gl_FragColor`) onto our standard `FrameUniforms` + `prev_frame`,
//! compiles via `naga::front::glsl`, and emits clean WGSL via `naga::back::wgsl`!

use anyhow::{anyhow, bail, Context, Result};
use naga::back::wgsl::{Writer as WgslWriter, WriterFlags as WgslWriterFlags};
use naga::front::glsl::{Frontend as GlslFrontend, Options as GlslInOptions};
use naga::valid::{Capabilities, ValidationFlags, Validator};
use serde::{Deserialize, Serialize};
use visual_core::{VisualManifest, VisualParamKind, VisualParamSpec};

/// Built-in MIT/CC0 ISF v2.0 showcase descriptor.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuiltinIsfShader {
    pub id: String,
    pub name: String,
    pub description: String,
    pub license: String,
    pub manifest: VisualManifest,
}

/// Parsed ISF v2.0 header metadata (`/*{ ... }*/`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct IsfMetadata {
    #[serde(default, rename = "DESCRIPTION")]
    pub description: String,
    #[serde(default, rename = "CREDIT")]
    pub credit: String,
    #[serde(default, rename = "ISFVSN")]
    pub isfvsn: String,
    #[serde(default, rename = "CATEGORIES")]
    pub categories: Vec<String>,
    #[serde(default, rename = "INPUTS")]
    pub inputs: Vec<IsfInput>,
    #[serde(default, rename = "PASSES")]
    pub passes: Vec<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IsfInput {
    #[serde(rename = "NAME")]
    pub name: String,
    #[serde(rename = "TYPE")]
    pub kind: String,
    #[serde(default, rename = "LABEL")]
    pub label: Option<String>,
    #[serde(default, rename = "DEFAULT")]
    pub default: Option<serde_json::Value>,
    #[serde(default, rename = "MIN")]
    pub min: Option<serde_json::Value>,
    #[serde(default, rename = "MAX")]
    pub max: Option<serde_json::Value>,
}

/// Result of transpiling an ISF v2.0 `.fs` shader to native Visual Forge WGSL.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IsfTranspileResult {
    pub metadata: IsfMetadata,
    pub manifest: VisualManifest,
    /// Full self-contained WGSL module (with `@group(0)` bindings + `vs_main` + `fs_main`)
    /// ready for `wgpu 30`, browser WebGPU, and `naga` WebGL2 export!
    pub wgsl: String,
    pub persistent_passes: usize,
}

/// Extract the leading `/*{ ... }*/` ISF JSON header and return `(IsfMetadata, glsl_body)`.
pub fn parse_isf_header(source: &str) -> Result<(IsfMetadata, String)> {
    let trimmed = source.trim_start();
    let Some(start) = trimmed.find("/*") else {
        bail!("ISF shader missing leading /*{{ ... }}*/ JSON header");
    };
    let rest = &trimmed[start + 2..];
    let Some(end) = rest.find("*/") else {
        bail!("unterminated ISF JSON header comment");
    };
    let json_raw = rest[..end].trim();
    let meta: IsfMetadata =
        serde_json::from_str(json_raw).context("parse ISF /*{ ... }*/ JSON header")?;
    let body = rest[end + 2..].to_string();
    Ok((meta, body))
}

/// Convert ISF `INPUTS` into Visual Forge's `VisualManifest` + GLSL accessor macros.
fn build_manifest_and_input_decls(meta: &IsfMetadata) -> (VisualManifest, String) {
    let mut params = Vec::new();
    let mut decls = String::new();

    for inp in &meta.inputs {
        if params.len() >= 16 {
            break;
        }
        let idx = params.len();
        let slot = idx / 4;
        let lane = match idx % 4 {
            0 => "x",
            1 => "y",
            2 => "z",
            _ => "w",
        };
        let label = inp.label.clone().unwrap_or_else(|| inp.name.clone());
        match inp.kind.to_ascii_lowercase().as_str() {
            "float" | "long" => {
                let min = inp.min.as_ref().and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                let max = inp.max.as_ref().and_then(|v| v.as_f64()).unwrap_or(1.0) as f32;
                let default = inp
                    .default
                    .as_ref()
                    .and_then(|v| v.as_f64())
                    .unwrap_or(f64::from((min + max) * 0.5)) as f32;
                params.push(VisualParamSpec {
                    name: inp.name.clone(),
                    label,
                    kind: VisualParamKind::Float,
                    min,
                    max,
                    default,
                });
                decls.push_str(&format!(
                    "#define {} (u.params[{}].{})\n",
                    inp.name, slot, lane
                ));
            }
            "bool" | "event" => {
                let default = if inp
                    .default
                    .as_ref()
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false)
                {
                    1.0
                } else {
                    0.0
                };
                params.push(VisualParamSpec {
                    name: inp.name.clone(),
                    label,
                    kind: VisualParamKind::Bool,
                    min: 0.0,
                    max: 1.0,
                    default,
                });
                decls.push_str(&format!(
                    "#define {} (u.params[{}].{} > 0.5)\n",
                    inp.name, slot, lane
                ));
            }
            _ => {
                // Skip non-scalar image inputs cleanly (audio/feedback bound via prev_frame)
            }
        }
    }

    (VisualManifest { params }, decls)
}

/// Transpile an ISF v2.0 `.fs` shader string directly into native Visual Forge WGSL
/// using `naga 30` (`glsl-in` -> validator -> `wgsl-out`)!
pub fn transpile_isf_to_wgsl(isf_source: &str) -> Result<IsfTranspileResult> {
    let (meta, raw_body) = parse_isf_header(isf_source)?;
    let (manifest, input_decls) = build_manifest_and_input_decls(&meta);

    let persistent_passes = meta
        .passes
        .iter()
        .filter(|p| {
            p.get("PERSISTENT")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
        })
        .count();

    // Strip any legacy `#version` directives in user ISF body and map `gl_FragColor` -> `vf_frag_out`
    let cleaned_body: String = raw_body
        .lines()
        .filter(|l| !l.trim_start().starts_with("#version"))
        .collect::<Vec<_>>()
        .join("\n")
        .replace("gl_FragColor", "vf_frag_out");

    // Wrap user ISF body inside a clean GLSL 450 fragment shader matching our exact
    // `FrameUniforms` (`@group(0) @binding(0)`) + `prev_frame` (`@binding(1)`) + `prev_sampler` (`@binding(2)`).
    let glsl_450 = format!(
        r#"#version 450
layout(location = 0) in vec2 isf_FragNormCoord;
layout(location = 0) out vec4 vf_frag_out;

layout(set = 0, binding = 0) uniform FrameUniforms {{
    vec4 time_beat_bpm_gain;
    vec4 res_lookahead;
    vec4 bands_0_3;
    vec4 bands_4_6_peak;
    vec4 probes[2];
    vec4 params[4];
}} u;

layout(set = 0, binding = 1) uniform texture2D prev_frame;
layout(set = 0, binding = 2) uniform sampler prev_sampler;

#define TIME (u.time_beat_bpm_gain.x)
#define BEAT (u.time_beat_bpm_gain.y)
#define BPM (u.time_beat_bpm_gain.z)
#define EXPOSURE_GAIN (u.time_beat_bpm_gain.w)
#define RENDERSIZE (u.res_lookahead.xy)
#define DROP_URGENCY (u.res_lookahead.z)
#define AUDIO_SUB (u.bands_0_3.x)
#define AUDIO_BASS (u.bands_0_3.y)
#define AUDIO_MID (u.bands_0_3.w)
#define AUDIO_PRESENCE (u.bands_4_6_peak.y)
#define AUDIO_AIR (u.bands_4_6_peak.z)
#define IMG_NORM_PIXEL(img, uv) texture(sampler2D(prev_frame, prev_sampler), clamp((uv), vec2(0.0), vec2(1.0)))
#define IMG_THIS_NORM_PIXEL(img) texture(sampler2D(prev_frame, prev_sampler), clamp(isf_FragNormCoord, vec2(0.0), vec2(1.0)))
{input_decls}
{cleaned_body}
"#
    );

    // Parse GLSL 450 via naga::front::glsl
    let mut frontend = GlslFrontend::default();
    let mut module = frontend
        .parse(&GlslInOptions::from(naga::ShaderStage::Fragment), &glsl_450)
        .map_err(|errs| {
            let msg = errs
                .errors
                .iter()
                .map(|e| format!("{e:?}"))
                .collect::<Vec<_>>()
                .join("; ");
            anyhow!("naga GLSL parse error in ISF shader: {msg}")
        })?;

    // Rename fragment entry point `main` -> `fs_main` so it matches Visual Forge pipeline cleanly!
    if let Some(ep) = module
        .entry_points
        .iter_mut()
        .find(|e| e.stage == naga::ShaderStage::Fragment)
    {
        ep.name = "fs_main".to_string();
    }

    let mut validator = Validator::new(ValidationFlags::all(), Capabilities::default());
    let info = validator.validate(&module).map_err(|e| {
        anyhow!(
            "naga ISF validation failed: {}",
            e.emit_to_string(&glsl_450)
        )
    })?;

    let mut wgsl_fs = String::new();
    let mut writer = WgslWriter::new(&mut wgsl_fs, WgslWriterFlags::empty());
    writer
        .write(&module, &info)
        .map_err(|e| anyhow!("naga WGSL emit failed: {e:?}"))?;

    // Append our standard fullscreen-triangle `vs_main` (outputting `@location(0) uv: vec2<f32>`)
    // plus `@param(...)` header comments so `extract_wgsl_manifest` preserves every ISF knob!
    let mut param_comments = String::new();
    for p in &manifest.params {
        param_comments.push_str(&format!(
            "// @param({}, {}, {}, {}, \"{}\")\n",
            p.name, p.min, p.max, p.default, p.label
        ));
    }

    let full_wgsl = format!(
        r#"{param_comments}
struct VfVsOut {{
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
}};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VfVsOut {{
    var positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -3.0),
        vec2<f32>(-1.0,  1.0),
        vec2<f32>( 3.0,  1.0),
    );
    let p = positions[vid];
    var out: VfVsOut;
    out.pos = vec4<f32>(p, 0.0, 1.0);
    out.uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    return out;
}}

{wgsl_fs}
"#
    );

    Ok(IsfTranspileResult {
        metadata: meta,
        manifest,
        wgsl: full_wgsl,
        persistent_passes,
    })
}

/// List built-in original MIT/CC0 ISF v2.0 showcase shaders.
pub fn list_builtin_isf_shaders() -> Vec<BuiltinIsfShader> {
    let items = [
        (
            "isf_chromatic_vortex",
            "ISF Chromatic Vortex",
            ISF_CHROMATIC_VORTEX,
        ),
        (
            "isf_plasma_lattice",
            "ISF Plasma Lattice",
            ISF_PLASMA_LATTICE,
        ),
    ];
    items
        .into_iter()
        .filter_map(|(id, name, src)| {
            let (meta, _) = parse_isf_header(src).ok()?;
            let (manifest, _) = build_manifest_and_input_decls(&meta);
            Some(BuiltinIsfShader {
                id: id.to_string(),
                name: name.to_string(),
                description: meta.description,
                license: "MIT OR Apache-2.0".to_string(),
                manifest,
            })
        })
        .collect()
}

pub fn builtin_isf_source(id: &str) -> Option<&'static str> {
    match id {
        "isf_chromatic_vortex" => Some(ISF_CHROMATIC_VORTEX),
        "isf_plasma_lattice" => Some(ISF_PLASMA_LATTICE),
        _ => None,
    }
}

pub const ISF_CHROMATIC_VORTEX: &str = r#"/*{
    "DESCRIPTION": "Original MIT ISF v2.0 chromatic spiral vortex with live audio-reactive twist and feedback trails",
    "CREDIT": "Imaginarium Visual Forge Mk2 (MIT)",
    "ISFVSN": "2.0",
    "CATEGORIES": ["Generator", "AudioReactive"],
    "INPUTS": [
        { "NAME": "twist", "TYPE": "float", "LABEL": "Spiral Twist", "DEFAULT": 4.2, "MIN": 0.5, "MAX": 12.0 },
        { "NAME": "speed", "TYPE": "float", "LABEL": "Vortex Speed", "DEFAULT": 1.1, "MIN": 0.1, "MAX": 3.5 },
        { "NAME": "feedback", "TYPE": "float", "LABEL": "Trail Feedback", "DEFAULT": 0.45, "MIN": 0.0, "MAX": 0.85 }
    ]
}*/

void main() {
    vec2 uv = isf_FragNormCoord;
    float aspect = RENDERSIZE.x / max(1.0, RENDERSIZE.y);
    vec2 p = (uv * 2.0 - 1.0) * vec2(aspect, 1.0);
    float r = length(p);
    float a = atan(p.y, p.x);

    float wave = sin(a * 5.0 + r * twist - TIME * speed * 2.6 + AUDIO_SUB * 2.2);
    float ring = exp(-abs(wave) * 2.4) * smoothstep(1.35, 0.08, r);

    vec3 c1 = vec3(0.95, 0.48, 0.18);
    vec3 c2 = vec3(0.22, 0.88, 0.98);
    vec3 c3 = vec3(0.96, 0.78, 0.30);
    vec3 col = mix(c1, c2, 0.5 + 0.5 * sin(a + TIME * 0.8 + AUDIO_BASS));
    col = mix(col, c3, AUDIO_PRESENCE * 0.55);
    col = col * ring * (0.45 + 1.15 * max(AUDIO_SUB, AUDIO_BASS)) + vec3(0.02, 0.03, 0.06);

    vec2 fb_uv = (uv - 0.5) * (0.988 - 0.014 * AUDIO_SUB) + 0.5;
    vec3 prev = IMG_NORM_PIXEL(prev_frame, fb_uv).rgb;
    col = mix(col, max(col, prev * 0.92), clamp(feedback, 0.0, 0.85));
    col = (col / (vec3(1.0) + col * 0.7)) * EXPOSURE_GAIN;
    gl_FragColor = vec4(clamp(col, 0.0, 1.0), 1.0);
}
"#;

pub const ISF_PLASMA_LATTICE: &str = r#"/*{
    "DESCRIPTION": "Original MIT ISF v2.0 crystalline harmonic plasma interference lattice",
    "CREDIT": "Imaginarium Visual Forge Mk2 (MIT)",
    "ISFVSN": "2.0",
    "CATEGORIES": ["Generator", "AudioReactive"],
    "INPUTS": [
        { "NAME": "scale", "TYPE": "float", "LABEL": "Lattice Scale", "DEFAULT": 5.5, "MIN": 2.0, "MAX": 14.0 },
        { "NAME": "flow", "TYPE": "float", "LABEL": "Plasma Flow", "DEFAULT": 1.2, "MIN": 0.1, "MAX": 3.5 },
        { "NAME": "glow", "TYPE": "float", "LABEL": "Edge Glow", "DEFAULT": 1.15, "MIN": 0.3, "MAX": 2.5 }
    ]
}*/

void main() {
    vec2 uv = isf_FragNormCoord;
    float aspect = RENDERSIZE.x / max(1.0, RENDERSIZE.y);
    vec2 p = (uv * 2.0 - 1.0) * vec2(aspect, 1.0) * (1.0 - 0.12 * AUDIO_SUB);
    float t = TIME * flow;

    float v1 = sin(p.x * scale + t + AUDIO_BASS * 1.6);
    float v2 = sin(p.y * scale - t * 1.15 + AUDIO_MID * 1.4);
    float v3 = sin((p.x + p.y) * scale * 0.72 + t * 0.85);
    float v4 = cos(length(p) * scale * 1.1 - t * 1.8 - AUDIO_SUB * 2.0);
    float field = (v1 + v2 + v3 + v4) * 0.25;

    float contour = 0.065 / (abs(field) + 0.045);
    vec3 col = mix(vec3(0.18, 0.88, 0.96), vec3(0.96, 0.68, 0.24), 0.5 + 0.5 * field);
    col = col * contour * (0.28 + 0.95 * max(AUDIO_BASS, AUDIO_PRESENCE)) * glow;
    col += vec3(0.02, 0.025, 0.05);

    vec3 prev = IMG_THIS_NORM_PIXEL(prev_frame).rgb;
    col = mix(col, max(col, prev * 0.90), 0.38);
    col = (col / (vec3(1.0) + col * 0.75)) * EXPOSURE_GAIN;
    gl_FragColor = vec4(clamp(col, 0.0, 1.0), 1.0);
}
"#;
