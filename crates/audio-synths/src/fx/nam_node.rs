//! Milestone 3 Pure-Rust Neural Amp Modeler (`nam-rs 0.5.1`, MIT) Hardware Capture FX
//! (`fx_kind: "nam_capture"` | `"nam"`).
//!
//! Features:
//! - Dual-mono stereo inference (`Model` built & prewarmed off the audio thread)
//! - Mandatory sample-rate guard (`model.expected_sample_rate()`) with zero-alloc
//!   windowed-sinc streaming resampling whenever `host_sr != expected_sr` (e.g., 48k ↔ 44.1k)
//! - Automatic 15 Hz DC blocker post-model
//! - Input/output dBu & loudness calibration + `includes_cab()` MCP inspection metadata
//! - NAM A2 `SlimmableContainer` `slim_ratio` (`0.0..=1.0`) quality/CPU knob
//! - Zero heap allocations on the audio path (`process_in_place`).

use std::collections::BTreeMap;
use std::path::Path;

use audio_core::{FxSlot, TrackFx};
use nam_rs::{Model, NamModel};
use serde::{Deserialize, Serialize};

const CHUNK_FRAMES: usize = 256;

/// Structured metadata extracted from a `.nam` file for MCP/agent inspection.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NamCaptureMetadata {
    pub expected_sample_rate: f64,
    pub includes_cab: Option<bool>,
    pub loudness_lufs: Option<f32>,
    pub input_level_dbu: Option<f32>,
    pub output_level_dbu: Option<f32>,
    pub receptive_field: usize,
    pub is_slimmable: bool,
    pub slimmable_submodels: usize,
}

/// Inspect a `.nam` file on disk without running audio inference.
pub fn inspect_nam_file(path: impl AsRef<Path>) -> anyhow::Result<NamCaptureMetadata> {
    let nam = NamModel::from_file(path.as_ref())
        .map_err(|e| anyhow::anyhow!("failed to parse .nam file: {e}"))?;
    inspect_nam_model(&nam)
}

/// Extract structured metadata from an already-parsed `NamModel`.
pub fn inspect_nam_model(nam: &NamModel) -> anyhow::Result<NamCaptureMetadata> {
    let model =
        Model::from_nam(nam).map_err(|e| anyhow::anyhow!("failed to build NAM model: {e}"))?;
    let (is_slimmable, slimmable_submodels) = match model.as_slimmable() {
        Some(s) => (true, s.len()),
        None => (false, 1),
    };
    Ok(NamCaptureMetadata {
        expected_sample_rate: nam.expected_sample_rate(),
        includes_cab: nam.includes_cab(),
        loudness_lufs: nam.loudness(),
        input_level_dbu: nam.input_level_dbu(),
        output_level_dbu: nam.output_level_dbu(),
        receptive_field: model.receptive_field(),
        is_slimmable,
        slimmable_submodels,
    })
}

/// Zero-allocation streaming windowed-sinc sample-rate converter (16-tap Blackman-Harris sinc).
/// Preallocates history ring on construction so `process()` performs zero heap allocations.
struct StreamingSincResampler {
    ratio_in_per_out: f64,
    /// Continuous fractional input position relative to the start of `hist`.
    read_pos: f64,
    hist: Vec<f32>,
    valid_len: usize,
}

impl StreamingSincResampler {
    const HALF_TAPS: usize = 8;

    fn new(src_sr: f64, dst_sr: f64, max_in_chunk: usize) -> Self {
        let ratio = (src_sr / dst_sr).clamp(0.125, 8.0);
        let cap = max_in_chunk + Self::HALF_TAPS * 4 + 64;
        Self {
            ratio_in_per_out: ratio,
            read_pos: Self::HALF_TAPS as f64,
            hist: vec![0.0; cap],
            valid_len: Self::HALF_TAPS * 2,
        }
    }

