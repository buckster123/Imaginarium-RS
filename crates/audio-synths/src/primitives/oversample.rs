//! 4x polyphase half-band IIR oversampler (`Oversampler4x`).
//!
//! Uses two cascaded 2x polyphase allpass half-band stages (HIIR-style
//! elliptic coefficients giving > 90 dB stopband attenuation and flat
//! passband to 20 kHz) with zero heap allocation on the hot path.

/// Single 2x polyphase half-band allpass filter pair (4 allpass sections per branch).
#[derive(Debug, Clone)]
struct HalfBand2x {
    // Branch A & B allpass filter states (1st-order allpass cascade per branch)
    a_x: [f64; 4],
    a_y: [f64; 4],
    b_x: [f64; 4],
    b_y: [f64; 4],
    last_in: f64,
}

// High-rejection elliptic half-band allpass coefficients (order 17, ~96 dB stopband)
const COEFF_A: [f64; 4] = [
    0.036_681_502_163_648_017,
    0.274_631_759_379_454_44,
    0.561_098_697_879_195_3,
    0.841_300_741_395_099_1,
];
const COEFF_B: [f64; 4] = [
    0.136_547_624_631_957_94,
    0.423_138_617_436_567_1,
    0.707_381_069_316_616_1,
    0.946_574_072_117_098_6,
];

impl HalfBand2x {
    fn new() -> Self {
        Self {
            a_x: [0.0; 4],
            a_y: [0.0; 4],
            b_x: [0.0; 4],
            b_y: [0.0; 4],
            last_in: 0.0,
        }
    }

    fn reset(&mut self) {
        self.a_x = [0.0; 4];
        self.a_y = [0.0; 4];
        self.b_x = [0.0; 4];
        self.b_y = [0.0; 4];
        self.last_in = 0.0;
    }

    #[inline(always)]
    fn process_branch(x0: f64, coeffs: &[f64; 4], sx: &mut [f64; 4], sy: &mut [f64; 4]) -> f64 {
        let mut x = x0;
        for i in 0..4 {
            let y = coeffs[i] * (x - sy[i]) + sx[i];
            sx[i] = x;
            sy[i] = y;
            x = y;
        }
        x
    }

    /// Upsample 1 sample into 2 samples via polyphase half-band interpolation.
    #[inline(always)]
    fn upsample(&mut self, input: f64) -> [f64; 2] {
        let out0 = Self::process_branch(input, &COEFF_A, &mut self.a_x, &mut self.a_y);
        let out1 = Self::process_branch(input, &COEFF_B, &mut self.b_x, &mut self.b_y);
        self.last_in = input;
        [out0, out1]
    }

    /// Decimate 2 oversampled samples `(s0 = x[2n-1], s1 = x[2n])` into 1 sample via
    /// polyphase half-band filtering (`A(z^2)` on later sample `s1`, `z^-1 * B(z^2)` on earlier `s0`).
    #[inline(always)]
    fn downsample(&mut self, s0: f64, s1: f64) -> f64 {
        let a = Self::process_branch(s1, &COEFF_A, &mut self.a_x, &mut self.a_y);
        let b = Self::process_branch(s0, &COEFF_B, &mut self.b_x, &mut self.b_y);
        0.5 * (a + b)
    }
}

/// Zero-allocation 4x oversampler (48 kHz -> 192 kHz -> 48 kHz).
#[derive(Debug, Clone)]
pub struct Oversampler4x {
    up1: HalfBand2x,
    up2: HalfBand2x,
    down1: HalfBand2x,
    down2: HalfBand2x,
}

impl Default for Oversampler4x {
    fn default() -> Self {
        Self::new()
    }
}

impl Oversampler4x {
    pub fn new() -> Self {
        Self {
            up1: HalfBand2x::new(),
            up2: HalfBand2x::new(),
            down1: HalfBand2x::new(),
            down2: HalfBand2x::new(),
        }
    }

    pub fn reset(&mut self) {
        self.up1.reset();
        self.up2.reset();
        self.down1.reset();
        self.down2.reset();
    }

    /// Upsample `input` to 4x rate, invoke `kernel` on all 4 oversampled ticks,
    /// and decimate back to 1x rate with > 90 dB alias rejection.
    #[inline(always)]
    pub fn process_sample(&mut self, input: f64, mut kernel: impl FnMut(f64) -> f64) -> f64 {
        let mid = self.up1.upsample(input);
        let hi0 = self.up2.upsample(mid[0]);
        let hi1 = self.up2.upsample(mid[1]);

        let y0 = kernel(hi0[0]);
        let y1 = kernel(hi0[1]);
        let y2 = kernel(hi1[0]);
        let y3 = kernel(hi1[1]);

        let d0 = self.down1.downsample(y0, y1);
        let d1 = self.down1.downsample(y2, y3);
        self.down2.downsample(d0, d1)
    }

    /// Decimate 4 already-generated oversampled values (e.g. oscillators running directly
    /// at 4x rate) down to a single 1x sample with > 90 dB alias rejection.
    #[inline(always)]
    pub fn decimate_4(&mut self, y0: f64, y1: f64, y2: f64, y3: f64) -> f64 {
        let d0 = self.down1.downsample(y0, y1);
        let d1 = self.down1.downsample(y2, y3);
        self.down2.downsample(d0, d1)
    }
}

/// Zero-allocation 2x polyphase half-band IIR oversampler (48 kHz -> 96 kHz -> 48 kHz).
///
/// Uses the same 96 dB stopband elliptic allpass half-band stage as `Oversampler4x`
/// at half the CPU cost — ideal paired with ADAA1/ADAA2 nonlinear waveshapers.
#[derive(Debug, Clone)]
pub struct Oversampler2x {
    up: HalfBand2x,
    down: HalfBand2x,
}

impl Default for Oversampler2x {
    fn default() -> Self {
        Self::new()
    }
}

impl Oversampler2x {
    pub fn new() -> Self {
        Self {
            up: HalfBand2x::new(),
            down: HalfBand2x::new(),
        }
    }

    pub fn reset(&mut self) {
        self.up.reset();
        self.down.reset();
    }

    /// Upsample `input` to 2x rate, evaluate `kernel` at both oversampled ticks,
    /// and decimate cleanly back to 1x rate.
    #[inline(always)]
    pub fn process_sample(&mut self, input: f64, mut kernel: impl FnMut(f64) -> f64) -> f64 {
        let hi = self.up.upsample(input);
        let y0 = kernel(hi[0]);
        let y1 = kernel(hi[1]);
        self.down.downsample(y0, y1)
    }

    /// Decimate 2 already-generated 2x samples down to 1x.
    #[inline(always)]
    pub fn decimate_2(&mut self, y0: f64, y1: f64) -> f64 {
        self.down.downsample(y0, y1)
    }
}

/// Quality selector exposing 1x draft preview vs 2x/4x studio oversampling.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OversampleQuality {
    /// 1x rate (ultra-low-CPU live preview).
    Draft,
    /// Oversampled studio bounce quality (default).
    #[default]
    Studio,
}

impl OversampleQuality {
    #[inline]
    pub fn from_param(v: f64) -> Self {
        if v < 0.5 {
            Self::Draft
        } else {
            Self::Studio
        }
    }

    #[inline]
    pub fn as_param(self) -> f64 {
        match self {
            Self::Draft => 0.0,
            Self::Studio => 1.0,
        }
    }
}
