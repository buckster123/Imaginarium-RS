//! Milestone 3 Zero-Latency Partitioned FFT IR Convolution (`fft-convolver 0.4.0`, MIT)
//! (`fx_kind: "ir_convolver"` | `"convolver"` | `"ir"`).
//!
//! Features:
//! - Automatic zero-latency engine selection:
//!   - `FFTConvolver<f32>` for short IRs (`< 16,384` samples: guitar cabs, springs, short rooms)
//!   - `TwoStageFFTConvolver<f32>` for long IRs (`>= 16,384` samples: halls, churches, plates)
//! - Automatic load-time IR sample-rate conversion (`ir_sr -> host_sr`)
//! - Built-in procedural studio IRs (`"builtin:studio_room"`, `"builtin:plate"`, `"builtin:cab_4x12"`)
//!   plus external `.wav` IR loading via `hound` (16/24/32-bit int & 32-bit float, mono or stereo)
//! - Studio sculpting controls: `pre_delay_ms`, `hp_hz` / `lp_hz` (Abbey Road trick),
//!   `decay_trim_ms` (cosine fade-out), `stereo_width`, `wet_dry` / `mix`, `output_db`
//! - Zero heap allocations on the audio path (`process_in_place`).

use std::collections::BTreeMap;
use std::path::Path;

use audio_core::{FxSlot, TrackFx};
use fft_convolver::{compute_tail_block_size, FFTConvolver, TwoStageFFTConvolver};

use crate::primitives::ZdfSvf;

const CONV_BLOCK_SIZE: usize = 256;
const TWO_STAGE_THRESHOLD: usize = 16_384;

/// Selected convolution backend (for inspection & unit tests).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConvolverEngineKind {
    Uniform,
    TwoStage,
}

enum MonoConvolver {
    Uniform(Box<FFTConvolver<f32>>),
    TwoStage(Box<TwoStageFFTConvolver<f32>>),
}

impl MonoConvolver {
    fn new(ir: &[f32]) -> anyhow::Result<Self> {
        if ir.len() >= TWO_STAGE_THRESHOLD {
            let tail_block = compute_tail_block_size(CONV_BLOCK_SIZE, ir.len()).max(1024);
            let mut conv = Box::new(TwoStageFFTConvolver::<f32>::default());
            conv.init(CONV_BLOCK_SIZE, tail_block, ir)
                .map_err(|e| anyhow::anyhow!("TwoStageFFTConvolver init: {e}"))?;
            Ok(Self::TwoStage(conv))
        } else {
            let mut conv = Box::new(FFTConvolver::<f32>::default());
            conv.init(CONV_BLOCK_SIZE, ir)
                .map_err(|e| anyhow::anyhow!("FFTConvolver init: {e}"))?;
            Ok(Self::Uniform(conv))
        }
    }

    fn kind(&self) -> ConvolverEngineKind {
        match self {
            Self::Uniform(_) => ConvolverEngineKind::Uniform,
            Self::TwoStage(_) => ConvolverEngineKind::TwoStage,
        }
    }

    #[inline]
    fn process(&mut self, input: &[f32], output: &mut [f32]) {
        match self {
            Self::Uniform(c) => {
                let _ = c.process(input, output);
            }
            Self::TwoStage(c) => {
                let _ = c.process(input, output);
            }
        }
    }
}

