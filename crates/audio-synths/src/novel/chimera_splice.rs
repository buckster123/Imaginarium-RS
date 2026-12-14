//! `Chimera-Splice` — 4-Gene Sub-Acoustic DNA Cross-Breeding Synthesizer (Phase 9).
//!
//! Splits any 48 kHz audio source (Sample Forge clip, mic recording, `library:{job_id}`,
//! or rendered native synth) into **4 orthogonal acoustic genes** using pure-Rust `realfft`
//! Sinusoidal + Residual + Cepstral Spectral Envelope + Autocorrelation Pitch Decomposition:
//! 1. **Excitation / Residual**: attack transient shape, breath/bow/pluck noise burst & brightness.
//! 2. **Pitch & Micro-Vibrato Contour**: frame-by-frame normalized `f0` trajectory + vibrato.
//! 3. **Spectral Envelope (Body / Formants)**: 32-band cepstrally smoothed resonant cavity shape.
//! 4. **Harmonic Structure & Phase Roughness**: 24 overtone ratios, relative amplitudes & inharmonicity.
//!
//! Cross-breed any 4 donors into a single unified acoustic body (`ChimeraGenome`, compactly
//! serialized as `preset: "chimera:<b64>"`) playable across 6 polyphonic voices with
//! `Ratio-Gravity` microtonal support.

use std::f32::consts::{PI, TAU};

use audio_core::{
    ControlSpec, ControlValue, InstrumentManifest, MacroSpec, ProbeSpec, SeededRng, UniversalSynth,
};
use base64::Engine as _;
use realfft::RealFftPlanner;
use serde::{Deserialize, Serialize};

use crate::primitives::{midi_note_to_hz, Dahdsr, DahdsrParams, DcBlocker};

pub const CHIMERA_ENV_BANDS: usize = 32;
pub const CHIMERA_HARMONICS: usize = 24;
pub const CHIMERA_FRAMES: usize = 16;
const MAX_VOICES: usize = 6;

pub const CHIMERA_PRESETS: &[&str] = &[
    "glass_cello",
    "breath_marimba",
    "brass_sitar",
    "velvet_bowl",
];

/// Extracted 4-gene acoustic anatomy of a sound source.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AcousticDna {
    pub label: String,
    /// Gene 1: Excitation / Residual transient envelope (16 normalized frames) + brightness.
    pub excitation_env: [f32; CHIMERA_FRAMES],
    pub excitation_brightness: f32,
    pub attack_ms: f32,
    /// Gene 2: Pitch & Micro-Vibrato Contour (16 normalized frames in semitones relative to median f0).
    pub pitch_contour_semis: [f32; CHIMERA_FRAMES],
    pub vibrato_hz: f32,
    pub vibrato_depth_cents: f32,
    pub detected_f0_hz: f32,
    /// Gene 3: 32-band cepstrally smoothed log spectral envelope (0.0..=1.0 normalized gain, 80 Hz..12 kHz).
    pub spectral_envelope: [f32; CHIMERA_ENV_BANDS],
    /// Gene 4: 24 overtone frequency ratios, amplitudes, and metallic/woody phase roughness.
    pub harmonic_ratios: [f32; CHIMERA_HARMONICS],
    pub harmonic_amps: [f32; CHIMERA_HARMONICS],
    pub phase_roughness: f32,
}

/// Cross-bred 4-gene Chimera instrument genome (mounts via `preset: "chimera:<b64>"`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChimeraGenome {
    pub name: String,
    pub donor_labels: [String; 4], // [excitation, pitch, body, overtones]
    pub excitation_env: [f32; CHIMERA_FRAMES],
    pub excitation_brightness: f32,
    pub attack_ms: f32,
    pub pitch_contour_semis: [f32; CHIMERA_FRAMES],
    pub vibrato_hz: f32,
    pub vibrato_depth_cents: f32,
    pub spectral_envelope: [f32; CHIMERA_ENV_BANDS],
    pub harmonic_ratios: [f32; CHIMERA_HARMONICS],
    pub harmonic_amps: [f32; CHIMERA_HARMONICS],
    pub phase_roughness: f32,
    pub mutation_rate: f32,
}

impl Default for ChimeraGenome {
    fn default() -> Self {
        get_chimera_preset("glass_cello").unwrap()
    }
}

impl ChimeraGenome {
    pub fn to_base64(&self) -> anyhow::Result<String> {
        let json = serde_json::to_vec(self)?;
        Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(json))
    }

    pub fn from_base64(b64: &str) -> anyhow::Result<Self> {
        let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(b64.trim())
            .or_else(|_| base64::engine::general_purpose::STANDARD.decode(b64.trim()))
            .map_err(|e| anyhow::anyhow!("invalid Chimera-Splice genome base64: {e}"))?;
        let mut g: Self = serde_json::from_slice(&raw)?;
        g.sanitize();
        Ok(g)
    }

    pub fn sanitize(&mut self) {
        for x in &mut self.excitation_env {
            *x = if x.is_finite() {
                x.clamp(0.0, 1.0)
            } else {
                0.0
            };
        }
        self.excitation_brightness = self.excitation_brightness.clamp(0.05, 1.0);
        self.attack_ms = self.attack_ms.clamp(1.0, 500.0);
        for x in &mut self.pitch_contour_semis {
            *x = if x.is_finite() {
                x.clamp(-12.0, 12.0)
            } else {
                0.0
            };
        }
        self.vibrato_hz = self.vibrato_hz.clamp(0.0, 14.0);
        self.vibrato_depth_cents = self.vibrato_depth_cents.clamp(0.0, 120.0);
        for x in &mut self.spectral_envelope {
            *x = if x.is_finite() {
                x.clamp(0.02, 1.0)
            } else {
                0.25
            };
        }
        for (i, r) in self.harmonic_ratios.iter_mut().enumerate() {
            *r = if r.is_finite() && *r > 0.2 {
                r.clamp(0.5, 28.0)
            } else {
                (i + 1) as f32
            };
        }
        for a in &mut self.harmonic_amps {
            *a = if a.is_finite() {
                a.clamp(0.0, 1.0)
            } else {
                0.0
            };
        }
        self.phase_roughness = self.phase_roughness.clamp(0.0, 1.0);
        self.mutation_rate = self.mutation_rate.clamp(0.0, 1.0);
    }

    /// Evaluate the 32-band log-frequency body envelope at an arbitrary frequency `hz`.
    #[inline]
    fn sample_body_gain(&self, hz: f32, shift_oct: f32) -> f32 {
        let shifted_hz = (hz * 2.0f32.powf(-shift_oct)).clamp(80.0, 12_000.0);
        let norm = (shifted_hz / 80.0).ln() / (12_000.0f32 / 80.0).ln();
        let fidx = norm.clamp(0.0, 1.0) * (CHIMERA_ENV_BANDS - 1) as f32;
        let i0 = (fidx.floor() as usize).min(CHIMERA_ENV_BANDS - 2);
        let frac = fidx - i0 as f32;
        self.spectral_envelope[i0]
            + (self.spectral_envelope[i0 + 1] - self.spectral_envelope[i0]) * frac
    }
}

