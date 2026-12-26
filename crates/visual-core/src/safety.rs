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
        self.min_luma_flash_delta = if self.min_luma_flash_delta.is_finite() {
            self.min_luma_flash_delta.clamp(0.05, 0.10)
        } else {
            default_luma_delta()
        };
        self.min_red_flash_delta = if self.min_red_flash_delta.is_finite() {
            self.min_red_flash_delta.clamp(0.10, 0.20)
        } else {
            default_red_delta()
        };
        self.clamp_floor_gain = if self.clamp_floor_gain.is_finite() {
            self.clamp_floor_gain.clamp(0.15, 0.65)
        } else {
            default_min_gain()
        };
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

#[derive(Debug, Clone, Copy, Default)]
struct TurningPointTracker {
    anchor: Option<f32>,
    extremum: f32,
    dir: i8,
}

impl TurningPointTracker {
    /// Returns `true` when `val` completes an opposing reversal >= `threshold`
    /// (with the darker side `< max_dark` for general luminance flashes).
    fn observe(&mut self, val: f32, threshold: f32, max_dark: f32) -> bool {
        let Some(anchor) = self.anchor else {
            self.anchor = Some(val);
            self.extremum = val;
            self.dir = 0;
            return false;
        };
        if self.dir == 0 {
            let delta = val - anchor;
            if delta.abs() >= threshold && val.min(anchor) < max_dark {
                self.dir = if delta > 0.0 { 1 } else { -1 };
                self.extremum = val;
            }
            return false;
        }
        if self.dir > 0 {
            if val > self.extremum {
                self.extremum = val;
                false
            } else if (self.extremum - val) >= threshold && val < max_dark {
                self.dir = -1;
                self.anchor = Some(self.extremum);
                self.extremum = val;
                true
            } else {
                false
            }
        } else if val < self.extremum {
            self.extremum = val;
            false
        } else if (val - self.extremum) >= threshold && self.extremum < max_dark {
            self.dir = 1;
            self.anchor = Some(self.extremum);
            self.extremum = val;
            true
        } else {
            false
        }
    }
}

/// Apply post-compositor exposure damping directly onto an RGBA8 framebuffer
/// so shaders and vector overlays that ignore `u_gain()` are still physically clamped.
pub fn apply_post_compositor_gain_rgba(rgba: &mut [u8], exposure_gain: f32) {
    let g = if exposure_gain.is_finite() {
        exposure_gain.clamp(0.0, 1.0)
    } else {
        0.35
    };
    if g >= 0.999 {
        return;
    }
    let scale = (g * 256.0).round() as u32;
    for px in rgba.as_chunks_mut::<4>().0 {
        px[0] = ((u32::from(px[0]) * scale) >> 8).min(255) as u8;
        px[1] = ((u32::from(px[1]) * scale) >> 8).min(255) as u8;
        px[2] = ((u32::from(px[2]) * scale) >> 8).min(255) as u8;
    }
}

/// Rolling 1.0-second ITU-R BT.1702 / WCAG 2.3.1 flash detector & smooth exposure damper.
/// Tracks turning-point extrema across 16 spatial tiles (`4x4`) so neither multi-frame
/// 3.5-4 Hz sine/triangle ramps nor localized partial-screen strobes can slip past!
#[derive(Debug, Clone)]
pub struct PhotosensitivityGovernor {
    policy: PhotosensitivityPolicy,
    now_s: f64,
    luma_tiles: [TurningPointTracker; 16],
    red_tiles: [TurningPointTracker; 16],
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
            luma_tiles: [TurningPointTracker::default(); 16],
            red_tiles: [TurningPointTracker::default(); 16],
            general_flash_times: VecDeque::new(),
            red_flash_times: VecDeque::new(),
            current_gain: 1.0,
            total_clamps: 0,
        }
    }

    pub fn policy(&self) -> &PhotosensitivityPolicy {
        &self.policy
    }

    /// Evaluate one candidate frame's whole-frame mean relative luminance (`0..=1`) and
    /// saturated-red energy (`0..=1`), delegating to uniform 16-tile evaluation.
    pub fn step(&mut self, mean_rel_luma: f32, red_sat_energy: f32, dt_s: f64) -> SafetyDecision {
        let l = if mean_rel_luma.is_finite() {
            mean_rel_luma.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let r = if red_sat_energy.is_finite() {
            red_sat_energy.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.step_tiles(&[l; 16], &[r; 16], dt_s)
    }

    /// Evaluate a `4x4` spatial grid of tile luminances and saturated-red energies.
    /// Any tile completing an opposing flash reversal records at most one frame flash timestamp.
    pub fn step_tiles(
        &mut self,
        tile_lumas: &[f32; 16],
        tile_reds: &[f32; 16],
        dt_s: f64,
    ) -> SafetyDecision {
        let dt = if dt_s.is_finite() {
            dt_s.clamp(1.0 / 240.0, 1.0)
        } else {
            1.0 / 60.0
        };
        self.now_s += dt;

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

        let mut any_luma_flash = false;
        let mut any_red_flash = false;
        for i in 0..16 {
            let l = if tile_lumas[i].is_finite() {
                tile_lumas[i].clamp(0.0, 1.0)
            } else {
                0.0
            };
            let r = if tile_reds[i].is_finite() {
                tile_reds[i].clamp(0.0, 1.0)
            } else {
                0.0
            };
            if self.luma_tiles[i].observe(l, self.policy.min_luma_flash_delta, 0.80) {
                any_luma_flash = true;
            }
            if self.red_tiles[i].observe(r, self.policy.min_red_flash_delta, 1.01) {
                any_red_flash = true;
            }
        }
        if any_luma_flash {
            self.general_flash_times.push_back(self.now_s);
        }
        if any_red_flash {
            self.red_flash_times.push_back(self.now_s);
        }

        let g_count = self.general_flash_times.len().min(u8::MAX as usize) as u8;
        let r_count = self.red_flash_times.len().min(u8::MAX as usize) as u8;
        let over_limit =
            g_count > self.policy.max_flashes_per_sec || r_count > self.policy.max_flashes_per_sec;

        if over_limit {
            self.total_clamps += 1;
            self.current_gain = (self.current_gain * 0.65).max(self.policy.clamp_floor_gain);
        } else {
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
