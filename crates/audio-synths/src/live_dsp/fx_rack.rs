//! Built-in `fundsp 0.23` Track/Bus FX Rack + Latency-Aligned Sidechain Compressor.
//!
//! Supported `FxSlot.kind` values:
//! - `"sidechain_comp"` (ducking compressor keyed by another track's PCM buffer!)
//! - `"reverb"` (`fundsp::hacker32::reverb_stereo` studio reverb)
//! - `"chorus"` (`fundsp::hacker32::chorus` stereo modulator)
//! - `"delay"` (stereo ping-pong feedback delay)
//! - `"distortion"` (ADAA asymmetric Multidrive)
//! - `"lowpass"` / `"highpass"` (2-pole Cytomic SVF)
//! - `"eq3"` (low / mid / high tilt + bell)

use audio_core::{FxSlot, TrackFx};
use fundsp::prelude32::{chorus, reverb_stereo, AudioUnit};

use crate::primitives::AdaaMultidrive;

/// Concrete `TrackFx` implementation wired into `audio-core`'s offline renderer.
pub fn build_fx_from_slot(slot: &FxSlot, sample_rate: u32) -> Option<Box<dyn TrackFx>> {
    if slot.bypassed {
        return None;
    }
    let sr = f64::from(sample_rate.max(8_000));
    match slot.kind.trim().to_ascii_lowercase().as_str() {
        "sidechain_comp" | "sidechain" | "compressor" => {
            Some(Box::new(SidechainCompressorFx::new(slot, sample_rate)))
        }
        "reverb" => {
            let room = slot
                .params
                .get("room_size")
                .copied()
                .unwrap_or(22.0)
                .clamp(5.0, 50.0);
            let time = slot
                .params
                .get("time_s")
                .copied()
                .unwrap_or(2.6)
                .clamp(0.2, 10.0);
            let mix = slot
                .params
                .get("mix")
                .copied()
                .unwrap_or(0.25)
                .clamp(0.0, 1.0) as f32;
            let damp_hz = slot
                .params
                .get("damp_hz")
                .copied()
                .unwrap_or(3800.0)
                .clamp(800.0, 16_000.0) as f32;
            let hp_hz = slot
                .params
                .get("hp_hz")
                .copied()
                .unwrap_or(180.0)
                .clamp(20.0, 1200.0) as f32;
            let predelay_ms = slot
                .params
                .get("predelay_ms")
                .copied()
                .unwrap_or(20.0)
                .clamp(0.0, 120.0) as f32;
            let mut unit = Box::new(reverb_stereo(room as f32, time as f32, 0.45));
            unit.set_sample_rate(sr);
            Some(Box::new(ValhallaReverbFx::new(
                unit,
                sample_rate,
                mix,
                damp_hz,
                hp_hz,
                predelay_ms,
            )))
        }
        "tape_glue" | "bus_glue" | "tape" => Some(Box::new(TapeGlueFx::new(slot, sample_rate))),
        "eq3" | "baxandall" => Some(Box::new(Eq3BaxandallFx::new(slot, sample_rate))),
        "air_exciter" | "silk_air" | "exciter" => {
            Some(Box::new(AirExciterFx::new(slot, sample_rate)))
        }
        "master_bus" | "studio_master" => Some(Box::new(MasterBusFx::new(slot, sample_rate))),
        "aw_console8_ch" | "aw_console8" | "console8_ch" | "console8" | "aw_console8_bus"
        | "console8_bus" | "aw_totape" | "totape" | "totape6" | "totape9" | "aw_density"
        | "density" | "aw_purest_drive" | "purest_drive" | "aw_galactic" | "galactic" => {
            crate::fx::build_airwindows_fx(slot, sample_rate)
        }
        "tp_limiter" | "true_peak_limiter" | "brickwall_limiter" | "dynamic_eq3"
        | "multiband_dyn_eq" | "dyn_eq" => crate::fx::build_mastering_fx(slot, sample_rate),
        "nam_capture" | "nam" => crate::fx::build_nam_fx(slot, sample_rate),
        "ir_convolver" | "convolver" | "ir" => crate::fx::build_convolver_fx(slot, sample_rate),
        "chorus" => {
            let mix = slot
                .params
                .get("mix")
                .copied()
                .unwrap_or(0.35)
                .clamp(0.0, 1.0) as f32;
            let sep = slot
                .params
                .get("depth")
                .copied()
                .unwrap_or(0.008)
                .clamp(0.001, 0.025) as f32;
            let var = slot
                .params
                .get("rate")
                .copied()
                .unwrap_or(0.004)
                .clamp(0.0005, 0.015) as f32;
            let mut unit_l = Box::new(chorus(11, sep, var, 0.5));
            let mut unit_r = Box::new(chorus(29, sep * 1.12, var * 1.05, 0.5));
            unit_l.set_sample_rate(sr);
            unit_r.set_sample_rate(sr);
            Some(Box::new(DualMonoFundspFx {
                unit_l,
                unit_r,
                mix,
            }))
        }
        "delay" => Some(Box::new(StereoDelayFx::new(slot, sample_rate))),
        "distortion" | "multidrive" => Some(Box::new(MultidriveFx::new(slot, sr))),
        "lowpass" | "highpass" => Some(Box::new(FilterFx::new(
            slot,
            sr,
            slot.kind.eq_ignore_ascii_case("highpass"),
        ))),
        _ => None,
    }
}