/// Built-in hand-sculpted 4-gene Chimera presets ready to play out of the box.
pub fn get_chimera_preset(name: &str) -> Option<ChimeraGenome> {
    let key = name.trim().to_ascii_lowercase();
    let mut g = match key.as_str() {
        "glass_cello" => {
            let mut env = [0.2f32; CHIMERA_ENV_BANDS];
            for (i, e) in env.iter_mut().enumerate() {
                let x = i as f32 / (CHIMERA_ENV_BANDS - 1) as f32;
                let cello = (-((x - 0.24) / 0.14).powi(2)).exp()
                    + 0.72 * (-((x - 0.56) / 0.16).powi(2)).exp();
                let glass = 0.45 * (-((x - 0.80) / 0.12).powi(2)).exp();
                *e = (0.14 + 0.72 * cello + glass).min(1.0);
            }
            let mut ratios = [1.0f32; CHIMERA_HARMONICS];
            let mut amps = [0.0f32; CHIMERA_HARMONICS];
            for i in 0..CHIMERA_HARMONICS {
                let n = (i + 1) as f32;
                ratios[i] = n * (1.0 + 0.004 * (n - 1.0).powf(1.3));
                amps[i] = 1.0 / n.powf(1.12);
            }
            ChimeraGenome {
                name: "glass_cello".into(),
                donor_labels: [
                    "rosin_bow_scrape".into(),
                    "cello_vibrato".into(),
                    "spruce_violin_body".into(),
                    "blown_glass_partials".into(),
                ],
                excitation_env: [
                    0.95, 0.72, 0.48, 0.34, 0.28, 0.24, 0.22, 0.20, 0.19, 0.18, 0.17, 0.16, 0.15,
                    0.14, 0.13, 0.12,
                ],
                excitation_brightness: 0.42,
                attack_ms: 48.0,
                pitch_contour_semis: [
                    -0.18, -0.06, 0.0, 0.02, 0.04, 0.01, -0.02, 0.0, 0.02, 0.03, 0.0, -0.02, 0.0,
                    0.01, 0.0, 0.0,
                ],
                vibrato_hz: 5.2,
                vibrato_depth_cents: 14.0,
                spectral_envelope: env,
                harmonic_ratios: ratios,
                harmonic_amps: amps,
                phase_roughness: 0.16,
                mutation_rate: 0.0,
            }
        }
        "breath_marimba" => {
            let mut env = [0.2f32; CHIMERA_ENV_BANDS];
            for (i, e) in env.iter_mut().enumerate() {
                let x = i as f32 / (CHIMERA_ENV_BANDS - 1) as f32;
                *e = (0.12
                    + 0.88 * (-((x - 0.30) / 0.16).powi(2)).exp()
                    + 0.55 * (-((x - 0.62) / 0.12).powi(2)).exp())
                .min(1.0);
            }
            let mut ratios = [1.0f32; CHIMERA_HARMONICS];
            let mut amps = [0.0f32; CHIMERA_HARMONICS];
            let bar: [f32; 8] = [1.0, 3.98, 9.2, 2.0, 5.4, 7.1, 11.4, 14.2];
            for i in 0..CHIMERA_HARMONICS {
                ratios[i] = if i < bar.len() {
                    bar[i]
                } else {
                    (i + 1) as f32 * 1.08
                };
                amps[i] = if i == 0 {
                    1.0
                } else if i == 1 {
                    0.42
                } else {
                    0.35 / ((i + 1) as f32).powf(1.45)
                };
            }
            ChimeraGenome {
                name: "breath_marimba".into(),
                donor_labels: [
                    "flute_breath_chiff".into(),
                    "human_hum_glide".into(),
                    "airway_vocal_formant".into(),
                    "rosewood_marimba_bar".into(),
                ],
                excitation_env: [
                    1.0, 0.65, 0.30, 0.14, 0.08, 0.05, 0.04, 0.03, 0.02, 0.02, 0.01, 0.01, 0.01,
                    0.01, 0.0, 0.0,
                ],
                excitation_brightness: 0.55,
                attack_ms: 8.0,
                pitch_contour_semis: [
                    0.22, 0.06, 0.0, 0.0, 0.0, 0.0, -0.02, -0.02, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
                    0.0, 0.0,
                ],
                vibrato_hz: 4.5,
                vibrato_depth_cents: 8.0,
                spectral_envelope: env,
                harmonic_ratios: ratios,
                harmonic_amps: amps,
                phase_roughness: 0.22,
                mutation_rate: 0.0,
            }
        }
        "brass_sitar" => {
            let mut env = [0.2f32; CHIMERA_ENV_BANDS];
            for (i, e) in env.iter_mut().enumerate() {
                let x = i as f32 / (CHIMERA_ENV_BANDS - 1) as f32;
                *e = (0.16
                    + 0.70 * (-((x - 0.38) / 0.18).powi(2)).exp()
                    + 0.80 * (-((x - 0.68) / 0.14).powi(2)).exp())
                .min(1.0);
            }
            let mut ratios = [1.0f32; CHIMERA_HARMONICS];
            let mut amps = [0.0f32; CHIMERA_HARMONICS];
            for i in 0..CHIMERA_HARMONICS {
                let n = (i + 1) as f32;
                ratios[i] = n + 0.02 * (n * 1.3).sin();
                amps[i] = 1.0 / n.powf(0.88);
            }
            ChimeraGenome {
                name: "brass_sitar".into(),
                donor_labels: [
                    "jawari_string_pluck".into(),
                    "meend_pitch_bend".into(),
                    "french_horn_bell".into(),
                    "sympathetic_sitar_overtones".into(),
                ],
                excitation_env: [
                    1.0, 0.58, 0.25, 0.12, 0.07, 0.05, 0.04, 0.03, 0.02, 0.02, 0.02, 0.01, 0.01,
                    0.01, 0.01, 0.01,
                ],
                excitation_brightness: 0.68,
                attack_ms: 14.0,
                pitch_contour_semis: [
                    -0.45, -0.18, -0.05, 0.0, 0.02, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
                    0.0, 0.0,
                ],
                vibrato_hz: 5.8,
                vibrato_depth_cents: 16.0,
                spectral_envelope: env,
                harmonic_ratios: ratios,
                harmonic_amps: amps,
                phase_roughness: 0.32,
                mutation_rate: 0.0,
            }
        }
        "velvet_bowl" => {
            let mut env = [0.2f32; CHIMERA_ENV_BANDS];
            for (i, e) in env.iter_mut().enumerate() {
                let x = i as f32 / (CHIMERA_ENV_BANDS - 1) as f32;
                *e = (0.14
                    + 0.85 * (-((x - 0.22) / 0.18).powi(2)).exp()
                    + 0.60 * (-((x - 0.52) / 0.15).powi(2)).exp())
                .min(1.0);
            }
            let mut ratios = [1.0f32; CHIMERA_HARMONICS];
            let mut amps = [0.0f32; CHIMERA_HARMONICS];
            let bowl: [f32; 10] = [1.0, 2.756, 5.404, 8.933, 2.0, 3.0, 4.12, 6.85, 9.9, 12.1];
            for i in 0..CHIMERA_HARMONICS {
                ratios[i] = if i < bowl.len() {
                    bowl[i]
                } else {
                    (i + 1) as f32 * 1.12
                };
                amps[i] = 1.0 / ((i + 1) as f32).powf(1.22);
            }
            ChimeraGenome {
                name: "velvet_bowl".into(),
                donor_labels: [
                    "felt_suede_rim".into(),
                    "slow_choral_drift".into(),
                    "warm_chamber_body".into(),
                    "tibetan_singing_bowl".into(),
                ],
                excitation_env: [
                    0.75, 0.55, 0.40, 0.28, 0.20, 0.15, 0.12, 0.10, 0.08, 0.07, 0.06, 0.05, 0.04,
                    0.03, 0.02, 0.02,
                ],
                excitation_brightness: 0.34,
                attack_ms: 36.0,
                pitch_contour_semis: [
                    0.0, 0.02, 0.04, 0.03, 0.01, -0.01, -0.03, -0.02, 0.0, 0.02, 0.03, 0.01, -0.01,
                    -0.02, 0.0, 0.0,
                ],
                vibrato_hz: 2.8,
                vibrato_depth_cents: 10.0,
                spectral_envelope: env,
                harmonic_ratios: ratios,
                harmonic_amps: amps,
                phase_roughness: 0.28,
                mutation_rate: 0.0,
            }
        }
        _ => return None,
    };
    g.sanitize();
    Some(g)
}

