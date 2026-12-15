//! Phase V3 Post-Human `SynthAnatomy` GPU Modes.
//!
//! All 4 modes wire Audio Forge's live `synth_probes` (`u_probe(0..7)`), 7-band FFT,
//! and retrocausal `LookaheadCue` (`u_drop_urgency()`, `u_energy_delta()`) directly
//! into original MIT/Apache-2.0 WGSL shaders (running identically on headless Vulkan
//! `wgpu 30`, browser WebGPU, and browser WebGL2!).

use serde::{Deserialize, Serialize};
use visual_core::{extract_wgsl_manifest, AnatomyVisualMode, VisualManifest};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SynthAnatomyPresetInfo {
    pub mode: AnatomyVisualMode,
    pub id: String,
    pub name: String,
    pub description: String,
    pub manifest: VisualManifest,
}

pub fn anatomy_wgsl(mode: AnatomyVisualMode) -> &'static str {
    match mode {
        AnatomyVisualMode::EigenHeightfield => WGSL_ANATOMY_EIGEN_HEIGHTFIELD,
        AnatomyVisualMode::PartialFlock3d => WGSL_ANATOMY_PARTIAL_FLOCK_3D,
        AnatomyVisualMode::AirwaySculpture => WGSL_ANATOMY_AIRWAY_SCULPTURE,
        AnatomyVisualMode::HyperMatrixNet => WGSL_ANATOMY_HYPER_MATRIX_NET,
    }
}

pub fn list_anatomy_presets() -> Vec<SynthAnatomyPresetInfo> {
    vec![
        SynthAnatomyPresetInfo {
            mode: AnatomyVisualMode::EigenHeightfield,
            id: "eigen_heightfield".into(),
            name: "Eigen-Mesh Heightfield".into(),
            description: "3D raymarched vibrational Chladni plate / resonant membrane with metallic gold-cyan standing-wave nodal lines driven by synth probes.".into(),
            manifest: extract_wgsl_manifest(WGSL_ANATOMY_EIGEN_HEIGHTFIELD),
        },
        SynthAnatomyPresetInfo {
            mode: AnatomyVisualMode::PartialFlock3d,
            id: "partial_flock_3d".into(),
            name: "Partial-Flock 3D Swarm".into(),
            description: "3D luminous harmonic overtone boids orbiting in depth with silk trails and retrocausal drop convergence.".into(),
            manifest: extract_wgsl_manifest(WGSL_ANATOMY_PARTIAL_FLOCK_3D),
        },
        SynthAnatomyPresetInfo {
            mode: AnatomyVisualMode::AirwaySculpture,
            id: "airway_sculpture".into(),
            name: "Airway-Sculpt Waveguide".into(),
            description: "Bioluminescent acoustic vocal-tract / Kelly-Lochbaum resonant cavity breathing and pulsing with formant cross-sections.".into(),
            manifest: extract_wgsl_manifest(WGSL_ANATOMY_AIRWAY_SCULPTURE),
        },
        SynthAnatomyPresetInfo {
            mode: AnatomyVisualMode::HyperMatrixNet,
            id: "hyper_matrix_net".into(),
            name: "Hyper-Matrix 16×16 Neural Net".into(),
            description: "Continuous-topology 16×16 phase-oscillator matrix with firing golden synaptic arcs and spectral chaos waves.".into(),
            manifest: extract_wgsl_manifest(WGSL_ANATOMY_HYPER_MATRIX_NET),
        },
    ]
}

/// 1. Eigen-Mesh: 3D Vibrational Standing-Wave Chladni Plate Heightfield
pub const WGSL_ANATOMY_EIGEN_HEIGHTFIELD: &str = r#"
// @param(mode_m, 1.0, 9.0, 3.0, "Chladni Mode M")
// @param(mode_n, 1.0, 9.0, 5.0, "Chladni Mode N")
// @param(displacement, 0.2, 2.5, 1.15, "Membrane Amplitude")
// @param(feedback_amt, 0.0, 0.80, 0.35, "Resonance Trails")