    /// Resample `input` into `out` (returning exact number of output frames produced).
    /// Zero heap allocations!
    fn process(&mut self, input: &[f32], out: &mut [f32]) -> usize {
        if input.is_empty() {
            return 0;
        }
        // Append input into preallocated history buffer
        let space = self.hist.len().saturating_sub(self.valid_len);
        let to_copy = input.len().min(space);
        self.hist[self.valid_len..self.valid_len + to_copy].copy_from_slice(&input[..to_copy]);
        self.valid_len += to_copy;

        let cutoff = (1.0 / self.ratio_in_per_out.max(1.0)).min(1.0) * 0.96;
        let max_readable = (self.valid_len as f64) - (Self::HALF_TAPS as f64) - 1.0;
        let mut produced = 0usize;

        while self.read_pos < max_readable && produced < out.len() {
            let center = self.read_pos.floor() as isize;
            let frac = self.read_pos - center as f64;
            let mut acc = 0.0f64;
            let mut norm = 0.0f64;
            let half = Self::HALF_TAPS as isize;
            for tap in -half..half {
                let idx = (center + tap).clamp(0, (self.valid_len - 1) as isize) as usize;
                let x = tap as f64 - frac;
                let wx = x * cutoff;
                let sinc = if wx.abs() < 1e-12 {
                    cutoff
                } else {
                    let px = std::f64::consts::PI * wx;
                    cutoff * (px.sin() / px)
                };
                // Blackman window over [-HALF_TAPS, +HALF_TAPS)
                let u = (x + Self::HALF_TAPS as f64) / (2.0 * Self::HALF_TAPS as f64);
                let win = if (0.0..=1.0).contains(&u) {
                    0.42 - 0.5 * (std::f64::consts::TAU * u).cos()
                        + 0.08 * (2.0 * std::f64::consts::TAU * u).cos()
                } else {
                    0.0
                };
                let w = sinc * win;
                acc += f64::from(self.hist[idx]) * w;
                norm += w;
            }
            out[produced] = if norm.abs() > 1e-9 {
                (acc / norm) as f32
            } else {
                0.0
            };
            produced += 1;
            self.read_pos += self.ratio_in_per_out;
        }

        // Shift consumed history left so buffer never overflows (zero alloc!)
        let keep_start = (self.read_pos.floor() as usize).saturating_sub(Self::HALF_TAPS);
        if keep_start > 0 && keep_start < self.valid_len {
            self.hist.copy_within(keep_start..self.valid_len, 0);
            self.valid_len -= keep_start;
            self.read_pos -= keep_start as f64;
        }
        produced
    }
}

/// 1st-order 15 Hz DC blocker (`y[n] = x[n] - x[n-1] + R * y[n-1]`).
#[derive(Clone, Copy)]
struct DcBlocker15Hz {
    r: f64,
    x1: f64,
    y1: f64,
}

impl DcBlocker15Hz {
    fn new(sr: f64) -> Self {
        let r = (1.0 - std::f64::consts::TAU * 15.0 / sr.max(8_000.0)).clamp(0.95, 0.9999);
        Self {
            r,
            x1: 0.0,
            y1: 0.0,
        }
    }

    #[inline(always)]
    fn tick(&mut self, x: f64) -> f64 {
        let y = x - self.x1 + self.r * self.y1;
        self.x1 = x;
        self.y1 = y;
        y
    }
}