/// Decompose any mono/stereo 48 kHz audio buffer into its 4 orthogonal acoustic genes
/// using pure-Rust `realfft` STFT + cepstral body envelope + autocorrelation pitch contour!
pub fn analyze_acoustic_dna(
    label: impl Into<String>,
    mono: &[f32],
    sample_rate: u32,
) -> AcousticDna {
    let label = label.into();
    let sr = sample_rate.max(8_000) as f32;
    let n = mono.len().max(1);

    // 1. Gene 1: Excitation / Residual envelope (16 time slices) & high-freq residual ratio
    let mut excitation_env = [0.0f32; CHIMERA_FRAMES];
    let slice_len = (n / CHIMERA_FRAMES).max(1);
    let mut max_res = 1e-6f32;
    let mut hf_energy = 0.0f32;
    let mut tot_energy = 1e-6f32;
    let mut peak_idx = 0usize;
    let mut peak_val = 0.0f32;

    for (i, &x) in mono.iter().enumerate() {
        let a = x.abs();
        if a > peak_val {
            peak_val = a;
            peak_idx = i;
        }
    }
    let attack_ms = ((peak_idx as f32 / sr) * 1000.0).clamp(2.0, 260.0);

    for (f, ex_slot) in excitation_env.iter_mut().enumerate() {
        let s0 = (f * slice_len).min(n - 1);
        let s1 = ((f + 1) * slice_len).min(n);
        let mut res_acc = 0.0f32;
        let mut prev = mono[s0];
        for &x in &mono[s0..s1] {
            let diff = x - prev; // 1st-difference high-pass emphasizes transient/breath residual
            prev = x;
            res_acc += diff * diff;
            hf_energy += diff * diff;
            tot_energy += x * x;
        }
        let rms = (res_acc / (s1 - s0).max(1) as f32).sqrt();
        *ex_slot = rms;
        max_res = max_res.max(rms);
    }
    for e in &mut excitation_env {
        *e = (*e / max_res).clamp(0.0, 1.0);
    }
    let excitation_brightness = ((hf_energy / tot_energy).sqrt() * 1.4).clamp(0.08, 0.96);

    // 2. Gene 2: Frame-by-frame autocorrelation pitch contour
    let mut frame_f0s = [0.0f32; CHIMERA_FRAMES];
    let mut valid_f0s = Vec::with_capacity(CHIMERA_FRAMES);
    let win_ac = 1024usize.min(n);
    let min_lag = (sr / 1100.0).round() as usize;
    let max_lag = ((sr / 55.0).round() as usize).min(win_ac / 2);

    for (f, f0_slot) in frame_f0s.iter_mut().enumerate() {
        let center = (f * n) / CHIMERA_FRAMES;
        let start = center
            .saturating_sub(win_ac / 2)
            .min(n.saturating_sub(win_ac));
        let seg = &mono[start..(start + win_ac).min(n)];
        if seg.len() > max_lag + 8 {
            let mut best_lag = 0usize;
            let mut best_corr = 0.0f32;
            let mut energy = 1e-6f32;
            for &x in seg {
                energy += x * x;
            }
            for lag in min_lag.max(8)..max_lag {
                let mut acc = 0.0f32;
                let len = seg.len() - lag;
                for i in 0..len {
                    acc += seg[i] * seg[i + lag];
                }
                let norm = acc / energy;
                if norm > best_corr {
                    best_corr = norm;
                    best_lag = lag;
                }
            }
            if best_lag > 0 && best_corr > 0.22 {
                let hz = sr / best_lag as f32;
                *f0_slot = hz;
                valid_f0s.push(hz);
            }
        }
    }
    valid_f0s.sort_by(|a, b| a.total_cmp(b));
    let detected_f0_hz = if !valid_f0s.is_empty() {
        valid_f0s[valid_f0s.len() / 2]
    } else {
        220.0
    };
    let mut pitch_contour_semis = [0.0f32; CHIMERA_FRAMES];
    let mut dev_acc = 0.0f32;
    let mut valid_count = 0.0f32;
    for f in 0..CHIMERA_FRAMES {
        if frame_f0s[f] > 30.0 {
            let semi = (12.0 * (frame_f0s[f] / detected_f0_hz).log2()).clamp(-2.0, 2.0);
            pitch_contour_semis[f] = semi;
            dev_acc += semi;
            valid_count += 1.0;
        }
    }
    // Mk1.1 Intonation Fix: zero-center pitch contour so bred Chimera never inherits a static off-key offset!
    if valid_count > 0.0 {
        let mean_semi = dev_acc / valid_count;
        for s in &mut pitch_contour_semis {
            *s = (*s - mean_semi).clamp(-0.45, 0.45);
        }
    }
    let mean_dev_semis =
        pitch_contour_semis.iter().map(|s| s.abs()).sum::<f32>() / CHIMERA_FRAMES as f32;
    let vibrato_depth_cents = (mean_dev_semis * 24.0).clamp(4.0, 18.0);
    let vibrato_hz = 4.8;

    // 3. Gene 3 & Gene 4: 4096-pt realfft averaged magnitude spectrum -> Cepstral Body + Harmonics
    let fft_len = 4096usize;
    let mut planner = RealFftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(fft_len);
    let mut inp = fft.make_input_vec();
    let mut out = fft.make_output_vec();
    let mut scratch = fft.make_scratch_vec();

    let bins = out.len();
    let mut avg_mag = vec![0.0f32; bins];
    let hops = 6usize;
    let mut frames_counted = 0usize;
    for h in 0..hops {
        let start = ((h * n) / (hops + 1)).min(n.saturating_sub(1));
        inp.fill(0.0);
        for (i, slot) in inp.iter_mut().enumerate().take(fft_len) {
            let s = mono.get(start + i).copied().unwrap_or(0.0);
            let w = 0.5 - 0.5 * (TAU * i as f32 / fft_len as f32).cos();
            *slot = s * w;
        }
        if fft
            .process_with_scratch(&mut inp, &mut out, &mut scratch)
            .is_ok()
        {
            for k in 0..bins {
                avg_mag[k] += out[k].norm() / (fft_len as f32 * 0.5);
            }
            frames_counted += 1;
        }
    }
    if frames_counted > 0 {
        for m in &mut avg_mag {
            *m /= frames_counted as f32;
        }
    }

    // 32 log-spaced spectral envelope bands (80 Hz..12 kHz) with 3-tap cepstral smoothing
    let bin_hz = sr / fft_len as f32;
    let mut raw_env = [0.0f32; CHIMERA_ENV_BANDS];
    let mut max_env = 1e-6f32;
    for (b, raw_slot) in raw_env.iter_mut().enumerate() {
        let t0 = b as f32 / CHIMERA_ENV_BANDS as f32;
        let t1 = (b + 1) as f32 / CHIMERA_ENV_BANDS as f32;
        let f0 = 80.0 * (12_000.0f32 / 80.0).powf(t0);
        let f1 = 80.0 * (12_000.0f32 / 80.0).powf(t1);
        let k0 = ((f0 / bin_hz).floor() as usize).clamp(1, bins - 2);
        let k1 = ((f1 / bin_hz).ceil() as usize).clamp(k0 + 1, bins - 1);
        let mut acc = 0.0f32;
        for &m in &avg_mag[k0..k1] {
            acc += m * m;
        }
        let rms = (acc / (k1 - k0).max(1) as f32).sqrt();
        *raw_slot = (1.0 + rms * 45.0).ln();
        max_env = max_env.max(*raw_slot);
    }
    let mut spectral_envelope = [0.2f32; CHIMERA_ENV_BANDS];
    for b in 0..CHIMERA_ENV_BANDS {
        let prev = raw_env[b.saturating_sub(1)];
        let curr = raw_env[b];
        let next = raw_env[(b + 1).min(CHIMERA_ENV_BANDS - 1)];
        spectral_envelope[b] =
            ((0.25 * prev + 0.5 * curr + 0.25 * next) / max_env).clamp(0.05, 1.0);
    }

    // Gene 4: Extract top 24 spectral peaks relative to detected_f0_hz
    let mut peaks: Vec<(f32, f32)> = Vec::new();
    let max_k = (bins - 2).min((14_000.0 / bin_hz) as usize);
    for k in 2..max_k {
        let m = avg_mag[k];
        if m > 1e-5 && m >= avg_mag[k - 1] && m >= avg_mag[k + 1] {
            let hz = k as f32 * bin_hz;
            let ratio = (hz / detected_f0_hz).clamp(0.5, 26.0);
            peaks.push((ratio, m));
        }
    }
    peaks.sort_by(|a, b| b.1.total_cmp(&a.1));

    let mut harmonic_ratios = [1.0f32; CHIMERA_HARMONICS];
    let mut harmonic_amps = [0.0f32; CHIMERA_HARMONICS];
    let peak_max = peaks.first().map(|p| p.1).unwrap_or(1.0).max(1e-6);
    let mut inharm_acc = 0.0f32;

    for i in 0..CHIMERA_HARMONICS {
        if let Some(&(r, m)) = peaks.get(i) {
            harmonic_ratios[i] = r;
            harmonic_amps[i] = (m / peak_max).clamp(0.02, 1.0);
            inharm_acc += (r - r.round()).abs();
        } else {
            harmonic_ratios[i] = (i + 1) as f32;
            harmonic_amps[i] = 0.18 / ((i + 1) as f32).powf(1.3);
        }
    }
    // Sort harmonics ascending by ratio, pin fundamental ratio[0] = 1.0 (Mk1.1 Intonation Lock!),
    // and ensure fundamental carries strong anchor amplitude so bred Chimeras always track MIDI pitch!
    let mut pairs: [(f32, f32); CHIMERA_HARMONICS] = [(1.0, 0.0); CHIMERA_HARMONICS];
    for i in 0..CHIMERA_HARMONICS {
        pairs[i] = (harmonic_ratios[i], harmonic_amps[i]);
    }
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let fund_anchor = pairs
        .iter()
        .filter(|(r, _)| *r >= 0.72 && *r <= 1.38)
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(r, _)| *r)
        .unwrap_or(1.0);
    for (i, (r, a)) in pairs.iter().enumerate() {
        if i == 0 {
            harmonic_ratios[0] = 1.0;
            harmonic_amps[0] = a.max(0.88);
        } else {
            let norm_r = (r / fund_anchor).clamp(1.0, 24.0);
            let nearest = norm_r.round().max(2.0);
            let snapped = if (norm_r - nearest).abs() < 0.14 {
                norm_r * 0.25 + nearest * 0.75
            } else {
                norm_r
            };
            harmonic_ratios[i] = snapped;
            harmonic_amps[i] = *a;
        }
    }
    let phase_roughness = (inharm_acc / (CHIMERA_HARMONICS as f32 * 0.35)).clamp(0.04, 0.55);

    AcousticDna {
        label,
        excitation_env,
        excitation_brightness,
        attack_ms,
        pitch_contour_semis,
        vibrato_hz,
        vibrato_depth_cents,
        detected_f0_hz,
        spectral_envelope,
        harmonic_ratios,
        harmonic_amps,
        phase_roughness,
    }
}