fn eigen_h(xz: vec2<f32>, t: f32, m: f32, n: f32, amp: f32) -> f32 {
    let p0 = max(0.15, abs(u_probe(0u)) + 0.45 * u_sub());
    let p1 = max(0.15, abs(u_probe(1u)) + 0.45 * u_bass());
    let p2 = max(0.10, abs(u_probe(2u)) + 0.40 * u_mid());
    let k = 1.65;
    let c1 = cos(m * xz.x * k + t * 0.9) * cos(n * xz.y * k - t * 0.7) * p0;
    let c2 = cos(n * xz.x * k - t * 0.6) * cos(m * xz.y * k + t * 1.1) * p1;
    let ripple = sin(length(xz) * 4.5 - t * 2.8) * 0.28 * p2;
    return ((c1 - c2) * 0.38 + ripple) * amp;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let res = u_res();
    let aspect = res.x / max(1.0, res.y);
    let m = param(0u);
    let n = param(1u);
    let amp = param(2u);
    let fb = clamp(param(3u), 0.0, 0.80);

    let uv = (in.uv * 2.0 - 1.0) * vec2<f32>(aspect, 1.0);
    let t = u_time();
    let drop_u = u_drop_urgency();

    let cam_ang = t * 0.22;
    let cam_r = 3.8 - 0.65 * drop_u;
    let ro = vec3<f32>(sin(cam_ang) * cam_r, 1.95 - 0.25 * u_sub(), cos(cam_ang) * cam_r);
    let fwd = normalize(-ro);
    let right = normalize(cross(vec3<f32>(0.0, 1.0, 0.0), fwd));
    let up = cross(fwd, right);
    let rd = normalize(fwd * 1.55 + right * uv.x + up * uv.y);

    var dist = 0.0;
    var hit = false;
    var pos = ro;
    for (var i = 0; i < 48; i = i + 1) {
        pos = ro + rd * dist;
        let h = pos.y - eigen_h(pos.xz, t, m, n, amp);
        if (h < 0.02) {
            hit = true;
            break;
        }
        dist += h * 0.58;
        if (dist > 18.0) {
            break;
        }
    }

    var col = mix(vec3<f32>(0.02, 0.03, 0.06), vec3<f32>(0.04, 0.06, 0.11), clamp(in.uv.y, 0.0, 1.0));
    if (hit) {
        let eps = 0.045;
        let h0 = eigen_h(pos.xz, t, m, n, amp);
        let hx = eigen_h(pos.xz + vec2<f32>(eps, 0.0), t, m, n, amp);
        let hz = eigen_h(pos.xz + vec2<f32>(0.0, eps), t, m, n, amp);
        let norm = normalize(vec3<f32>(h0 - hx, eps, h0 - hz));

        // Glowing nodal contour lines where standing-wave displacement crosses zero!
        let nodal = exp(-abs(h0) * 16.0);
        let fresnel = pow(1.0 - max(0.0, dot(norm, -rd)), 3.0);
        let ldir = normalize(vec3<f32>(0.6, 0.8, 0.4));
        let spec = pow(max(0.0, dot(reflect(rd, norm), ldir)), 24.0);

        let gold = vec3<f32>(0.96, 0.74, 0.30);
        let cyan = vec3<f32>(0.22, 0.88, 0.98);
        let copper = vec3<f32>(0.96, 0.44, 0.18);

        var surf = vec3<f32>(0.03, 0.045, 0.08);
        surf += gold * nodal * (0.65 + 1.35 * max(u_sub(), u_mid()));
        surf += cyan * fresnel * (0.45 + 0.95 * u_presence());
        surf += copper * spec * (0.75 + 1.1 * u_bass());
        let fog = exp(-dist * 0.14);
        col = mix(col, surf, fog);
    }

    let prev = textureSample(prev_frame, prev_sampler, in.uv).rgb;
    col = mix(col, max(col, prev * 0.90), fb);
    col = (col / (vec3<f32>(1.0) + col * 0.72)) * u_gain();
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#;

/// 2. Partial-Flock: 3D Luminous Harmonic Partial Boids Swarm
pub const WGSL_ANATOMY_PARTIAL_FLOCK_3D: &str = r#"
// @param(swarm_spread, 0.3, 2.2, 1.05, "Flock Spread")
// @param(orbit_speed, 0.2, 3.0, 1.15, "Orbit Velocity")
// @param(glow_radius, 0.4, 2.4, 1.1, "Partial Glow")
// @param(feedback_amt, 0.0, 0.90, 0.68, "Silk Motion Trails")

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let res = u_res();
    let aspect = res.x / max(1.0, res.y);
    let spread = param(0u) * (1.0 - 0.32 * u_drop_urgency());
    let spd = param(1u);
    let glow = param(2u);
    let fb = clamp(param(3u), 0.0, 0.90);

    let p = (in.uv * 2.0 - 1.0) * vec2<f32>(aspect, 1.0);
    let t = u_time() * spd;
    let sub = u_sub();
    let bass = u_bass();
    let pres = u_presence();
    let air = u_air();

    var col = vec3<f32>(0.016, 0.024, 0.048) * (1.0 - 0.25 * length(p));
    let c_gold = vec3<f32>(0.98, 0.78, 0.32);
    let c_cyan = vec3<f32>(0.22, 0.90, 1.00);
    let c_rose = vec3<f32>(0.95, 0.38, 0.62);

    // 24 luminous 3D harmonic overtone boids driven by synth_probes & spectral bands
    for (var i = 0; i < 24; i = i + 1) {
        let fi = f32(i);
        let h_ratio = 1.0 + fi * 0.27;
        let prb = abs(u_probe(u32(i % 8)));
        let ang1 = t * (0.45 + 0.08 * fi) + fi * 2.39996;
        let ang2 = t * (0.31 + 0.05 * h_ratio) - fi * 1.13;

        let rad = (0.28 + 0.48 * sin(ang2 * 0.7 + fi) * 0.5 + 0.30 * prb) * spread;
        let b3 = vec3<f32>(
            cos(ang1) * rad * (1.15 + 0.22 * bass),
            sin(ang2) * rad * 0.72,
            2.4 + sin(ang1 * 0.6 + fi) * 0.95
        );
        let proj = b3.xy / max(0.8, b3.z) * 2.2;
        let d = length(p - proj);
        let size = (0.008 + 0.014 * prb + 0.008 * sub) * glow / max(0.7, b3.z * 0.45);
        let lum = size / (d * d + 0.0014);

        let hue_t = fract(fi / 24.0 + t * 0.05);
        var bcol = mix(c_cyan, c_gold, hue_t);
        bcol = mix(bcol, c_rose, clamp(pres * 0.65, 0.0, 1.0));
        col += bcol * lum * (0.14 + 0.38 * (prb + air));
    }

    // Retrocausal drop convergence ring
    let conv_r = 0.75 * (1.0 - 0.65 * u_drop_urgency());
    let conv = 0.008 / (abs(length(p) - conv_r) + 0.012);
    col += c_gold * conv * (0.12 + 0.95 * u_drop_urgency());

    let fb_uv = (in.uv - 0.5) * (0.992 - 0.008 * sub) + 0.5;
    let prev = textureSample(prev_frame, prev_sampler, clamp(fb_uv, vec2<f32>(0.0), vec2<f32>(1.0))).rgb;
    col = mix(col, max(col, prev * 0.94), fb);
    col = (col / (vec3<f32>(1.0) + col * 0.78)) * u_gain();
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#;

/// 3. Airway-Sculpt: Bioluminescent Vocal-Tract Acoustic Waveguide Sculpture
pub const WGSL_ANATOMY_AIRWAY_SCULPTURE: &str = r#"
// @param(tract_rings, 6.0, 24.0, 14.0, "Waveguide Segments")
// @param(formant_morph, 0.2, 2.5, 1.1, "Formant Resonance")
// @param(breath_speed, 0.2, 3.0, 1.0, "Breath Flow")
// @param(feedback_amt, 0.0, 0.85, 0.50, "Bioluminescent Trails")

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let res = u_res();
    let aspect = res.x / max(1.0, res.y);
    let segs = clamp(param(0u), 6.0, 24.0);
    let morph = param(1u);
    let spd = param(2u);
    let fb = clamp(param(3u), 0.0, 0.85);

    let p = (in.uv * 2.0 - 1.0) * vec2<f32>(aspect, 1.0);
    let t = u_time() * spd;
    let sub = u_sub();
    let mid = u_mid();
    let pres = u_presence();
    let f1 = max(0.15, abs(u_probe(0u)) + 0.5 * u_bass());
    let f2 = max(0.15, abs(u_probe(1u)) + 0.5 * mid);
    let f3 = max(0.15, abs(u_probe(2u)) + 0.5 * pres);

    var col = vec3<f32>(0.015, 0.022, 0.046);
    let c_teal = vec3<f32>(0.18, 0.90, 0.84);
    let c_amber = vec3<f32>(0.98, 0.62, 0.24);
    let c_violet = vec3<f32>(0.68, 0.42, 0.98);

    // 16 Kelly-Lochbaum acoustic tube cross-sections rendered as perspective luminous rings
    for (var i = 0; i < 18; i = i + 1) {
        let fi = f32(i);
        if (fi >= segs) {
            break;
        }
        let u_pos = fi / max(1.0, segs - 1.0); // 0 = glottis -> 1 = lips
        let x_c = (u_pos - 0.5) * 2.1;
        let y_c = 0.14 * sin(u_pos * 4.5 - t * 1.4) * (0.4 + f2);

        // Vocal tract area function modulated by F1/F2/F3 formant constrictions
        let area = 0.22
            + 0.16 * sin(u_pos * 6.283 + t * 1.2) * f1 * morph
            + 0.11 * cos(u_pos * 12.56 - t * 1.8) * f2 * morph
            + 0.07 * sin(u_pos * 18.85 + t * 2.5) * f3;
        let rx = 0.075 + 0.04 * abs(area);
        let ry = clamp(abs(area) + 0.08 * sub, 0.08, 0.68);

        let q = vec2<f32>((p.x - x_c) / rx, (p.y - y_c) / ry);
        let d_ring = abs(length(q) - 1.0);
        let glow = (0.045 + 0.055 * f2) / (d_ring + 0.032);

        let rcol = mix(mix(c_violet, c_teal, u_pos), c_amber, clamp(pres * 0.7 + 0.2 * sin(t + fi), 0.0, 1.0));
        col += rcol * glow * (0.14 + 0.34 * (f1 + mid)) * smoothstep(2.2, 0.0, abs(p.x - x_c));
    }

    // Traveling glottal acoustic pressure pulse streaming left -> right along the tract
    let pulse_x = (fract(t * 0.55 + u_beat() * 0.125) - 0.5) * 2.4;
    let pulse = exp(-pow(p.x - pulse_x, 2.0) * 14.0) * exp(-p.y * p.y * 6.0);
    col += c_amber * pulse * (0.45 + 1.15 * sub);

    let prev = textureSample(prev_frame, prev_sampler, in.uv).rgb;
    col = mix(col, max(col, prev * 0.91), fb);
    col = (col / (vec3<f32>(1.0) + col * 0.75)) * u_gain();
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#;

/// 4. Hyper-Matrix: 16×16 Continuous-Topology Neural Phase-Oscillator Network
pub const WGSL_ANATOMY_HYPER_MATRIX_NET: &str = r#"
// @param(grid_n, 4.0, 16.0, 10.0, "Matrix Neurons")
// @param(synapse_rate, 0.2, 4.0, 1.35, "Firing Rate")
// @param(chaos_drive, 0.2, 2.5, 1.15, "Coupling Chaos")
// @param(feedback_amt, 0.0, 0.85, 0.52, "Synaptic Afterglow")

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let res = u_res();
    let aspect = res.x / max(1.0, res.y);
    let n = clamp(floor(param(0u)), 4.0, 16.0);
    let rate = param(1u);
    let chaos = param(2u);
    let fb = clamp(param(3u), 0.0, 0.85);

    let p = (in.uv * 2.0 - 1.0) * vec2<f32>(aspect, 1.0);
    let t = u_time() * rate;
    let sub = u_sub();
    let bass = u_bass();
    let pres = u_presence();
    let drop_u = u_drop_urgency();

    // Scale coordinate space into an N×N continuous-topology neural matrix
    let gp = p * (n * 0.52) * (1.0 - 0.12 * sub - 0.10 * drop_u);
    let cell = floor(gp);
    let local = fract(gp) - 0.5;

    let cid = abs(cell.x * 13.0 + cell.y * 7.0);
    let prb = abs(u_probe(u32(cid) % 8u));

    // Coupled phase oscillator state per neuron node
    let phase = sin(cell.x * 0.85 + t * 1.6 + sin(cell.y * 1.1 - t) * chaos)
        * cos(cell.y * 0.95 - t * 1.3 + prb * 3.14);
    let firing = smoothstep(0.15, 0.95, abs(phase) * (0.65 + 0.95 * max(sub, prb)));

    let gold = vec3<f32>(0.98, 0.76, 0.28);
    let cyan = vec3<f32>(0.20, 0.90, 1.00);
    let copper = vec3<f32>(0.98, 0.42, 0.16);

    var col = vec3<f32>(0.016, 0.020, 0.036);

    // Neuron core node
    let d_node = length(local);
    let node_r = 0.06 + 0.12 * firing;
    let node_glow = node_r / (d_node * d_node + 0.015);
    col += mix(cyan, gold, firing) * node_glow * (0.20 + 0.75 * firing);

    // Horizontal & vertical synaptic axon traces pulsing with energy cascades
    let ax_h = exp(-abs(local.y) * 26.0) * (0.20 + 0.85 * pow(max(0.0, sin(gp.x * 2.5 - t * 3.5)), 4.0));
    let ax_v = exp(-abs(local.x) * 26.0) * (0.20 + 0.85 * pow(max(0.0, cos(gp.y * 2.5 + t * 3.1)), 4.0));
    col += copper * ax_h * (0.25 + 0.95 * bass);
    col += cyan * ax_v * (0.22 + 0.95 * pres);

    // Diagonal cross-coupling pulse on heavy sub hits
    let ax_d = exp(-abs(local.x - local.y) * 22.0) * sub * chaos;
    col += gold * ax_d * 0.65;

    let mask = smoothstep(1.38, 0.65, length(p / vec2<f32>(aspect, 1.0)));
    col *= mask;

    let fb_uv = (in.uv - 0.5) * (0.992 - 0.010 * sub) + 0.5;
    let prev = textureSample(prev_frame, prev_sampler, clamp(fb_uv, vec2<f32>(0.0), vec2<f32>(1.0))).rgb;
    col = mix(col, max(col, prev * 0.92), fb);
    col = (col / (vec3<f32>(1.0) + col * 0.78)) * u_gain();
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#;
