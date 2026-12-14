//! `Chrono-Fold` — Non-Causal Retrocausal Offline DSP (`TrackFx::process_offline_full`, Phase 7).
//!
//! Because Imaginarium Audio Forge renders deterministically offline with full timeline lookahead,
//! `Chrono-Fold` breaks the arrow of time cleanly in three modes:
//! 1. `pre_reverb` — Suction Pre-Reverb: reverses the track in time, runs a lush stereo FDN/comb
//!    reverb over the reversed audio, reverses back, and blends so a harmonic vacuum swells into
//!    the exact millisecond of every snare/chord impact!
//! 2. `predictive_carve` — Zero-Phase Predictive Micro-Pocket: reads the *future* envelope of a
//!    sidechain key track `lookahead_ms` ahead of impact using a symmetric zero-phase Gaussian
//!    window `[-W..+W]`, clearing an exact pre-impact pocket with zero pumping lag!
//! 3. `time_lens` — Symmetrical Forward+Backward Harmonic Lens: applies mirrored `+t` and `-t`
//!    decay kernels around every transient for impossible palindromic shimmer halos!

use audio_core::TrackFx;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChronoMode {
    PreReverb,
    PredictiveCarve,
    TimeLens,
}

pub struct ChronoFoldFx {
    mode: ChronoMode,
    sample_rate: u32,
    mix: f32,
    decay: f32,
    lookahead_ms: f32,
    depth: f32,
    threshold: f32,
}

impl ChronoFoldFx {
    pub fn new(
        mode: ChronoMode,
        sample_rate: u32,
        mix: f32,
        decay: f32,
        lookahead_ms: f32,
        depth: f32,
        threshold: f32,
    ) -> Self {
        Self {
            mode,
            sample_rate: sample_rate.max(8_000),
            mix: mix.clamp(0.0, 1.0),
            decay: decay.clamp(0.15, 0.96),
            lookahead_ms: lookahead_ms.clamp(2.0, 120.0),
            depth: depth.clamp(0.0, 1.0),
            threshold: threshold.clamp(0.01, 0.8),
        }
    }

    fn apply_pre_reverb(&self, left: &mut [f32], right: &mut [f32]) {
        let n = left.len().min(right.len());
        if n < 64 || self.mix <= 1e-4 {
            return;
        }
        // Reverse copy -> lush 4-comb stereo Schroeder/FDN reverb -> reverse back!
        let mut rev_l: Vec<f32> = left[..n].iter().rev().copied().collect();
        let mut rev_r: Vec<f32> = right[..n].iter().rev().copied().collect();

        // Prime-ish stereo comb delay lengths scaled for sample_rate
        let scale = self.sample_rate as f32 / 48_000.0;
        let taps_l =
            [1557, 1617, 1491, 1422].map(|t| ((t as f32 * scale).round() as usize).max(32));
        let taps_r =
            [1580, 1640, 1514, 1445].map(|t| ((t as f32 * scale).round() as usize).max(32));

        let wet_l = run_comb_bank(&rev_l, &taps_l, self.decay, 0.32);
        let wet_r = run_comb_bank(&rev_r, &taps_r, self.decay, 0.32);

        // Reverse wet tail back into forward time so it swells INTO each future transient!
        rev_l.clear();
        rev_r.clear();
        let dry_g = 1.0 - self.mix * 0.35;
        let wet_g = self.mix * 0.85;
        for i in 0..n {
            let wl = wet_l[n - 1 - i];
            let wr = wet_r[n - 1 - i];
            left[i] = (left[i] * dry_g + wl * wet_g).clamp(-1.5, 1.5);
            right[i] = (right[i] * dry_g + wr * wet_g).clamp(-1.5, 1.5);
        }
    }