/// Cross-breed 4 donor `AcousticDna` tracks into a unified `ChimeraGenome` with optional seeded mutation.
pub fn breed_chimera_genome(
    name: impl Into<String>,
    transient_donor: &AcousticDna,
    pitch_donor: &AcousticDna,
    body_donor: &AcousticDna,
    overtones_donor: &AcousticDna,
    mutation_rate: f32,
    seed: u64,
) -> ChimeraGenome {
    let mut rng = SeededRng::new(seed ^ 0x4348_494D_4552_4139);
    let mut_r = mutation_rate.clamp(0.0, 1.0);

    let mut excitation_env = transient_donor.excitation_env;
    let mut pitch_contour_semis = pitch_donor.pitch_contour_semis;
    let mut spectral_envelope = body_donor.spectral_envelope;
    let mut harmonic_ratios = overtones_donor.harmonic_ratios;
    let mut harmonic_amps = overtones_donor.harmonic_amps;

    if mut_r > 1e-4 {
        for x in &mut excitation_env {
            *x = (*x + (rng.next_f32() - 0.5) * 0.35 * mut_r).clamp(0.0, 1.0);
        }
        for x in &mut pitch_contour_semis {
            *x = (*x + (rng.next_f32() - 0.5) * 0.25 * mut_r).clamp(-0.45, 0.45);
        }
        for x in &mut spectral_envelope {
            *x = (*x + (rng.next_f32() - 0.5) * 0.3 * mut_r).clamp(0.05, 1.0);
        }
        for i in 1..CHIMERA_HARMONICS {
            harmonic_ratios[i] = (harmonic_ratios[i]
                * (1.0 + (rng.next_f32() - 0.5) * 0.04 * mut_r))
                .clamp(1.0, 24.0);
            harmonic_amps[i] =
                (harmonic_amps[i] * (1.0 + (rng.next_f32() - 0.5) * 0.40 * mut_r)).clamp(0.01, 1.0);
        }
    }
    // Always lock Gene 4 fundamental to 1.0 so bred instruments stay dead-in-tune!
    harmonic_ratios[0] = 1.0;
    harmonic_amps[0] = harmonic_amps[0].max(0.88);

    let mut g = ChimeraGenome {
        name: name.into(),
        donor_labels: [
            transient_donor.label.clone(),
            pitch_donor.label.clone(),
            body_donor.label.clone(),
            overtones_donor.label.clone(),
        ],
        excitation_env,
        excitation_brightness: transient_donor.excitation_brightness,
        attack_ms: transient_donor.attack_ms,
        pitch_contour_semis,
        vibrato_hz: pitch_donor.vibrato_hz,
        vibrato_depth_cents: pitch_donor.vibrato_depth_cents,
        spectral_envelope,
        harmonic_ratios,
        harmonic_amps,
        phase_roughness: overtones_donor.phase_roughness,
        mutation_rate: mut_r,
    };
    g.sanitize();
    g
}

