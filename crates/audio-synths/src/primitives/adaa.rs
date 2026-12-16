//! 1st- and 2nd-order Antiderivative Antialiasing (ADAA) waveshapers (zero allocations).
//!
//! Suppresses harmonic foldback aliasing on nonlinear saturation, clipping, diode stages,
//! and trigonometric wavefolding — especially effective when combined with `Oversampler2x`
//! or `Oversampler4x` (`>= 25–40 dB` Nyquist foldback reduction!).
//!
//! Based on Parker et al. (DAFx-16) continuous-time antiderivative antialiasing:
//!   ADAA1: `y[n] = (F1(x[n]) - F1(x[n-1])) / (x[n] - x[n-1])` with ill-conditioning guard.

const ADAA_EPS: f64 = 1.0e-5;

/// Numerically stable `ln(cosh(x))` = first antiderivative of `tanh(x)`.
#[inline(always)]
fn f1_tanh(x: f64) -> f64 {
    let ax = x.abs();
    ax + (-2.0 * ax).exp().ln_1p() - std::f64::consts::LN_2
}

/// First antiderivative of rational soft clip `x / (1 + |x|)`:
/// `F1(x) = |x| - ln(1 + |x|)` (continuous & symmetric; derivative wrt x is `sign(x) * |x| / (1 + |x|) = x / (1 + |x|)`).
#[inline(always)]
fn f1_softclip(x: f64) -> f64 {
    let ax = x.abs();
    ax - ax.ln_1p()
}

/// Asymmetric diode/tube clipper `f(x)`:
/// - `x >= 0`: `tanh(1.15 * x) / 1.15` (warmer even-harmonic compression on positive half-cycle)
/// - `x <  0`: `tanh(0.85 * x) / 0.85` (softer negative excursion -> authentic 2nd harmonic warmth)
#[inline(always)]
fn fn_diode(x: f64) -> f64 {
    if x >= 0.0 {
        (1.15 * x).tanh() / 1.15
    } else {
        (0.85 * x).tanh() / 0.85
    }
}

/// Exact first antiderivative of `fn_diode(x)` (continuous at `x = 0` where `F1(0) = 0`).
#[inline(always)]
fn f1_diode(x: f64) -> f64 {
    if x >= 0.0 {
        f1_tanh(1.15 * x) / (1.15 * 1.15)
    } else {
        f1_tanh(0.85 * x) / (0.85 * 0.85)
    }
}

/// First-order ADAA `tanh(x)` waveshaper (zero heap allocation).
#[derive(Debug, Clone, Copy, Default)]
pub struct Adaa1Tanh {
    x1: f64,
    f1_x1: f64,
}

impl Adaa1Tanh {
    pub const fn new() -> Self {
        Self {
            x1: 0.0,
            f1_x1: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.x1 = 0.0;
        self.f1_x1 = 0.0;
    }

    #[inline(always)]
    pub fn process(&mut self, x: f64) -> f64 {
        let f1 = f1_tanh(x);
        let dx = x - self.x1;
        let y = if dx.abs() < ADAA_EPS {
            (0.5 * (x + self.x1)).tanh()
        } else {
            (f1 - self.f1_x1) / dx
        };
        self.x1 = x;
        self.f1_x1 = f1;
        y
    }
}

/// First-order ADAA rational soft-clipper `x / (1 + |x|)`.
#[derive(Debug, Clone, Copy, Default)]
pub struct Adaa1SoftClip {
    x1: f64,
    f1_x1: f64,
}

impl Adaa1SoftClip {
    pub const fn new() -> Self {
        Self {
            x1: 0.0,
            f1_x1: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.x1 = 0.0;
        self.f1_x1 = 0.0;
    }

    #[inline(always)]
    pub fn process(&mut self, x: f64) -> f64 {
        let f1 = f1_softclip(x);
        let dx = x - self.x1;
        let y = if dx.abs() < ADAA_EPS {
            let xm = 0.5 * (x + self.x1);
            xm / (1.0 + xm.abs())
        } else {
            (f1 - self.f1_x1) / dx
        };
        self.x1 = x;
        self.f1_x1 = f1;
        y
    }
}

/// First-order ADAA asymmetric diode saturator (adds musical 2nd + 3rd harmonics without harsh aliasing).
#[derive(Debug, Clone, Copy, Default)]
pub struct Adaa1Diode {
    x1: f64,
    f1_x1: f64,
}

impl Adaa1Diode {
    pub const fn new() -> Self {
        Self {
            x1: 0.0,
            f1_x1: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.x1 = 0.0;
        self.f1_x1 = 0.0;
    }

    #[inline(always)]
    pub fn process(&mut self, x: f64) -> f64 {
        let f1 = f1_diode(x);
        let dx = x - self.x1;
        let y = if dx.abs() < ADAA_EPS {
            fn_diode(0.5 * (x + self.x1))
        } else {
            (f1 - self.f1_x1) / dx
        };
        self.x1 = x;
        self.f1_x1 = f1;
        y
    }
}

/// First-order ADAA West-Coast sine wavefolder `sin(x)` with exact antiderivative `-cos(x)`.
///
/// Pass pre-scaled folded phase `x = (input * drive + sym) * FRAC_PI_2` to eliminate
/// the steep high-order alias sidebands produced by naive `sin(k * x)` wavefolding.
#[derive(Debug, Clone, Copy)]
pub struct Adaa1Fold {
    x1: f64,
    f1_x1: f64,
}

impl Default for Adaa1Fold {
    fn default() -> Self {
        Self::new()
    }
}

impl Adaa1Fold {
    pub const fn new() -> Self {
        Self {
            x1: 0.0,
            f1_x1: -1.0, // -cos(0.0)
        }
    }

