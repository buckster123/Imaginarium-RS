//! `Ratio-Gravity` — Spring-Physics Microtonal Tuning Field & BPM-Locked Acoustic Beating (Phase 7).
//!
//! Sits cleanly between `Pattern` events and every synth in Audio Forge:
//! - Pulls simultaneously sounding voices in log-frequency space (`cents`) toward pure rational
//!   intervals (`3:2`, `5:4`, `6:5`, `7:4`, `11:8`, etc.) via iterative spring relaxation.
//! - Optionally detunes paired chord voices by exact logarithmic offsets so their acoustic
//!   interference beating rate locks mathematically to the track's BPM (e.g., 16th-note triplets!).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RatioGravityConfig {
    /// Master enable switch for microtonal spring-physics tuning.
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Spring attraction strength toward pure just-intonation ratios (`0.0` = 12-TET, `1.0` = pure JI).
    #[serde(default = "default_just_strength")]
    pub just_strength: f64,
    /// Prime limit for the harmonic ratio attractor lattice (`5`, `7`, or `11`).
    #[serde(default = "default_prime_limit")]
    pub prime_limit: u8,
    /// Optional BPM-locked acoustic beating multiplier (`beats_per_sec * subdiv`, e.g. `6.0` = 16th-note triplets!).
    /// When set, upper voices in a chord receive exact `Δf` Hz offsets so their acoustic beating locks to tempo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beat_lock_subdiv: Option<f64>,
    /// Optional track IDs to exclude (e.g. drum tracks like `"drums"` are automatically skipped by drum model,
    /// and users can exclude additional track IDs here).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exclude_tracks: Vec<String>,
}

fn default_true() -> bool {
    true
}
fn default_just_strength() -> f64 {
    0.85
}
fn default_prime_limit() -> u8 {
    7
}