#[derive(Debug, Clone)]
struct ChimeraVoice {
    active_key: Option<u8>,
    midi_pitch: f64,
    velocity: f32,
    age: u64,
    env: Dahdsr,
    time_s: f32,
    phases: [f32; CHIMERA_HARMONICS],
    phases_det: [f32; CHIMERA_HARMONICS],
    vib_phase: f32,
    noise_lp: f32,
    noise_hp: f32,
    rng: SeededRng,
}

impl ChimeraVoice {
    fn new(seed: u64) -> Self {
        Self {
            active_key: None,
            midi_pitch: 60.0,
            velocity: 0.0,
            age: 0,
            env: Dahdsr::new(),
            time_s: 0.0,
            phases: [0.0; CHIMERA_HARMONICS],
            phases_det: [0.0; CHIMERA_HARMONICS],
            vib_phase: 0.0,
            noise_lp: 0.0,
            noise_hp: 0.0,
            rng: SeededRng::new(seed),
        }
    }

    fn reset(&mut self) {
        self.active_key = None;
        self.velocity = 0.0;
        self.env = Dahdsr::new();
        self.time_s = 0.0;
        self.phases.fill(0.0);
        self.phases_det.fill(0.0);
        self.vib_phase = 0.0;
        self.noise_lp = 0.0;
        self.noise_hp = 0.0;
    }
}

