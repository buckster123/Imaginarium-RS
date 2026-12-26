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
    /// 8 live Post-Human `synth_probes` channels packed as 2×`vec4<f32>`
    /// (populated from real Audio Forge `synth_probes` or harmonic physics proxies).
    pub probes: [[f32; 4]; 2],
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
            probes: [[0.0; 4]; 2],
            params: [[0.0; 4]; 4],
        }
    }
}

#[inline]
fn finite_or(v: f32, fallback: f32) -> f32 {
    if v.is_finite() {
        v
    } else {
        fallback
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
        let drop_urgency = finite_or(
            visual_core::sample_telemetry_signal(frame, "lookahead.drop_urgency"),
            0.0,
        )
        .clamp(0.0, 1.0);
        let energy_delta = finite_or(
            frame
                .lookahead
                .as_ref()
                .map(|l| l.next_section_energy_delta)
                .unwrap_or(0.0),
            0.0,
        )
        .clamp(-2.0, 2.0);
        let peak_l = finite_or(frame.master_peak_db[0], -60.0);
        let peak_r = finite_or(frame.master_peak_db[1], -60.0);
        let peak_norm = ((peak_l.max(peak_r) + 60.0) / 60.0).clamp(0.0, 1.0);
        let safe_bands: [f32; 7] =
            std::array::from_fn(|i| finite_or(frame.master_bands_7[i], 0.0).clamp(0.0, 1.0));

        let mut params = [[0.0f32; 4]; 4];
        let layer_uniforms = match &layer.source {
            visual_core::LayerSource::LiveWgsl { uniforms, .. }
            | visual_core::LayerSource::BuiltinPreset { uniforms, .. } => Some(uniforms),
            visual_core::LayerSource::IsfShader { inputs, .. } => Some(inputs),
            _ => None,
        };
        for (idx, spec) in layer.manifest.params.iter().take(16).enumerate() {
            let path = format!("scene.layer.{}.uniform.{}", layer.id, spec.name);
            let fallback = finite_or(spec.default, 0.0);
            let val = bound_overrides
                .get(&path)
                .copied()
                .filter(|v| v.is_finite())
                .or_else(|| {
                    layer_uniforms
                        .and_then(|m| m.get(&spec.name))
                        .and_then(VisualValue::as_f32)
                })
                .unwrap_or(fallback);
            params[idx / 4][idx % 4] = finite_or(val, fallback);
        }

        // Extract up to 8 Post-Human synth probe floats (prioritizing SynthAnatomy source_track
        // when present, then any active synth_probes, falling back to harmonic band proxies).
        let mut flat_probes = [0.0f32; 8];
        let preferred_track = match &layer.source {
            visual_core::LayerSource::SynthAnatomy { source_track, .. }
                if !source_track.trim().is_empty() =>
            {
                Some(source_track.as_str())
            }
            _ => None,
        };
        let mut filled = 0usize;
        if let Some(tid) = preferred_track {
            for (k, vals) in &frame.synth_probes {
                if k.contains(tid) {
                    for &v in vals {
                        if filled < 8 {
                            flat_probes[filled] = finite_or(v, 0.0).clamp(-2.0, 2.0);
                            filled += 1;
                        }
                    }
                }
            }
        }
        if filled == 0 {
            for vals in frame.synth_probes.values() {
                for &v in vals {
                    if filled < 8 {
                        flat_probes[filled] = finite_or(v, 0.0).clamp(-2.0, 2.0);
                        filled += 1;
                    }
                }
            }
        }
        if filled == 0 {
            // Standalone audio track (Suno/Music3/ACE/WAV): derive rich physics proxies from 7 bands + peak
            flat_probes = [
                safe_bands[0],
                safe_bands[1],
                safe_bands[2],
                safe_bands[3],
                safe_bands[4],
                safe_bands[5],
                safe_bands[6],
                peak_norm,
            ];
        }
        let probes = [
            [
                flat_probes[0],
                flat_probes[1],
                flat_probes[2],
                flat_probes[3],
            ],
            [
                flat_probes[4],
                flat_probes[5],
                flat_probes[6],
                flat_probes[7],
            ],
        ];

        Self {
            time_beat_bpm_gain: [
                finite_or(time_sec, 0.0),
                finite_or(frame.beat_pos as f32, 0.0),
                finite_or(frame.bpm as f32, 120.0).clamp(20.0, 400.0),
                finite_or(exposure_gain, 1.0).clamp(0.0, 1.0),
            ],
            res_lookahead: [width as f32, height as f32, drop_urgency, energy_delta],
            bands_0_3: [safe_bands[0], safe_bands[1], safe_bands[2], safe_bands[3]],
            bands_4_6_peak: [safe_bands[4], safe_bands[5], safe_bands[6], peak_norm],
            probes,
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
    probes: array<vec4<f32>, 2>,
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
fn u_energy_delta() -> f32 { return u.res_lookahead.w; }
fn u_sub() -> f32 { return u.bands_0_3.x; }
fn u_bass() -> f32 { return u.bands_0_3.y; }
fn u_low_mid() -> f32 { return u.bands_0_3.z; }
fn u_mid() -> f32 { return u.bands_0_3.w; }
fn u_upper_mid() -> f32 { return u.bands_4_6_peak.x; }
fn u_presence() -> f32 { return u.bands_4_6_peak.y; }
fn u_air() -> f32 { return u.bands_4_6_peak.z; }
fn u_peak() -> f32 { return u.bands_4_6_peak.w; }

fn u_probe(idx: u32) -> f32 {
    let slot = u.probes[min(idx / 4u, 1u)];
    let lane = idx % 4u;
    if (lane == 0u) { return slot.x; }
    if (lane == 1u) { return slot.y; }
    if (lane == 2u) { return slot.z; }
    return slot.w;
}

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
        // Count every `\n` inside `STANDARD_WGSL_PRELUDE` plus the joining `\n` in `format!`
        // so `naga` line numbers subtract to the exact 1-based user line.
        let offset = STANDARD_WGSL_PRELUDE
            .bytes()
            .filter(|&b| b == b'\n')
            .count()
            + 1;
        (format!("{STANDARD_WGSL_PRELUDE}\n{user_code}"), offset)
    }
}