    pub fn reset(&mut self) {
        self.x1 = 0.0;
        self.f1_x1 = -1.0;
    }

    #[inline(always)]
    pub fn process(&mut self, x: f64) -> f64 {
        let f1 = -x.cos();
        let dx = x - self.x1;
        let y = if dx.abs() < ADAA_EPS {
            (0.5 * (x + self.x1)).sin()
        } else {
            (f1 - self.f1_x1) / dx
        };
        self.x1 = x;
        self.f1_x1 = f1;
        y
    }
}

/// Second-order ADAA cubic soft-clipper (`clip(x)` = `x - x^3/3` on `|x| <= 1`, `±2/3` outside)
/// with exact closed-form 1st and 2nd antiderivatives (`F1`, `F2`) for ultra-clean hard drive!
#[derive(Debug, Clone, Copy, Default)]
pub struct Adaa2SoftClip {
    x1: f64,
    x2: f64,
    f2_x1: f64,
    f2_x2: f64,
    d1_prev: f64,
}

impl Adaa2SoftClip {
    pub const fn new() -> Self {
        Self {
            x1: 0.0,
            x2: 0.0,
            f2_x1: 0.0,
            f2_x2: 0.0,
            d1_prev: 0.0,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    #[inline(always)]
    fn f0(x: f64) -> f64 {
        if x >= 1.0 {
            2.0 / 3.0
        } else if x <= -1.0 {
            -2.0 / 3.0
        } else {
            x - (x * x * x) / 3.0
        }
    }

    #[inline(always)]
    fn f1(x: f64) -> f64 {
        let ax = x.abs();
        if ax <= 1.0 {
            0.5 * x * x - (x * x * x * x) / 12.0
        } else {
            (2.0 / 3.0) * ax - 0.25
        }
    }

    /// Second antiderivative `F2(x) = ∫ F1(t) dt` (continuous C2 across `|x| = 1`).
    #[inline(always)]
    fn f2(x: f64) -> f64 {
        let ax = x.abs();
        let mag = if ax <= 1.0 {
            (ax * ax * ax) / 6.0 - (ax * ax * ax * ax * ax) / 60.0
        } else {
            (ax * ax) / 3.0 - 0.25 * ax + (1.0 / 15.0)
        };
        if x >= 0.0 {
            mag
        } else {
            -mag
        }
    }

    #[inline(always)]
    pub fn process(&mut self, x: f64) -> f64 {
        let f2 = Self::f2(x);
        let dx1 = x - self.x1;
        let d1 = if dx1.abs() < ADAA_EPS {
            Self::f1(0.5 * (x + self.x1))
        } else {
            (f2 - self.f2_x1) / dx1
        };

        let dx2 = x - self.x2;
        let y = if dx2.abs() < ADAA_EPS {
            Self::f0(0.5 * (x + self.x2))
        } else {
            2.0 * (d1 - self.d1_prev) / dx2
        };

        self.x2 = self.x1;
        self.f2_x2 = self.f2_x1;
        self.x1 = x;
        self.f2_x1 = f2;
        self.d1_prev = d1;
        y
    }
}

/// Convenience stateless-style wrapper helpers matching the roadmap naming.
#[inline(always)]
pub fn adaa1_tanh(state: &mut Adaa1Tanh, x: f64) -> f64 {
    state.process(x)
}

#[inline(always)]
pub fn adaa1_softclip(state: &mut Adaa1SoftClip, x: f64) -> f64 {
    state.process(x)
}

#[inline(always)]
pub fn adaa1_diode(state: &mut Adaa1Diode, x: f64) -> f64 {
    state.process(x)
}

#[inline(always)]
pub fn adaa1_fold(state: &mut Adaa1Fold, x: f64) -> f64 {
    state.process(x)
}
