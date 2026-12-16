//! Pure-Rust ports of selected MIT-licensed Airwindows analog studio algorithms.
//!
//! Original algorithms by Chris Johnson (Airwindows, https://github.com/airwindows/airwindows),
//! licensed under the MIT License (preserved in workspace `NOTICE`).
//!
//! Zero external dependencies, zero audio-thread heap allocations (`process_in_place` is RT-safe):
//! 1. `aw_console8_ch` / `aw_console8_bus` — Console8 non-linear `sin()`/`asin()` summing desk pair
//! 2. `aw_totape` — Magnetic tape head bump, flux hysteresis saturation, HF rolloff & subtle flutter
//! 3. `aw_density` — Musical odd-harmonic sinusoidal console saturation with optional high-pass
//! 4. `aw_purest_drive` — Zero-aliasing slew-coupled dynamic harmonic warmth
//! 5. `aw_galactic` — Huge 4×4 Householder feedback-delay-network ambient reverb space

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use audio_core::{FxSlot, TrackFx};

use crate::primitives::{Adaa1Tanh, DcBlocker, Oversampler2x};

/// Build one of the 5 MIT Airwindows studio FX nodes from an `FxSlot`.
pub fn build_airwindows_fx(slot: &FxSlot, sample_rate: u32) -> Option<Box<dyn TrackFx>> {
    match slot.kind.to_ascii_lowercase().as_str() {
        "aw_console8_ch" | "aw_console8" | "console8_ch" | "console8" => {
            Some(Box::new(AwConsole8ChannelFx::new(slot, sample_rate)))
        }
        "aw_console8_bus" | "console8_bus" => {
            Some(Box::new(AwConsole8BusFx::new(slot, sample_rate)))
        }
        "aw_totape" | "totape" | "totape6" | "totape9" => {
            Some(Box::new(AwToTapeFx::new(slot, sample_rate)))
        }
        "aw_density" | "density" => Some(Box::new(AwDensityFx::new(slot, sample_rate))),
        "aw_purest_drive" | "purest_drive" => Some(Box::new(AwPurestDriveFx::new(slot))),
        "aw_galactic" | "galactic" => Some(Box::new(AwGalacticFx::new(slot, sample_rate))),
        _ => None,
    }
}

// -----------------------------------------------------------------------------
// 1. Airwindows Console8 Channel + Bus Pair (MIT)
// -----------------------------------------------------------------------------

/// Airwindows Console8 Channel (`aw_console8_ch`):
/// Applies smooth `sin()` nonlinear encoding + subtle Console8 low-end weight and
/// high-frequency ultrasonic smoothing prior to summing into `aw_console8_bus`.
pub struct AwConsole8ChannelFx {
    trim_gain: f64,
    soft_sat: f64,
    iir_l: f64,
    iir_r: f64,
    lp_alpha: f64,
    dc_l: DcBlocker,
    dc_r: DcBlocker,
}

impl AwConsole8ChannelFx {
    pub fn new(slot: &FxSlot, sample_rate: u32) -> Self {
        let sr = f64::from(sample_rate.max(8_000));
        let trim_db = slot
            .params
            .get("trim_db")
            .copied()
            .unwrap_or(0.0)
            .clamp(-24.0, 18.0);
        let soft_sat = slot
            .params
            .get("drive")
            .copied()
            .unwrap_or(0.5)
            .clamp(0.0, 1.5);
        // Ultrasonic ~22 kHz analog transformer rolloff
        let lp_hz = (sr * 0.44).min(21_000.0);
        let lp_alpha = (1.0 - (-TAU * lp_hz / sr).exp()).clamp(0.05, 0.99);
        Self {
            trim_gain: 10.0_f64.powf(trim_db / 20.0),
            soft_sat,
            iir_l: 0.0,
            iir_r: 0.0,
            lp_alpha,
            dc_l: DcBlocker::new(sr, 12.0),
            dc_r: DcBlocker::new(sr, 12.0),
        }
    }

    #[inline(always)]
    fn encode_sample(x: f64, sat: f64) -> f64 {
        // Console8 nonlinear channel encode: sin(clamp(x, -pi/2, pi/2)) blended with linear headroom
        let clamped = (x * (0.75 + 0.25 * sat)).clamp(-FRAC_PI_2, FRAC_PI_2);
        let encoded = clamped.sin() / (0.75 + 0.25 * sat);
        // Subtle 2nd-harmonic discrete console transformer kiss
        encoded + 0.012 * sat * encoded * encoded.abs()
    }
}

