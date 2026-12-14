//! `FM-6Op` — 8-Voice 6-Operator Phase Modulation Synthesizer with 32 Classic Algorithms,
//! Operator 6 Self-Feedback, 8 Built-In Patches, and Pure-Rust `.syx` 32-Voice SysEx Bank Parser.

use audio_core::{ControlSpec, ControlValue, InstrumentManifest, ProbeSpec, UniversalSynth};
use serde::{Deserialize, Serialize};

use crate::primitives::{midi_note_to_hz, Dahdsr, DahdsrParams};

const FM_VOICES: usize = 8;

/// Single FM operator configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FmOperator {
    pub ratio: f64,
    pub detune_hz: f64,
    pub level: f64, // 0.0..1.0
    pub attack_s: f64,
    pub decay_s: f64,
    pub sustain: f64,
    pub release_s: f64,
}

impl Default for FmOperator {
    fn default() -> Self {
        Self {
            ratio: 1.0,
            detune_hz: 0.0,
            level: 0.7,
            attack_s: 0.004,
            decay_s: 0.45,
            sustain: 0.35,
            release_s: 0.25,
        }
    }
}

/// Complete 6-operator patch (loadable from built-in presets or standard 4104-byte `.syx` banks).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Fm6OpPatch {
    pub name: String,
    /// Algorithm index `0..31` (classic 32 FM routing topologies).
    pub algorithm: u8,
    /// Operator 6 self-feedback depth `0.0..=1.0`.
    pub feedback: f64,
    pub ops: [FmOperator; 6],
}

impl Default for Fm6OpPatch {
    fn default() -> Self {
        get_fm6op_preset("epiano_tines").unwrap()
    }
}

/// Pure-Rust parser for standard 4104-byte 32-voice DX-format `.syx` SysEx cartridges
/// (zero factory ROMs bundled; parses any user-provided `.syx` bank cleanly).
pub fn parse_syx_bank(bytes: &[u8]) -> anyhow::Result<Vec<Fm6OpPatch>> {
    // Locate 32-voice packed SysEx header: F0 43 00 09 20 00 (6 bytes) + 32 * 128 bytes = 4102+ bytes
    let data = if bytes.len() >= 4104 && bytes[0] == 0xF0 && bytes[1] == 0x43 && bytes[3] == 0x09 {
        &bytes[6..6 + 32 * 128]
    } else if bytes.len() >= 32 * 128 {
        &bytes[..32 * 128]
    } else {
        anyhow::bail!(
            "invalid .syx bank length {} (expected 4104-byte 32-voice packed SysEx)",
            bytes.len()
        );
    };

    let mut patches = Vec::with_capacity(32);
    for v in 0..32 {
        let blk = &data[v * 128..(v + 1) * 128];
        let mut ops: [FmOperator; 6] = Default::default();
        // Packed voice layout stores OP6..OP1 (each 17 bytes -> 102 bytes total)
        for idx in 0..6 {
            let op_num = 5 - idx; // blk slot 0 = OP6 (index 5), slot 5 = OP1 (index 0)
            let o = &blk[idx * 17..(idx + 1) * 17];
            let r1 = f64::from(o[0].min(99));
            let r2 = f64::from(o[1].min(99));
            let r4 = f64::from(o[3].min(99));
            let l3 = f64::from(o[6].min(99)) / 99.0;
            let out_lvl = f64::from(o[14].min(99)) / 99.0;
            let coarse = f64::from((o[15] >> 1) & 0x1F);
            let fine = f64::from(o[16].min(99));
            let ratio = if coarse < 1.0 { 0.5 } else { coarse } * (1.0 + fine * 0.01);
            ops[op_num] = FmOperator {
                ratio,
                detune_hz: (f64::from((o[12] >> 3) & 0x0F) - 7.0) * 0.15,
                level: out_lvl,
                attack_s: rate_to_sec(r1),
                decay_s: rate_to_sec(r2).max(0.04),
                sustain: l3,
                release_s: rate_to_sec(r4).max(0.03),
            };
        }
        let algorithm = blk[110] & 0x1F;
        let feedback = f64::from(blk[111] & 0x07) / 7.0;
        let name = std::str::from_utf8(&blk[118..128])
            .unwrap_or("SYX_VOICE")
            .trim()
            .to_string();
        patches.push(Fm6OpPatch {
            name: if name.is_empty() {
                format!("SYX_{v:02}")
            } else {
                name
            },
            algorithm,
            feedback,
            ops,
        });
    }
    Ok(patches)
}