/// Pure-Rust Dual-Mono Neural Amp Modeler (`nam-rs`) Track/Bus FX node.
pub struct NamCaptureFx {
    model_l: Model,
    model_r: Model,
    metadata: NamCaptureMetadata,
    input_gain: f32,
    output_gain: f32,
    cal_gain: f32,
    mix: f32,
    dc_l: DcBlocker15Hz,
    dc_r: DcBlocker15Hz,
    // Optional sample-rate guard resamplers (host_sr <-> model_sr)
    needs_resample: bool,
    up_l: Option<StreamingSincResampler>,
    up_r: Option<StreamingSincResampler>,
    down_l: Option<StreamingSincResampler>,
    down_r: Option<StreamingSincResampler>,
    // Preallocated audio-thread scratch buffers (zero heap allocations during `process_in_place`)
    work_l: Vec<f32>,
    work_r: Vec<f32>,
    resamp_l: Vec<f32>,
    resamp_r: Vec<f32>,
    out_l: Vec<f32>,
    out_r: Vec<f32>,
    fifo_l: Vec<f32>,
    fifo_r: Vec<f32>,
    fifo_read_l: usize,
    fifo_len_l: usize,
    fifo_read_r: usize,
    fifo_len_r: usize,
}

impl NamCaptureFx {
    /// Load a `.nam` capture from disk and prepare dual-mono prewarmed models off the audio thread.
    pub fn from_file(
        path: impl AsRef<Path>,
        host_sample_rate: u32,
        params: &BTreeMap<String, f64>,
    ) -> anyhow::Result<Self> {
        let nam = NamModel::from_file(path.as_ref())
            .map_err(|e| anyhow::anyhow!("load NAM file '{}': {e}", path.as_ref().display()))?;
        Self::from_nam_model(&nam, host_sample_rate, params)
    }

    /// Build from an already-parsed `NamModel` (also used by unit tests with inline JSON captures).
    pub fn from_nam_model(
        nam: &NamModel,
        host_sample_rate: u32,
        params: &BTreeMap<String, f64>,
    ) -> anyhow::Result<Self> {
        let mut model_l =
            Model::from_nam(nam).map_err(|e| anyhow::anyhow!("build NAM model L: {e}"))?;
        let mut model_r =
            Model::from_nam(nam).map_err(|e| anyhow::anyhow!("build NAM model R: {e}"))?;

        let slim_ratio = params
            .get("slim_ratio")
            .copied()
            .unwrap_or(1.0)
            .clamp(0.0, 1.0) as f32;
        if let Some(s) = model_l.as_slimmable_mut() {
            s.set_slim_size(slim_ratio);
        }
        if let Some(s) = model_r.as_slimmable_mut() {
            s.set_slim_size(slim_ratio);
        }

        let (is_slimmable, slimmable_submodels) = match model_l.as_slimmable() {
            Some(s) => (true, s.len()),
            None => (false, 1),
        };
        let expected_sr = {
            let r = nam.expected_sample_rate();
            if r.is_finite() && r >= 8_000.0 {
                r
            } else {
                48_000.0
            }
        };
        let metadata = NamCaptureMetadata {
            expected_sample_rate: expected_sr,
            includes_cab: nam.includes_cab(),
            loudness_lufs: nam.loudness(),
            input_level_dbu: nam.input_level_dbu(),
            output_level_dbu: nam.output_level_dbu(),
            receptive_field: model_l.receptive_field(),
            is_slimmable,
            slimmable_submodels,
        };

        let host_sr = f64::from(host_sample_rate.max(8_000));
        let input_db = params
            .get("input_db")
            .copied()
            .unwrap_or(0.0)
            .clamp(-24.0, 24.0) as f32;
        let output_db = params
            .get("output_db")
            .copied()
            .unwrap_or(0.0)
            .clamp(-24.0, 24.0) as f32;
        let normalize_loudness = params.get("normalize_loudness").copied().unwrap_or(1.0) >= 0.5;
        let cal_db = if normalize_loudness {
            metadata
                .loudness_lufs
                .map(|l| (-18.0 - l).clamp(-18.0, 18.0))
                .unwrap_or(0.0)
        } else {
            0.0
        };
        let mix = params.get("mix").copied().unwrap_or(1.0).clamp(0.0, 1.0) as f32;

        let needs_resample = (expected_sr - host_sr).abs() > 1.0;
        let max_resamp_len = ((CHUNK_FRAMES as f64
            * (expected_sr / host_sr).max(host_sr / expected_sr))
        .ceil() as usize)
            + 64;

        let (up_l, up_r, down_l, down_r) = if needs_resample {
            (
                Some(StreamingSincResampler::new(
                    host_sr,
                    expected_sr,
                    CHUNK_FRAMES,
                )),
                Some(StreamingSincResampler::new(
                    host_sr,
                    expected_sr,
                    CHUNK_FRAMES,
                )),
                Some(StreamingSincResampler::new(
                    expected_sr,
                    host_sr,
                    max_resamp_len,
                )),
                Some(StreamingSincResampler::new(
                    expected_sr,
                    host_sr,
                    max_resamp_len,
                )),
            )
        } else {
            (None, None, None, None)
        };

        let fifo_cap = (max_resamp_len * 4).next_power_of_two();
        let fifo_cushion = if needs_resample { 16 } else { 0 };
        Ok(Self {
            model_l,
            model_r,
            metadata,
            input_gain: 10.0f32.powf(input_db / 20.0),
            output_gain: 10.0f32.powf(output_db / 20.0),
            cal_gain: 10.0f32.powf(cal_db / 20.0),
            mix,
            dc_l: DcBlocker15Hz::new(host_sr),
            dc_r: DcBlocker15Hz::new(host_sr),
            needs_resample,
            up_l,
            up_r,
            down_l,
            down_r,
            work_l: vec![0.0; CHUNK_FRAMES],
            work_r: vec![0.0; CHUNK_FRAMES],
            resamp_l: vec![0.0; max_resamp_len],
            resamp_r: vec![0.0; max_resamp_len],
            out_l: vec![0.0; max_resamp_len],
            out_r: vec![0.0; max_resamp_len],
            fifo_l: vec![0.0; fifo_cap],
            fifo_r: vec![0.0; fifo_cap],
            fifo_read_l: 0,
            fifo_len_l: fifo_cushion,
            fifo_read_r: 0,
            fifo_len_r: fifo_cushion,
        })
    }

