//! Phase V4 Evolutionary Look Discovery (`imaginarium_visual_evolve`).
//!
//! Breeds `@param(...)` uniform genomes of ANY Visual Forge shader (built-in presets,
//! `SynthAnatomy`, transpiled ISF v2.0, or live agent WGSL) directly on the headless
//! `wgpu 30` GPU against visual fitness objectives:
//! - Target perceptual luminance
//! - Contrast ratio (dynamic punch)
//! - Frame-to-frame motion energy (ensures looks actually move dynamically!)
//! - Color harmony / palette diversity
//! - Clipped-pixel penalty & ITU-R BT.1702 photosafety guard!

use std::collections::BTreeMap;
use std::time::Instant;

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use visual_core::{LiveTelemetryFrame, VisualParamSpec, VisualProject};

use crate::renderer::HeadlessVisualRenderer;
use crate::vision::{
    analyze_rgba_frame, encode_rgba_png, measure_safety_luma_red, VisionTelemetry,
};

/// Target visual aesthetic profile for evolutionary look breeding.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisualEvolveTarget {
    #[serde(default = "default_target_luma")]
    pub target_luminance: f32,
    #[serde(default = "default_min_contrast")]
    pub min_contrast: f32,
    #[serde(default = "default_min_motion")]
    pub min_motion_energy: f32,
    #[serde(default = "default_color_div")]
    pub target_color_diversity: f32,
    #[serde(default = "default_max_clip")]
    pub max_clipped_ratio: f32,
    #[serde(default = "default_true")]
    pub require_photosafe: bool,
}

fn default_target_luma() -> f32 {
    0.26
}
fn default_min_contrast() -> f32 {
    6.5
}
fn default_min_motion() -> f32 {
    0.05
}
fn default_color_div() -> f32 {
    0.45
}
fn default_max_clip() -> f32 {
    0.04
}
fn default_true() -> bool {
    true
}

impl Default for VisualEvolveTarget {
    fn default() -> Self {
        Self {
            target_luminance: default_target_luma(),
            min_contrast: default_min_contrast(),
            min_motion_energy: default_min_motion(),
            target_color_diversity: default_color_div(),
            max_clipped_ratio: default_max_clip(),
            require_photosafe: true,
        }
    }
}

/// Request to evolve the active shader layer's `@param(...)` uniform genome on the GPU.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisualEvolveRequest {
    #[serde(default = "default_gens")]
    pub generations: usize,
    #[serde(default = "default_pop")]
    pub population: usize,
    #[serde(default = "default_top_k")]
    pub return_top_k: usize,
    #[serde(default = "default_seed")]
    pub seed: u64,
    #[serde(default)]
    pub target_profile: VisualEvolveTarget,
    #[serde(default = "default_true")]
    pub mount_winner: bool,
}

fn default_gens() -> usize {
    8
}
fn default_pop() -> usize {
    10
}
fn default_top_k() -> usize {
    3
}
fn default_seed() -> u64 {
    0xC457_0B42_5512
}