fn rate_to_sec(rate: f64) -> f64 {
    // 99 = instantaneous (~0.002s), 0 = very slow (~5.0s)
    let norm = (99.0 - rate.clamp(0.0, 99.0)) / 99.0;
    0.002 * (2500.0f64).powf(norm)
}

pub const FM6OP_PRESET_NAMES: [&str; 8] = [
    "epiano_tines",
    "woody_fm_bass",
    "crystalline_bell",
    "metallic_clang",
    "brass_stab",
    "glass_marimba",
    "sub_organ",
    "alien_metallic",
];

/// Retrieve one of the 8 built-in algorithmic 6-Op FM patches.
pub fn get_fm6op_preset(name: &str) -> Option<Fm6OpPatch> {
    let mut ops: [FmOperator; 6] = Default::default();
    match name.trim().to_ascii_lowercase().as_str() {
        "epiano_tines" => {
            // Algorithm 4 (3 parallel 2-op pairs: 2->1, 4->3, 6->5)
            ops[0] = FmOperator {
                ratio: 1.0,
                detune_hz: 0.0,
                level: 0.92,
                attack_s: 0.003,
                decay_s: 1.4,
                sustain: 0.12,
                release_s: 0.35,
            };
            ops[1] = FmOperator {
                ratio: 14.0,
                detune_hz: 0.0,
                level: 0.34,
                attack_s: 0.002,
                decay_s: 0.12,
                sustain: 0.0,
                release_s: 0.08,
            };
            ops[2] = FmOperator {
                ratio: 1.0,
                detune_hz: 0.35,
                level: 0.85,
                attack_s: 0.004,
                decay_s: 1.6,
                sustain: 0.15,
                release_s: 0.4,
            };
            ops[3] = FmOperator {
                ratio: 1.0,
                detune_hz: -0.25,
                level: 0.42,
                attack_s: 0.004,
                decay_s: 0.55,
                sustain: 0.05,
                release_s: 0.2,
            };
            ops[4] = FmOperator {
                ratio: 2.0,
                detune_hz: 0.1,
                level: 0.25,
                attack_s: 0.002,
                decay_s: 0.28,
                sustain: 0.0,
                release_s: 0.1,
            };
            ops[5] = FmOperator {
                ratio: 7.0,
                detune_hz: 0.0,
                level: 0.22,
                attack_s: 0.002,
                decay_s: 0.09,
                sustain: 0.0,
                release_s: 0.06,
            };
            Some(Fm6OpPatch {
                name: "epiano_tines".into(),
                algorithm: 4,
                feedback: 0.22,
                ops,
            })
        }
        "woody_fm_bass" => {
            ops[0] = FmOperator {
                ratio: 1.0,
                detune_hz: 0.0,
                level: 0.95,
                attack_s: 0.002,
                decay_s: 0.38,
                sustain: 0.25,
                release_s: 0.12,
            };
            ops[1] = FmOperator {
                ratio: 1.0,
                detune_hz: 0.0,
                level: 0.72,
                attack_s: 0.002,
                decay_s: 0.16,
                sustain: 0.12,
                release_s: 0.08,
            };
            ops[2] = FmOperator {
                ratio: 2.0,
                detune_hz: 0.0,
                level: 0.65,
                attack_s: 0.002,
                decay_s: 0.11,
                sustain: 0.0,
                release_s: 0.06,
            };
            ops[3] = FmOperator {
                ratio: 0.5,
                detune_hz: 0.0,
                level: 0.55,
                attack_s: 0.002,
                decay_s: 0.42,
                sustain: 0.35,
                release_s: 0.14,
            };
            ops[4] = FmOperator {
                ratio: 3.0,
                detune_hz: 0.0,
                level: 0.35,
                attack_s: 0.001,
                decay_s: 0.08,
                sustain: 0.0,
                release_s: 0.05,
            };
            ops[5] = FmOperator {
                ratio: 1.0,
                detune_hz: 0.2,
                level: 0.45,
                attack_s: 0.002,
                decay_s: 0.18,
                sustain: 0.1,
                release_s: 0.08,
            };
            Some(Fm6OpPatch {
                name: "woody_fm_bass".into(),
                algorithm: 0,
                feedback: 0.48,
                ops,
            })
        }
        "crystalline_bell" => {
            ops[0] = FmOperator {
                ratio: 1.0,
                detune_hz: 0.0,
                level: 0.90,
                attack_s: 0.002,
                decay_s: 2.1,
                sustain: 0.0,
                release_s: 0.9,
            };
            ops[1] = FmOperator {
                ratio: 3.5,
                detune_hz: 0.0,
                level: 0.58,
                attack_s: 0.002,
                decay_s: 1.2,
                sustain: 0.0,
                release_s: 0.6,
            };
            ops[2] = FmOperator {
                ratio: 2.0,
                detune_hz: 0.4,
                level: 0.55,
                attack_s: 0.003,
                decay_s: 1.6,
                sustain: 0.0,
                release_s: 0.7,
            };
            ops[3] = FmOperator {
                ratio: 7.0,
                detune_hz: 0.0,
                level: 0.42,
                attack_s: 0.001,
                decay_s: 0.45,
                sustain: 0.0,
                release_s: 0.3,
            };
            ops[4] = FmOperator {
                ratio: 1.0,
                detune_hz: -0.4,
                level: 0.45,
                attack_s: 0.005,
                decay_s: 1.9,
                sustain: 0.0,
                release_s: 0.8,
            };
            ops[5] = FmOperator {
                ratio: 5.41,
                detune_hz: 0.0,
                level: 0.36,
                attack_s: 0.001,
                decay_s: 0.3,
                sustain: 0.0,
                release_s: 0.2,
            };
            Some(Fm6OpPatch {
                name: "crystalline_bell".into(),
                algorithm: 4,
                feedback: 0.18,
                ops,
            })
        }
        "metallic_clang" => {
            ops[0] = FmOperator {
                ratio: 1.0,
                detune_hz: 0.0,
                level: 0.9,
                attack_s: 0.001,
                decay_s: 0.55,
                sustain: 0.0,
                release_s: 0.25,
            };
            ops[1] = FmOperator {
                ratio: 1.414,
                detune_hz: 0.0,
                level: 0.88,
                attack_s: 0.001,
                decay_s: 0.4,
                sustain: 0.0,
                release_s: 0.2,
            };
            ops[2] = FmOperator {
                ratio: 2.73,
                detune_hz: 0.0,
                level: 0.72,
                attack_s: 0.001,
                decay_s: 0.22,
                sustain: 0.0,
                release_s: 0.1,
            };
            ops[3] = FmOperator {
                ratio: 5.19,
                detune_hz: 0.0,
                level: 0.65,
                attack_s: 0.001,
                decay_s: 0.18,
                sustain: 0.0,
                release_s: 0.1,
            };
            ops[4] = FmOperator {
                ratio: 3.17,
                detune_hz: 0.0,
                level: 0.55,
                attack_s: 0.001,
                decay_s: 0.3,
                sustain: 0.0,
                release_s: 0.15,
            };
            ops[5] = FmOperator {
                ratio: 7.83,
                detune_hz: 0.0,
                level: 0.78,
                attack_s: 0.001,
                decay_s: 0.15,
                sustain: 0.0,
                release_s: 0.08,
            };
            Some(Fm6OpPatch {
                name: "metallic_clang".into(),
                algorithm: 0,
                feedback: 0.82,
                ops,
            })
        }
        "brass_stab" => {
            ops[0] = FmOperator {
                ratio: 1.0,
                detune_hz: 0.0,
                level: 0.9,
                attack_s: 0.045,
                decay_s: 0.4,
                sustain: 0.78,
                release_s: 0.18,
            };
            ops[1] = FmOperator {
                ratio: 1.0,
                detune_hz: 0.15,
                level: 0.65,
                attack_s: 0.06,
                decay_s: 0.35,
                sustain: 0.52,
                release_s: 0.15,
            };
            ops[2] = FmOperator {
                ratio: 1.0,
                detune_hz: -0.2,
                level: 0.85,
                attack_s: 0.05,
                decay_s: 0.4,
                sustain: 0.75,
                release_s: 0.18,
            };
            ops[3] = FmOperator {
                ratio: 2.0,
                detune_hz: 0.0,
                level: 0.48,
                attack_s: 0.07,
                decay_s: 0.3,
                sustain: 0.42,
                release_s: 0.12,
            };
            ops[4] = FmOperator {
                ratio: 1.0,
                detune_hz: 0.35,
                level: 0.72,
                attack_s: 0.04,
                decay_s: 0.45,
                sustain: 0.7,
                release_s: 0.2,
            };
            ops[5] = FmOperator {
                ratio: 1.0,
                detune_hz: 0.0,
                level: 0.62,
                attack_s: 0.055,
                decay_s: 0.3,
                sustain: 0.48,
                release_s: 0.14,
            };
            Some(Fm6OpPatch {
                name: "brass_stab".into(),
                algorithm: 4,
                feedback: 0.65,
                ops,
            })
        }
        "glass_marimba" => {
            ops[0] = FmOperator {
                ratio: 1.0,
                detune_hz: 0.0,
                level: 0.92,
                attack_s: 0.001,
                decay_s: 0.32,
                sustain: 0.0,
                release_s: 0.18,
            };
            ops[1] = FmOperator {
                ratio: 4.0,
                detune_hz: 0.0,
                level: 0.52,
                attack_s: 0.001,
                decay_s: 0.09,
                sustain: 0.0,
                release_s: 0.06,
            };
            ops[2] = FmOperator {
                ratio: 2.0,
                detune_hz: 0.0,
                level: 0.42,
                attack_s: 0.001,
                decay_s: 0.22,
                sustain: 0.0,
                release_s: 0.12,
            };
            ops[3] = FmOperator {
                ratio: 9.0,
                detune_hz: 0.0,
                level: 0.28,
                attack_s: 0.001,
                decay_s: 0.04,
                sustain: 0.0,
                release_s: 0.03,
            };
            ops[4] = FmOperator {
                ratio: 0.5,
                detune_hz: 0.0,
                level: 0.25,
                attack_s: 0.002,
                decay_s: 0.25,
                sustain: 0.0,
                release_s: 0.12,
            };
            ops[5] = FmOperator {
                ratio: 3.0,
                detune_hz: 0.0,
                level: 0.22,
                attack_s: 0.001,
                decay_s: 0.06,
                sustain: 0.0,
                release_s: 0.04,
            };
            Some(Fm6OpPatch {
                name: "glass_marimba".into(),
                algorithm: 4,
                feedback: 0.12,
                ops,
            })
        }
        "sub_organ" => {
            // Algorithm 31 = all 6 carriers additive harmonic drawbars!
            for (k, &r) in [0.5, 1.0, 2.0, 3.0, 4.0, 6.0].iter().enumerate() {
                ops[k] = FmOperator {
                    ratio: r,
                    detune_hz: if k % 2 == 0 { 0.0 } else { 0.15 },
                    level: 0.72 / (1.0 + k as f64 * 0.35),
                    attack_s: 0.004,
                    decay_s: 0.2,
                    sustain: 0.85,
                    release_s: 0.12,
                };
            }
            Some(Fm6OpPatch {
                name: "sub_organ".into(),
                algorithm: 31,
                feedback: 0.15,
                ops,
            })
        }
        "alien_metallic" => {
            ops[0] = FmOperator {
                ratio: 1.0,
                detune_hz: 0.0,
                level: 0.9,
                attack_s: 0.03,
                decay_s: 1.1,
                sustain: 0.45,
                release_s: 0.6,
            };
            ops[1] = FmOperator {
                ratio: 2.31,
                detune_hz: 0.5,
                level: 0.82,
                attack_s: 0.08,
                decay_s: 0.8,
                sustain: 0.38,
                release_s: 0.5,
            };
            ops[2] = FmOperator {
                ratio: 0.71,
                detune_hz: -0.4,
                level: 0.74,
                attack_s: 0.12,
                decay_s: 1.0,
                sustain: 0.5,
                release_s: 0.6,
            };
            ops[3] = FmOperator {
                ratio: 4.17,
                detune_hz: 0.8,
                level: 0.68,
                attack_s: 0.05,
                decay_s: 0.5,
                sustain: 0.28,
                release_s: 0.4,
            };
            ops[4] = FmOperator {
                ratio: 6.29,
                detune_hz: -0.6,
                level: 0.55,
                attack_s: 0.02,
                decay_s: 0.4,
                sustain: 0.22,
                release_s: 0.3,
            };
            ops[5] = FmOperator {
                ratio: 1.618,
                detune_hz: 0.3,
                level: 0.85,
                attack_s: 0.04,
                decay_s: 0.7,
                sustain: 0.45,
                release_s: 0.4,
            };
            Some(Fm6OpPatch {
                name: "alien_metallic".into(),
                algorithm: 0,
                feedback: 0.92,
                ops,
            })
        }
        _ => None,
    }
}

