//! Voice allocation modes: Mono (Low / High / Last), Duo (2-note Paraphonic),
//! and Unshackled Poly (up to 8 full voices).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VoiceMode {
    #[default]
    MonoLast,
    MonoLow,
    MonoHigh,
    DuoParaphonic,
    Poly4,
    Poly8,
}

impl VoiceMode {
    pub fn from_index(idx: i64) -> Self {
        match idx.rem_euclid(6) {
            0 => Self::MonoLast,
            1 => Self::MonoLow,
            2 => Self::MonoHigh,
            3 => Self::DuoParaphonic,
            4 => Self::Poly4,
            _ => Self::Poly8,
        }
    }

    pub fn is_poly(self) -> bool {
        matches!(self, Self::Poly4 | Self::Poly8)
    }

    pub fn max_poly(self) -> usize {
        match self {
            Self::Poly4 => 4,
            Self::Poly8 => 8,
            _ => 1,
        }
    }
}

/// Lightweight held-note stack supporting Mono priority & Duo 2-note paraphonic split
/// (zero heap allocations on steady state; capped at 16 held notes).
#[derive(Debug, Clone, Default)]
pub struct NoteStack {
    held: Vec<(u8, f32)>,
}

impl NoteStack {
    pub fn new() -> Self {
        Self {
            held: Vec::with_capacity(16),
        }
    }

    pub fn clear(&mut self) {
        self.held.clear();
    }

    pub fn push(&mut self, note: u8, velocity: f32) {
        self.held.retain(|&(n, _)| n != note);
        if self.held.len() >= 16 {
            self.held.remove(0);
        }
        self.held.push((note, velocity));
    }

    pub fn remove(&mut self, note: u8) {
        self.held.retain(|&(n, _)| n != note);
    }

    pub fn is_empty(&self) -> bool {
        self.held.is_empty()
    }

    pub fn len(&self) -> usize {
        self.held.len()
    }

    /// Resolve active `(osc1_note, osc2_note, velocity)` for Mono or Duo Paraphonic modes.
    pub fn resolve_mono_duo(&self, mode: VoiceMode) -> Option<(u8, u8, f32)> {
        if self.held.is_empty() {
            return None;
        }
        match mode {
            VoiceMode::MonoLast => {
                let &(n, v) = self.held.last()?;
                Some((n, n, v))
            }
            VoiceMode::MonoLow => {
                let &(n, v) = self.held.iter().min_by_key(|&&(n, _)| n)?;
                Some((n, n, v))
            }
            VoiceMode::MonoHigh => {
                let &(n, v) = self.held.iter().max_by_key(|&&(n, _)| n)?;
                Some((n, n, v))
            }
            VoiceMode::DuoParaphonic => {
                // Lowest held note drives Osc 1 (+ Sub); highest held note drives Osc 2!
                let &(lo, v_lo) = self.held.iter().min_by_key(|&&(n, _)| n)?;
                let &(hi, v_hi) = self.held.iter().max_by_key(|&&(n, _)| n)?;
                Some((lo, hi, v_lo.max(v_hi)))
            }
            VoiceMode::Poly4 | VoiceMode::Poly8 => {
                let &(n, v) = self.held.last()?;
                Some((n, n, v))
            }
        }
    }
}
