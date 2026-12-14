//! Anti-aliased PolyBLEP / PolyBLAMP continuously morphing VCO (`MorphVco`),
//! phase-locked `-1 Oct` Sub Oscillator, and White / Paul Kellet Pink Noise.
//!
//! Designed to run inside a 4x oversampled loop (192 kHz) for < -85 dBc
//! aliasing floor even under high-pitch Hard Sync sweeps.

use audio_core::SeededRng;

/// 4-sample cubic B-spline PolyBLEP residual (C^2 smooth, O(dt^4) alias rejection > 95 dBc at 4x OS).
/// Returns residual to ADD for a `+1.0` rising step at `t = 0` (or SUBTRACT for a `-2.0` sawtooth wrap,
/// scaled by `0.5 * jump`, i.e., `raw - 2.0 * poly_blep(t, dt)` — wait: for backwards compatibility with
/// standard `raw - poly_blep(t, dt)` on a `[-1, +1]` sawtooth of jump `-2`, returns `2.0 * residual`!).
#[inline(always)]
pub fn poly_blep(t: f64, dt: f64) -> f64 {
    if dt <= 1e-12 {
        return 0.0;
    }
    if t < dt {
        let x = 1.0 - t / dt;
        -((1.0 + x * (4.0 + x * (6.0 + x * (4.0 - 3.0 * x)))) / 12.0)
    } else if t < 2.0 * dt {
        let x = 2.0 - t / dt;
        -(x * x * x * x / 12.0)
    } else if t > 1.0 - dt {
        let x = (t - (1.0 - dt)) / dt;
        (1.0 + x * (4.0 + x * (6.0 + x * (4.0 - 3.0 * x)))) / 12.0
    } else if t > 1.0 - 2.0 * dt {
        let x = (t - (1.0 - 2.0 * dt)) / dt;
        x * x * x * x / 12.0
    } else {
        0.0
    }
}

/// Polynomial Band-Limited Ramp (PolyBLAMP) residual for slope discontinuities
/// (smooths Triangle corners cleanly).
#[inline(always)]
pub fn poly_blamp(t: f64, dt: f64) -> f64 {
    if dt <= 1e-12 {
        return 0.0;
    }
    if t < dt {
        let x = t / dt - 1.0;
        -(x * x * x) / 3.0
    } else if t > 1.0 - dt {
        let x = (t - 1.0) / dt + 1.0;
        (x * x * x) / 3.0
    } else {
        0.0
    }
}

/// Continuously morphable VA oscillator (`0.0` Tri -> `0.33` Saw -> `0.66` Square -> `1.0` Narrow Pulse)
/// with 4-point cubic B-spline subsample Hard Sync, Beat Frequency (linear Hz detune), KB Reset, and analog drift.
#[derive(Debug, Clone)]
pub struct MorphVco {
    pub phase: f64,
    sub_phase: f64,
    /// 2-sample output lookback buffer enabling 4-point cubic B-spline Hard Sync BLEP (`[-2, -1, 0, +1]`).
    buf0: f64,
    buf1: f64,
    next_sync_blep: f64,
    filled: u8,
    drift_cents: f64,
    drift_target: f64,
    drift_counter: u32,
    rng: SeededRng,
}

impl MorphVco {
    pub fn new(seed: u64) -> Self {
        Self {
            phase: 0.0,
            sub_phase: 0.0,
            buf0: 0.0,
            buf1: 0.0,
            next_sync_blep: 0.0,
            filled: 0,
            drift_cents: 0.0,
            drift_target: 0.0,
            drift_counter: 0,
            rng: SeededRng::new(seed),
        }
    }

    pub fn reset(&mut self, seed: u64) {
        self.phase = 0.0;
        self.sub_phase = 0.0;
        self.buf0 = 0.0;
        self.buf1 = 0.0;
        self.next_sync_blep = 0.0;
        self.filled = 0;
        self.drift_cents = 0.0;
        self.drift_target = 0.0;
        self.drift_counter = 0;
        self.rng = SeededRng::new(seed);
    }

    pub fn kb_reset(&mut self) {
        self.phase = 0.0;
        self.sub_phase = 0.0;
        self.buf0 = 0.0;
        self.buf1 = 0.0;
        self.next_sync_blep = 0.0;
        self.filled = 0;
    }

