//! Deterministic seeded PRNG (`SplitMix64`) derived strictly from
//! `(project_seed, bar_index, track_id, event_index)` so every probabilistic trigger,
//! noise burst, and offline render is 100% bit-identical across runs.

use sha2::{Digest, Sha256};

/// Derive a deterministic 64-bit seed from musical coordinates.
pub fn derive_event_seed(
    project_seed: u64,
    bar_index: u64,
    track_id: &str,
    event_index: u64,
) -> u64 {
    let mut h = Sha256::new();
    h.update(project_seed.to_le_bytes());
    h.update(bar_index.to_le_bytes());
    h.update(track_id.as_bytes());
    h.update([0xff]);
    h.update(event_index.to_le_bytes());
    let digest = h.finalize();
    u64::from_le_bytes([
        digest[0], digest[1], digest[2], digest[3], digest[4], digest[5], digest[6], digest[7],
    ])
}

/// Fast zero-allocation SplitMix64 PRNG for deterministic audio synthesis and triggers.
#[derive(Debug, Clone, Copy)]
pub struct SeededRng {
    state: u64,
}

impl SeededRng {
    pub const fn new(seed: u64) -> Self {
        Self {
            state: seed.wrapping_add(0x9E37_79B9_7F4A_7C15),
        }
    }

    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform float in `[0.0, 1.0)`.
    #[inline]
    pub fn next_f32(&mut self) -> f32 {
        ((self.next_u64() >> 40) as f32) / ((1u32 << 24) as f32)
    }

    /// Bipolar white noise sample in `[-1.0, 1.0]`.
    #[inline]
    pub fn next_bipolar(&mut self) -> f32 {
        self.next_f32() * 2.0 - 1.0
    }
}