    pub fn metadata(&self) -> &NamCaptureMetadata {
        &self.metadata
    }

    pub fn is_resampling(&self) -> bool {
        self.needs_resample
    }
}

impl TrackFx for NamCaptureFx {
    fn process_in_place(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        _sidechain: Option<(&[f32], &[f32])>,
    ) {
        let total = left.len().min(right.len());
        let out_scale = self.output_gain * self.cal_gain;
        let dry_w = 1.0 - self.mix;
        let wet_w = self.mix;

        let mut offset = 0usize;
        while offset < total {
            let chunk = CHUNK_FRAMES.min(total - offset);
            for i in 0..chunk {
                self.work_l[i] = left[offset + i] * self.input_gain;
                self.work_r[i] = right[offset + i] * self.input_gain;
            }

            if self.needs_resample {
                let (Some(up_l), Some(up_r), Some(down_l), Some(down_r)) = (
                    self.up_l.as_mut(),
                    self.up_r.as_mut(),
                    self.down_l.as_mut(),
                    self.down_r.as_mut(),
                ) else {
                    break;
                };
                let n_mid_l = up_l.process(&self.work_l[..chunk], &mut self.resamp_l);
                let n_mid_r = up_r.process(&self.work_r[..chunk], &mut self.resamp_r);
                self.model_l.process_buffer(&mut self.resamp_l[..n_mid_l]);
                self.model_r.process_buffer(&mut self.resamp_r[..n_mid_r]);
                let n_out_l = down_l.process(&self.resamp_l[..n_mid_l], &mut self.out_l);
                let n_out_r = down_r.process(&self.resamp_r[..n_mid_r], &mut self.out_r);

                let mask = self.fifo_l.len() - 1;
                for &s in &self.out_l[..n_out_l] {
                    if self.fifo_len_l < self.fifo_l.len() {
                        let w = (self.fifo_read_l + self.fifo_len_l) & mask;
                        self.fifo_l[w] = s;
                        self.fifo_len_l += 1;
                    }
                }
                for &s in &self.out_r[..n_out_r] {
                    if self.fifo_len_r < self.fifo_r.len() {
                        let w = (self.fifo_read_r + self.fifo_len_r) & mask;
                        self.fifo_r[w] = s;
                        self.fifo_len_r += 1;
                    }
                }

                for i in 0..chunk {
                    let wl = if self.fifo_len_l > 0 {
                        let v = self.fifo_l[self.fifo_read_l];
                        self.fifo_read_l = (self.fifo_read_l + 1) & mask;
                        self.fifo_len_l -= 1;
                        v
                    } else {
                        0.0
                    };
                    let wr = if self.fifo_len_r > 0 {
                        let v = self.fifo_r[self.fifo_read_r];
                        self.fifo_read_r = (self.fifo_read_r + 1) & mask;
                        self.fifo_len_r -= 1;
                        v
                    } else {
                        0.0
                    };
                    let dl = self.dc_l.tick(f64::from(wl)) as f32 * out_scale;
                    let dr = self.dc_r.tick(f64::from(wr)) as f32 * out_scale;
                    let yl = left[offset + i] * dry_w + dl * wet_w;
                    let yr = right[offset + i] * dry_w + dr * wet_w;
                    left[offset + i] = if yl.is_finite() { yl } else { 0.0 };
                    right[offset + i] = if yr.is_finite() { yr } else { 0.0 };
                }
            } else {
                self.model_l.process_buffer(&mut self.work_l[..chunk]);
                self.model_r.process_buffer(&mut self.work_r[..chunk]);
                for i in 0..chunk {
                    let dl = self.dc_l.tick(f64::from(self.work_l[i])) as f32 * out_scale;
                    let dr = self.dc_r.tick(f64::from(self.work_r[i])) as f32 * out_scale;
                    let yl = left[offset + i] * dry_w + dl * wet_w;
                    let yr = right[offset + i] * dry_w + dr * wet_w;
                    left[offset + i] = if yl.is_finite() { yl } else { 0.0 };
                    right[offset + i] = if yr.is_finite() { yr } else { 0.0 };
                }
            }

            offset += chunk;
        }
    }