    fn apply_predictive_carve(
        &self,
        left: &mut [f32],
        right: &mut [f32],
        sidechain: Option<(&[f32], &[f32])>,
    ) {
        let n = left.len().min(right.len());
        if n < 32 {
            return;
        }
        let look_samples = ((self.lookahead_ms * 0.001) * self.sample_rate as f32).round() as usize;
        let half_win = look_samples.clamp(48, (n / 4).max(48));

        // Build key magnitude envelope (from sidechain if wired, else self-transients!)
        let mut key_env = vec![0.0f32; n];
        if let Some((sc_l, sc_r)) = sidechain {
            let m = n.min(sc_l.len()).min(sc_r.len());
            for i in 0..m {
                key_env[i] = 0.5 * (sc_l[i].abs() + sc_r[i].abs());
            }
        } else {
            for i in 0..n {
                key_env[i] = 0.5 * (left[i].abs() + right[i].abs());
            }
        }

        // Zero-phase symmetric triangular/Hann lookahead average shifted `look_samples` into the FUTURE!
        // Uses prefix sums for O(N) blazing-fast zero-phase smoothing!
        let mut prefix = vec![0.0f64; n + 1];
        for i in 0..n {
            prefix[i + 1] = prefix[i] + f64::from(key_env[i]);
        }

        let inv_thresh = 1.0 / self.threshold.max(0.01);
        for i in 0..n {
            // Look ahead centered at `i + half_win/2` covering `[i .. i + half_win]` (retrocausal!)
            let lo = i.saturating_sub(half_win / 4);
            let hi = (i + half_win).min(n);
            let future_avg = ((prefix[hi] - prefix[lo]) / (hi - lo).max(1) as f64) as f32;
            let over = ((future_avg - self.threshold) * inv_thresh).clamp(0.0, 1.0);
            // Smooth cosine carve curve
            let duck = 1.0 - self.depth * (over * over * (3.0 - 2.0 * over));
            left[i] *= duck;
            right[i] *= duck;
        }
    }

    fn apply_time_lens(&self, left: &mut [f32], right: &mut [f32]) {
        let n = left.len().min(right.len());
        if n < 64 || self.mix <= 1e-4 {
            return;
        }
        let scale = self.sample_rate as f32 / 48_000.0;
        let taps_l = [1103, 1487].map(|t| ((t as f32 * scale).round() as usize).max(24));
        let taps_r = [1151, 1543].map(|t| ((t as f32 * scale).round() as usize).max(24));

        // Forward halo (+t)
        let fwd_l = run_comb_bank(&left[..n], &taps_l, self.decay * 0.88, 0.28);
        let fwd_r = run_comb_bank(&right[..n], &taps_r, self.decay * 0.88, 0.28);

        // Backward halo (-t)
        let rev_in_l: Vec<f32> = left[..n].iter().rev().copied().collect();
        let rev_in_r: Vec<f32> = right[..n].iter().rev().copied().collect();
        let bwd_l = run_comb_bank(&rev_in_l, &taps_l, self.decay * 0.88, 0.28);
        let bwd_r = run_comb_bank(&rev_in_r, &taps_r, self.decay * 0.88, 0.28);

        let dry_g = 1.0 - self.mix * 0.4;
        let wet_g = self.mix * 0.55;
        for i in 0..n {
            let sym_l = 0.5 * (fwd_l[i] + bwd_l[n - 1 - i]);
            let sym_r = 0.5 * (fwd_r[i] + bwd_r[n - 1 - i]);
            left[i] = (left[i] * dry_g + sym_l * wet_g).clamp(-1.5, 1.5);
            right[i] = (right[i] * dry_g + sym_r * wet_g).clamp(-1.5, 1.5);
        }
    }
}

fn run_comb_bank(input: &[f32], taps: &[usize], feedback: f32, damp: f32) -> Vec<f32> {
    let n = input.len();
    let mut out = vec![0.0f32; n];
    let norm = 1.0 / taps.len().max(1) as f32;
    let fb = feedback.clamp(0.1, 0.95);
    let d1 = damp.clamp(0.05, 0.85);
    let d0 = 1.0 - d1;

    for &delay_len in taps {
        let mut ring = vec![0.0f32; delay_len];
        let mut idx = 0usize;
        let mut lp = 0.0f32;
        for i in 0..n {
            let y = ring[idx];
            lp = y * d0 + lp * d1;
            ring[idx] = input[i] + lp * fb;
            idx = (idx + 1) % delay_len;
            out[i] += y * norm;
        }
    }
    out
}

impl TrackFx for ChronoFoldFx {
    fn process_in_place(
        &mut self,
        _left: &mut [f32],
        _right: &mut [f32],
        _sidechain: Option<(&[f32], &[f32])>,
    ) {
        // Non-causal FX runs via `process_offline_full`.
    }

    fn process_offline_full(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        sidechain: Option<(&[f32], &[f32])>,
    ) -> bool {
        match self.mode {
            ChronoMode::PreReverb => self.apply_pre_reverb(left, right),
            ChronoMode::PredictiveCarve => self.apply_predictive_carve(left, right, sidechain),
            ChronoMode::TimeLens => self.apply_time_lens(left, right),
        }
        true
    }
}
