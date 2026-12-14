//! Portamento / Glide engine (Const-Time, Const-Rate, Exponential).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GlideMode {
    #[default]
    Exponential,
    ConstTime,
    ConstRate,
}

impl GlideMode {
    pub fn from_index(idx: i64) -> Self {
        match idx.rem_euclid(3) {
            0 => Self::Exponential,
            1 => Self::ConstTime,
            _ => Self::ConstRate,
        }
    }
}

/// Tracks MIDI pitch in fractional semitones with smooth portamento.
#[derive(Debug, Clone)]
pub struct Glide {
    current_note: f64,
    target_note: f64,
    step_per_sample: f64,
    initialized: bool,
}

impl Default for Glide {
    fn default() -> Self {
        Self::new()
    }
}

impl Glide {
    pub fn new() -> Self {
        Self {
            current_note: 48.0,
            target_note: 48.0,
            step_per_sample: 0.0,
            initialized: false,
        }
    }

    pub fn reset(&mut self) {
        self.initialized = false;
        self.step_per_sample = 0.0;
    }

    pub fn set_target(
        &mut self,
        note: f64,
        time_s: f64,
        mode: GlideMode,
        legato_active: bool,
        legato_only: bool,
        sample_rate: f64,
    ) {
        self.target_note = note;
        if !self.initialized || time_s <= 0.0005 || (legato_only && !legato_active) {
            self.current_note = note;
            self.step_per_sample = 0.0;
            self.initialized = true;
            return;
        }
        let sr = sample_rate.max(1.0);
        let diff = self.target_note - self.current_note;
        self.step_per_sample = match mode {
            GlideMode::ConstTime => diff / (time_s * sr),
            GlideMode::ConstRate => {
                // `time_s` = time to traverse 1 octave (12 semitones)
                let rate = 12.0 / (time_s * sr);
                if diff >= 0.0 {
                    rate
                } else {
                    -rate
                }
            }
            GlideMode::Exponential => 0.0,
        };
    }

    #[inline(always)]
    pub fn tick(&mut self, time_s: f64, mode: GlideMode, sample_rate: f64) -> f64 {
        if !self.initialized || time_s <= 0.0005 {
            self.current_note = self.target_note;
            return self.current_note;
        }
        match mode {
            GlideMode::Exponential => {
                let coeff = 1.0 - (-1.0 / (time_s.max(0.0005) * 0.35 * sample_rate.max(1.0))).exp();
                self.current_note += (self.target_note - self.current_note) * coeff;
            }
            GlideMode::ConstTime | GlideMode::ConstRate => {
                let next = self.current_note + self.step_per_sample;
                if (self.step_per_sample >= 0.0 && next >= self.target_note)
                    || (self.step_per_sample <= 0.0 && next <= self.target_note)
                {
                    self.current_note = self.target_note;
                    self.step_per_sample = 0.0;
                } else {
                    self.current_note = next;
                }
            }
        }
        self.current_note
    }
}

/// Convert fractional MIDI note to Hz (`A4 = 69 -> 440.0 Hz`).
#[inline(always)]
pub fn midi_note_to_hz(note: f64) -> f64 {
    440.0 * (2.0f64).powf((note - 69.0) / 12.0)
}