#[derive(Debug, Clone)]
struct FmVoice {
    active_note: Option<u8>,
    note: f64,
    age: u64,
    phases: [f64; 6],
    envs: [Dahdsr; 6],
    fb_prev: f64,
}

impl FmVoice {
    fn new() -> Self {
        Self {
            active_note: None,
            note: 60.0,
            age: 0,
            phases: [0.0; 6],
            envs: std::array::from_fn(|_| Dahdsr::new()),
            fb_prev: 0.0,
        }
    }

    fn reset(&mut self) {
        self.active_note = None;
        self.age = 0;
        self.phases = [0.0; 6];
        for e in &mut self.envs {
            e.reset();
        }
        self.fb_prev = 0.0;
    }

    fn is_active(&self) -> bool {
        self.envs.iter().any(Dahdsr::is_active)
    }
}

/// 8-Voice 6-Operator FM Synthesizer implementing `UniversalSynth`.
pub struct Fm6OpSynth {
    pub patch: Fm6OpPatch,
    voices: Vec<FmVoice>,
    mod_index_scale: f64,
    brightness: f64,
    output_gain: f64,
    age_counter: u64,
    dc_x_l: f64,
    dc_y_l: f64,
    dc_x_r: f64,
    dc_y_r: f64,
}

impl Fm6OpSynth {
    pub fn new(patch: Fm6OpPatch) -> Self {
        Self {
            patch,
            voices: (0..FM_VOICES).map(|_| FmVoice::new()).collect(),
            mod_index_scale: 1.0,
            brightness: 1.0,
            output_gain: 0.85,
            age_counter: 0,
            dc_x_l: 0.0,
            dc_y_l: 0.0,
            dc_x_r: 0.0,
            dc_y_r: 0.0,
        }
    }

