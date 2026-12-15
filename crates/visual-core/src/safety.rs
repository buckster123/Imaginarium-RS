//! Mandatory ITU-R BT.1702 / WCAG 2.3.1 Photosensitivity Governor.
//!
//! Enforced automatically at Visual Forge's final compositor pass so wild
//! autonomous shader mutations can never emit unsafe strobe flashes (>= 3/sec).

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

/// Hard safety policy carried by every `VisualProject`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PhotosensitivityPolicy {
    /// Strict WCAG 2.3.1 / ITU-R BT.1702 cap: strictly fewer than 3 flashes/sec.
    #[serde(default = "default_max_flashes")]
    pub max_flashes_per_sec: u8,
    /// Relative luminance step threshold (ITU-R BT.1702 = 0.10).
    #[serde(default = "default_luma_delta")]
    pub min_luma_flash_delta: f32,
    /// Saturated-red step threshold (`R - max(G, B)` delta).
    #[serde(default = "default_red_delta")]
    pub min_red_flash_delta: f32,
    /// Minimum exposure gain floor when actively damping a runaway strobe.
    #[serde(default = "default_min_gain")]
    pub clamp_floor_gain: f32,
}

fn default_max_flashes() -> u8 {
    2 // Strictly < 3 flashes per rolling 1.0s window
}

fn default_luma_delta() -> f32 {
    0.10
}

fn default_red_delta() -> f32 {
    0.20
}

fn default_min_gain() -> f32 {
    0.35
}

impl Default for PhotosensitivityPolicy {
    fn default() -> Self {
        Self {
            max_flashes_per_sec: default_max_flashes(),
            min_luma_flash_delta: default_luma_delta(),
            min_red_flash_delta: default_red_delta(),
            clamp_floor_gain: default_min_gain(),
        }
    }
}

impl PhotosensitivityPolicy {
    /// Clamp any user/agent policy mutation so it can never bypass ITU-R BT.1702 ceilings.
    pub fn enforce_safe_bounds(&mut self) {
        self.max_flashes_per_sec = self.max_flashes_per_sec.clamp(1, 2);
        self.min_luma_flash_delta = self.min_luma_flash_delta.clamp(0.05, 0.10);
        self.min_red_flash_delta = self.min_red_flash_delta.clamp(0.10, 0.20);
        self.clamp_floor_gain = self.clamp_floor_gain.clamp(0.15, 0.65);
    }
}

/// Output of the per-frame photosensitivity check.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SafetyDecision {
    /// Exposure multiplier (`0.15..=1.0`) applied to the compositor output.
    pub exposure_gain: f32,
    /// `true` when the governor actively damped a strobe transition on this frame.
    pub clamped: bool,
    pub general_flashes_1s: u8,
    pub red_flashes_1s: u8,
}

/// Rolling 1.0-second ITU-R BT.1702 / WCAG 2.3.1 flash detector & smooth exposure damper.
#[derive(Debug, Clone)]
pub struct PhotosensitivityGovernor {
    policy: PhotosensitivityPolicy,
    now_s: f64,
    prev_luma: Option<f32>,
    prev_luma_dir: i8,
    prev_red: Option<f32>,
    prev_red_dir: i8,
    general_flash_times: VecDeque<f64>,
    red_flash_times: VecDeque<f64>,
    current_gain: f32,
    pub total_clamps: u64,
}

impl PhotosensitivityGovernor {
    pub fn new(mut policy: PhotosensitivityPolicy) -> Self {
        policy.enforce_safe_bounds();
        Self {
            policy,
            now_s: 0.0,
            prev_luma: None,
            prev_luma_dir: 0,
            prev_red: None,
            prev_red_dir: 0,
            general_flash_times: VecDeque::new(),
            red_flash_times: VecDeque::new(),
            current_gain: 1.0,
            total_clamps: 0,
        }
    }

    pub fn policy(&self) -> &PhotosensitivityPolicy {
        &self.policy
    }

    /// Evaluate one candidate frame's mean relative luminance (`0..=1`) and saturated-red
    /// energy (`0..=1`, e.g. `max(0, R - max(G, B))`) advancing time by `dt_s`.
    pub fn step(&mut self, mean_rel_luma: f32, red_sat_energy: f32, dt_s: f64) -> SafetyDecision {
        let dt = dt_s.max(1.0 / 240.0);
        self.now_s += dt;

        // Evict timestamps older than 1.0s
        let cutoff = self.now_s - 1.0;
        while self
            .general_flash_times
            .front()
            .is_some_and(|&t| t < cutoff)
        {
            self.general_flash_times.pop_front();
        }
        while self.red_flash_times.front().is_some_and(|&t| t < cutoff) {
            self.red_flash_times.pop_front();
        }

        let luma = mean_rel_luma.clamp(0.0, 1.0);
        let red = red_sat_energy.clamp(0.0, 1.0);

        // ITU-R BT.1702 general flash: opposing luminance transition >= threshold with darker < 0.80
        if let Some(prev) = self.prev_luma {
            let delta = luma - prev;
            let darker = luma.min(prev);
            if delta.abs() >= self.policy.min_luma_flash_delta && darker < 0.80 {
                let dir = if delta > 0.0 { 1 } else { -1 };
                if self.prev_luma_dir != 0 && dir != self.prev_luma_dir {
                    self.general_flash_times.push_back(self.now_s);
                }
                self.prev_luma_dir = dir;
            }
        }
        self.prev_luma = Some(luma);

        // Saturated red flash
        if let Some(prev_r) = self.prev_red {
            let dr = red - prev_r;
            if dr.abs() >= self.policy.min_red_flash_delta {
                let dir = if dr > 0.0 { 1 } else { -1 };
                if self.prev_red_dir != 0 && dir != self.prev_red_dir {
                    self.red_flash_times.push_back(self.now_s);
                }
                self.prev_red_dir = dir;
            }
        }
        self.prev_red = Some(red);

        let g_count = self.general_flash_times.len().min(u8::MAX as usize) as u8;
        let r_count = self.red_flash_times.len().min(u8::MAX as usize) as u8;
        let over_limit =
            g_count > self.policy.max_flashes_per_sec || r_count > self.policy.max_flashes_per_sec;

        if over_limit {
            self.total_clamps += 1;
            // Fast protective attenuation toward clamp_floor_gain
            self.current_gain = (self.current_gain * 0.65).max(self.policy.clamp_floor_gain);
        } else {
            // Smooth non-flashing recovery (~0.6s)
            let alpha = (dt as f32 / 0.6).clamp(0.0, 1.0);
            self.current_gain = (self.current_gain + (1.0 - self.current_gain) * alpha).min(1.0);
        }

        SafetyDecision {
            exposure_gain: self.current_gain,
            clamped: over_limit,
            general_flashes_1s: g_count,
            red_flashes_1s: r_count,
        }
    }
}