/// Resample an offline IR buffer from `src_sr` to `dst_sr` using 16-tap Blackman-windowed sinc.
fn resample_ir_offline(ir: &[f32], src_sr: u32, dst_sr: u32) -> Vec<f32> {
    if ir.is_empty() || src_sr == dst_sr || src_sr == 0 || dst_sr == 0 {
        return ir.to_vec();
    }
    let ratio = f64::from(src_sr) / f64::from(dst_sr);
    let out_len = ((ir.len() as f64 / ratio).round() as usize).max(1);
    let mut out = vec![0.0f32; out_len];
    let cutoff = (1.0 / ratio.max(1.0)).min(1.0) * 0.96;
    const HALF: isize = 8;

    for (i, slot) in out.iter_mut().enumerate() {
        let pos = i as f64 * ratio;
        let center = pos.floor() as isize;
        let frac = pos - center as f64;
        let mut acc = 0.0f64;
        let mut norm = 0.0f64;
        for tap in -HALF..HALF {
            let idx = center + tap;
            if idx < 0 || idx >= ir.len() as isize {
                continue;
            }
            let x = tap as f64 - frac;
            let wx = x * cutoff;
            let sinc = if wx.abs() < 1e-12 {
                cutoff
            } else {
                let px = std::f64::consts::PI * wx;
                cutoff * (px.sin() / px)
            };
            let u = (x + HALF as f64) / (2.0 * HALF as f64);
            let win = if (0.0..=1.0).contains(&u) {
                0.42 - 0.5 * (std::f64::consts::TAU * u).cos()
                    + 0.08 * (2.0 * std::f64::consts::TAU * u).cos()
            } else {
                0.0
            };
            let w = sinc * win;
            acc += f64::from(ir[idx as usize]) * w;
            norm += w;
        }
        // Preserve impulse energy scaling across sample-rate conversion
        let val = if norm.abs() > 1e-9 { acc / norm } else { 0.0 };
        *slot = (val * ratio.sqrt()) as f32;
    }
    out
}

/// Apply optional `decay_trim_ms` truncation with a smooth 20 ms cosine fade-out.
fn apply_decay_trim(ir: &mut Vec<f32>, decay_trim_ms: f64, sr: u32) {
    if decay_trim_ms <= 0.0 || ir.is_empty() {
        return;
    }
    let max_samples = ((decay_trim_ms * 0.001 * f64::from(sr)).round() as usize).max(16);
    if ir.len() > max_samples {
        ir.truncate(max_samples);
        let fade_len = ((0.020 * f64::from(sr)).round() as usize).min(ir.len() / 2);
        let start = ir.len() - fade_len;
        for i in 0..fade_len {
            let u = i as f64 / fade_len.max(1) as f64;
            let w = 0.5 * (1.0 + (std::f64::consts::PI * u).cos());
            ir[start + i] *= w as f32;
        }
    }
}

/// Load a mono or stereo `.wav` impulse response from disk via `hound`.
pub fn load_ir_wav(path: impl AsRef<Path>) -> anyhow::Result<(Vec<f32>, Vec<f32>, u32)> {
    let mut reader = hound::WavReader::open(path.as_ref())
        .map_err(|e| anyhow::anyhow!("open IR wav '{}': {e}", path.as_ref().display()))?;
    let spec = reader.spec();
    let ch = spec.channels.max(1) as usize;
    let raw: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => reader
            .samples::<f32>()
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| anyhow::anyhow!("read float IR wav: {e}"))?,
        hound::SampleFormat::Int => {
            let max_val = ((1i64 << (spec.bits_per_sample.saturating_sub(1).min(31))) - 1) as f32;
            reader
                .samples::<i32>()
                .map(|r| r.map(|s| s as f32 / max_val.max(1.0)))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| anyhow::anyhow!("read int IR wav: {e}"))?
        }
    };
    let frames = raw.len() / ch;
    let mut left = Vec::with_capacity(frames);
    let mut right = Vec::with_capacity(frames);
    for f in 0..frames {
        let l = raw[f * ch];
        let r = if ch >= 2 { raw[f * ch + 1] } else { l };
        left.push(if l.is_finite() { l } else { 0.0 });
        right.push(if r.is_finite() { r } else { 0.0 });
    }
    Ok((left, right, spec.sample_rate))
}

