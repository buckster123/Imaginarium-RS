//! Analog Component Tolerance, Ornstein-Uhlenbeck Pitch Drift & Equal-Power Unison Spread.
//!
//! Deterministic seeded per-voice imperfections giving pure-Rust synths genuine vintage
//! hardware life without breaking offline bit-identity (`analog_drift = 0.0` is an exact no-op).

use std::f64::consts::{FRAC_1_SQRT_2, FRAC_PI_2};

/// Fast deterministic SplitMix64 PRNG for zero-allocation audio-thread Ornstein-Uhlenbeck drift.
#[derive(Debug, Clone, Copy)]
struct FastPrng {
    state: u64,
}

impl FastPrng {
    fn new(seed: u64) -> Self {
        Self {
            state: seed ^ 0x9E37_79B9_7F4A_7C15,
        }
    }

    #[inline(always)]
    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in `[-1.0, 1.0]`.
    #[inline(always)]
    fn next_bipolar(&mut self) -> f64 {
        let u = (self.next_u64() >> 11) as f64 * (1.0 / ((1u64 << 53) as f64));
        u * 2.0 - 1.0
    }
}

/// Per-voice vintage analog tolerance & slow Ornstein-Uhlenbeck pitch drift.
///
/// - `pitch_ratio(amount)`: slow OU drift bounded within `±6 cents` at `amount = 1.0`
///   (and exact `1.0` when `amount == 0.0`).
/// - `cutoff_scale(amount)`: static voice resistor/cap tolerance `±1.5%`.
/// - `decay_scale(amount)`: static voice envelope capacitor tolerance `±1.5%`.
#[derive(Debug, Clone)]
pub struct AnalogDrift {
    seed: u64,
    rng: FastPrng,
    /// Current Ornstein-Uhlenbeck pitch drift state in `[-1.0, 1.0]`.
    ou_state: f64,
    /// Fixed per-voice cutoff tolerance offset in `[-1.0, 1.0]`.
    cutoff_tol: f64,
    /// Fixed per-voice envelope decay tolerance offset in `[-1.0, 1.0]`.
    decay_tol: f64,
    /// Decimation counter so OU noise updates smoothly every 64 samples (~750 Hz @ 48 kHz).
    tick_ctr: u32,
}

impl AnalogDrift {
    pub fn new(seed: u64) -> Self {
        let mut rng = FastPrng::new(seed);
        let cutoff_tol = rng.next_bipolar();
        let decay_tol = rng.next_bipolar();
        let ou_init = rng.next_bipolar() * 0.35;
        Self {
            seed,
            rng,
            ou_state: ou_init,
            cutoff_tol,
            decay_tol,
            tick_ctr: 0,
        }
    }

    pub fn reset(&mut self, seed: u64) {
        *self = Self::new(seed);
    }

    pub fn reseed(&mut self) {
        let s = self.seed;
        self.reset(s);
    }

    /// Advance the slow Ornstein-Uhlenbeck thermal pitch wander (`mean = 0`, `theta = 0.008`).
    /// Returns a frequency multiplier (`1.0` when `amount <= 0.0`; `±6.0 cents` max at `amount = 1.0`).
    #[inline(always)]
    pub fn tick_pitch_ratio(&mut self, amount: f64) -> f64 {
        let amt = amount.clamp(0.0, 1.0);
        if amt <= 1e-6 {
            return 1.0;
        }
        self.tick_ctr = self.tick_ctr.wrapping_add(1);
        if (self.tick_ctr & 63) == 0 {
            let theta = 0.012;
            let sigma = 0.045;
            let noise = self.rng.next_bipolar();
            self.ou_state = (self.ou_state * (1.0 - theta) + sigma * noise).clamp(-1.0, 1.0);
        }
        let cents = self.ou_state * 6.0 * amt;
        (2.0_f64).powf(cents / 1200.0)
    }

    /// Per-voice static filter cutoff tolerance (`1.0 ± 0.015 * amount`).
    #[inline(always)]
    pub fn cutoff_scale(&self, amount: f64) -> f64 {
        1.0 + self.cutoff_tol * 0.015 * amount.clamp(0.0, 1.0)
    }

    /// Per-voice static envelope decay tolerance (`1.0 ± 0.015 * amount`).
    #[inline(always)]
    pub fn decay_scale(&self, amount: f64) -> f64 {
        1.0 + self.decay_tol * 0.015 * amount.clamp(0.0, 1.0)
    }
}

/// Compute equal-power stereo pan `(gain_l, gain_r)` and symmetric pitch detune ratio
/// for unison voice `idx` out of `count` (`1..=8`) with total detune spread in cents.
#[inline]
pub fn unison_voice_spread(
    idx: usize,
    count: usize,
    detune_cents: f64,
    stereo_width: f64,
) -> (f64, f64, f64) {
    let n = count.clamp(1, 8);
    if n == 1 {
        return (1.0, FRAC_1_SQRT_2, FRAC_1_SQRT_2);
    }
    let pos = (idx as f64 / (n - 1) as f64) * 2.0 - 1.0; // -1.0 .. +1.0
    let cents = pos * detune_cents.clamp(0.0, 50.0);
    let pitch_ratio = (2.0_f64).powf(cents / 1200.0);

    // Alternate left/right panning across unison stack for balanced low-end imaging
    let pan = (pos * stereo_width.clamp(0.0, 1.0)).clamp(-1.0, 1.0);
    let angle = (pan * 0.5 + 0.5) * FRAC_PI_2;
    let norm = 1.0 / (n as f64).sqrt();
    (pitch_ratio, angle.cos() * norm, angle.sin() * norm)
}