impl TrackFx for AwConsole8ChannelFx {
    fn process_in_place(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        _sidechain: Option<(&[f32], &[f32])>,
    ) {
        let sat = self.soft_sat;
        for i in 0..left.len().min(right.len()) {
            let l_in = self.dc_l.tick(f64::from(left[i]) * self.trim_gain);
            let r_in = self.dc_r.tick(f64::from(right[i]) * self.trim_gain);
            self.iir_l += self.lp_alpha * (l_in - self.iir_l);
            self.iir_r += self.lp_alpha * (r_in - self.iir_r);
            left[i] = Self::encode_sample(self.iir_l, sat) as f32;
            right[i] = Self::encode_sample(self.iir_r, sat) as f32;
        }
    }
}

/// Airwindows Console8 Bus (`aw_console8_bus`):
/// Complements `aw_console8_ch` via smooth `asin()` bus decoding so individual stems
/// sit in transparent depth while summed peaks glue together with cohesive analog weight.
pub struct AwConsole8BusFx {
    trim_gain: f64,
    soft_sat: f64,
    dc_l: DcBlocker,
    dc_r: DcBlocker,
}

impl AwConsole8BusFx {
    pub fn new(slot: &FxSlot, sample_rate: u32) -> Self {
        let sr = f64::from(sample_rate.max(8_000));
        let trim_db = slot
            .params
            .get("trim_db")
            .copied()
            .unwrap_or(0.0)
            .clamp(-24.0, 18.0);
        let soft_sat = slot
            .params
            .get("drive")
            .copied()
            .unwrap_or(0.5)
            .clamp(0.0, 1.5);
        Self {
            trim_gain: 10.0_f64.powf(trim_db / 20.0),
            soft_sat,
            dc_l: DcBlocker::new(sr, 10.0),
            dc_r: DcBlocker::new(sr, 10.0),
        }
    }

    #[inline(always)]
    fn decode_sample(x: f64, sat: f64) -> f64 {
        let scale = 0.75 + 0.25 * sat;
        let scaled = (x * scale).clamp(-0.995, 0.995);
        // Smooth inverse Console8 bus decode + gentle peak safety ceiling
        let decoded = scaled.asin() / scale;
        (decoded * 0.92).tanh() / 0.92
    }
}

impl TrackFx for AwConsole8BusFx {
    fn process_in_place(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        _sidechain: Option<(&[f32], &[f32])>,
    ) {
        let sat = self.soft_sat;
        for i in 0..left.len().min(right.len()) {
            let l = Self::decode_sample(f64::from(left[i]), sat) * self.trim_gain;
            let r = Self::decode_sample(f64::from(right[i]), sat) * self.trim_gain;
            left[i] = self.dc_l.tick(l) as f32;
            right[i] = self.dc_r.tick(r) as f32;
        }
    }
}

// -----------------------------------------------------------------------------
// 2. Airwindows ToTape (MIT) — Head Bump + Flux Hysteresis + Flutter + Soften
// -----------------------------------------------------------------------------

const FLUTTER_BUF_LEN: usize = 512;

/// Airwindows ToTape (`aw_totape`):
/// Analog 1/2" mastering tape model featuring resonant head-bump low weight,
/// 2x oversampled ADAA flux saturation, gentle HF tape softening, and subtle flutter.
pub struct AwToTapeFx {
    sr: f64,
    drive: f64,
    head_bump: f64,
    flutter_depth: f64,
    soften: f64,
    wet: f64,
    // Head-bump resonant low-frequency filter (around ~68 Hz)
    bump_lp_l: f64,
    bump_bp_l: f64,
    bump_lp_r: f64,
    bump_bp_r: f64,
    // Subtle flutter delay ring
    buf_l: [f64; FLUTTER_BUF_LEN],
    buf_r: [f64; FLUTTER_BUF_LEN],
    pos: usize,
    flutter_phase: f64,
    // HF tape rolloff + 2x ADAA flux stage
    hf_l: f64,
    hf_r: f64,
    os_l: Oversampler2x,
    os_r: Oversampler2x,
    adaa_l: Adaa1Tanh,
    adaa_r: Adaa1Tanh,
}