/// Mk1.1 Valhalla-Style Studio Reverb: wraps `reverb_stereo` with stereo pre-delay,
/// mud-clearing wet HPF (180 Hz default), and warm 2-pole wet LPF damping (3.8 kHz default)
/// so reverb tails bloom dark and velvety with zero metallic 80's digital ring!
struct ValhallaReverbFx {
    unit: Box<dyn AudioUnit>,
    mix: f32,
    lp_a: f32,
    hp_a: f32,
    pre_l: Vec<f32>,
    pre_r: Vec<f32>,
    pre_idx: usize,
    lp_l1: f32,
    lp_l2: f32,
    lp_r1: f32,
    lp_r2: f32,
    hp_l: f32,
    hp_r: f32,
}

impl ValhallaReverbFx {
    fn new(
        unit: Box<dyn AudioUnit>,
        sample_rate: u32,
        mix: f32,
        damp_hz: f32,
        hp_hz: f32,
        predelay_ms: f32,
    ) -> Self {
        let sr = sample_rate.max(8_000) as f32;
        let pre_len = ((predelay_ms * 0.001 * sr).round() as usize).max(1);
        let lp_a = (1.0 - (-std::f32::consts::TAU * damp_hz.clamp(600.0, sr * 0.42) / sr).exp())
            .clamp(0.005, 0.99);
        let hp_a = (1.0 - (-std::f32::consts::TAU * hp_hz.clamp(20.0, 2000.0) / sr).exp())
            .clamp(0.001, 0.5);
        Self {
            unit,
            mix,
            lp_a,
            hp_a,
            pre_l: vec![0.0; pre_len],
            pre_r: vec![0.0; pre_len],
            pre_idx: 0,
            lp_l1: 0.0,
            lp_l2: 0.0,
            lp_r1: 0.0,
            lp_r2: 0.0,
            hp_l: 0.0,
            hp_r: 0.0,
        }
    }
}

impl TrackFx for ValhallaReverbFx {
    fn process_in_place(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        _sidechain: Option<(&[f32], &[f32])>,
    ) {
        let dry = 1.0 - self.mix * 0.55;
        let wet = self.mix;
        let pre_len = self.pre_l.len();
        for i in 0..left.len().min(right.len()) {
            let in_l = left[i];
            let in_r = right[i];
            let dl = self.pre_l[self.pre_idx];
            let dr = self.pre_r[self.pre_idx];
            self.pre_l[self.pre_idx] = in_l;
            self.pre_r[self.pre_idx] = in_r;
            self.pre_idx = (self.pre_idx + 1) % pre_len;

            let mut out = [0.0f32; 2];
            self.unit.tick(&[dl, dr], &mut out);
            let raw_l = if out[0].is_finite() { out[0] } else { 0.0 };
            let raw_r = if out[1].is_finite() { out[1] } else { 0.0 };

            // Wet HPF (clears low-end mud from tail)
            self.hp_l += self.hp_a * (raw_l - self.hp_l);
            self.hp_r += self.hp_a * (raw_r - self.hp_r);
            let h_l = raw_l - self.hp_l;
            let h_r = raw_r - self.hp_r;

            // 2-pole warm wet damping LPF (silky Valhalla dark tail)
            self.lp_l1 += self.lp_a * (h_l - self.lp_l1);
            self.lp_l2 += self.lp_a * (self.lp_l1 - self.lp_l2);
            self.lp_r1 += self.lp_a * (h_r - self.lp_r1);
            self.lp_r2 += self.lp_a * (self.lp_r1 - self.lp_r2);

            left[i] = in_l * dry + self.lp_l2 * wet;
            right[i] = in_r * dry + self.lp_r2 * wet;
        }
    }
}

/// Mk1.1+ Analog Tape & Optical Bus Glue FX (`"tape_glue"` / `"bus_glue"`):
/// 2x oversampled ADAA1 saturation + gentle 2.2:1 program-dependent glue + silk HF polish.
struct TapeGlueFx {
    drive: f32,
    threshold: f32,
    ratio: f32,
    makeup: f32,
    att_a: f32,
    rel_a: f32,
    lp_a: f32,
    env: f32,
    lp_l: f32,
    lp_r: f32,
    quality: crate::primitives::OversampleQuality,
    os_l: crate::primitives::Oversampler2x,
    os_r: crate::primitives::Oversampler2x,
    adaa_l: crate::primitives::Adaa1Tanh,
    adaa_r: crate::primitives::Adaa1Tanh,
}