/// Generate a deterministic procedural CC0 studio impulse response for built-in presets
/// (`"builtin:studio_room"`, `"builtin:plate"`, `"builtin:cab_4x12"`).
pub fn synthesize_builtin_ir(name: &str, sr: u32) -> (Vec<f32>, Vec<f32>) {
    let sr_f = f64::from(sr.max(8_000));
    let mut rng = audio_core::SeededRng::new(0x1B0C_0042);
    match name {
        "builtin:cab_4x12" => {
            // Short 1024-sample resonant speaker cabinet IR (warm 120 Hz body + 2.8 kHz presence + 5.5 kHz rolloff)
            let len = 1024usize;
            let mut l = vec![0.0f32; len];
            let mut r = vec![0.0f32; len];
            let mut svf = ZdfSvf::new(sr_f);
            svf.set_params(4200.0, 0.35);
            for i in 0..len {
                let imp = if i == 0 {
                    1.0
                } else {
                    let t = i as f64 / sr_f;
                    (-t * 140.0).exp() * (std::f64::consts::TAU * 135.0 * t).sin() * 0.25
                        + (-t * 280.0).exp() * (std::f64::consts::TAU * 2650.0 * t).sin() * 0.14
                };
                let y = svf.process_all(imp).low as f32;
                l[i] = y;
                r[i] = y;
            }
            (l, r)
        }
        "builtin:plate" => {
            // 1.6s stereo metallic plate reverb IR (>= 16,384 samples -> triggers TwoStageFFTConvolver!)
            let len = (sr_f * 1.6).round() as usize;
            let mut l = vec![0.0f32; len];
            let mut r = vec![0.0f32; len];
            let mut lp_l = 0.0f64;
            let mut lp_r = 0.0f64;
            for i in 0..len {
                let t = i as f64 / sr_f;
                let env = (-t * 4.2).exp() * (1.0 - (-t * 120.0).exp());
                let nl = (f64::from(rng.next_f32()) * 2.0 - 1.0) * env;
                let nr = (f64::from(rng.next_f32()) * 2.0 - 1.0) * env;
                let damp = (0.35 - 0.25 * (t / 1.6).min(1.0)).clamp(0.05, 0.5);
                lp_l += damp * (nl - lp_l);
                lp_r += damp * (nr - lp_r);
                l[i] = (lp_l * 0.08) as f32;
                r[i] = (lp_r * 0.08) as f32;
            }
            (l, r)
        }
        _ => {
            // Default `"builtin:studio_room"`: 0.28s tight wooden live-room reflections
            let len = (sr_f * 0.28).round() as usize;
            let mut l = vec![0.0f32; len];
            let mut r = vec![0.0f32; len];
            let mut lp_l = 0.0f64;
            let mut lp_r = 0.0f64;
            for i in 0..len {
                let t = i as f64 / sr_f;
                let env = (-t * 18.0).exp();
                let nl = (f64::from(rng.next_f32()) * 2.0 - 1.0) * env;
                let nr = (f64::from(rng.next_f32()) * 2.0 - 1.0) * env;
                lp_l += 0.28 * (nl - lp_l);
                lp_r += 0.28 * (nr - lp_r);
                l[i] = (lp_l * 0.14) as f32;
                r[i] = (lp_r * 0.14) as f32;
            }
            if len > 12 {
                l[0] += 0.45;
                r[0] += 0.45;
            }
            (l, r)
        }
    }
}

/// Zero-Latency Partitioned FFT Stereo IR Convolver FX (`"ir_convolver"`).
pub struct IrConvolverFx {
    sample_rate: f64,
    conv_l: MonoConvolver,
    conv_r: MonoConvolver,
    ir_len: usize,
    pre_delay_l: Vec<f32>,
    pre_delay_r: Vec<f32>,
    pre_idx: usize,
    use_pre_delay: bool,
    hp_hz: f64,
    lp_hz: f64,
    hp_l: ZdfSvf,
    hp_r: ZdfSvf,
    lp_l: ZdfSvf,
    lp_r: ZdfSvf,
    stereo_width: f32,
    wet_dry: f32,
    output_gain: f32,
    // Preallocated audio-thread chunk buffers (zero alloc during `process_in_place`)
    in_l: Vec<f32>,
    in_r: Vec<f32>,
    wet_l: Vec<f32>,
    wet_r: Vec<f32>,
}

impl IrConvolverFx {
    /// Load an IR from disk (or `"builtin:studio_room"` / `"builtin:plate"` / `"builtin:cab_4x12"`).
    pub fn from_asset(
        asset_path: &str,
        host_sample_rate: u32,
        params: &BTreeMap<String, f64>,
    ) -> anyhow::Result<Self> {
        let (ir_l, ir_r, ir_sr) = if asset_path.starts_with("builtin:") {
            let (l, r) = synthesize_builtin_ir(asset_path, host_sample_rate);
            (l, r, host_sample_rate)
        } else {
            load_ir_wav(asset_path)?
        };
        Self::from_ir_buffers(&ir_l, &ir_r, ir_sr, host_sample_rate, params)
    }