impl AwToTapeFx {
    pub fn new(slot: &FxSlot, sample_rate: u32) -> Self {
        Self {
            sr: f64::from(sample_rate.max(8_000)),
            drive: slot
                .params
                .get("drive")
                .copied()
                .unwrap_or(0.42)
                .clamp(0.0, 2.0),
            head_bump: slot
                .params
                .get("head_bump")
                .copied()
                .unwrap_or(0.35)
                .clamp(0.0, 1.0),
            flutter_depth: slot
                .params
                .get("flutter")
                .copied()
                .unwrap_or(0.18)
                .clamp(0.0, 1.0),
            soften: slot
                .params
                .get("soften")
                .copied()
                .unwrap_or(0.32)
                .clamp(0.0, 1.0),
            wet: slot
                .params
                .get("wet")
                .copied()
                .unwrap_or(1.0)
                .clamp(0.0, 1.0),
            bump_lp_l: 0.0,
            bump_bp_l: 0.0,
            bump_lp_r: 0.0,
            bump_bp_r: 0.0,
            buf_l: [0.0; FLUTTER_BUF_LEN],
            buf_r: [0.0; FLUTTER_BUF_LEN],
            pos: 0,
            flutter_phase: 0.0,
            hf_l: 0.0,
            hf_r: 0.0,
            os_l: Oversampler2x::new(),
            os_r: Oversampler2x::new(),
            adaa_l: Adaa1Tanh::new(),
            adaa_r: Adaa1Tanh::new(),
        }
    }

    #[inline(always)]
    fn read_delay(buf: &[f64; FLUTTER_BUF_LEN], pos: usize, delay: f64) -> f64 {
        let len = FLUTTER_BUF_LEN as f64;
        let d = delay.clamp(1.0, len - 2.0);
        let idx = (pos as f64 + len - d) % len;
        let i0 = idx.floor() as usize % FLUTTER_BUF_LEN;
        let i1 = (i0 + 1) % FLUTTER_BUF_LEN;
        let f = idx - idx.floor();
        buf[i0] * (1.0 - f) + buf[i1] * f
    }
}

impl TrackFx for AwToTapeFx {
    fn process_in_place(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        _sidechain: Option<(&[f32], &[f32])>,
    ) {
        let bump_f = (2.0 * (PI * 68.0 / self.sr).sin()).clamp(0.002, 0.25);
        let bump_q = 0.72;
        let g_in = 1.0 + self.drive * 1.35;
        let norm = 1.0 / g_in.powf(0.72);
        let hf_hz = 19_500.0 - self.soften * 11_000.0;
        let hf_a = (1.0 - (-TAU * hf_hz.min(self.sr * 0.44) / self.sr).exp()).clamp(0.08, 0.99);
        let flutter_inc = TAU * 6.4 / self.sr;

        for i in 0..left.len().min(right.len()) {
            let dry_l = f64::from(left[i]);
            let dry_r = f64::from(right[i]);

            // 1. Subtle mechanical tape flutter modulation
            self.buf_l[self.pos] = dry_l;
            self.buf_r[self.pos] = dry_r;
            let (fl_l, fl_r) = if self.flutter_depth > 1e-4 {
                self.flutter_phase = (self.flutter_phase + flutter_inc) % TAU;
                let mod_s = (self.flutter_phase.sin() * 0.65
                    + (self.flutter_phase * 2.13).cos() * 0.35)
                    * self.flutter_depth
                    * 1.8;
                (
                    Self::read_delay(&self.buf_l, self.pos, 8.0 + mod_s),
                    Self::read_delay(&self.buf_r, self.pos, 8.0 - mod_s * 0.85),
                )
            } else {
                (dry_l, dry_r)
            };
            self.pos = (self.pos + 1) % FLUTTER_BUF_LEN;

            // 2. Magnetic head-bump low resonance (~68 Hz)
            let hp_l = fl_l - self.bump_lp_l - bump_q * self.bump_bp_l;
            self.bump_bp_l += bump_f * hp_l;
            self.bump_lp_l += bump_f * self.bump_bp_l;

            let hp_r = fl_r - self.bump_lp_r - bump_q * self.bump_bp_r;
            self.bump_bp_r += bump_f * hp_r;
            self.bump_lp_r += bump_f * self.bump_bp_r;

            let bumped_l = fl_l + self.bump_bp_l * self.head_bump * 0.32;
            let bumped_r = fl_r + self.bump_bp_r * self.head_bump * 0.32;

            // 3. 2x oversampled ADAA flux saturation
            let ad_l = &mut self.adaa_l;
            let ad_r = &mut self.adaa_r;
            let sat_l = self
                .os_l
                .process_sample(bumped_l * g_in, |x| ad_l.process(x))
                * norm;
            let sat_r = self
                .os_r
                .process_sample(bumped_r * g_in, |x| ad_r.process(x))
                * norm;

            // 4. Gentle HF tape softening
            self.hf_l += hf_a * (sat_l - self.hf_l);
            self.hf_r += hf_a * (sat_r - self.hf_r);

            left[i] = (dry_l * (1.0 - self.wet) + self.hf_l * self.wet) as f32;
            right[i] = (dry_r * (1.0 - self.wet) + self.hf_r * self.wet) as f32;
        }
    }
}