impl TapeGlueFx {
    fn new(slot: &FxSlot, sample_rate: u32) -> Self {
        let sr = sample_rate.max(8_000) as f32;
        let drive = slot
            .params
            .get("drive")
            .copied()
            .unwrap_or(0.32)
            .clamp(0.0, 2.0) as f32;
        let thresh_db = slot
            .params
            .get("threshold_db")
            .copied()
            .unwrap_or(-14.0)
            .clamp(-36.0, -1.0) as f32;
        let ratio = slot
            .params
            .get("ratio")
            .copied()
            .unwrap_or(2.2)
            .clamp(1.0, 8.0) as f32;
        let makeup_db = slot
            .params
            .get("makeup_db")
            .copied()
            .unwrap_or(1.2)
            .clamp(-6.0, 12.0) as f32;
        let warmth_hz = slot
            .params
            .get("warmth_lp_hz")
            .copied()
            .unwrap_or(11_500.0)
            .clamp(2500.0, 20_000.0) as f32;
        let quality = slot
            .params
            .get("quality")
            .copied()
            .map(crate::primitives::OversampleQuality::from_param)
            .unwrap_or(crate::primitives::OversampleQuality::Studio);
        Self {
            drive,
            threshold: 10.0f32.powf(thresh_db / 20.0),
            ratio,
            makeup: 10.0f32.powf(makeup_db / 20.0),
            att_a: 1.0 - (-1.0 / (0.018 * sr)).exp(),
            rel_a: 1.0 - (-1.0 / (0.180 * sr)).exp(),
            lp_a: (1.0 - (-std::f32::consts::TAU * warmth_hz.min(sr * 0.44) / sr).exp())
                .clamp(0.02, 0.99),
            env: 0.0,
            lp_l: 0.0,
            lp_r: 0.0,
            quality,
            os_l: crate::primitives::Oversampler2x::new(),
            os_r: crate::primitives::Oversampler2x::new(),
            adaa_l: crate::primitives::Adaa1Tanh::new(),
            adaa_r: crate::primitives::Adaa1Tanh::new(),
        }
    }
}

impl TrackFx for TapeGlueFx {
    fn process_in_place(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        _sidechain: Option<(&[f32], &[f32])>,
    ) {
        let g_in = f64::from(1.0 + self.drive * 1.4);
        let bias = f64::from(0.045 * self.drive); // gentle 2nd-harmonic console warmth
        let bias_dc = bias.tanh();
        let norm = g_in.powf(0.65);
        for i in 0..left.len().min(right.len()) {
            let l = left[i];
            let r = right[i];
            let det = l.abs().max(r.abs());
            let a = if det > self.env {
                self.att_a
            } else {
                self.rel_a
            };
            self.env += a * (det - self.env);
            let gr = if self.env > self.threshold {
                let over = self.env / self.threshold;
                over.powf(1.0 / self.ratio - 1.0)
            } else {
                1.0
            };
            let gl = f64::from(l * gr * self.makeup);
            let gr_r = f64::from(r * gr * self.makeup);
            let (sl, sr_s) = match self.quality {
                crate::primitives::OversampleQuality::Studio => {
                    let ad_l = &mut self.adaa_l;
                    let ad_r = &mut self.adaa_r;
                    (
                        self.os_l
                            .process_sample(gl * g_in + bias, |x| ad_l.process(x)),
                        self.os_r
                            .process_sample(gr_r * g_in + bias, |x| ad_r.process(x)),
                    )
                }
                crate::primitives::OversampleQuality::Draft => (
                    self.adaa_l.process(gl * g_in + bias),
                    self.adaa_r.process(gr_r * g_in + bias),
                ),
            };
            let sl = ((sl - bias_dc) / norm) as f32;
            let sr_s = ((sr_s - bias_dc) / norm) as f32;
            self.lp_l += self.lp_a * (sl - self.lp_l);
            self.lp_r += self.lp_a * (sr_s - self.lp_r);
            left[i] = self.lp_l;
            right[i] = self.lp_r;
        }
    }
}

struct DualMonoFundspFx {
    unit_l: Box<dyn AudioUnit>,
    unit_r: Box<dyn AudioUnit>,
    mix: f32,
}

impl TrackFx for DualMonoFundspFx {
    fn process_in_place(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        _sidechain: Option<(&[f32], &[f32])>,
    ) {
        let dry = 1.0 - self.mix;
        let wet = self.mix;
        for i in 0..left.len().min(right.len()) {
            let mut ol = [0.0f32; 1];
            let mut or = [0.0f32; 1];
            self.unit_l.tick(&[left[i]], &mut ol);
            self.unit_r.tick(&[right[i]], &mut or);
            left[i] = left[i] * dry + ol[0] * wet;
            right[i] = right[i] * dry + or[0] * wet;
        }
    }
}

/// Latency-aligned Sidechain / Bus Compressor with lookahead RMS/peak detector
/// and optional `sidechain_hp_hz` detector high-pass filter so sub-rumble doesn't falsely pump.
struct SidechainCompressorFx {
    threshold_db: f32,
    ratio: f32,
    attack_coeff: f32,
    release_coeff: f32,
    max_duck_db: f32,
    lookahead_frames: usize,
    sidechain_hp_hz: f64,
    sc_hp_l: crate::primitives::ZdfSvf,
    sc_hp_r: crate::primitives::ZdfSvf,
    env_lin: f32,
}