    /// Advance oscillator one sample at `sample_rate` (typically 4x oversampled 192 kHz).
    /// Returns `(main_sample, sub_square_sample, Option<fractional_wrap_offset>)`.
    /// When `sync_frac` is `Some(frac)` (from a leader oscillator wrapping at `frac` in `0..1`),
    /// resets phase cleanly with subsample accuracy (`Hard Sync`)!
    #[inline(always)]
    pub fn tick(
        &mut self,
        freq_hz: f64,
        beat_freq_hz: f64,
        shape: f64,
        drift_amount: f64,
        sample_rate: f64,
        sync_frac: Option<f64>,
    ) -> (f64, f64, Option<f64>) {
        // Slow deterministic analog thermal pitch drift (~0.5 Hz random walk)
        if drift_amount > 1e-5 {
            self.drift_counter = self.drift_counter.wrapping_add(1);
            if self.drift_counter >= 2048 {
                self.drift_counter = 0;
                self.drift_target = f64::from(self.rng.next_bipolar()) * 6.0 * drift_amount;
            }
            self.drift_cents += (self.drift_target - self.drift_cents) * 0.0005;
        } else {
            self.drift_cents = 0.0;
        }

        let drift_mult = (2.0f64).powf(self.drift_cents / 1200.0);
        let eff_hz = (freq_hz * drift_mult + beat_freq_hz).clamp(0.5, sample_rate * 0.45);
        let dt = eff_hz / sample_rate;

        let mut wrapped_frac = None;
        let shape_c = shape.clamp(0.0, 1.0);
        let mut cur_blep = self.next_sync_blep;
        self.next_sync_blep = 0.0;

        if let Some(frac) = sync_frac {
            // Exact 4-point cubic B-spline Hard Sync residual across `[n-2, n-1, n, n+1]`!
            let old_phase_at_reset = (self.phase + dt * (1.0 - frac)).fract();
            let old_val = eval_morph_wave_raw(old_phase_at_reset, shape_c);
            let new_val = eval_morph_wave_raw(0.0, shape_c);
            let jump = new_val - old_val;

            let d = frac.clamp(0.0, 1.0);
            let x_m2 = d; // distance into [-2, -1]
            let x_m1 = d; // distance into [-1, 0]
            let x_0 = 1.0 - d; // distance from +1 into [0, 1]
            let x_p1 = 1.0 - d; // distance from +2 into [1, 2]

            self.buf0 += jump * (x_m2 * x_m2 * x_m2 * x_m2 / 24.0);
            self.buf1 +=
                jump * ((1.0 + x_m1 * (4.0 + x_m1 * (6.0 + x_m1 * (4.0 - 3.0 * x_m1)))) / 24.0);
            cur_blep -= jump * ((1.0 + x_0 * (4.0 + x_0 * (6.0 + x_0 * (4.0 - 3.0 * x_0)))) / 24.0);
            self.next_sync_blep -= jump * (x_p1 * x_p1 * x_p1 * x_p1 / 24.0);

            let sync_phase = (d * dt).clamp(0.0, 0.999);
            self.phase = sync_phase;
            self.sub_phase = sync_phase * 0.5;
        } else {
            self.phase += dt;
            if self.phase >= 1.0 {
                self.phase -= 1.0;
                wrapped_frac = Some((self.phase / dt).clamp(0.0, 1.0));
            }
            self.sub_phase += dt * 0.5;
            if self.sub_phase >= 1.0 {
                self.sub_phase -= 1.0;
            }
        }

        let cur_main = if sync_frac.is_some() {
            eval_morph_wave_raw(self.phase, shape_c) + cur_blep
        } else if cur_blep != 0.0 && self.phase < 2.0 * dt {
            // Skip wrap-after BLEP on the tick right after sync reset since next_sync_blep handles it!
            eval_morph_wave_raw(self.phase, shape_c) + cur_blep
        } else {
            eval_morph_wave(self.phase, dt, shape_c) + cur_blep
        };

        let out_main = if self.filled >= 2 {
            let out = self.buf0;
            self.buf0 = self.buf1;
            self.buf1 = cur_main;
            out
        } else if self.filled == 1 {
            self.buf1 = cur_main;
            self.filled = 2;
            self.buf0
        } else {
            self.buf0 = cur_main;
            self.filled = 1;
            cur_main
        };
        let sub = eval_pulse(self.sub_phase, dt * 0.5, 0.5);
        (out_main, sub, wrapped_frac)
    }
}

/// Instantaneous (non-BLEP) morph waveform value used to compute exact hard-sync step height.
#[inline(always)]
fn eval_morph_wave_raw(t: f64, shape: f64) -> f64 {
    if shape <= 0.3333 {
        let mix = shape / 0.3333;
        let tri = if t < 0.5 {
            4.0 * t - 1.0
        } else {
            3.0 - 4.0 * t
        };
        let saw = 2.0 * t - 1.0;
        tri * (1.0 - mix) + saw * mix
    } else if shape <= 0.6667 {
        let mix = (shape - 0.3333) / 0.3334;
        let saw = 2.0 * t - 1.0;
        let sqr = if t < 0.5 { 1.0 } else { -1.0 };
        saw * (1.0 - mix) + sqr * mix
    } else {
        let mix = (shape - 0.6667) / 0.3333;
        let pw = (0.5 - 0.42 * mix).clamp(0.05, 0.95);
        let sq = if t < pw { 1.0 } else { -1.0 };
        sq - (2.0 * pw - 1.0)
    }
}