// -----------------------------------------------------------------------------
// 3. Airwindows Density (MIT) — Musical Sinusoidal Harmonic Weight
// -----------------------------------------------------------------------------

/// Airwindows Density (`aw_density`):
/// Signature smooth sinusoidal odd-harmonic density saturator with optional pre-HPF
/// so drums, basses, and sub-groups gain perceived loudness without brittle clipping.
pub struct AwDensityFx {
    density: f64,
    hp_alpha: f64,
    out_gain: f64,
    wet: f64,
    hp_l: f64,
    hp_r: f64,
    os_l: Oversampler2x,
    os_r: Oversampler2x,
}

impl AwDensityFx {
    pub fn new(slot: &FxSlot, sample_rate: u32) -> Self {
        let sr = f64::from(sample_rate.max(8_000));
        let hp_hz = slot
            .params
            .get("hp_hz")
            .copied()
            .unwrap_or(20.0)
            .clamp(0.0, 600.0);
        let hp_alpha = if hp_hz > 1.0 {
            (TAU * hp_hz / sr).clamp(0.0005, 0.25)
        } else {
            0.0
        };
        let out_db = slot
            .params
            .get("output_db")
            .copied()
            .unwrap_or(0.0)
            .clamp(-18.0, 12.0);
        Self {
            density: slot
                .params
                .get("density")
                .or_else(|| slot.params.get("drive"))
                .copied()
                .unwrap_or(0.65)
                .clamp(-1.0, 4.0),
            hp_alpha,
            out_gain: 10.0_f64.powf(out_db / 20.0),
            wet: slot
                .params
                .get("wet")
                .copied()
                .unwrap_or(1.0)
                .clamp(0.0, 1.0),
            hp_l: 0.0,
            hp_r: 0.0,
            os_l: Oversampler2x::new(),
            os_r: Oversampler2x::new(),
        }
    }

    #[inline(always)]
    fn shape_density(mut x: f64, density: f64) -> f64 {
        if density >= 0.0 {
            // Iterative Airwindows Density sinusoidal saturation stages
            let mut rem = density;
            while rem > 0.0 {
                let stage = rem.min(1.0);
                let clamped = x.clamp(-FRAC_PI_2, FRAC_PI_2);
                let shaped = clamped.sin();
                x = x * (1.0 - stage) + shaped * stage;
                rem -= 1.0;
            }
            x
        } else {
            // Negative density: subtle Airwindows "anti-density" open punch
            let amt = (-density).min(1.0);
            let clamped = x.clamp(-0.98, 0.98);
            let open = clamped + 0.16 * clamped * clamped * clamped;
            x * (1.0 - amt) + open * amt
        }
    }
}

impl TrackFx for AwDensityFx {
    fn process_in_place(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        _sidechain: Option<(&[f32], &[f32])>,
    ) {
        let d = self.density;
        for i in 0..left.len().min(right.len()) {
            let dry_l = f64::from(left[i]);
            let dry_r = f64::from(right[i]);

            let (in_l, in_r) = if self.hp_alpha > 0.0 {
                self.hp_l += self.hp_alpha * (dry_l - self.hp_l);
                self.hp_r += self.hp_alpha * (dry_r - self.hp_r);
                (dry_l - self.hp_l, dry_r - self.hp_r)
            } else {
                (dry_l, dry_r)
            };

            let wl = self
                .os_l
                .process_sample(in_l, |s| Self::shape_density(s, d))
                * self.out_gain;
            let wr = self
                .os_r
                .process_sample(in_r, |s| Self::shape_density(s, d))
                * self.out_gain;

            left[i] = (dry_l * (1.0 - self.wet) + wl * self.wet) as f32;
            right[i] = (dry_r * (1.0 - self.wet) + wr * self.wet) as f32;
        }
    }
}