impl SidechainCompressorFx {
    fn new(slot: &FxSlot, sample_rate: u32) -> Self {
        let sr = sample_rate.max(8_000) as f32;
        let threshold_db = slot
            .params
            .get("threshold_db")
            .copied()
            .unwrap_or(-22.0)
            .clamp(-60.0, -1.0) as f32;
        let ratio = slot
            .params
            .get("ratio")
            .copied()
            .unwrap_or(8.0)
            .clamp(1.0, 20.0) as f32;
        let attack_ms = slot
            .params
            .get("attack_ms")
            .copied()
            .unwrap_or(2.0)
            .clamp(0.2, 80.0) as f32;
        let release_ms = slot
            .params
            .get("release_ms")
            .copied()
            .unwrap_or(110.0)
            .clamp(10.0, 800.0) as f32;
        let max_duck_db = slot
            .params
            .get("max_duck_db")
            .copied()
            .unwrap_or(18.0)
            .clamp(1.0, 48.0) as f32;
        let lookahead_ms = slot
            .params
            .get("lookahead_ms")
            .copied()
            .unwrap_or(1.5)
            .clamp(0.0, 15.0) as f32;
        let sidechain_hp_hz = slot
            .params
            .get("sidechain_hp_hz")
            .copied()
            .unwrap_or(0.0)
            .clamp(0.0, 1200.0);

        let mut sc_hp_l = crate::primitives::ZdfSvf::new(f64::from(sr));
        let mut sc_hp_r = crate::primitives::ZdfSvf::new(f64::from(sr));
        if sidechain_hp_hz >= 15.0 {
            sc_hp_l.set_params(sidechain_hp_hz, 0.29);
            sc_hp_r.set_params(sidechain_hp_hz, 0.29);
        }

        Self {
            threshold_db,
            ratio,
            attack_coeff: (-1.0 / (attack_ms * 0.001 * sr)).exp(),
            release_coeff: (-1.0 / (release_ms * 0.001 * sr)).exp(),
            max_duck_db,
            lookahead_frames: (lookahead_ms * 0.001 * sr).round() as usize,
            sidechain_hp_hz,
            sc_hp_l,
            sc_hp_r,
            env_lin: 0.0,
        }
    }
}

impl TrackFx for SidechainCompressorFx {
    fn process_in_place(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        sidechain: Option<(&[f32], &[f32])>,
    ) {
        let n = left.len().min(right.len());
        let sc_len = sidechain.map(|(l, r)| l.len().min(r.len())).unwrap_or(0);
        let use_hp = self.sidechain_hp_hz >= 15.0;

        for i in 0..n {
            // Latency-aligned lookahead key lookup (zero phase lag on target track!)
            let (raw_kl, raw_kr) = if let Some((sl, sr)) = sidechain {
                if sc_len > 0 {
                    let idx = (i + self.lookahead_frames).min(sc_len - 1);
                    (sl[idx], sr[idx])
                } else {
                    (0.0, 0.0)
                }
            } else {
                (left[i], right[i])
            };

            let key = if use_hp {
                self.sc_hp_l.set_params(self.sidechain_hp_hz, 0.29);
                self.sc_hp_r.set_params(self.sidechain_hp_hz, 0.29);
                let hl = self.sc_hp_l.process_all(f64::from(raw_kl)).high as f32;
                let hr = self.sc_hp_r.process_all(f64::from(raw_kr)).high as f32;
                hl.abs().max(hr.abs())
            } else {
                raw_kl.abs().max(raw_kr.abs())
            };

            if key > self.env_lin {
                self.env_lin = self.attack_coeff * self.env_lin + (1.0 - self.attack_coeff) * key;
            } else {
                self.env_lin = self.release_coeff * self.env_lin + (1.0 - self.release_coeff) * key;
            }

            let env_db = if self.env_lin <= 1e-6 {
                -96.0
            } else {
                20.0 * self.env_lin.log10()
            };
            let gr_db = if env_db > self.threshold_db {
                let excess = env_db - self.threshold_db;
                (excess * (1.0 - 1.0 / self.ratio)).min(self.max_duck_db)
            } else {
                0.0
            };
            let gain = 10.0f32.powf(-gr_db / 20.0);
            left[i] *= gain;
            right[i] *= gain;
        }
    }

    fn set_param(&mut self, param_id: &str, value: f64) -> bool {
        if !value.is_finite() {
            return false;
        }
        match param_id {
            "threshold_db" => self.threshold_db = value.clamp(-60.0, -1.0) as f32,
            "ratio" => self.ratio = value.clamp(1.0, 20.0) as f32,
            "max_duck_db" => self.max_duck_db = value.clamp(1.0, 48.0) as f32,
            "sidechain_hp_hz" => self.sidechain_hp_hz = value.clamp(0.0, 1200.0),
            _ => return false,
        }
        true
    }
}

