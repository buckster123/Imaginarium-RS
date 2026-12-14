//! Audio-rate LFO (`0.01 Hz .. 1_000 Hz`) with Tri, Square, Saw, Ramp, and Sample & Hold + slew.

use audio_core::SeededRng;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LfoWave {
    #[default]
    Triangle,
    Square,
    SawDown,
    RampUp,
    SampleAndHold,
}

impl LfoWave {
    pub fn from_index(idx: i64) -> Self {
        match idx.rem_euclid(5) {
            0 => Self::Triangle,
            1 => Self::Square,
            2 => Self::SawDown,
            3 => Self::RampUp,
            _ => Self::SampleAndHold,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AudioRateLfo {
    phase: f64,
    sh_value: f64,
    slewed: f64,
    rng: SeededRng,
}

impl AudioRateLfo {
    pub fn new(seed: u64) -> Self {
        Self {
            phase: 0.0,
            sh_value: 0.0,
            slewed: 0.0,
            rng: SeededRng::new(seed),
        }
    }

    pub fn reset(&mut self, seed: u64) {
        self.phase = 0.0;
        self.sh_value = 0.0;
        self.slewed = 0.0;
        self.rng = SeededRng::new(seed);
    }

    pub fn kb_reset(&mut self) {
        self.phase = 0.0;
    }

    /// Advance LFO one sample (`rate_hz` in `0.01..=1000.0`, returns `-1.0..=1.0`).
    #[inline(always)]
    pub fn tick(&mut self, rate_hz: f64, wave: LfoWave, slew: f64, sample_rate: f64) -> f64 {
        let hz = rate_hz.clamp(0.01, 1_000.0);
        let dt = hz / sample_rate.max(1.0);
        self.phase += dt;
        if self.phase >= 1.0 {
            self.phase -= self.phase.floor();
            self.sh_value = f64::from(self.rng.next_bipolar());
        }
        let raw = match wave {
            LfoWave::Triangle => {
                if self.phase < 0.25 {
                    self.phase * 4.0
                } else if self.phase < 0.75 {
                    2.0 - self.phase * 4.0
                } else {
                    self.phase * 4.0 - 4.0
                }
            }
            LfoWave::Square => {
                if self.phase < 0.5 {
                    1.0
                } else {
                    -1.0
                }
            }
            LfoWave::SawDown => 1.0 - 2.0 * self.phase,
            LfoWave::RampUp => 2.0 * self.phase - 1.0,
            LfoWave::SampleAndHold => self.sh_value,
        };
        if slew > 1e-4 {
            let alpha = (1.0 - slew.clamp(0.0, 0.999)).max(0.0005);
            self.slewed += (raw - self.slewed) * alpha;
            self.slewed
        } else {
            self.slewed = raw;
            raw
        }
    }
}