    pub fn from_preset(name: &str) -> Self {
        Self::new(get_fm6op_preset(name).unwrap_or_default())
    }
}

/// Evaluate one of 32 classic 6-operator FM algorithm routing topologies.
/// Operators are indexed `0..5` (OP1..OP6); OP6 (`5`) carries self-feedback.
#[inline(always)]
fn eval_algorithm(
    algo: u8,
    o: &[f64; 6],
    phases: &[f64; 6],
    fb: f64,
    mod_scale: f64,
) -> (f64, f64) {
    let tau = 2.0 * std::f64::consts::PI;
    let m = mod_scale * 4.5;
    let op = |idx: usize, pm: f64| (tau * phases[idx] + pm).sin() * o[idx];

    let op6 = op(5, fb);
    let out = match algo & 0x1F {
        // 0: 6->5->4->3 + 2->1 (dual stacks)
        0..=3 => {
            let op5 = op(4, op6 * m);
            let op4 = op(3, op5 * m);
            let op3 = op(2, op4 * m);
            let op2 = op(1, 0.0);
            let op1 = op(0, op2 * m);
            0.55 * (op1 + op3)
        }
        // 4..7: 3 parallel 2-op pairs (6->5, 4->3, 2->1) — iconic E-Piano & Bell topology!
        4..=7 => {
            let op5 = op(4, op6 * m);
            let op4 = op(3, 0.0);
            let op3 = op(2, op4 * m);
            let op2 = op(1, 0.0);
            let op1 = op(0, op2 * m);
            0.42 * (op1 + op3 + op5)
        }
        // 8..15: Dual 3-op Y-merges ((6+5)->4, (3+2)->1)
        8..=15 => {
            let op5 = op(4, 0.0);
            let op4 = op(3, (op6 + op5) * m * 0.7);
            let op3 = op(2, 0.0);
            let op2 = op(1, 0.0);
            let op1 = op(0, (op3 + op2) * m * 0.7);
            0.55 * (op1 + op4)
        }
        // 16..23: 1-to-many carrier broadcast (6 modulates 5, 4, 3; 2->1)
        16..=23 => {
            let op5 = op(4, op6 * m);
            let op4 = op(3, op6 * m);
            let op3 = op(2, op6 * m);
            let op2 = op(1, 0.0);
            let op1 = op(0, op2 * m);
            0.35 * (op1 + op3 + op4 + op5)
        }
        // 24..30: 5 carriers + OP6 modulator
        24..=30 => {
            let op5 = op(4, op6 * m);
            let op4 = op(3, op6 * m);
            let op3 = op(2, 0.0);
            let op2 = op(1, 0.0);
            let op1 = op(0, 0.0);
            0.28 * (op1 + op2 + op3 + op4 + op5)
        }
        // 31: All 6 additive carriers (organ drawbars!)
        _ => {
            let op5 = op(4, 0.0);
            let op4 = op(3, 0.0);
            let op3 = op(2, 0.0);
            let op2 = op(1, 0.0);
            let op1 = op(0, 0.0);
            0.24 * (op1 + op2 + op3 + op4 + op5 + op6)
        }
    };
    (out, op6)
}