struct StereoDelayFx {
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    pos_l: usize,
    pos_r: usize,
    feedback: f32,
    mix: f32,
    hp_a: f32,
    lp_a: f32,
    hp_l: f32,
    hp_r: f32,
    lp_l: f32,
    lp_r: f32,
    use_dub_filter: bool,
}

impl StereoDelayFx {
    fn new(slot: &FxSlot, sample_rate: u32) -> Self {
        let sr = f64::from(sample_rate.max(8_000));
        let (default_l_ms, default_r_ms) = if let Some(sync_beats) = slot.params.get("sync_beats") {
            let bpm = slot
                .params
                .get("bpm")
                .copied()
                .unwrap_or(128.0)
                .clamp(30.0, 300.0);
            let beat_ms = 60_000.0 / bpm;
            let l_ms = (sync_beats.clamp(0.0625, 4.0) * beat_ms).clamp(10.0, 2000.0);
            let r_beats = slot
                .params
                .get("sync_r_beats")
                .copied()
                .unwrap_or(*sync_beats * 0.6667);
            let r_ms = (r_beats.clamp(0.0625, 4.0) * beat_ms).clamp(10.0, 2000.0);
            (l_ms, r_ms)
        } else {
            (280.0, 350.0)
        };
        let time_l_ms = slot
            .params
            .get("time_ms")
            .copied()
            .unwrap_or(default_l_ms)
            .clamp(10.0, 2000.0);
        let time_r_ms = slot
            .params
            .get("time_r_ms")
            .copied()
            .unwrap_or(if slot.params.contains_key("time_ms") {
                time_l_ms * 1.25
            } else {
                default_r_ms
            })
            .clamp(10.0, 2000.0);
        let len_l = ((time_l_ms * 0.001) * sr).round().max(16.0) as usize;
        let len_r = ((time_r_ms * 0.001) * sr).round().max(16.0) as usize;
        let use_dub_filter = slot.params.contains_key("hp_hz") || slot.params.contains_key("lp_hz");
        let hp_hz = slot
            .params
            .get("hp_hz")
            .copied()
            .unwrap_or(160.0)
            .clamp(20.0, 2000.0);
        let lp_hz = slot
            .params
            .get("lp_hz")
            .copied()
            .unwrap_or(5500.0)
            .clamp(600.0, sr * 0.44);
        let hp_a = (1.0 - (-std::f64::consts::TAU * hp_hz / sr).exp()).clamp(0.001, 0.8) as f32;
        let lp_a = (1.0 - (-std::f64::consts::TAU * lp_hz / sr).exp()).clamp(0.01, 0.99) as f32;
        Self {
            buf_l: vec![0.0; len_l],
            buf_r: vec![0.0; len_r],
            pos_l: 0,
            pos_r: 0,
            feedback: slot
                .params
                .get("feedback")
                .copied()
                .unwrap_or(0.38)
                .clamp(0.0, 0.92) as f32,
            mix: slot
                .params
                .get("mix")
                .copied()
                .unwrap_or(0.25)
                .clamp(0.0, 1.0) as f32,
            hp_a,
            lp_a,
            hp_l: 0.0,
            hp_r: 0.0,
            lp_l: 0.0,
            lp_r: 0.0,
            use_dub_filter,
        }
    }
}

impl TrackFx for StereoDelayFx {
    fn process_in_place(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        _sidechain: Option<(&[f32], &[f32])>,
    ) {
        for i in 0..left.len().min(right.len()) {
            let mut dl = self.buf_l[self.pos_l];
            let mut dr = self.buf_r[self.pos_r];
            if self.use_dub_filter {
                self.hp_l += self.hp_a * (dl - self.hp_l);
                self.hp_r += self.hp_a * (dr - self.hp_r);
                let hl = dl - self.hp_l;
                let hr = dr - self.hp_r;
                self.lp_l += self.lp_a * (hl - self.lp_l);
                self.lp_r += self.lp_a * (hr - self.lp_r);
                dl = self.lp_l;
                dr = self.lp_r;
            }
            // Ping-pong cross-feed
            self.buf_l[self.pos_l] = (left[i] + dr * self.feedback).clamp(-1.5, 1.5);
            self.buf_r[self.pos_r] = (right[i] + dl * self.feedback).clamp(-1.5, 1.5);
            self.pos_l = (self.pos_l + 1) % self.buf_l.len();
            self.pos_r = (self.pos_r + 1) % self.buf_r.len();
            left[i] = left[i] * (1.0 - self.mix) + dl * self.mix;
            right[i] = right[i] * (1.0 - self.mix) + dr * self.mix;
        }
    }

    fn set_param(&mut self, param_id: &str, value: f64) -> bool {
        if !value.is_finite() {
            return false;
        }
        match param_id {
            "feedback" => self.feedback = value.clamp(0.0, 0.92) as f32,
            "mix" => self.mix = value.clamp(0.0, 1.0) as f32,
            _ => return false,
        }
        true
    }
}

struct MultidriveFx {
    left: AdaaMultidrive,
    right: AdaaMultidrive,
    drive: f64,
    mix: f32,
}