// -----------------------------------------------------------------------------
// 4. Airwindows PurestDrive (MIT) — Zero-Aliasing Slew-Coupled Subtle Warmth
// -----------------------------------------------------------------------------

/// Airwindows PurestDrive (`aw_purest_drive`):
/// Applies signal-coupled sinusoidal saturation weighted by instantaneous amplitude
/// (high-energy transients stay open & silky while quiet tails stay crystal-clean).
pub struct AwPurestDriveFx {
    drive: f64,
    prev_l: f64,
    prev_r: f64,
}

impl AwPurestDriveFx {
    pub fn new(slot: &FxSlot) -> Self {
        Self {
            drive: slot
                .params
                .get("drive")
                .copied()
                .unwrap_or(0.55)
                .clamp(0.0, 1.0),
            prev_l: 0.0,
            prev_r: 0.0,
        }
    }

    #[inline(always)]
    fn tick_ch(x: f64, prev: &mut f64, drive: f64) -> f64 {
        let clamped = x.clamp(-FRAC_PI_2, FRAC_PI_2);
        let sin_x = clamped.sin();
        // Smooth average-level coupling (classic Airwindows PurestDrive dynamic blend)
        let apply = ((x.abs() + prev.abs()) * 0.5 * drive).clamp(0.0, 1.0);
        *prev = x;
        x * (1.0 - apply) + sin_x * apply
    }
}

impl TrackFx for AwPurestDriveFx {
    fn process_in_place(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        _sidechain: Option<(&[f32], &[f32])>,
    ) {
        let drv = self.drive;
        for i in 0..left.len().min(right.len()) {
            left[i] = Self::tick_ch(f64::from(left[i]), &mut self.prev_l, drv) as f32;
            right[i] = Self::tick_ch(f64::from(right[i]), &mut self.prev_r, drv) as f32;
        }
    }
}

// -----------------------------------------------------------------------------
// 5. Airwindows Galactic (MIT) — Huge 4x4 Householder Ambient Space Reverb
// -----------------------------------------------------------------------------

/// Airwindows Galactic (`aw_galactic`):
/// Lush, ultra-wide 4×4 Householder feedback-delay-network ambient reverb with
/// dual-stage early diffusion, brightness damping, subtle pitch drift, and huge tail.
pub struct AwGalacticFx {
    replace: f64,
    brightness: f64,
    detune: f64,
    bigness: f64,
    wet: f64,
    // 4 stereo FDN delay lines (mutually prime lengths scaled to sample rate)
    lines_l: [Vec<f64>; 4],
    lines_r: [Vec<f64>; 4],
    pos_l: [usize; 4],
    pos_r: [usize; 4],
    damp_l: [f64; 4],
    damp_r: [f64; 4],
    mod_phase: f64,
    sr: f64,
}

impl AwGalacticFx {
    pub fn new(slot: &FxSlot, sample_rate: u32) -> Self {
        let sr = f64::from(sample_rate.max(8_000));
        let scale = sr / 48_000.0;
        let bigness = slot
            .params
            .get("bigness")
            .copied()
            .unwrap_or(0.75)
            .clamp(0.2, 1.0);
        let size_mul = 0.45 + bigness * 0.85;
        // Prime-spaced delay lengths (~35 ms to ~95 ms @ 48 kHz) for zero metallic ringing
        const BASE_L: [f64; 4] = [1733.0, 2381.0, 3169.0, 4219.0];
        const BASE_R: [f64; 4] = [1811.0, 2473.0, 3299.0, 4391.0];
        let mk = |arr: [f64; 4]| -> [Vec<f64>; 4] {
            arr.map(|n| vec![0.0; ((n * scale * size_mul).round() as usize).max(64)])
        };
        Self {
            replace: slot
                .params
                .get("replace")
                .or_else(|| slot.params.get("decay"))
                .copied()
                .unwrap_or(0.72)
                .clamp(0.1, 0.96),
            brightness: slot
                .params
                .get("brightness")
                .copied()
                .unwrap_or(0.62)
                .clamp(0.05, 0.98),
            detune: slot
                .params
                .get("detune")
                .copied()
                .unwrap_or(0.28)
                .clamp(0.0, 1.0),
            bigness,
            wet: slot
                .params
                .get("wet")
                .copied()
                .unwrap_or(0.38)
                .clamp(0.0, 1.0),
            lines_l: mk(BASE_L),
            lines_r: mk(BASE_R),
            pos_l: [0; 4],
            pos_r: [0; 4],
            damp_l: [0.0; 4],
            damp_r: [0.0; 4],
            mod_phase: 0.0,
            sr,
        }
    }