impl Default for RatioGravityConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            just_strength: default_just_strength(),
            prime_limit: default_prime_limit(),
            beat_lock_subdiv: None,
            exclude_tracks: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SolvedVoicePitch {
    pub midi_note: u8,
    pub solved_midi: f64,
    pub cents_offset: f64,
    pub freq_hz: f64,
    pub matched_ratio: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TuningSolution {
    pub bpm: f64,
    pub beat_hz: Option<f64>,
    pub voices: Vec<SolvedVoicePitch>,
}

/// Rational harmonic ratios inside one octave `[1/1 .. 2/1]` with their prime-limit tags.
const RATIOS: &[(u32, u32, u8)] = &[
    (1, 1, 3),
    (16, 15, 5),
    (9, 8, 3),
    (7, 6, 7),
    (6, 5, 5),
    (5, 4, 5),
    (4, 3, 3),
    (11, 8, 11),
    (7, 5, 7),
    (45, 32, 5),
    (3, 2, 3),
    (8, 5, 5),
    (5, 3, 5),
    (7, 4, 7),
    (9, 5, 5),
    (15, 8, 5),
    (2, 1, 3),
];

#[inline]
pub fn midi_to_hz(midi: f64) -> f64 {
    440.0 * 2.0f64.powf((midi - 69.0) / 12.0)
}

#[inline]
pub fn hz_to_midi(hz: f64) -> f64 {
    69.0 + 12.0 * (hz.max(1.0) / 440.0).log2()
}

fn nearest_just_ratio_semitones(interval_st: f64, prime_limit: u8) -> (f64, String) {
    let octaves = (interval_st / 12.0).floor();
    let rem = interval_st - octaves * 12.0; // in [0, 12)
    let limit = prime_limit.max(5);

    let mut best_st = rem;
    let mut best_err = f64::INFINITY;
    let mut best_label = "1:1".to_string();

    for &(num, den, p) in RATIOS {
        if p > limit {
            continue;
        }
        let ratio_st = 12.0 * (f64::from(num) / f64::from(den)).log2();
        let err = (rem - ratio_st).abs();
        if err < best_err {
            best_err = err;
            best_st = ratio_st;
            best_label = format!("{num}:{den}");
        }
    }
    (octaves * 12.0 + best_st, best_label)
}

/// Solve equilibrium microtonal pitches for a simultaneous chord/cluster of MIDI notes
/// using spring-physics relaxation in log-frequency space (`cents`) + optional BPM-locked beating!
pub fn solve_ratio_gravity_chord(
    notes: &[u8],
    bpm: f64,
    cfg: &RatioGravityConfig,
) -> TuningSolution {
    if notes.is_empty() {
        return TuningSolution {
            bpm,
            beat_hz: None,
            voices: Vec::new(),
        };
    }

    let strength = cfg.just_strength.clamp(0.0, 1.0);
    let anchor = *notes.iter().min().unwrap_or(&60);
    let anchor_f = f64::from(anchor);

    let mut pitches: Vec<f64> = notes.iter().map(|&n| f64::from(n)).collect();
    let mut labels: Vec<String> = vec!["1:1".into(); notes.len()];

    if cfg.enabled && strength > 1e-4 {
        // 1. Compute primary attractor relative to chord root anchor
        let mut root_targets: Vec<f64> = Vec::with_capacity(notes.len());
        for (i, &n) in notes.iter().enumerate() {
            if n == anchor {
                root_targets.push(anchor_f);
                labels[i] = "1:1".into();
            } else {
                let (just_int, lbl) =
                    nearest_just_ratio_semitones(f64::from(n) - anchor_f, cfg.prime_limit);
                root_targets.push(anchor_f + just_int);
                labels[i] = lbl;
            }
        }

        // 2. Iterative spring relaxation: voices pull toward both the root harmonic lattice
        //    AND mutually consonant pairwise intervals (e.g. pure 6:5/5:4/3:2 between upper voices!)
        for _iter in 0..8 {
            let prev = pitches.clone();
            for i in 0..notes.len() {
                if notes[i] == anchor {
                    continue; // root stays globally anchored
                }
                let mut force = (root_targets[i] - prev[i]) * 0.72;
                let mut weight_sum = 0.72;
                for j in 0..notes.len() {
                    if i == j {
                        continue;
                    }
                    let diff = prev[i] - prev[j];
                    let (pair_just, _) = nearest_just_ratio_semitones(diff.abs(), cfg.prime_limit);
                    let target_i = if diff >= 0.0 {
                        prev[j] + pair_just
                    } else {
                        prev[j] - pair_just
                    };
                    // Pairwise spring only engages when already within 45 cents of a pure ratio
                    if (target_i - prev[i]).abs() < 0.45 {
                        force += (target_i - prev[i]) * 0.28;
                        weight_sum += 0.28;
                    }
                }
                pitches[i] = prev[i] + (force / weight_sum) * 0.65;
            }
        }

        // Blend smoothly by `just_strength`, with Mk1.1 comma-drift guard on 5-limit progressions
        // (preserves pure 5:4 = -13.7¢ & 6:5 = +15.6¢ while preventing >= 22¢ sour overlaps across barlines!)
        for (i, &n) in notes.iter().enumerate() {
            let eq = f64::from(n);
            let mut delta = (pitches[i] - eq) * strength;
            if cfg.prime_limit <= 5 && cfg.beat_lock_subdiv.is_none() {
                delta = delta.clamp(-0.165, 0.165);
            }
            pitches[i] = eq + delta;
        }
    }

    // 3. Optional BPM-Locked Acoustic Beating:
    //    Shift non-anchor voices so their acoustic beating Δf locks to `(bpm / 60.0) * subdiv` Hz!
    let beat_hz = cfg
        .beat_lock_subdiv
        .filter(|&s| cfg.enabled && s > 0.05 && s < 64.0)
        .map(|subdiv| (bpm.clamp(30.0, 300.0) / 60.0) * subdiv);

    if let Some(target_beat_hz) = beat_hz {
        // Apply exact beat offset to alternating upper voices (or paired octave/fifth voices)
        let mut upper_idx = 0usize;
        for (i, &n) in notes.iter().enumerate() {
            if n == anchor && notes.iter().filter(|&&x| x == anchor).count() == 1 {
                continue;
            }
            if upper_idx % 2 == 1 || (notes.len() == 2 && i == 1) {
                let f = midi_to_hz(pitches[i]);
                let shifted_f = f + target_beat_hz;
                pitches[i] = hz_to_midi(shifted_f);
            }
            upper_idx += 1;
        }
    }

    let voices = notes
        .iter()
        .enumerate()
        .map(|(i, &n)| {
            let solved = pitches[i];
            SolvedVoicePitch {
                midi_note: n,
                solved_midi: solved,
                cents_offset: (solved - f64::from(n)) * 100.0,
                freq_hz: midi_to_hz(solved),
                matched_ratio: labels[i].clone(),
            }
        })
        .collect();

    TuningSolution {
        bpm,
        beat_hz,
        voices,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ratio_gravity_snaps_major_triad_to_pure_5_4_and_3_2_and_locks_bpm_beating() {
        let cfg = RatioGravityConfig {
            enabled: true,
            just_strength: 1.0,
            prime_limit: 7,
            beat_lock_subdiv: None,
            exclude_tracks: Vec::new(),
        };
        // C4, E4, G4 (60, 64, 67): 12-TET E4 is +13.69 cents sharp of pure 5:4; G4 is -1.96 cents flat of 3:2
        let sol = solve_ratio_gravity_chord(&[60, 64, 67], 120.0, &cfg);
        assert!((sol.voices[0].cents_offset).abs() < 1e-6);
        assert!(
            (sol.voices[1].cents_offset - (-13.686)).abs() < 0.8,
            "expected pure 5:4 major third (~-13.7c), got {:.2}c",
            sol.voices[1].cents_offset
        );
        assert!(
            (sol.voices[2].cents_offset - 1.955).abs() < 0.8,
            "expected pure 3:2 fifth (~+2.0c), got {:.2}c",
            sol.voices[2].cents_offset
        );

        // BPM-locked 16th-note triplet beating at 120 BPM = (120/60)*6 = 12.0 Hz exact beating!
        let beat_cfg = RatioGravityConfig {
            beat_lock_subdiv: Some(6.0),
            ..cfg
        };
        let bsol = solve_ratio_gravity_chord(&[48, 48], 120.0, &beat_cfg);
        let diff_hz = (bsol.voices[1].freq_hz - bsol.voices[0].freq_hz).abs();
        assert!(
            (diff_hz - 12.0).abs() < 0.02,
            "expected exact 12.0 Hz BPM-locked beating, got {diff_hz:.4} Hz"
        );
    }
}