pub struct ChimeraSpliceSynth {
    genome: ChimeraGenome,
    voices: Vec<ChimeraVoice>,
    age_counter: u64,

    // Controls
    excitation_mix: f32,
    pitch_contour_amt: f32,
    body_shift_oct: f32,
    body_depth: f32,
    harmonic_roughness: f32,
    stereo_spread: f32,
    tone_lp_hz: f32,
    attack_s: f64,
    decay_s: f64,
    sustain: f64,
    release_s: f64,
    output_gain: f32,

    // Velvet LP & DC blocker
    lp_l: f32,
    lp_r: f32,
    dc_l: DcBlocker,
    dc_r: DcBlocker,

    // Live probes
    last_gene_energies: [f32; 4],
}

impl ChimeraSpliceSynth {
    pub fn new(genome: ChimeraGenome, seed: u64) -> Self {
        let attack_s = (f64::from(genome.attack_ms) * 0.001).clamp(0.003, 0.35);
        let roughness = genome.phase_roughness;
        let voices = (0..MAX_VOICES)
            .map(|i| ChimeraVoice::new(seed ^ (i as u64).wrapping_mul(0xD1B5_4A32_D192_ED03)))
            .collect();
        Self {
            genome,
            voices,
            age_counter: 0,
            excitation_mix: 0.35,
            pitch_contour_amt: 0.65,
            body_shift_oct: 0.0,
            body_depth: 0.85,
            harmonic_roughness: roughness,
            stereo_spread: 0.55,
            tone_lp_hz: 7600.0,
            attack_s,
            decay_s: 0.55,
            sustain: 0.62,
            release_s: 0.48,
            output_gain: 0.88,
            lp_l: 0.0,
            lp_r: 0.0,
            dc_l: DcBlocker::default(),
            dc_r: DcBlocker::default(),
            last_gene_energies: [0.0; 4],
        }
    }

    pub fn from_preset_spec(spec: Option<&str>, seed: u64) -> anyhow::Result<Self> {
        let genome = match spec.map(str::trim).filter(|s| !s.is_empty()) {
            None => ChimeraGenome::default(),
            Some(s) => {
                if let Some(b64) = s.strip_prefix("chimera:") {
                    ChimeraGenome::from_base64(b64)?
                } else if let Some(p) = get_chimera_preset(s) {
                    p
                } else {
                    ChimeraGenome::from_base64(s).map_err(|_| {
                        anyhow::anyhow!(
                            "unknown Chimera-Splice preset '{s}' (built-in: {:?}, or 'chimera:<b64>')",
                            CHIMERA_PRESETS
                        )
                    })?
                }
            }
        };
        Ok(Self::new(genome, seed))
    }

    pub fn genome(&self) -> &ChimeraGenome {
        &self.genome
    }

    fn trigger_voice(&mut self, key_id: u8, midi_pitch: f64, velocity: f32, seed: u64) {
        self.age_counter += 1;
        let slot = self
            .voices
            .iter()
            .position(|v| !v.env.is_active())
            .or_else(|| {
                self.voices
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, v)| v.age)
                    .map(|(i, _)| i)
            })
            .unwrap_or(0);
        let v = &mut self.voices[slot];
        v.active_key = Some(key_id);
        v.midi_pitch = midi_pitch;
        v.velocity = velocity.clamp(0.05, 1.0);
        v.age = self.age_counter;
        v.time_s = 0.0;
        v.vib_phase = 0.0;
        v.rng = SeededRng::new(seed ^ (slot as u64).wrapping_mul(0x9E37_79B9));
        for ph in &mut v.phases {
            *ph = v.rng.next_f32() * self.harmonic_roughness * 0.35;
        }
        for ph in &mut v.phases_det {
            *ph = v.rng.next_f32();
        }
        let ep = DahdsrParams {
            attack_s: self.attack_s,
            decay_s: self.decay_s,
            sustain: self.sustain,
            release_s: self.release_s,
            ..Default::default()
        };
        v.env.trigger(v.velocity, 0.72, &ep);
    }

    #[inline]
    fn sample_frame_curve(arr: &[f32; CHIMERA_FRAMES], time_s: f32, span_s: f32) -> f32 {
        let norm = (time_s / span_s.max(0.1)).clamp(0.0, 1.0);
        let fidx = norm * (CHIMERA_FRAMES - 1) as f32;
        let i0 = (fidx.floor() as usize).min(CHIMERA_FRAMES - 2);
        let frac = fidx - i0 as f32;
        arr[i0] + (arr[i0 + 1] - arr[i0]) * frac
    }
}