    fn set_param(&mut self, param_id: &str, value: f64) -> bool {
        if !value.is_finite() {
            return false;
        }
        match param_id {
            "input_db" => self.input_gain = 10.0f32.powf((value.clamp(-24.0, 24.0) as f32) / 20.0),
            "output_db" => {
                self.output_gain = 10.0f32.powf((value.clamp(-24.0, 24.0) as f32) / 20.0)
            }
            "mix" | "wet_dry" => self.mix = value.clamp(0.0, 1.0) as f32,
            "slim_ratio" => {
                let r = value.clamp(0.0, 1.0) as f32;
                if let Some(s) = self.model_l.as_slimmable_mut() {
                    s.set_slim_size(r);
                }
                if let Some(s) = self.model_r.as_slimmable_mut() {
                    s.set_slim_size(r);
                }
            }
            _ => return false,
        }
        true
    }
}

/// Build `NamCaptureFx` from an `FxSlot` (`slot.asset_path` points to a `.nam` file).
pub fn build_nam_fx(slot: &FxSlot, sample_rate: u32) -> Option<Box<dyn TrackFx>> {
    let Some(path) = slot.asset_path.as_deref() else {
        eprintln!(
            "[audio-synths] NamCaptureFx slot '{}' missing asset_path",
            slot.id
        );
        return None;
    };
    match NamCaptureFx::from_file(path, sample_rate, &slot.params) {
        Ok(fx) => Some(Box::new(fx)),
        Err(e) => {
            eprintln!(
                "[audio-synths] NamCaptureFx slot '{}' failed to load '{}': {e}",
                slot.id, path
            );
            None
        }
    }
}