impl Default for VisualEvolveRequest {
    fn default() -> Self {
        Self {
            generations: default_gens(),
            population: default_pop(),
            return_top_k: default_top_k(),
            seed: default_seed(),
            target_profile: VisualEvolveTarget::default(),
            mount_winner: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisualEvolveMetrics {
    pub luminance: f32,
    pub contrast_ratio: f32,
    pub motion_energy: f32,
    pub color_diversity: f32,
    pub clipped_ratio: f32,
    pub photosafe: bool,
}

#[derive(Debug, Clone)]
pub struct VisualEvolvedCandidate {
    pub rank: usize,
    pub name: String,
    pub fitness: f32,
    pub uniforms: BTreeMap<String, f32>,
    pub metrics: VisualEvolveMetrics,
    pub preview_png: Vec<u8>,
    pub preview_telemetry: VisionTelemetry,
}

#[derive(Debug, Clone)]
pub struct VisualEvolveOutput {
    pub layer_id: String,
    pub adapter_name: String,
    pub backend: String,
    pub generations: usize,
    pub population: usize,
    pub total_evaluated: usize,
    pub elapsed_ms: f64,
    pub target_profile: VisualEvolveTarget,
    pub candidates: Vec<VisualEvolvedCandidate>,
}

/// Deterministic XorShift64* PRNG for reproducible visual look evolution.
struct Rng64(u64);
impl Rng64 {
    fn new(seed: u64) -> Self {
        Self(if seed == 0 {
            0x9E37_79B9_7F4A_7C15
        } else {
            seed
        })
    }
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn f32_01(&mut self) -> f32 {
        ((self.next_u64() >> 40) as f32) / ((1u32 << 24) as f32)
    }
    fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.f32_01()
    }
}

fn color_diversity_score(palette: &[String]) -> f32 {
    if palette.len() < 2 {
        return 0.0;
    }
    let rgbs: Vec<[f32; 3]> = palette
        .iter()
        .filter_map(|h| {
            let s = h.trim_start_matches('#');
            if s.len() < 6 {
                return None;
            }
            let r = u8::from_str_radix(&s[0..2], 16).ok()? as f32 / 255.0;
            let g = u8::from_str_radix(&s[2..4], 16).ok()? as f32 / 255.0;
            let b = u8::from_str_radix(&s[4..6], 16).ok()? as f32 / 255.0;
            Some([r, g, b])
        })
        .collect();
    if rgbs.len() < 2 {
        return 0.0;
    }
    let mut sum_dist = 0.0f32;
    let mut pairs = 0usize;
    for i in 0..rgbs.len() {
        for j in (i + 1)..rgbs.len() {
            let dr = rgbs[i][0] - rgbs[j][0];
            let dg = rgbs[i][1] - rgbs[j][1];
            let db = rgbs[i][2] - rgbs[j][2];
            sum_dist += (dr * dr + dg * dg + db * db).sqrt();
            pairs += 1;
        }
    }
    (sum_dist / (pairs.max(1) as f32 * 0.85)).clamp(0.0, 1.0)
}

fn mean_frame_motion(a: &[u8], b: &[u8]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    let mut acc = 0.0f64;
    let mut n = 0usize;
    for (pa, pb) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0.iter()) {
        let d = (f64::from(pa[0]).sub_abs(f64::from(pb[0]))
            + f64::from(pa[1]).sub_abs(f64::from(pb[1]))
            + f64::from(pa[2]).sub_abs(f64::from(pb[2])))
            / (3.0 * 255.0);
        acc += d;
        n += 1;
    }
    (acc / n.max(1) as f64) as f32
}

trait SubAbs {
    fn sub_abs(self, other: Self) -> Self;
}
impl SubAbs for f64 {
    #[inline]
    fn sub_abs(self, other: Self) -> Self {
        (self - other).abs()
    }
}

fn score_candidate(m: &VisualEvolveMetrics, tgt: &VisualEvolveTarget) -> f32 {
    // 1. Perceptual luminance closeness
    let luma_err = (m.luminance - tgt.target_luminance).abs();
    let s_luma = (1.0 - luma_err * 2.8).clamp(0.0, 1.0);

    // 2. Contrast punch (saturates gracefully above min_contrast)
    let s_contrast = (m.contrast_ratio / tgt.min_contrast.max(1.5)).clamp(0.0, 1.25) / 1.25;

    // 3. Motion energy (rewards living kinetic motion above min_motion_energy)
    let s_motion = if m.motion_energy < tgt.min_motion_energy * 0.3 {
        0.15
    } else {
        (m.motion_energy / tgt.min_motion_energy.max(0.01)).clamp(0.0, 1.4) / 1.4
    };

    // 4. Palette harmony / color diversity
    let div_err = (m.color_diversity - tgt.target_color_diversity).abs();
    let s_div = (1.0 - div_err * 1.8).clamp(0.0, 1.0);

    // 5. Clipping & photosafety penalties
    let clip_pen = ((m.clipped_ratio - tgt.max_clipped_ratio).max(0.0) * 4.0).min(0.6);
    let safe_pen = if tgt.require_photosafe && !m.photosafe {
        0.45
    } else {
        0.0
    };

    (0.28 * s_luma + 0.28 * s_contrast + 0.24 * s_motion + 0.20 * s_div - clip_pen - safe_pen)
        .clamp(0.0, 1.0)
}

fn genome_to_overrides(
    layer_id: &str,
    specs: &[VisualParamSpec],
    vals: &[f32],
) -> BTreeMap<String, f32> {
    let mut ovr = BTreeMap::new();
    for (spec, &v) in specs.iter().zip(vals.iter()) {
        ovr.insert(format!("scene.layer.{layer_id}.uniform.{}", spec.name), v);
    }
    ovr
}

/// Evolve the active shader layer's `@param(...)` uniform genome directly on the GPU!
pub fn evolve_visual_look(
    renderer: &HeadlessVisualRenderer,
    project: &VisualProject,
    req: &VisualEvolveRequest,
) -> Result<VisualEvolveOutput> {
    let t0 = Instant::now();
    let (base_layer, code, entry) = HeadlessVisualRenderer::resolve_active_layer_pub(project);
    let specs = base_layer.manifest.params.clone();
    if specs.is_empty() {
        bail!(
            "active visual layer '{}' has no @param(...) knobs to evolve",
            base_layer.id
        );
    }

    let gens = req.generations.clamp(2, 30);
    let pop = req.population.clamp(4, 32);
    let top_k = req.return_top_k.clamp(1, 6).min(pop);
    let mut rng = Rng64::new(req.seed);

    // Representative kinetic audio telemetry pair (beat drop -> sustained mid groove)
    let tf_a = LiveTelemetryFrame {
        project_id: project.id.clone(),
        beat_pos: 4.0,
        bpm: 140.0,
        master_peak_db: [-3.5, -3.8],
        master_bands_7: [0.92, 0.84, 0.55, 0.68, 0.52, 0.78, 0.65],
        track_envelopes: BTreeMap::new(),
        synth_probes: BTreeMap::new(),
        lookahead: None,
    };
    let tf_b = LiveTelemetryFrame {
        project_id: project.id.clone(),
        beat_pos: 4.9,
        bpm: 140.0,
        master_peak_db: [-6.0, -6.2],
        master_bands_7: [0.35, 0.48, 0.62, 0.75, 0.66, 0.44, 0.52],
        track_envelopes: BTreeMap::new(),
        synth_probes: BTreeMap::new(),
        lookahead: None,
    };

    // Compile pipeline ONCE and reuse one fast 160x90 PingPongRenderTarget across ALL genomes!
    let (pipeline, bgl) = renderer.build_pipeline_pub(&code, &entry)?;
    let mut eval_rt = renderer.new_target_pub(&bgl, 160, 90);

    // Seed initial population: candidate 0 = current defaults, rest = uniform random across knob bounds
    let mut genomes: Vec<Vec<f32>> = Vec::with_capacity(pop);
    genomes.push(specs.iter().map(|s| s.default).collect());
    for _ in 1..pop {
        genomes.push(specs.iter().map(|s| rng.range(s.min, s.max)).collect());
    }

    let mut total_evaluated = 0usize;
    let mut best_archive: Vec<(f32, Vec<f32>, VisualEvolveMetrics)> = Vec::new();

    for gen in 0..gens {
        let mut scored: Vec<(f32, Vec<f32>, VisualEvolveMetrics)> = Vec::with_capacity(pop);
        for genome in &genomes {
            let ovr = genome_to_overrides(&base_layer.id, &specs, genome);

            let u_a = crate::uniforms::FrameUniforms::from_telemetry(
                2.2,
                160,
                90,
                1.0,
                &tf_a,
                &base_layer,
                &ovr,
            );
            let rgba_a = renderer.render_on_target_pub(&mut eval_rt, &pipeline, &u_a)?;

            let u_b = crate::uniforms::FrameUniforms::from_telemetry(
                2.65,
                160,
                90,
                1.0,
                &tf_b,
                &base_layer,
                &ovr,
            );
            let rgba_b = renderer.render_on_target_pub(&mut eval_rt, &pipeline, &u_b)?;
            total_evaluated += 1;

            let vis = analyze_rgba_frame(&rgba_b, 160, 90, 0.5);
            let (luma_a, red_a) = measure_safety_luma_red(&rgba_a, 160, 90);
            let (luma_b, red_b) = measure_safety_luma_red(&rgba_b, 160, 90);
            let photosafe = (luma_b - luma_a).abs() < 0.25 && (red_b - red_a).abs() < 0.22;

            let metrics = VisualEvolveMetrics {
                luminance: vis.mean_relative_luminance,
                contrast_ratio: vis.contrast_ratio,
                motion_energy: (mean_frame_motion(&rgba_a, &rgba_b) * 1000.0).round() / 1000.0,
                color_diversity: (color_diversity_score(&vis.dominant_palette_hex) * 1000.0)
                    .round()
                    / 1000.0,
                clipped_ratio: vis.luminance_histogram_5[4],
                photosafe,
            };
            let fit = (score_candidate(&metrics, &req.target_profile) * 1000.0).round() / 1000.0;
            scored.push((fit, genome.clone(), metrics));
        }

        scored.sort_by(|a, b| b.0.total_cmp(&a.0));
        best_archive = scored.clone();

        if gen + 1 < gens {
            let elite_n = (pop / 3).max(2);
            let mut next_gen = Vec::with_capacity(pop);
            for item in scored.iter().take(elite_n) {
                next_gen.push(item.1.clone());
            }
            let sigma = 0.28 * (1.0 - (gen as f32 / gens as f32) * 0.65);
            while next_gen.len() < pop {
                let pa = &scored[(rng.next_u64() as usize) % elite_n].1;
                let pb = &scored[(rng.next_u64() as usize) % elite_n].1;
                let mut child = Vec::with_capacity(specs.len());
                for (i, s) in specs.iter().enumerate() {
                    let base = if rng.f32_01() < 0.5 { pa[i] } else { pb[i] };
                    let span = (s.max - s.min).max(1e-4);
                    let jitter = (rng.f32_01() * 2.0 - 1.0) * span * sigma;
                    child.push((base + jitter).clamp(s.min, s.max));
                }
                next_gen.push(child);
            }
            genomes = next_gen;
        }
    }

    // Deduplicate near-identical elites and render crisp 640×360 PNG preview cards for top-k!
    let mut preview_rt = renderer.new_target_pub(&bgl, 640, 360);
    let mut selected: Vec<(f32, Vec<f32>, VisualEvolveMetrics)> = Vec::new();
    for cand in best_archive {
        let too_close = selected.iter().any(|s| {
            s.1.iter()
                .zip(cand.1.iter())
                .zip(specs.iter())
                .all(|((a, b), sp)| (a - b).abs() < (sp.max - sp.min).max(1e-4) * 0.04)
        });
        if !too_close || selected.is_empty() {
            selected.push(cand);
            if selected.len() >= top_k {
                break;
            }
        }
    }

    let mut candidates = Vec::with_capacity(selected.len());
    for (rank_idx, (fit, genome, metrics)) in selected.into_iter().enumerate() {
        let ovr = genome_to_overrides(&base_layer.id, &specs, &genome);
        // Warm 2 frames for silky feedback trails on the 640×360 preview card
        let u1 = crate::uniforms::FrameUniforms::from_telemetry(
            2.45,
            640,
            360,
            1.0,
            &tf_a,
            &base_layer,
            &ovr,
        );
        let _ = renderer.render_on_target_pub(&mut preview_rt, &pipeline, &u1)?;
        let pt0 = Instant::now();
        let u2 = crate::uniforms::FrameUniforms::from_telemetry(
            2.50,
            640,
            360,
            1.0,
            &tf_a,
            &base_layer,
            &ovr,
        );
        let rgba = renderer.render_on_target_pub(&mut preview_rt, &pipeline, &u2)?;
        let gpu_ms = pt0.elapsed().as_secs_f32() * 1000.0;

        let preview_telemetry = analyze_rgba_frame(&rgba, 640, 360, gpu_ms);
        let preview_png = encode_rgba_png(&rgba, 640, 360)?;

        let mut uniforms = BTreeMap::new();
        for (s, &v) in specs.iter().zip(genome.iter()) {
            uniforms.insert(s.name.clone(), (v * 1000.0).round() / 1000.0);
        }

        candidates.push(VisualEvolvedCandidate {
            rank: rank_idx + 1,
            name: format!("mutant_g{}_r{}", gens, rank_idx + 1),
            fitness: fit,
            uniforms,
            metrics,
            preview_png,
            preview_telemetry,
        });
    }

    Ok(VisualEvolveOutput {
        layer_id: base_layer.id,
        adapter_name: renderer.adapter_name.clone(),
        backend: renderer.backend.clone(),
        generations: gens,
        population: pop,
        total_evaluated,
        elapsed_ms: (t0.elapsed().as_secs_f64() * 1000.0 * 10.0).round() / 10.0,
        target_profile: req.target_profile.clone(),
        candidates,
    })
}