impl UniversalSynth for ChimeraSpliceSynth {
    fn manifest(&self) -> InstrumentManifest {
        InstrumentManifest {
            id: "chimera_splice".into(),
            display_name: format!("Chimera-Splice ({})", self.genome.name),
            category: "post_human".into(),
            max_polyphony: MAX_VOICES as u8,
            controls: vec![
                c(
                    "excitation_mix",
                    "Gene 1: Excitation Mix",
                    "DNA Genes",
                    0.35,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "pitch_contour_amt",
                    "Gene 2: Pitch Contour",
                    "DNA Genes",
                    0.65,
                    0.0,
                    1.5,
                    "",
                ),
                c(
                    "body_shift_oct",
                    "Gene 3: Body Formant Shift",
                    "DNA Genes",
                    0.0,
                    -2.0,
                    2.0,
                    "oct",
                ),
                c(
                    "body_depth",
                    "Gene 3: Body Depth",
                    "DNA Genes",
                    0.85,
                    0.0,
                    1.5,
                    "",
                ),
                c(
                    "harmonic_roughness",
                    "Gene 4: Overtone Roughness",
                    "DNA Genes",
                    f64::from(self.genome.phase_roughness),
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "stereo_spread",
                    "Stereo Partial Spread",
                    "Tone",
                    0.55,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "tone_lp_hz",
                    "Velvet LP Polish",
                    "Tone",
                    7600.0,
                    400.0,
                    18000.0,
                    "Hz",
                ),
                c(
                    "attack_s",
                    "Attack",
                    "Envelope",
                    self.attack_s,
                    0.002,
                    2.0,
                    "s",
                ),
                c("decay_s", "Decay", "Envelope", 0.55, 0.02, 3.0, "s"),
                c("sustain", "Sustain", "Envelope", 0.62, 0.0, 1.0, ""),
                c("release_s", "Release", "Envelope", 0.48, 0.02, 4.0, "s"),
                c("output_gain", "Output Gain", "Output", 0.88, 0.0, 2.0, ""),
            ],
            macros: vec![MacroSpec {
                id: "hybrid_anatomy".into(),
                label: "Hybrid Anatomy".into(),
                description:
                    "Balances transient excitation, body formant shift, and overtone roughness."
                        .into(),
                targets: vec![
                    "excitation_mix".into(),
                    "body_shift_oct".into(),
                    "harmonic_roughness".into(),
                ],
            }],
            probes: vec![
                ProbeSpec {
                    id: "gene_energies".into(),
                    label: "4-Gene Activity [Excite, Pitch, Body, Overtones]".into(),
                    unit: "norm".into(),
                    channels: 4,
                },
                ProbeSpec {
                    id: "voice_env".into(),
                    label: "Peak Voice Envelope".into(),
                    unit: "norm".into(),
                    channels: 1,
                },
            ],
        }
    }

    fn note_on(&mut self, note: u8, velocity: f32, seed: u64) {
        self.trigger_voice(note, f64::from(note), velocity, seed);
    }

    fn note_on_microtonal(&mut self, key_id: u8, midi_pitch: f64, velocity: f32, seed: u64) {
        self.trigger_voice(key_id, midi_pitch, velocity, seed);
    }

    fn note_off(&mut self, note: u8) {
        for v in &mut self.voices {
            if v.active_key == Some(note) {
                v.env.release();
                v.active_key = None;
            }
        }
    }

    fn set_param(&mut self, param_id: &str, value: &ControlValue) -> bool {
        if let ControlValue::Enum { variant } = value {
            if param_id == "preset" {
                if let Some(p) = get_chimera_preset(variant) {
                    self.genome = p;
                    return true;
                }
            }
        }
        let Some(v) = value.as_f64() else {
            return false;
        };
        match param_id {
            "excitation_mix" => self.excitation_mix = (v as f32).clamp(0.0, 1.0),
            "pitch_contour_amt" => self.pitch_contour_amt = (v as f32).clamp(0.0, 1.5),
            "body_shift_oct" => self.body_shift_oct = (v as f32).clamp(-2.0, 2.0),
            "body_depth" => self.body_depth = (v as f32).clamp(0.0, 1.5),
            "harmonic_roughness" => self.harmonic_roughness = (v as f32).clamp(0.0, 1.0),
            "stereo_spread" => self.stereo_spread = (v as f32).clamp(0.0, 1.0),
            "tone_lp_hz" => self.tone_lp_hz = (v as f32).clamp(400.0, 18_000.0),
            "attack_s" => self.attack_s = v.clamp(0.002, 2.0),
            "decay_s" => self.decay_s = v.clamp(0.02, 3.0),
            "sustain" => self.sustain = v.clamp(0.0, 1.0),
            "release_s" => self.release_s = v.clamp(0.02, 4.0),
            "output_gain" => self.output_gain = (v as f32).clamp(0.0, 2.0),
            _ => return false,
        }
        true
    }