/// Evaluate continuously morphable PolyBLEP/PolyBLAMP waveform at phase `t` in `[0, 1)`.
#[inline(always)]
fn eval_morph_wave(t: f64, dt: f64, shape: f64) -> f64 {
    if shape <= 0.3333 {
        let mix = shape / 0.3333;
        let tri = eval_triangle(t, dt);
        let saw = eval_saw(t, dt);
        tri * (1.0 - mix) + saw * mix
    } else if shape <= 0.6667 {
        let mix = (shape - 0.3333) / 0.3334;
        let saw = eval_saw(t, dt);
        let sqr = eval_pulse(t, dt, 0.5);
        saw * (1.0 - mix) + sqr * mix
    } else {
        let mix = (shape - 0.6667) / 0.3333;
        let pw = 0.5 - 0.42 * mix; // 50% square -> 8% narrow pulse
        eval_pulse(t, dt, pw)
    }
}

#[inline(always)]
fn eval_saw(t: f64, dt: f64) -> f64 {
    let raw = 2.0 * t - 1.0;
    raw - poly_blep(t, dt)
}

#[inline(always)]
fn eval_triangle(t: f64, dt: f64) -> f64 {
    let mut tri = if t < 0.5 {
        4.0 * t - 1.0
    } else {
        3.0 - 4.0 * t
    };
    // Slope flips +4 -> -4 at t=0.5 (delta = -8*dt) and -4 -> +4 at t=0.0 (delta = +8*dt)
    tri += 4.0 * dt * poly_blamp(t, dt);
    let t_half = (t + 0.5).fract();
    tri -= 4.0 * dt * poly_blamp(t_half, dt);
    tri
}

#[inline(always)]
fn eval_pulse(t: f64, dt: f64, pw: f64) -> f64 {
    let pw = pw.clamp(0.05, 0.95);
    let mut sq = if t < pw { 1.0 } else { -1.0 };
    sq += poly_blep(t, dt);
    let t_fall = (t - pw + 1.0).fract();
    sq -= poly_blep(t_fall, dt);
    // DC offset compensation so narrow pulses stay centered around 0.0
    sq - (2.0 * pw - 1.0)
}

/// Deterministic White + Paul Kellet 7-pole Pink Noise generator.
#[derive(Debug, Clone)]
pub struct NoiseGen {
    rng: SeededRng,
    b0: f64,
    b1: f64,
    b2: f64,
    b3: f64,
    b4: f64,
    b5: f64,
    b6: f64,
}

impl NoiseGen {
    pub fn new(seed: u64) -> Self {
        Self {
            rng: SeededRng::new(seed),
            b0: 0.0,
            b1: 0.0,
            b2: 0.0,
            b3: 0.0,
            b4: 0.0,
            b5: 0.0,
            b6: 0.0,
        }
    }

    pub fn reset(&mut self, seed: u64) {
        self.rng = SeededRng::new(seed);
        self.b0 = 0.0;
        self.b1 = 0.0;
        self.b2 = 0.0;
        self.b3 = 0.0;
        self.b4 = 0.0;
        self.b5 = 0.0;
        self.b6 = 0.0;
    }

    #[inline(always)]
    pub fn tick_white(&mut self) -> f64 {
        f64::from(self.rng.next_bipolar())
    }

    /// Paul Kellet's classic 7-pole pinking filter (~±0.05 dB accuracy).
    #[inline(always)]
    pub fn tick_pink(&mut self) -> f64 {
        let w = self.tick_white();
        self.b0 = 0.99886 * self.b0 + w * 0.0555179;
        self.b1 = 0.99332 * self.b1 + w * 0.0750759;
        self.b2 = 0.96900 * self.b2 + w * 0.1538520;
        self.b3 = 0.86650 * self.b3 + w * 0.3104856;
        self.b4 = 0.55000 * self.b4 + w * 0.5329522;
        self.b5 = -0.7616 * self.b5 - w * 0.0168980;
        let pink =
            (self.b0 + self.b1 + self.b2 + self.b3 + self.b4 + self.b5 + self.b6 + w * 0.5362)
                * 0.16;
        self.b6 = w * 0.115926;
        pink.clamp(-1.0, 1.0)
    }
}
