//! First-order ADAA (Antiderivative Anti-Aliasing) asymmetric OTA/diode Multidrive
//! saturator + 12 Hz 1-pole DC blocker.

/// 1-pole high-pass DC blocker (~12 Hz at 48 kHz or oversampled rate).
#[derive(Debug, Clone)]
pub struct DcBlocker {
    r: f64,
    x1: f64,
    y1: f64,
}

impl DcBlocker {
    pub fn new(sample_rate: f64, cutoff_hz: f64) -> Self {
        let fc = cutoff_hz.clamp(2.0, 80.0);
        let r = (-2.0 * std::f64::consts::PI * fc / sample_rate.max(8_000.0)).exp();
        Self {
            r,
            x1: 0.0,
            y1: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.x1 = 0.0;
        self.y1 = 0.0;
    }

    #[inline(always)]
    pub fn tick(&mut self, x: f64) -> f64 {
        let y = x - self.x1 + self.r * self.y1;
        self.x1 = x;
        self.y1 = if y.is_finite() { y } else { 0.0 };
        self.y1
    }

    /// Sample-rate-adaptive 15 Hz DC-blocking step.
    #[inline(always)]
    pub fn process(&mut self, x: f64, sample_rate: f64) -> f64 {
        let r = (-2.0 * std::f64::consts::PI * 15.0 / sample_rate.max(8_000.0)).exp();
        let y = x - self.x1 + r * self.y1;
        self.x1 = x;
        self.y1 = if y.is_finite() { y } else { 0.0 };
        self.y1
    }
}

impl Default for DcBlocker {
    fn default() -> Self {
        Self::new(48_000.0, 15.0)
    }
}

/// Asymmetric ADAA Multidrive saturator:
/// `f(x) = tanh(x + bias) - tanh(bias)` with exact closed-form antiderivative
/// `F1(x) = ln(cosh(x + bias)) - x * tanh(bias)` (numerically stable `|u| + ln((1+exp(-2|u|))/2)`),
/// paired with a gentle high-shelf pre-emphasis tilt and post DC blocker.
#[derive(Debug, Clone)]
pub struct AdaaMultidrive {
    x_prev: f64,
    f1_prev: f64,
    tilt_lp: f64,
    dc: DcBlocker,
}

impl AdaaMultidrive {
    pub fn new(sample_rate: f64) -> Self {
        Self {
            x_prev: 0.0,
            f1_prev: 0.0,
            tilt_lp: 0.0,
            dc: DcBlocker::new(sample_rate, 14.0),
        }
    }

    pub fn reset(&mut self) {
        self.x_prev = 0.0;
        self.f1_prev = 0.0;
        self.tilt_lp = 0.0;
        self.dc.reset();
    }

    /// Process one sample with `drive` in `0.0..=1.0`.
    #[inline(always)]
    pub fn tick(&mut self, input: f64, drive: f64) -> f64 {
        let d = drive.clamp(0.0, 1.0);
        if d < 1e-4 {
            return self.dc.tick(input);
        }

        // Pre-emphasis subtle mid/upper boost before asymmetric OTA clipping
        self.tilt_lp += 0.08 * (input - self.tilt_lp);
        let pre = input + (input - self.tilt_lp) * (0.35 * d);

        let gain = 1.0 + d * 7.5; // 1x..8.5x drive
        let bias = 0.22 * d; // even-harmonic diode asymmetry
        let x = pre * gain;
        let f1_x = antideriv_asym_tanh(x, bias);

        let diff = x - self.x_prev;
        let shaped = if diff.abs() > 1e-5 {
            (f1_x - self.f1_prev) / diff
        } else {
            asym_tanh(0.5 * (x + self.x_prev), bias)
        };
        self.x_prev = x;
        self.f1_prev = f1_x;

        // Output makeup normalization + DC removal
        let norm = shaped / (1.0 + 0.35 * d);
        self.dc.tick(norm)
    }
}

#[inline(always)]
fn asym_tanh(x: f64, bias: f64) -> f64 {
    (x + bias).tanh() - bias.tanh()
}

/// Numerically overflow-safe `ln(cosh(x + bias)) - x * tanh(bias)`.
#[inline(always)]
fn antideriv_asym_tanh(x: f64, bias: f64) -> f64 {
    let u = x + bias;
    let au = u.abs();
    // ln(cosh(u)) = |u| + ln(1 + exp(-2|u|)) - ln(2)
    let ln_cosh = au + (-2.0 * au).exp().ln_1p() - std::f64::consts::LN_2;
    ln_cosh - x * bias.tanh()
}