    /// Build from raw stereo IR slices (automatically resamples `ir_sr -> host_sample_rate`,
    /// applies optional `decay_trim_ms`, and selects `FFTConvolver` vs `TwoStageFFTConvolver`).
    pub fn from_ir_buffers(
        ir_l: &[f32],
        ir_r: &[f32],
        ir_sample_rate: u32,
        host_sample_rate: u32,
        params: &BTreeMap<String, f64>,
    ) -> anyhow::Result<Self> {
        let sr = host_sample_rate.max(8_000);
        let sr_f = f64::from(sr);
        let mut l = resample_ir_offline(ir_l, ir_sample_rate, sr);
        let mut r = resample_ir_offline(ir_r, ir_sample_rate, sr);

        let decay_trim_ms = params.get("decay_trim_ms").copied().unwrap_or(0.0);
        apply_decay_trim(&mut l, decay_trim_ms, sr);
        apply_decay_trim(&mut r, decay_trim_ms, sr);

        let ir_len = l.len().max(r.len());
        let conv_l = MonoConvolver::new(&l)?;
        let conv_r = MonoConvolver::new(&r)?;

        let pre_delay_ms = params
            .get("pre_delay_ms")
            .or_else(|| params.get("predelay_ms"))
            .copied()
            .unwrap_or(0.0)
            .clamp(0.0, 250.0);
        let pre_frames = (pre_delay_ms * 0.001 * sr_f).round() as usize;
        let use_pre_delay = pre_frames > 0;
        let pre_len = pre_frames.max(1);

        let hp_hz = params
            .get("hp_hz")
            .copied()
            .unwrap_or(0.0)
            .clamp(0.0, 2000.0);
        let lp_hz = params
            .get("lp_hz")
            .copied()
            .unwrap_or(sr_f * 0.46)
            .clamp(400.0, sr_f * 0.47);
        let stereo_width = params
            .get("stereo_width")
            .copied()
            .unwrap_or(1.0)
            .clamp(0.0, 2.0) as f32;
        let wet_dry = params
            .get("wet_dry")
            .or_else(|| params.get("mix"))
            .copied()
            .unwrap_or(1.0)
            .clamp(0.0, 1.0) as f32;
        let output_db = params
            .get("output_db")
            .copied()
            .unwrap_or(0.0)
            .clamp(-24.0, 24.0) as f32;

        let mut hp_l = ZdfSvf::new(sr_f);
        let mut hp_r = ZdfSvf::new(sr_f);
        let mut lp_l = ZdfSvf::new(sr_f);
        let mut lp_r = ZdfSvf::new(sr_f);
        if hp_hz >= 15.0 {
            hp_l.set_params(hp_hz, 0.29);
            hp_r.set_params(hp_hz, 0.29);
        }
        lp_l.set_params(lp_hz, 0.29);
        lp_r.set_params(lp_hz, 0.29);

        Ok(Self {
            sample_rate: sr_f,
            conv_l,
            conv_r,
            ir_len,
            pre_delay_l: vec![0.0; pre_len],
            pre_delay_r: vec![0.0; pre_len],
            pre_idx: 0,
            use_pre_delay,
            hp_hz,
            lp_hz,
            hp_l,
            hp_r,
            lp_l,
            lp_r,
            stereo_width,
            wet_dry,
            output_gain: 10.0f32.powf(output_db / 20.0),
            in_l: vec![0.0; CONV_BLOCK_SIZE],
            in_r: vec![0.0; CONV_BLOCK_SIZE],
            wet_l: vec![0.0; CONV_BLOCK_SIZE],
            wet_r: vec![0.0; CONV_BLOCK_SIZE],
        })
    }

    pub fn engine_kind(&self) -> ConvolverEngineKind {
        self.conv_l.kind()
    }

    pub fn ir_len(&self) -> usize {
        self.ir_len
    }
}