impl MultidriveFx {
    fn new(slot: &FxSlot, sr: f64) -> Self {
        Self {
            left: AdaaMultidrive::new(sr),
            right: AdaaMultidrive::new(sr),
            drive: slot
                .params
                .get("drive")
                .copied()
                .unwrap_or(0.45)
                .clamp(0.0, 1.0),
            mix: slot
                .params
                .get("mix")
                .copied()
                .unwrap_or(1.0)
                .clamp(0.0, 1.0) as f32,
        }
    }
}

impl TrackFx for MultidriveFx {
    fn process_in_place(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        _sidechain: Option<(&[f32], &[f32])>,
    ) {
        for i in 0..left.len().min(right.len()) {
            let wl = self.left.tick(f64::from(left[i]), self.drive) as f32;
            let wr = self.right.tick(f64::from(right[i]), self.drive) as f32;
            left[i] = left[i] * (1.0 - self.mix) + wl * self.mix;
            right[i] = right[i] * (1.0 - self.mix) + wr * self.mix;
        }
    }
}

struct FilterFx {
    cutoff_hz: f64,
    q: f64,
    sr: f64,
    highpass: bool,
    l_z1: f64,
    l_z2: f64,
    r_z1: f64,
    r_z2: f64,
}

impl FilterFx {
    fn new(slot: &FxSlot, sr: f64, highpass: bool) -> Self {
        Self {
            cutoff_hz: slot
                .params
                .get("cutoff_hz")
                .copied()
                .unwrap_or(if highpass { 120.0 } else { 2400.0 })
                .clamp(20.0, sr * 0.42),
            q: slot
                .params
                .get("q")
                .copied()
                .unwrap_or(0.707)
                .clamp(0.3, 12.0),
            sr,
            highpass,
            l_z1: 0.0,
            l_z2: 0.0,
            r_z1: 0.0,
            r_z2: 0.0,
        }
    }
}

impl TrackFx for FilterFx {
    fn process_in_place(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        _sidechain: Option<(&[f32], &[f32])>,
    ) {
        let g = (std::f64::consts::PI * self.cutoff_hz / self.sr).tan();
        let k = 1.0 / self.q;
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        let a3 = g * a2;
        for i in 0..left.len().min(right.len()) {
            for (s, ic1, ic2) in [
                (&mut left[i], &mut self.l_z1, &mut self.l_z2),
                (&mut right[i], &mut self.r_z1, &mut self.r_z2),
            ] {
                let x = f64::from(*s);
                let v3 = x - *ic2;
                let v1 = a1 * *ic1 + a2 * v3;
                let v2 = *ic2 + a2 * *ic1 + a3 * v3;
                *ic1 = 2.0 * v1 - *ic1;
                *ic2 = 2.0 * v2 - *ic2;
                *s = (if self.highpass { x - k * v1 - v2 } else { v2 }) as f32;
            }
        }
    }

    fn set_param(&mut self, param_id: &str, value: f64) -> bool {
        if !value.is_finite() {
            return false;
        }
        match param_id {
            "cutoff_hz" | "cutoff" => self.cutoff_hz = value.clamp(20.0, self.sr * 0.42),
            "q" | "resonance" => self.q = value.clamp(0.3, 12.0),
            _ => return false,
        }
        true
    }
}