    fn process_block(&mut self, sample_rate: u32, out_l: &mut [f32], out_r: &mut [f32]) {
        let sr = f64::from(sample_rate.max(8_000));
        let sr32 = sr as f32;
        let inv_sr = 1.0 / sr32;
        let ep = DahdsrParams {
            attack_s: self.attack_s,
            decay_s: self.decay_s,
            sustain: self.sustain,
            release_s: self.release_s,
            ..Default::default()
        };
        let lp_a = (1.0 - (-TAU * self.tone_lp_hz.clamp(400.0, sr32 * 0.44) * inv_sr).exp())
            .clamp(0.005, 0.99);
        let noise_lp_a = (0.04 + self.genome.excitation_brightness * 0.48).clamp(0.02, 0.72);
        let nyq = sr32 * 0.45;

        let frames = out_l.len().min(out_r.len());
        let mut g_ex = 0.0f32;
        let mut g_pi = 0.0f32;
        let mut g_bo = 0.0f32;
        let mut g_ov = 0.0f32;

        for i in 0..frames {
            let mut sum_l = 0.0f32;
            let mut sum_r = 0.0f32;

            for v in &mut self.voices {
                if !v.env.is_active() {
                    continue;
                }
                let env_amp = v.env.tick(&ep, sr) as f32;
                v.time_s += inv_sr;

                // Gene 2: Pitch contour + micro-vibrato
                let contour_semi =
                    Self::sample_frame_curve(&self.genome.pitch_contour_semis, v.time_s, 1.0)
                        * self.pitch_contour_amt;
                v.vib_phase = (v.vib_phase + self.genome.vibrato_hz * inv_sr).fract();
                let vib_semi = (v.vib_phase * TAU).sin()
                    * (self.genome.vibrato_depth_cents * 0.01)
                    * (v.time_s * 2.5).min(1.0)
                    * self.pitch_contour_amt;
                let pitch_semi = contour_semi + vib_semi;
                let base_hz = midi_note_to_hz(v.midi_pitch + f64::from(pitch_semi)) as f32;
                g_pi = g_pi.max(pitch_semi.abs());

                // Gene 1: Filtered excitation / residual burst shaped by Gene 3 body
                let ex_env = Self::sample_frame_curve(&self.genome.excitation_env, v.time_s, 0.65);
                let white = v.rng.next_f32() * 2.0 - 1.0;
                v.noise_lp += noise_lp_a * (white - v.noise_lp);
                v.noise_hp = v.noise_hp * 0.88 + v.noise_lp * 0.12;
                let residual =
                    (v.noise_lp - v.noise_hp * 0.65) * ex_env * self.excitation_mix * 0.55;
                g_ex = g_ex.max(residual.abs());

                // Gene 3 + Gene 4: 24 harmonic/inharmonic partials sculpted by 32-band cepstral body
                let mut vl = residual;
                let mut vr = residual;
                let mut body_acc = 0.0f32;
                let mut ov_acc = 0.0f32;

                for h in 0..CHIMERA_HARMONICS {
                    let amp0 = self.genome.harmonic_amps[h];
                    if amp0 < 1e-4 {
                        continue;
                    }
                    // Mk1.1 Lush Studio Unison + Acoustic High-Partial Damping:
                    // Fundamental (h=0) stays razor-locked in tune; upper harmonics bloom with gentle
                    // ±5.5¢ stereo chorusing and warm exponential damping over sustain!
                    let raw_ratio = self.genome.harmonic_ratios[h];
                    let stretched = if h == 0 {
                        1.0
                    } else {
                        raw_ratio
                            * (1.0
                                + self.harmonic_roughness
                                    * 0.014
                                    * (h as f32)
                                    * ((h as f32) * 1.7).sin())
                    };
                    let hz = base_hz * stretched;
                    if hz >= nyq {
                        continue;
                    }
                    let detune =
                        1.0 + 0.0032 * self.stereo_spread * if h % 2 == 0 { 1.0 } else { -1.0 };
                    v.phases[h] = (v.phases[h] + hz * inv_sr).fract();
                    v.phases_det[h] = (v.phases_det[h] + hz * detune * inv_sr).fract();
                    let body_gain = self.genome.sample_body_gain(hz, self.body_shift_oct);
                    let shaped_body = 1.0 - self.body_depth + self.body_depth * body_gain;
                    let partial_decay = (-v.time_s * 0.22 * (h as f32)).exp();
                    let scale = amp0 * shaped_body * partial_decay * 0.22;
                    let s_main = (v.phases[h] * TAU).sin() * scale;
                    let s_uni = (v.phases_det[h] * TAU).sin() * scale * (0.45 * self.stereo_spread);

                    let pan = (((h as f32) * 1.618_034).sin()) * self.stereo_spread * 0.85;
                    let ang = (pan * 0.5 + 0.5) * (PI * 0.5);
                    vl += s_main * ang.cos() + s_uni * ang.sin();
                    vr += s_main * ang.sin() + s_uni * ang.cos();
                    body_acc += body_gain;
                    ov_acc += s_main.abs();
                }

                g_bo = g_bo.max(body_acc / CHIMERA_HARMONICS as f32);
                g_ov = g_ov.max(ov_acc);

                sum_l += vl * env_amp * v.velocity;
                sum_r += vr * env_amp * v.velocity;
            }

            let sat_l = (sum_l * self.output_gain).tanh();
            let sat_r = (sum_r * self.output_gain).tanh();
            self.lp_l += lp_a * (sat_l - self.lp_l);
            self.lp_r += lp_a * (sat_r - self.lp_r);
            out_l[i] += self.dc_l.process(f64::from(self.lp_l), sr) as f32;
            out_r[i] += self.dc_r.process(f64::from(self.lp_r), sr) as f32;
        }

        self.last_gene_energies = [
            g_ex.clamp(0.0, 1.0),
            (g_pi / 2.0).clamp(0.0, 1.0),
            g_bo.clamp(0.0, 1.0),
            g_ov.clamp(0.0, 1.0),
        ];
    }

    fn read_probe(&self, probe_id: &str) -> Option<Vec<f32>> {
        match probe_id {
            "gene_energies" => Some(self.last_gene_energies.to_vec()),
            "voice_env" => {
                let pk = self
                    .voices
                    .iter()
                    .map(|v| v.env.level() as f32)
                    .fold(0.0f32, f32::max);
                Some(vec![pk])
            }
            _ => None,
        }
    }

    fn reset(&mut self) {
        self.age_counter = 0;
        self.lp_l = 0.0;
        self.lp_r = 0.0;
        self.dc_l = DcBlocker::default();
        self.dc_r = DcBlocker::default();
        self.last_gene_energies = [0.0; 4];
        for v in &mut self.voices {
            v.reset();
        }
    }
}

/// Render a 1.8-second melodic 3-note stereo 24-bit WAV audition of any `ChimeraGenome`.
pub fn render_chimera_audition_wav(
    genome: &ChimeraGenome,
    sample_rate: u32,
    seed: u64,
) -> anyhow::Result<Vec<u8>> {
    let sr = sample_rate.max(8_000);
    let total = (sr as f64 * 1.8) as usize;
    let mut synth = ChimeraSpliceSynth::new(genome.clone(), seed);
    let mut l = vec![0.0f32; total];
    let mut r = vec![0.0f32; total];
    let notes = [
        (0usize, (sr as f64 * 0.50) as usize, 60u8),
        (
            (sr as f64 * 0.55) as usize,
            (sr as f64 * 1.05) as usize,
            64u8,
        ),
        (
            (sr as f64 * 1.10) as usize,
            (sr as f64 * 1.65) as usize,
            67u8,
        ),
    ];
    let mut pos = 0usize;
    let block = 256usize;
    let mut on_flags = [false; 3];
    let mut off_flags = [false; 3];
    while pos < total {
        let end = (pos + block).min(total);
        for (idx, &(s, e, note)) in notes.iter().enumerate() {
            if !on_flags[idx] && pos >= s {
                synth.note_on(note, 0.86, seed ^ ((idx as u64 + 1) * 77));
                on_flags[idx] = true;
            }
            if !off_flags[idx] && pos >= e {
                synth.note_off(note);
                off_flags[idx] = true;
            }
        }
        synth.process_block(sr, &mut l[pos..end], &mut r[pos..end]);
        pos = end;
    }
    audio_core::encode_wav_24bit(&l, &r, sr)
}

fn c(
    id: &str,
    label: &str,
    group: &str,
    default: f64,
    min: f64,
    max: f64,
    unit: &str,
) -> ControlSpec {
    ControlSpec {
        id: id.into(),
        label: label.into(),
        group: group.into(),
        default: ControlValue::Float { value: default },
        min: Some(min),
        max: Some(max),
        unit: if unit.is_empty() {
            None
        } else {
            Some(unit.into())
        },
        variants: Vec::new(),
    }
}