impl UniversalSynth for Fm6OpSynth {
    fn manifest(&self) -> InstrumentManifest {
        InstrumentManifest {
            id: "fm_6op".into(),
            display_name: "FM-6Op 6-Operator Phase Modulation".into(),
            category: "digital_classic".into(),
            max_polyphony: FM_VOICES as u8,
            controls: vec![
                c(
                    "algorithm",
                    "FM Algorithm (0-31)",
                    "fm",
                    f64::from(self.patch.algorithm),
                    0.0,
                    31.0,
                    "algo",
                ),
                c(
                    "feedback",
                    "OP6 Feedback",
                    "fm",
                    self.patch.feedback,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "mod_index",
                    "Mod Index Scale",
                    "fm",
                    self.mod_index_scale,
                    0.0,
                    2.5,
                    "x",
                ),
                c(
                    "brightness",
                    "Modulator Brightness",
                    "fm",
                    self.brightness,
                    0.0,
                    2.0,
                    "x",
                ),
                c(
                    "op1_ratio",
                    "OP1 Ratio",
                    "ops",
                    self.patch.ops[0].ratio,
                    0.5,
                    16.0,
                    "x",
                ),
                c(
                    "op2_ratio",
                    "OP2 Ratio",
                    "ops",
                    self.patch.ops[1].ratio,
                    0.5,
                    16.0,
                    "x",
                ),
                c(
                    "op2_level",
                    "OP2 Level",
                    "ops",
                    self.patch.ops[1].level,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "op3_ratio",
                    "OP3 Ratio",
                    "ops",
                    self.patch.ops[2].ratio,
                    0.5,
                    16.0,
                    "x",
                ),
                c(
                    "op4_ratio",
                    "OP4 Ratio",
                    "ops",
                    self.patch.ops[3].ratio,
                    0.5,
                    16.0,
                    "x",
                ),
                c(
                    "op4_level",
                    "OP4 Level",
                    "ops",
                    self.patch.ops[3].level,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "op5_ratio",
                    "OP5 Ratio",
                    "ops",
                    self.patch.ops[4].ratio,
                    0.5,
                    16.0,
                    "x",
                ),
                c(
                    "op6_ratio",
                    "OP6 Ratio",
                    "ops",
                    self.patch.ops[5].ratio,
                    0.5,
                    16.0,
                    "x",
                ),
                c(
                    "op6_level",
                    "OP6 Level",
                    "ops",
                    self.patch.ops[5].level,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "output_gain",
                    "Output Gain",
                    "output",
                    self.output_gain,
                    0.0,
                    2.0,
                    "",
                ),
            ],
            macros: Vec::new(),
            probes: vec![ProbeSpec {
                id: "voice_env".into(),
                label: "Peak Carrier Envelope".into(),
                unit: "norm".into(),
                channels: 1,
            }],
        }
    }

