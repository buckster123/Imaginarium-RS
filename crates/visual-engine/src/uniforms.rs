//! Standard GPU Uniform Buffer (`FrameUniforms`) and auto-injected WGSL shader prelude.
//!
//! Every Visual Forge shader (built-in or agent-authored) automatically receives:
//! - `@group(0) @binding(0) var<uniform> u: FrameUniforms;`
//! - `@group(0) @binding(1) var prev_frame: texture_2d<f32>;`
//! - `@group(0) @binding(2) var prev_sampler: sampler;`
//! - Built-in full-screen triangle vertex shader `vs_main`
//! - Helper `param(i: u32) -> f32` for reading up to 16 live `@param(...)` knobs!

use bytemuck::{Pod, Zeroable};
use visual_core::{LiveTelemetryFrame, VisualLayer, VisualValue};

/// 16-byte-aligned uniform block uploaded to the GPU every frame.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct FrameUniforms {
    /// `[time_sec, beat_pos, bpm, exposure_gain]`
    pub time_beat_bpm_gain: [f32; 4],
    /// `[width, height, drop_urgency, energy_delta]`
    pub res_lookahead: [f32; 4],
    /// `[sub, bass, low_mid, mid]` (`0.0..=1.0`)
    pub bands_0_3: [f32; 4],
    /// `[upper_mid, presence, air, master_peak_norm]` (`0.0..=1.0`)
    pub bands_4_6_peak: [f32; 4],
    /// 16 live `@param(...)` float uniform slots packed as 4×`vec4<f32>`.
    pub params: [[f32; 4]; 4],
}

impl Default for FrameUniforms {
    fn default() -> Self {
        Self {
            time_beat_bpm_gain: [0.0, 0.0, 120.0, 1.0],
            res_lookahead: [1280.0, 720.0, 0.0, 0.0],
            bands_0_3: [0.0; 4],
            bands_4_6_peak: [0.0; 4],
            params: [[0.0; 4]; 4],
        }
    }
}

impl FrameUniforms {
    pub fn from_telemetry(
        time_sec: f32,
        width: u32,
        height: u32,
        exposure_gain: f32,
        frame: &LiveTelemetryFrame,
        layer: &VisualLayer,
        bound_overrides: &std::collections::BTreeMap<String, f32>,
    ) -> Self {
        let drop_urgency = visual_core::sample_telemetry_signal(frame, "lookahead.drop_urgency");
        let energy_delta = frame
            .lookahead
            .as_ref()
            .map(|l| l.next_section_energy_delta)
            .unwrap_or(0.0);
        let peak_norm =
            ((frame.master_peak_db[0].max(frame.master_peak_db[1]) + 60.0) / 60.0).clamp(0.0, 1.0);

        let mut params = [[0.0f32; 4]; 4];
        let layer_uniforms = match &layer.source {
            visual_core::LayerSource::LiveWgsl { uniforms, .. }
            | visual_core::LayerSource::BuiltinPreset { uniforms, .. } => Some(uniforms),
            visual_core::LayerSource::IsfShader { inputs, .. } => Some(inputs),
            _ => None,
        };
        for (idx, spec) in layer.manifest.params.iter().take(16).enumerate() {
            let path = format!("scene.layer.{}.uniform.{}", layer.id, spec.name);
            let val = bound_overrides
                .get(&path)
                .copied()
                .or_else(|| {
                    layer_uniforms
                        .and_then(|m| m.get(&spec.name))
                        .and_then(VisualValue::as_f32)
                })
                .unwrap_or(spec.default);
            params[idx / 4][idx % 4] = val;
        }

        Self {
            time_beat_bpm_gain: [
                time_sec,
                frame.beat_pos as f32,
                frame.bpm as f32,
                exposure_gain,
            ],
            res_lookahead: [width as f32, height as f32, drop_urgency, energy_delta],
            bands_0_3: [
                frame.master_bands_7[0],
                frame.master_bands_7[1],
                frame.master_bands_7[2],
                frame.master_bands_7[3],
            ],
            bands_4_6_peak: [
                frame.master_bands_7[4],
                frame.master_bands_7[5],
                frame.master_bands_7[6],
                peak_norm,
            ],
            params,
        }
    }
}

/// Auto-injected WGSL prelude prepended whenever user WGSL omits `@group(0) @binding(0)`.
pub const STANDARD_WGSL_PRELUDE: &str = r#"
struct FrameUniforms {
    time_beat_bpm_gain: vec4<f32>,
    res_lookahead: vec4<f32>,
    bands_0_3: vec4<f32>,
    bands_4_6_peak: vec4<f32>,
    params: array<vec4<f32>, 4>,
};

@group(0) @binding(0) var<uniform> u: FrameUniforms;
@group(0) @binding(1) var prev_frame: texture_2d<f32>;
@group(0) @binding(2) var prev_sampler: sampler;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VsOut {
    var positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -3.0),
        vec2<f32>(-1.0,  1.0),
        vec2<f32>( 3.0,  1.0),
    );
    let p = positions[vid];
    var out: VsOut;
    out.pos = vec4<f32>(p, 0.0, 1.0);
    out.uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    return out;
}

fn u_time() -> f32 { return u.time_beat_bpm_gain.x; }
fn u_beat() -> f32 { return u.time_beat_bpm_gain.y; }
fn u_bpm() -> f32 { return u.time_beat_bpm_gain.z; }
fn u_gain() -> f32 { return u.time_beat_bpm_gain.w; }
fn u_res() -> vec2<f32> { return u.res_lookahead.xy; }
fn u_drop_urgency() -> f32 { return u.res_lookahead.z; }
fn u_sub() -> f32 { return u.bands_0_3.x; }
fn u_bass() -> f32 { return u.bands_0_3.y; }
fn u_low_mid() -> f32 { return u.bands_0_3.z; }
fn u_mid() -> f32 { return u.bands_0_3.w; }
fn u_upper_mid() -> f32 { return u.bands_4_6_peak.x; }
fn u_presence() -> f32 { return u.bands_4_6_peak.y; }
fn u_air() -> f32 { return u.bands_4_6_peak.z; }
fn u_peak() -> f32 { return u.bands_4_6_peak.w; }

fn param(idx: u32) -> f32 {
    let slot = u.params[min(idx / 4u, 3u)];
    let lane = idx % 4u;
    if (lane == 0u) { return slot.x; }
    if (lane == 1u) { return slot.y; }
    if (lane == 2u) { return slot.z; }
    return slot.w;
}
"#;

/// Wrap user WGSL with `STANDARD_WGSL_PRELUDE` if it does not declare its own bindings,
/// returning `(full_wgsl, prelude_line_offset)` so compiler diagnostics map back to user lines.
pub fn assemble_wgsl(user_code: &str) -> (String, usize) {
    if user_code.contains("@group(0)") && user_code.contains("@vertex") {
        (user_code.to_string(), 0)
    } else {
        let offset = STANDARD_WGSL_PRELUDE.lines().count();
        (format!("{STANDARD_WGSL_PRELUDE}\n{user_code}"), offset)
    }
}
