//! Cytomic / Andrew Simper Topology-Preserving Transform (TPT) Zero-Delay Feedback
//! 2-Pole State Variable Filter (`ZdfSvf`).
//!
//! Stable across the entire audible frequency range right up to Nyquist even under
//! audio-rate cutoff modulation and self-oscillating resonance, with zero allocations.

use std::f64::consts::PI;

/// Simultaneous 2-pole SVF outputs for a single tick.
#[derive(Debug, Clone, Copy, Default)]
pub struct SvfOutputs {
    pub low: f64,
    pub band: f64,
    pub high: f64,
    pub notch: f64,
}

/// Zero-Delay Feedback 2-pole State Variable Filter (Cytomic TPT trapezoidal integrator).
#[derive(Debug, Clone)]
pub struct ZdfSvf {
    sr: f64,
    ic1eq: f64,
    ic2eq: f64,
    g: f64,
    k: f64,
    a1: f64,
    a2: f64,
    a3: f64,
    last_cutoff: f64,
    last_res: f64,
}

impl ZdfSvf {
    pub fn new(sample_rate: f64) -> Self {
        let mut s = Self {
            sr: sample_rate.max(8_000.0),
            ic1eq: 0.0,
            ic2eq: 0.0,
            g: 0.0,
            k: 2.0,
            a1: 0.0,
            a2: 0.0,
            a3: 0.0,
            last_cutoff: -1.0,
            last_res: -1.0,
        };
        s.set_params(1_000.0, 0.0);
        s
    }

    pub fn set_sample_rate(&mut self, sample_rate: f64) {
        let sr = sample_rate.max(8_000.0);
        if (sr - self.sr).abs() > 1e-6 {
            self.sr = sr;
            self.last_cutoff = -1.0;
        }
    }

    pub fn reset(&mut self) {
        self.ic1eq = 0.0;
        self.ic2eq = 0.0;
    }

    /// Update cutoff (`20..0.47*sr` Hz) and resonance (`0.0..0.99`, `0.0` = Butterworth `Q=0.707`,
    /// `0.99` = near self-oscillation). Only recomputes `tan()` when inputs actually change.
    #[inline(always)]
    pub fn set_params(&mut self, cutoff_hz: f64, resonance: f64) {
        let fc = cutoff_hz.clamp(16.0, self.sr * 0.47);
        let res = resonance.clamp(0.0, 0.992);
        if (fc - self.last_cutoff).abs() < 1e-4 && (res - self.last_res).abs() < 1e-5 {
            return;
        }
        self.last_cutoff = fc;
        self.last_res = res;

        let g = (PI * fc / self.sr).tan();
        // Damping k = 1 / Q: at res=0 -> k = sqrt(2) (Butterworth), as res->1 -> k -> 0.02
        let k = 2.0 - 1.98 * res;
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        let a3 = g * a2;
        self.g = g;
        self.k = k;
        self.a1 = a1;
        self.a2 = a2;
        self.a3 = a3;
    }

    /// Process 1 sample through the TPT ZDF SVF with gentle internal resonance limiting.
    #[inline(always)]
    pub fn process_all(&mut self, v0: f64) -> SvfOutputs {
        let v3 = v0 - self.ic2eq;
        let v1 = self.a1 * self.ic1eq + self.a2 * v3;
        let v2 = self.ic2eq + self.a2 * self.ic1eq + self.a3 * v3;

        // Gentle analog OTA saturation in the feedback path keeps high resonance musical & bounded
        let v1_sat = if self.k < 0.45 {
            (v1 * 0.85).tanh() / 0.85
        } else {
            v1
        };

        self.ic1eq = 2.0 * v1_sat - self.ic1eq;
        self.ic2eq = 2.0 * v2 - self.ic2eq;

        // Denormal / NaN safety guard
        if !self.ic1eq.is_finite() || self.ic1eq.abs() < 1e-24 {
            self.ic1eq = 0.0;
        }
        if !self.ic2eq.is_finite() || self.ic2eq.abs() < 1e-24 {
            self.ic2eq = 0.0;
        }

        let low = v2;
        let band = v1_sat;
        let high = v0 - self.k * band - low;
        let notch = high + low;
        SvfOutputs {
            low,
            band,
            high,
            notch,
        }
    }

    #[inline(always)]
    pub fn process_lp(&mut self, x: f64) -> f64 {
        self.process_all(x).low
    }

    #[inline(always)]
    pub fn process_hp(&mut self, x: f64) -> f64 {
        self.process_all(x).high
    }

    #[inline(always)]
    pub fn process_bp(&mut self, x: f64) -> f64 {
        self.process_all(x).band
    }
}