    #[inline(always)]
    fn read_mod(buf: &[f64], pos: usize, offset: f64) -> f64 {
        let len = buf.len();
        let d = offset.clamp(0.0, (len - 2) as f64);
        let idx = (pos as f64 + len as f64 - d) % len as f64;
        let i0 = idx.floor() as usize % len;
        let i1 = (i0 + 1) % len;
        let f = idx - idx.floor();
        buf[i0] * (1.0 - f) + buf[i1] * f
    }

    /// 4x4 orthogonal Householder reflection matrix (`H = I - 0.5 * 1*1^T`):
    /// preserves energy identically while maximizing modal diffusion!
    #[inline(always)]
    fn householder4(v: [f64; 4]) -> [f64; 4] {
        let half_sum = 0.5 * (v[0] + v[1] + v[2] + v[3]);
        [
            v[0] - half_sum,
            v[1] - half_sum,
            v[2] - half_sum,
            v[3] - half_sum,
        ]
    }
}

impl TrackFx for AwGalacticFx {
    fn process_in_place(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        _sidechain: Option<(&[f32], &[f32])>,
    ) {
        let fb = 0.55 + self.replace * 0.40; // 0.59..0.934 lush decay without runaway
        let damp_a = (0.12 + self.brightness * 0.78).clamp(0.08, 0.95);
        let mod_inc = TAU * (0.28 + self.detune * 0.45) / self.sr;
        let mod_depth = self.detune * (3.5 + self.bigness * 4.5);

        for i in 0..left.len().min(right.len()) {
            let dry_l = f64::from(left[i]);
            let dry_r = f64::from(right[i]);

            self.mod_phase = (self.mod_phase + mod_inc) % TAU;

            for k in 0..4 {
                let phase = self.mod_phase + (k as f64) * FRAC_PI_2;
                let max_l = (self.lines_l[k].len() as f64) - 16.0;
                let max_r = (self.lines_r[k].len() as f64) - 16.0;
                let off_l = (max_l + phase.sin() * mod_depth)
                    .clamp(16.0, self.lines_l[k].len() as f64 - 2.0);
                let off_r = (max_r + phase.cos() * mod_depth)
                    .clamp(16.0, self.lines_r[k].len() as f64 - 2.0);
                let rl = Self::read_mod(&self.lines_l[k], self.pos_l[k], off_l);
                let rr = Self::read_mod(&self.lines_r[k], self.pos_r[k], off_r);

                self.damp_l[k] += damp_a * (rl - self.damp_l[k]);
                self.damp_r[k] += damp_a * (rr - self.damp_r[k]);
            }
            let out_l = self.damp_l;
            let out_r = self.damp_r;

            let mix_l = Self::householder4(out_l);
            let mix_r = Self::householder4(out_r);

            // Cross-pollinate L/R subtly for enveloping stereo cosmos
            let inject_l = dry_l * 0.32 + dry_r * 0.08;
            let inject_r = dry_r * 0.32 + dry_l * 0.08;
            for k in 0..4 {
                let sign = if k % 2 == 0 { 1.0 } else { -1.0 };
                let wl = (inject_l * sign + mix_l[k] * fb * 0.92 + mix_r[k] * fb * 0.08)
                    .clamp(-4.0, 4.0);
                let wr = (inject_r * sign + mix_r[k] * fb * 0.92 + mix_l[k] * fb * 0.08)
                    .clamp(-4.0, 4.0);
                let pl = self.pos_l[k];
                let pr = self.pos_r[k];
                self.lines_l[k][pl] = wl;
                self.lines_r[k][pr] = wr;
                self.pos_l[k] = (pl + 1) % self.lines_l[k].len();
                self.pos_r[k] = (pr + 1) % self.lines_r[k].len();
            }

            let rev_l = 0.35 * (out_l[0] - out_l[1] + out_l[2] - out_l[3]);
            let rev_r = 0.35 * (out_r[0] + out_r[1] - out_r[2] - out_r[3]);

            left[i] = (dry_l * (1.0 - self.wet * 0.55) + rev_l * self.wet) as f32;
            right[i] = (dry_r * (1.0 - self.wet * 0.55) + rev_r * self.wet) as f32;
        }
    }
}
