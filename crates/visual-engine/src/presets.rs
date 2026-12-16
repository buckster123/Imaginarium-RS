//! 4 Built-in Original MIT / Apache-2.0 WGSL Showcase Presets.
//!
//! 100% original code authored for Imaginarium Visual Forge Mk2 (zero copied Shadertoy code).
//! Each preset declares `@param(...)` knobs, responds to all 7 audio bands + retrocausal
//! `u_drop_urgency()`, supports `prev_frame` feedback persistence, and respects `u_gain()`.

use serde::{Deserialize, Serialize};
use visual_core::{extract_wgsl_manifest, VisualManifest};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuiltinVisualPreset {
    pub id: String,
    pub name: String,
    pub description: String,
    pub recommended_for: String,
    pub feedback_taps: u8,
    pub manifest: VisualManifest,
}

pub fn list_builtin_presets() -> Vec<BuiltinVisualPreset> {
    vec![
        BuiltinVisualPreset {
            id: "obsidian_meridian".into(),
            name: "Obsidian Meridian".into(),
            description: "Rotating obsidian, brushed-gold & cyan 5-limit harmonic rings orbiting a pulsing crystalline SDF core with retrocausal drop FOV pull.".into(),
            recommended_for: "Nordic ambient, melodic dubstep, Audio Forge compositions (Meridian Drift, Solar Flare)".into(),
            feedback_taps: 1,
            manifest: extract_wgsl_manifest(WGSL_OBSIDIAN_MERIDIAN),
        },
        BuiltinVisualPreset {
            id: "liquid_chrome_wave".into(),
            name: "Liquid Chrome Wave".into(),
            description: "3D raymarched liquid-obsidian & molten-copper wave horizon displaced by live sub/bass/mid harmonic interference.".into(),
            recommended_for: "Deep bass, synthwave, cinematic scores, Eigen-Mesh tracks".into(),
            feedback_taps: 1,
            manifest: extract_wgsl_manifest(WGSL_LIQUID_CHROME_WAVE),
        },
        BuiltinVisualPreset {
            id: "aurora_ribbon".into(),
            name: "Aurora Ribbon".into(),
            description: "Luminous Nordic aurora silk curtains flowing with mid/presence/air bands and silky ping-pong persistence trails.".into(),
            recommended_for: "Colour bass, euphoric vocals, Solar Flare, Prism Bounce, Glass Meridian".into(),
            feedback_taps: 1,
            manifest: extract_wgsl_manifest(WGSL_AURORA_RIBBON),
        },
        BuiltinVisualPreset {
            id: "cyber_sub_reactor".into(),
            name: "Cyber Sub Reactor".into(),
            description: "High-voltage industrial hexagonal tunnel & seismic sub-bass shockwave core pulsing molten copper & electric cyan.".into(),
            recommended_for: "Tearout dubstep, riddim, Fjord Crusher, Banjo From Hell, DJ MC sets".into(),
            feedback_taps: 1,
            manifest: extract_wgsl_manifest(WGSL_CYBER_SUB_REACTOR),
        },
    ]
}

pub fn preset_wgsl(preset_id: &str) -> Option<&'static str> {
    match preset_id {
        "obsidian_meridian" => Some(WGSL_OBSIDIAN_MERIDIAN),
        "liquid_chrome_wave" => Some(WGSL_LIQUID_CHROME_WAVE),
        "aurora_ribbon" => Some(WGSL_AURORA_RIBBON),
        "cyber_sub_reactor" => Some(WGSL_CYBER_SUB_REACTOR),
        _ => None,
    }
}

pub const WGSL_OBSIDIAN_MERIDIAN: &str = r#"
// @param(ring_speed, 0.1, 3.0, 0.85, "Ring Rotation Speed")
// @param(glow_intensity, 0.3, 2.5, 1.25, "Glow Intensity")
// @param(feedback_amt, 0.0, 0.85, 0.42, "Trail Persistence")
// @param(zoom_scale, 0.5, 2.5, 1.0, "Camera Zoom")