impl TrackFx for IrConvolverFx {
    fn process_in_place(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        _sidechain: Option<(&[f32], &[f32])>,
    ) {
        let total = left.len().min(right.len());
        let dry_w = 1.0 - self.wet_dry;
        let wet_w = self.wet_dry * self.output_gain;
        let use_hp = self.hp_hz >= 15.0;
        let use_lp = self.lp_hz < self.sample_rate * 0.44;
        if use_hp {
            self.hp_l.set_params(self.hp_hz, 0.29);
            self.hp_r.set_params(self.hp_hz, 0.29);
        }
        if use_lp {
            self.lp_l.set_params(self.lp_hz, 0.29);
            self.lp_r.set_params(self.lp_hz, 0.29);
        }

        let mut offset = 0usize;
        while offset < total {
            let chunk = CONV_BLOCK_SIZE.min(total - offset);
            if self.use_pre_delay {
                let pre_len = self.pre_delay_l.len();
                for i in 0..chunk {
                    self.in_l[i] = self.pre_delay_l[self.pre_idx];
                    self.in_r[i] = self.pre_delay_r[self.pre_idx];
                    self.pre_delay_l[self.pre_idx] = left[offset + i];
                    self.pre_delay_r[self.pre_idx] = right[offset + i];
                    self.pre_idx = (self.pre_idx + 1) % pre_len;
                }
            } else {
                self.in_l[..chunk].copy_from_slice(&left[offset..offset + chunk]);
                self.in_r[..chunk].copy_from_slice(&right[offset..offset + chunk]);
            }

            self.conv_l
                .process(&self.in_l[..chunk], &mut self.wet_l[..chunk]);
            self.conv_r
                .process(&self.in_r[..chunk], &mut self.wet_r[..chunk]);

            for i in 0..chunk {
                let mut wl = f64::from(self.wet_l[i]);
                let mut wr = f64::from(self.wet_r[i]);

                // Abbey Road wet HPF/LPF sculpting
                if use_hp {
                    wl = self.hp_l.process_all(wl).high;
                    wr = self.hp_r.process_all(wr).high;
                }
                if use_lp {
                    wl = self.lp_l.process_all(wl).low;
                    wr = self.lp_r.process_all(wr).low;
                }

                // Mid/Side stereo width sculpting on wet tail
                let mut wl32 = wl as f32;
                let mut wr32 = wr as f32;
                if (self.stereo_width - 1.0).abs() > 1e-4 {
                    let mid = 0.5 * (wl32 + wr32);
                    let side = 0.5 * (wl32 - wr32) * self.stereo_width;
                    wl32 = mid + side;
                    wr32 = mid - side;
                }

                let yl = left[offset + i] * dry_w + wl32 * wet_w;
                let yr = right[offset + i] * dry_w + wr32 * wet_w;
                left[offset + i] = if yl.is_finite() { yl } else { 0.0 };
                right[offset + i] = if yr.is_finite() { yr } else { 0.0 };
            }

            offset += chunk;
        }
    }

    fn set_param(&mut self, param_id: &str, value: f64) -> bool {
        if !value.is_finite() {
            return false;
        }
        match param_id {
            "wet_dry" | "mix" => self.wet_dry = value.clamp(0.0, 1.0) as f32,
            "stereo_width" => self.stereo_width = value.clamp(0.0, 2.0) as f32,
            "hp_hz" => self.hp_hz = value.clamp(0.0, 2000.0),
            "lp_hz" => self.lp_hz = value.clamp(400.0, self.sample_rate * 0.47),
            "output_db" => {
                self.output_gain = 10.0f32.powf((value.clamp(-24.0, 24.0) as f32) / 20.0)
            }
            _ => return false,
        }
        true
    }
}

/// Build `IrConvolverFx` from an `FxSlot` (`slot.asset_path` = `.wav` file or `"builtin:studio_room"` / `"builtin:plate"` / `"builtin:cab_4x12"`).
pub fn build_convolver_fx(slot: &FxSlot, sample_rate: u32) -> Option<Box<dyn TrackFx>> {
    let asset = slot.asset_path.as_deref().unwrap_or("builtin:studio_room");
    match IrConvolverFx::from_asset(asset, sample_rate, &slot.params) {
        Ok(fx) => Some(Box::new(fx)),
        Err(e) => {
            eprintln!(
                "[audio-synths] IrConvolverFx slot '{}' failed to load IR '{}': {e}",
                slot.id, asset
            );
            None
        }
    }
}