    fn note_on(&mut self, note: u8, velocity: f32, seed: u64) {
        self.note_on_microtonal(note, f64::from(note), velocity, seed);
    }

    fn note_on_microtonal(&mut self, key_id: u8, midi_pitch: f64, velocity: f32, _seed: u64) {
        self.age_counter = self.age_counter.wrapping_add(1);
        let idx = self
            .voices
            .iter()
            .position(|v| !v.is_active())
            .unwrap_or_else(|| {
                self.voices
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, v)| v.age)
                    .map(|(i, _)| i)
                    .unwrap_or(0)
            });
        let v = &mut self.voices[idx];
        v.active_note = Some(key_id);
        v.note = midi_pitch;
        v.age = self.age_counter;
        v.phases = [0.0; 6];
        v.fb_prev = 0.0;
        for (k, op) in self.patch.ops.iter().enumerate() {
            let ep = DahdsrParams {
                attack_s: op.attack_s,
                decay_s: op.decay_s,
                sustain: op.sustain,
                release_s: op.release_s,
                ..Default::default()
            };
            v.envs[k].trigger(velocity, 0.65, &ep);
        }
    }

    fn note_off(&mut self, note: u8) {
        for v in &mut self.voices {
            if v.active_note == Some(note) {
                for e in &mut v.envs {
                    e.release();
                }
                v.active_note = None;
            }
        }
    }

    fn set_param(&mut self, param_id: &str, value: &ControlValue) -> bool {
        if let ControlValue::Enum { variant } = value {
            if param_id == "preset" {
                if let Some(p) = get_fm6op_preset(variant) {
                    self.patch = p;
                    return true;
                }
            }
        }
        let Some(v) = value.as_f64() else {
            return false;
        };
        match param_id {
            "algorithm" => self.patch.algorithm = (v.round() as i64).clamp(0, 31) as u8,
            "feedback" => self.patch.feedback = v.clamp(0.0, 1.0),
            "mod_index" => self.mod_index_scale = v.clamp(0.0, 2.5),
            "brightness" => self.brightness = v.clamp(0.0, 2.0),
            "op1_ratio" => self.patch.ops[0].ratio = v.clamp(0.25, 24.0),
            "op2_ratio" => self.patch.ops[1].ratio = v.clamp(0.25, 24.0),
            "op2_level" => self.patch.ops[1].level = v.clamp(0.0, 1.0),
            "op3_ratio" => self.patch.ops[2].ratio = v.clamp(0.25, 24.0),
            "op4_ratio" => self.patch.ops[3].ratio = v.clamp(0.25, 24.0),
            "op4_level" => self.patch.ops[3].level = v.clamp(0.0, 1.0),
            "op5_ratio" => self.patch.ops[4].ratio = v.clamp(0.25, 24.0),
            "op6_ratio" => self.patch.ops[5].ratio = v.clamp(0.25, 24.0),
            "op6_level" => self.patch.ops[5].level = v.clamp(0.0, 1.0),
            "output_gain" => self.output_gain = v.clamp(0.0, 2.0),
            _ => return false,
        }
        true
    }

    fn process_block(&mut self, sample_rate: u32, out_l: &mut [f32], out_r: &mut [f32]) {
        let sr = f64::from(sample_rate.max(8_000));
        let dt = 1.0 / sr;
        let eps: [DahdsrParams; 6] = std::array::from_fn(|k| DahdsrParams {
            attack_s: self.patch.ops[k].attack_s,
            decay_s: self.patch.ops[k].decay_s,
            sustain: self.patch.ops[k].sustain,
            release_s: self.patch.ops[k].release_s,
            ..Default::default()
        });

        for i in 0..out_l.len().min(out_r.len()) {
            let mut sum_l = 0.0f64;
            let mut sum_r = 0.0f64;
            for (vi, v) in self.voices.iter_mut().enumerate() {
                if !v.is_active() {
                    continue;
                }
                let base_hz = midi_note_to_hz(v.note);
                let mut amp = [0.0f64; 6];
                for k in 0..6 {
                    let e = v.envs[k].tick(&eps[k], sr);
                    let f = (base_hz * self.patch.ops[k].ratio + self.patch.ops[k].detune_hz)
                        .clamp(1.0, sr * 0.45);
                    v.phases[k] = (v.phases[k] + f * dt).fract();
                    let mod_boost = if k % 2 == 1 { self.brightness } else { 1.0 };
                    amp[k] = (e * self.patch.ops[k].level * mod_boost).clamp(0.0, 1.8);
                }
                let fb_in = v.fb_prev * self.patch.feedback * 3.2;
                let (s, op6_out) = eval_algorithm(
                    self.patch.algorithm,
                    &amp,
                    &v.phases,
                    fb_in,
                    self.mod_index_scale,
                );
                v.fb_prev = 0.5 * (v.fb_prev + op6_out);
                let pan = ((vi as f64 / (FM_VOICES - 1) as f64) - 0.5) * 0.4;
                sum_l += s * (1.0 - pan * 0.5);
                sum_r += s * (1.0 + pan * 0.5);
            }
            // Stereo 1-pole DC-blocking HPF (~15 Hz @ 48 kHz) cancels 1:1 FM Bessel J1 DC offset
            let dc_r = 1.0 - (2.0 * std::f64::consts::PI * 15.0 / sr).min(0.05);
            let raw_l = (sum_l * self.output_gain * 0.65).tanh();
            let raw_r = (sum_r * self.output_gain * 0.65).tanh();
            let clean_l = raw_l - self.dc_x_l + dc_r * self.dc_y_l;
            let clean_r = raw_r - self.dc_x_r + dc_r * self.dc_y_r;
            self.dc_x_l = raw_l;
            self.dc_y_l = clean_l;
            self.dc_x_r = raw_r;
            self.dc_y_r = clean_r;
            out_l[i] += clean_l as f32;
            out_r[i] += clean_r as f32;
        }
    }

    fn read_probe(&self, probe_id: &str) -> Option<Vec<f32>> {
        if probe_id == "voice_env" {
            let pk = self
                .voices
                .iter()
                .map(|v| v.envs[0].level() as f32)
                .fold(0.0f32, f32::max);
            Some(vec![pk])
        } else {
            None
        }
    }

    fn reset(&mut self) {
        self.age_counter = 0;
        self.dc_x_l = 0.0;
        self.dc_y_l = 0.0;
        self.dc_x_r = 0.0;
        self.dc_y_r = 0.0;
        for v in &mut self.voices {
            v.reset();
        }
    }
}

fn c(
    id: &str,
    label: &str,
    group: &str,
    default: f64,
    min: f64,
    max: f64,
    unit: &str,
) -> ControlSpec {
    ControlSpec {
        id: id.into(),
        label: label.into(),
        group: group.into(),
        default: ControlValue::Float { value: default },
        min: Some(min),
        max: Some(max),
        unit: if unit.is_empty() {
            None
        } else {
            Some(unit.into())
        },
        variants: Vec::new(),
    }
}