/// Pure-Rust RBJ/Audio-EQ-Cookbook biquad filter (zero-alloc, stereo pair).
#[derive(Clone, Copy)]
struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl Biquad {
    fn identity() -> Self {
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn low_shelf(sr: f64, freq: f64, gain_db: f64) -> Self {
        if gain_db.abs() < 0.05 {
            return Self::identity();
        }
        let a = 10.0f64.powf(gain_db / 40.0);
        let w0 = std::f64::consts::TAU * freq.clamp(25.0, sr * 0.4) / sr;
        let cw = w0.cos();
        let sw = w0.sin();
        let alpha = sw / 2.0 * 2.0f64.sqrt(); // S=1 gentle Baxandall slope
        let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;
        let a0 = (a + 1.0) + (a - 1.0) * cw + two_sqrt_a_alpha;
        Self {
            b0: (a * ((a + 1.0) - (a - 1.0) * cw + two_sqrt_a_alpha)) / a0,
            b1: (2.0 * a * ((a - 1.0) - (a + 1.0) * cw)) / a0,
            b2: (a * ((a + 1.0) - (a - 1.0) * cw - two_sqrt_a_alpha)) / a0,
            a1: (-2.0 * ((a - 1.0) + (a + 1.0) * cw)) / a0,
            a2: ((a + 1.0) + (a - 1.0) * cw - two_sqrt_a_alpha) / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn peaking(sr: f64, freq: f64, q: f64, gain_db: f64) -> Self {
        if gain_db.abs() < 0.05 {
            return Self::identity();
        }
        let a = 10.0f64.powf(gain_db / 40.0);
        let w0 = std::f64::consts::TAU * freq.clamp(60.0, sr * 0.42) / sr;
        let cw = w0.cos();
        let alpha = w0.sin() / (2.0 * q.clamp(0.3, 8.0));
        let a0 = 1.0 + alpha / a;
        Self {
            b0: (1.0 + alpha * a) / a0,
            b1: (-2.0 * cw) / a0,
            b2: (1.0 - alpha * a) / a0,
            a1: (-2.0 * cw) / a0,
            a2: (1.0 - alpha / a) / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn high_shelf(sr: f64, freq: f64, gain_db: f64) -> Self {
        if gain_db.abs() < 0.05 {
            return Self::identity();
        }
        let a = 10.0f64.powf(gain_db / 40.0);
        let w0 = std::f64::consts::TAU * freq.clamp(1000.0, sr * 0.44) / sr;
        let cw = w0.cos();
        let sw = w0.sin();
        let alpha = sw / 2.0 * 2.0f64.sqrt();
        let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;
        let a0 = (a + 1.0) - (a - 1.0) * cw + two_sqrt_a_alpha;
        Self {
            b0: (a * ((a + 1.0) + (a - 1.0) * cw + two_sqrt_a_alpha)) / a0,
            b1: (-2.0 * a * ((a - 1.0) + (a + 1.0) * cw)) / a0,
            b2: (a * ((a + 1.0) + (a - 1.0) * cw - two_sqrt_a_alpha)) / a0,
            a1: (2.0 * ((a - 1.0) - (a + 1.0) * cw)) / a0,
            a2: ((a + 1.0) - (a - 1.0) * cw - two_sqrt_a_alpha) / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    #[inline(always)]
    fn tick(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

/// Mk1.2 Baxandall Console 3-Band EQ (`"eq3"` / `"baxandall"`):
/// smooth low shelf (`low_db`, `low_hz`), wide mid sculpt bell (`mid_db`, `mid_hz`, `mid_q`),
/// and silky high shelf (`high_db`, `high_hz`) — ideal for sculpting the Studio Smile curve!
struct Eq3BaxandallFx {
    lo_l: Biquad,
    lo_r: Biquad,
    mid_l: Biquad,
    mid_r: Biquad,
    hi_l: Biquad,
    hi_r: Biquad,
}

impl Eq3BaxandallFx {
    fn new(slot: &FxSlot, sample_rate: u32) -> Self {
        let sr = f64::from(sample_rate.max(8_000));
        let low_db = slot
            .params
            .get("low_db")
            .copied()
            .unwrap_or(0.0)
            .clamp(-15.0, 15.0);
        let low_hz = slot.params.get("low_hz").copied().unwrap_or(120.0);
        let mid_db = slot
            .params
            .get("mid_db")
            .copied()
            .unwrap_or(0.0)
            .clamp(-15.0, 15.0);
        let mid_hz = slot.params.get("mid_hz").copied().unwrap_or(1050.0);
        let mid_q = slot.params.get("mid_q").copied().unwrap_or(0.72);
        let high_db = slot
            .params
            .get("high_db")
            .copied()
            .unwrap_or(0.0)
            .clamp(-15.0, 15.0);
        let high_hz = slot.params.get("high_hz").copied().unwrap_or(6500.0);
        let lo = Biquad::low_shelf(sr, low_hz, low_db);
        let mid = Biquad::peaking(sr, mid_hz, mid_q, mid_db);
        let hi = Biquad::high_shelf(sr, high_hz, high_db);
        Self {
            lo_l: lo,
            lo_r: lo,
            mid_l: mid,
            mid_r: mid,
            hi_l: hi,
            hi_r: hi,
        }
    }
}

impl TrackFx for Eq3BaxandallFx {
    fn process_in_place(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        _sidechain: Option<(&[f32], &[f32])>,
    ) {
        for i in 0..left.len().min(right.len()) {
            let l = self
                .hi_l
                .tick(self.mid_l.tick(self.lo_l.tick(f64::from(left[i]))));
            let r = self
                .hi_r
                .tick(self.mid_r.tick(self.lo_r.tick(f64::from(right[i]))));
            left[i] = if l.is_finite() { l as f32 } else { 0.0 };
            right[i] = if r.is_finite() { r as f32 } else { 0.0 };
        }
    }
}

/// Mk1.2 Psychoacoustic Silky Air Exciter & Organic Stereo Room-Air Bed (`"air_exciter"` / `"silk_air"`):
/// generates non-harsh 6–18 kHz even-harmonic sheen from upper-mid content + blends an ultra-subtle
/// stereo acoustic room-air floor (`room_air_db`, default `-48 dB`) so pure-Rust mixes live in real air!
struct AirExciterFx {
    amount: f32,
    drive: f32,
    room_air_lin: f32,
    hp_a: f32,
    lp_a: f32,
    hp_l1: f32,
    hp_l2: f32,
    hp_r1: f32,
    hp_r2: f32,
    lp_l: f32,
    lp_r: f32,
    air_lp_l: f32,
    air_lp_r: f32,
    rng: audio_core::SeededRng,
}

impl AirExciterFx {
    fn new(slot: &FxSlot, sample_rate: u32) -> Self {
        let sr = sample_rate.max(8_000) as f32;
        let hp_hz = slot
            .params
            .get("hp_hz")
            .copied()
            .unwrap_or(3600.0)
            .clamp(1200.0, 10_000.0) as f32;
        let amount = slot
            .params
            .get("amount")
            .copied()
            .unwrap_or(0.28)
            .clamp(0.0, 1.5) as f32;
        let drive = slot
            .params
            .get("drive")
            .copied()
            .unwrap_or(1.8)
            .clamp(0.2, 6.0) as f32;
        let room_air_db = slot
            .params
            .get("room_air_db")
            .copied()
            .unwrap_or(-48.0)
            .clamp(-96.0, -24.0) as f32;
        let room_air_lin = if room_air_db <= -90.0 {
            0.0
        } else {
            10.0f32.powf(room_air_db / 20.0)
        };
        let hp_a = (1.0 - (-std::f32::consts::TAU * hp_hz / sr).exp()).clamp(0.02, 0.85);
        let lp_a = (1.0 - (-std::f32::consts::TAU * 16_500.0f32.min(sr * 0.44) / sr).exp())
            .clamp(0.1, 0.98);
        Self {
            amount,
            drive,
            room_air_lin,
            hp_a,
            lp_a,
            hp_l1: 0.0,
            hp_l2: 0.0,
            hp_r1: 0.0,
            hp_r2: 0.0,
            lp_l: 0.0,
            lp_r: 0.0,
            air_lp_l: 0.0,
            air_lp_r: 0.0,
            rng: audio_core::SeededRng::new(0xA1E0_0012),
        }
    }
}

impl TrackFx for AirExciterFx {
    fn process_in_place(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        _sidechain: Option<(&[f32], &[f32])>,
    ) {
        let mut active_env = 0.0f32;
        for i in 0..left.len().min(right.len()) {
            let l = left[i];
            let r = right[i];
            active_env = active_env * 0.997 + l.abs().max(r.abs()) * 0.003;

            // 2-pole HPF isolates upper-mid/presence harmonics for clean excitation
            self.hp_l1 += self.hp_a * (l - self.hp_l1);
            let h1_l = l - self.hp_l1;
            self.hp_l2 += self.hp_a * (h1_l - self.hp_l2);
            let hi_l = h1_l - self.hp_l2;

            self.hp_r1 += self.hp_a * (r - self.hp_r1);
            let h1_r = r - self.hp_r1;
            self.hp_r2 += self.hp_a * (h1_r - self.hp_r2);
            let hi_r = h1_r - self.hp_r2;

            // Gentle asymmetric even-harmonic tube sheen (zero metallic fuzz)
            let sh_l = ((hi_l * self.drive + 0.06).tanh() - 0.06f32.tanh()) / self.drive.sqrt();
            let sh_r = ((hi_r * self.drive + 0.06).tanh() - 0.06f32.tanh()) / self.drive.sqrt();
            self.lp_l += self.lp_a * (sh_l - self.lp_l);
            self.lp_r += self.lp_a * (sh_r - self.lp_r);

            // Subtle program-gated stereo room-air floor (soft pink-tinted acoustic air, gated on silence!)
            let mut air_l = 0.0f32;
            let mut air_r = 0.0f32;
            if self.room_air_lin > 0.0 {
                let gate = (active_env * 40.0).clamp(0.0, 1.0);
                let wl = self.rng.next_f32() * 2.0 - 1.0;
                let wr = self.rng.next_f32() * 2.0 - 1.0;
                self.air_lp_l += 0.35 * (wl - self.air_lp_l);
                self.air_lp_r += 0.35 * (wr - self.air_lp_r);
                // High-pass the room air gently so it adds silky shimmer without sub-rumble
                air_l = (wl - self.air_lp_l) * self.room_air_lin * gate;
                air_r = (wr - self.air_lp_r) * self.room_air_lin * gate;
            }

            left[i] = l + self.lp_l * self.amount + air_l;
            right[i] = r + self.lp_r * self.amount + air_r;
        }
    }
}

/// Mk1.2 All-in-One Studio Mastering Strip (`"master_bus"` / `"studio_master"`):
/// chains Baxandall `eq3` -> silky `air_exciter` -> warm `tape_glue` in one clean bus/track slot!
struct MasterBusFx {
    eq: Eq3BaxandallFx,
    air: AirExciterFx,
    glue: TapeGlueFx,
}

impl MasterBusFx {
    fn new(slot: &FxSlot, sample_rate: u32) -> Self {
        Self {
            eq: Eq3BaxandallFx::new(slot, sample_rate),
            air: AirExciterFx::new(slot, sample_rate),
            glue: TapeGlueFx::new(slot, sample_rate),
        }
    }
}

impl TrackFx for MasterBusFx {
    fn process_in_place(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        sidechain: Option<(&[f32], &[f32])>,
    ) {
        self.eq.process_in_place(left, right, sidechain);
        self.air.process_in_place(left, right, sidechain);
        self.glue.process_in_place(left, right, sidechain);
    }
}