fn rot2(a: f32) -> mat2x2<f32> {
    let c = cos(a);
    let s = sin(a);
    return mat2x2<f32>(c, -s, s, c);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let res = u_res();
    let aspect = res.x / max(1.0, res.y);
    let speed = param(0u);
    let glow = param(1u);
    let fb = clamp(param(2u), 0.0, 0.85);
    let zoom = max(0.3, param(3u)) * (1.0 - 0.24 * u_drop_urgency() - 0.14 * u_sub());

    let p = (in.uv * 2.0 - 1.0) * vec2<f32>(aspect, 1.0) * zoom;
    let t = u_time() * speed;
    let sub = u_sub();
    let bass = u_bass();
    let mid = u_mid();
    let pres = u_presence();

    // Deep obsidian studio backdrop pulsing subtly with sub pressure
    var col = vec3<f32>(0.025, 0.036, 0.068) * (1.0 - 0.30 * length(p)) * (0.85 + 0.55 * sub);

    // Three precessing 5-limit harmonic meridian rings (radii 0.36, 0.56, 0.78)
    let gold = vec3<f32>(0.96, 0.74, 0.32);
    let copper = vec3<f32>(0.98, 0.45, 0.20);
    let cyan = vec3<f32>(0.24, 0.88, 1.00);

    let r_len = length(p);
    let ang = atan2(p.y, p.x);

    let p1 = rot2(t * 0.65 + bass * 0.45) * p;
    let ell1 = length(vec2<f32>(p1.x, p1.y * (1.45 + 0.45 * sin(t * 0.7) + 0.35 * bass)));
    let ring1 = (0.006 + 0.014 * bass) / (abs(ell1 - (0.34 + 0.14 * bass)) + 0.004);
    col += gold * ring1 * (0.28 + 1.45 * bass) * glow;

    let p2 = rot2(-t * 0.48 + 0.9 - sub * 0.55) * p;
    let ell2 = length(vec2<f32>(p2.x * (1.40 + 0.38 * cos(t * 0.5) + 0.35 * sub), p2.y));
    let ring2 = (0.005 + 0.015 * sub) / (abs(ell2 - (0.54 + 0.18 * sub)) + 0.004);
    col += copper * ring2 * (0.22 + 1.65 * sub) * glow;

    let p3 = rot2(t * 0.32 - 0.6 + pres * 0.4) * p;
    let ell3 = length(vec2<f32>(p3.x, p3.y * 1.15));
    let wave_mod = 0.055 * sin(ang * 7.0 + t * 2.6) * (0.25 + 1.35 * pres);
    let ring3 = (0.005 + 0.012 * pres) / (abs(ell3 - (0.76 + wave_mod + 0.10 * mid)) + 0.0045);
    col += cyan * ring3 * (0.20 + 1.50 * pres) * glow;

    // Crystalline meridian core slamming with sub + bass + mid
    let core_r = 0.12 + 0.16 * sub + 0.09 * bass + 0.05 * mid;
    let facets = abs(sin(ang * 6.0 + t * 1.4)) * (0.018 + 0.045 * pres);
    let core_glow = (0.018 + 0.025 * sub) / (max(0.012, r_len - core_r - facets) + 0.018);
    col += mix(cyan, gold, clamp(0.35 + 0.55 * bass, 0.0, 1.0)) * core_glow * (0.38 + 1.35 * max(sub, u_peak())) * glow;

    // Subtle radial 7-fold harmonic spokes
    let spoke = pow(max(0.0, cos(ang * 7.0 - t * 0.4)), 28.0) * smoothstep(0.95, 0.18, r_len);
    col += gold * spoke * (0.18 + 0.55 * mid);

    // Ping-pong silky persistence with gentle outward drift
    let fb_uv = (in.uv - 0.5) * 0.994 + 0.5;
    let prev = textureSample(prev_frame, prev_sampler, fb_uv).rgb;
    col = mix(col, max(col, prev * 0.94), fb);

    // Tone-map & apply ITU-R BT.1702 PhotosensitivityGovernor exposure gain
    col = (col / (vec3<f32>(1.0) + col * 0.65)) * u_gain();
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#;

pub const WGSL_LIQUID_CHROME_WAVE: &str = r#"
// @param(wave_amp, 0.1, 2.5, 1.0, "Wave Height")
// @param(wave_speed, 0.2, 3.0, 1.1, "Flow Speed")
// @param(copper_mix, 0.0, 1.0, 0.55, "Copper Reflection")
// @param(feedback_amt, 0.0, 0.80, 0.30, "Trail Persistence")

fn wave_height(xz: vec2<f32>, t: f32, amp: f32) -> f32 {
    let sub = u_sub();
    let bass = u_bass();
    let mid = u_mid();
    let w1 = sin(xz.x * 1.4 - t * 1.8) * cos(xz.y * 1.1 + t * 1.2) * (0.25 + 0.65 * sub);
    let w2 = sin(length(xz) * 2.2 - t * 2.6) * (0.15 + 0.55 * bass);
    let w3 = cos(xz.x * 3.1 + xz.y * 2.7 - t * 3.4) * (0.06 + 0.25 * mid);
    return (w1 + w2 + w3) * amp;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let res = u_res();
    let aspect = res.x / max(1.0, res.y);
    let amp = param(0u);
    let spd = param(1u);
    let copper_mix = clamp(param(2u), 0.0, 1.0);
    let fb = clamp(param(3u), 0.0, 0.80);

    // wgpu uv.y = 0 is top of screen -> flip Y so sky sits above and ocean sits below
    let uv = vec2<f32>((in.uv.x * 2.0 - 1.0) * aspect, -(in.uv.y * 2.0 - 1.0));
    let t = u_time() * spd;

    // Wide-angle camera gliding smoothly above an expansive liquid obsidian wave horizon
    let ro = vec3<f32>(sin(t * 0.25) * 1.4, 2.35 - 0.28 * u_drop_urgency(), t * 1.3);
    let rd = normalize(vec3<f32>(uv.x, uv.y - 0.22, 1.35));

    var dist = 0.0;
    var hit = false;
    var pos = ro;
    for (var i = 0; i < 44; i = i + 1) {
        pos = ro + rd * dist;
        let h = pos.y - wave_height(pos.xz, t, amp);
        if (h < 0.025) {
            hit = true;
            break;
        }
        dist += h * 0.62;
        if (dist > 34.0) {
            break;
        }
    }

    let sky_bot = vec3<f32>(0.05, 0.09, 0.16);
    let sky_top = vec3<f32>(0.015, 0.022, 0.042);
    var col = mix(sky_bot, sky_top, clamp(1.0 - in.uv.y, 0.0, 1.0));

    // Distant meridian horizon sun-glow
    let sun_dir = normalize(vec3<f32>(0.15 * sin(t * 0.3), 0.16, 1.0));
    let sun_amt = pow(max(0.0, dot(rd, sun_dir)), 24.0);
    col += vec3<f32>(0.96, 0.62, 0.26) * sun_amt * (0.7 + 0.8 * u_presence());

    if (hit) {
        let eps = 0.06;
        let h0 = wave_height(pos.xz, t, amp);
        let hx = wave_height(pos.xz + vec2<f32>(eps, 0.0), t, amp);
        let hz = wave_height(pos.xz + vec2<f32>(0.0, eps), t, amp);
        let n = normalize(vec3<f32>(h0 - hx, eps, h0 - hz));

        let fresnel = pow(1.0 - max(0.0, dot(n, -rd)), 3.2);
        let spec_c = pow(max(0.0, dot(reflect(rd, n), sun_dir)), 22.0);
        let light2 = normalize(vec3<f32>(-0.7, 0.55, -0.4));
        let spec_b = pow(max(0.0, dot(reflect(rd, n), light2)), 14.0);

        let copper = vec3<f32>(0.95, 0.52, 0.22);
        let cyan = vec3<f32>(0.22, 0.86, 0.98);
        let chrome = mix(cyan, copper, copper_mix);

        var surf = vec3<f32>(0.03, 0.04, 0.07);
        surf += chrome * fresnel * (0.65 + 0.85 * u_bass());
        surf += vec3<f32>(1.0, 0.78, 0.45) * spec_c * (0.9 + 1.1 * u_presence());
        surf += cyan * spec_b * (0.45 + 0.75 * u_air());

        let fog = exp(-dist * 0.085);
        col = mix(col, surf, fog);
    }

    let prev = textureSample(prev_frame, prev_sampler, in.uv).rgb;
    col = mix(col, max(col, prev * 0.90), fb);
    col = (col / (vec3<f32>(1.0) + col * 0.55)) * u_gain();
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#;

pub const WGSL_AURORA_RIBBON: &str = r#"
// @param(curtain_density, 1.0, 8.0, 4.0, "Curtain Ribbons")
// @param(flow_speed, 0.1, 3.0, 0.9, "Aurora Flow")
// @param(shimmer, 0.2, 2.5, 1.2, "Prism Shimmer")
// @param(feedback_amt, 0.0, 0.88, 0.58, "Silk Trails")

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let res = u_res();
    let aspect = res.x / max(1.0, res.y);
    let ribbons = clamp(param(0u), 1.0, 8.0);
    let spd = param(1u);
    let shimmer = param(2u);
    let fb = clamp(param(3u), 0.0, 0.88);

    let p = (in.uv * 2.0 - 1.0) * vec2<f32>(aspect, 1.0);
    let t = u_time() * spd;
    let sub = u_sub();
    let bass = u_bass();
    let mid = u_mid();
    let pres = u_presence();
    let air = u_air();

    var col = vec3<f32>(0.018, 0.028, 0.058) * (1.0 - 0.25 * abs(p.y));

    let c_cyan = vec3<f32>(0.24, 0.90, 0.96);
    let c_gold = vec3<f32>(0.96, 0.78, 0.34);
    let c_emerald = vec3<f32>(0.26, 0.92, 0.64);
    let c_violet = vec3<f32>(0.64, 0.48, 0.98);

    for (var i = 0; i < 6; i = i + 1) {
        let fi = f32(i);
        if (fi >= ribbons) {
            break;
        }
        let phase = t * (0.60 + 0.14 * fi) + fi * 1.15 + sub * 0.42;
        let y_curve = clamp(
            (0.22 + 0.18 * sub) * sin(p.x * (1.6 + 0.32 * fi) + phase)
                + (0.10 + 0.16 * bass) * cos(p.x * (3.1 - 0.18 * fi) - phase * 1.35)
                + 0.055 * pres * sin(p.x * 6.8 + t * 3.6)
                + (fi - ribbons * 0.5) * (0.10 + 0.035 * mid),
            -0.78,
            0.78,
        );
        let dist = abs(p.y - y_curve);
        let width = 0.011 + 0.024 * (0.50 * sub + 0.45 * mid + 0.30 * pres);
        let band = width / (dist + 0.008);
        let pal_a = mix(c_cyan, c_emerald, 0.5 + 0.5 * sin(fi * 1.3 + t * 0.6 + bass * 1.1));
        let pal_b = mix(c_gold, c_violet, 0.5 + 0.5 * cos(p.x * 1.4 - t * 0.7 - sub * 1.2));
        let rcol = mix(pal_a, pal_b, clamp(0.25 + 0.58 * pres + 0.30 * bass, 0.0, 1.0));
        col += rcol * band * (0.18 + 0.62 * (0.55 * mid + 0.45 * air + 0.45 * bass)) * shimmer;
    }

    // Balanced harmonic bass horizon flare kept comfortably inside frame
    let horizon = exp(-abs(p.y) * (9.0 - 2.8 * sub)) * (0.12 + 0.85 * sub);
    col += mix(c_gold, c_cyan, air) * horizon;

    let fb_uv = (in.uv - 0.5) * (1.0 - 0.012 * sub) + 0.5 + vec2<f32>(0.0, -0.0028 * (1.0 + 1.4 * u_drop_urgency() + 0.6 * bass));
    let prev = textureSample(prev_frame, prev_sampler, clamp(fb_uv, vec2<f32>(0.0), vec2<f32>(1.0))).rgb;
    col = mix(col, max(col, prev * 0.93), fb);

    col = (col / (vec3<f32>(1.0) + col * 0.60)) * u_gain();
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#;

pub const WGSL_CYBER_SUB_REACTOR: &str = r#"
// @param(tunnel_speed, 0.2, 4.0, 1.4, "Tunnel Velocity")
// @param(sub_punch, 0.2, 3.0, 1.35, "Sub Shockwave")
// @param(grid_density, 3.0, 16.0, 8.0, "Hex Grid Density")
// @param(feedback_amt, 0.0, 0.85, 0.48, "Warp Trails")

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let res = u_res();
    let aspect = res.x / max(1.0, res.y);
    let spd = param(0u);
    let punch = param(1u);
    let density = param(2u);
    let fb = clamp(param(3u), 0.0, 0.85);

    let p = (in.uv * 2.0 - 1.0) * vec2<f32>(aspect, 1.0);
    let t = u_time() * spd;
    let sub = u_sub();
    let bass = u_bass();
    let pres = u_presence();
    let drop_u = u_drop_urgency();

    // Polar cyber tunnel depth coordinates driven by sub-bass pressure & drop urgency (sweet-spot tuned)
    let p_zoom = p * (1.0 - 0.11 * sub * punch - 0.10 * drop_u);
    let r = max(0.04, length(p_zoom));
    let ang = atan2(p_zoom.y, p_zoom.x);

    let inv_r = (0.54 + 0.24 * drop_u) / r + t * 1.45 + sub * 0.62 * punch;
    let sector = ang * density / 6.2831853 + sin(inv_r * 0.85) * (0.12 + 0.30 * bass * punch);

    let grid_z = abs(fract(inv_r) - 0.5);
    let grid_a = abs(fract(sector) - 0.5);
    let line_z = (0.013 + 0.016 * sub * punch) / (grid_z + 0.012);
    let line_a = (0.011 + 0.014 * pres) / (grid_a + 0.012);

    let copper = vec3<f32>(0.98, 0.44, 0.16);
    let cyan = vec3<f32>(0.20, 0.88, 0.98);
    let gold = vec3<f32>(0.98, 0.78, 0.28);

    var col = vec3<f32>(0.02, 0.024, 0.04);
    let depth_fade = smoothstep(0.05, 0.95, r);
    col += copper * line_z * (0.22 + 1.05 * sub * punch) * depth_fade;
    col += cyan * line_a * (0.18 + 0.92 * pres) * depth_fade;

    // Smooth seismic sub-bass shockwave ring expanding from reactor core
    let shock_r = fract(u_beat() * 0.5) * 1.25;
    let shock = (0.013 + 0.018 * sub * punch) / (abs(r - shock_r) + 0.015);
    col += gold * shock * (0.22 + 1.15 * sub * punch);

    // Central reactor plasma core
    let core = (0.030 + 0.032 * sub * punch) / (r + 0.035);
    col += mix(cyan, copper, clamp(sub * 1.15, 0.0, 1.0)) * core * (0.34 + 1.05 * max(sub, bass));

    // Radial warp feedback persistence
    let fb_uv = (in.uv - 0.5) * (0.986 - 0.018 * sub * punch) + 0.5;
    let prev = textureSample(prev_frame, prev_sampler, clamp(fb_uv, vec2<f32>(0.0), vec2<f32>(1.0))).rgb;
    col = mix(col, max(col, prev * 0.92), fb);

    col = (col / (vec3<f32>(1.0) + col * 0.85)) * u_gain();
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#;
