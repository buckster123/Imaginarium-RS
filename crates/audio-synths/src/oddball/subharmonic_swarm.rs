//! `Subharmonic-Swarm` — Undertone Subharmonic Divider (`f/1, f/2, f/3, f/4, f/5, f/7`) +
//! 8-Oscillator Ribbon Detune Swarm through a velvety 4-pole ZDF Ladder (Phase 8).
//!
//! Creates hypnotic film-score sub-undertone chords and massive converging/diverging swarm pads.

use std::f64::consts::TAU;

use audio_core::{ControlSpec, ControlValue, InstrumentManifest, ProbeSpec, UniversalSynth};

use crate::primitives::{midi_note_to_hz, poly_blep, Dahdsr, DahdsrParams, DcBlocker, ZdfLadder};

const SWARM_OSCS: usize = 8;
const SWARM_VOICES: usize = 4;

struct SwarmVoice {
    active_key: Option<u8>,
    midi_pitch: f64,
    velocity: f32,
    age: u64,
    swarm_phases: [f64; SWARM_OSCS],
    sub_phases: [f64; 5], // f/2, f/3, f/4, f/5, f/7 undertones!
    env: Dahdsr,
    ladder_l: ZdfLadder,
    ladder_r: ZdfLadder,
}

impl SwarmVoice {
    fn new() -> Self {
        Self {
            active_key: None,
            midi_pitch: 60.0,
            velocity: 0.0,
            age: 0,
            swarm_phases: [0.0, 0.13, 0.27, 0.41, 0.55, 0.69, 0.83, 0.91],
            sub_phases: [0.0; 5],
            env: Dahdsr::new(),
            ladder_l: ZdfLadder::new(48_000.0),
            ladder_r: ZdfLadder::new(48_000.0),
        }
    }

    fn reset(&mut self) {
        self.active_key = None;
        self.age = 0;
        self.swarm_phases = [0.0, 0.13, 0.27, 0.41, 0.55, 0.69, 0.83, 0.91];
        self.sub_phases = [0.0; 5];
        self.env.reset();
        self.ladder_l.reset();
        self.ladder_r.reset();
    }
}

/// 4-Voice Undertone Subharmonic + 8-Oscillator Swarm Synthesizer.
pub struct SubharmonicSwarmSynth {
    swarm_spread: f64,  // 0..1 -> 0..65 cents wide convergence/divergence!
    undertone_mix: f64, // 0..1 blend of f/2..f/7 undertone series
    sub_div3: f64,      // f/3 weight (deep sub-fifth)
    sub_div5: f64,      // f/5 weight (dark minor-sixth undertone)
    sub_div7: f64,      // f/7 weight (eerie septimal undertone)
    cutoff_hz: f64,
    resonance: f64,
    attack_s: f64,
    release_s: f64,
    output_gain: f64,
    voices: Vec<SwarmVoice>,
    age_counter: u64,
    dc_l: DcBlocker,
    dc_r: DcBlocker,
}

impl SubharmonicSwarmSynth {
    pub fn new() -> Self {
        Self {
            swarm_spread: 0.42,
            undertone_mix: 0.55,
            sub_div3: 0.72,
            sub_div5: 0.45,
            sub_div7: 0.28,
            cutoff_hz: 1_850.0,
            resonance: 0.26,
            attack_s: 0.22,
            release_s: 0.95,
            output_gain: 0.84,
            voices: (0..SWARM_VOICES).map(|_| SwarmVoice::new()).collect(),
            age_counter: 0,
            dc_l: DcBlocker::default(),
            dc_r: DcBlocker::default(),
        }
    }

    fn trigger_voice(&mut self, key_id: u8, midi_pitch: f64, velocity: f32) {
        self.age_counter += 1;
        let idx = self
            .voices
            .iter()
            .position(|v| !v.env.is_active())
            .unwrap_or_else(|| {
                self.voices
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, v)| v.age)
                    .map(|(i, _)| i)
                    .unwrap_or(0)
            });
        let ep = DahdsrParams {
            attack_s: self.attack_s,
            decay_s: 0.5,
            sustain: 0.85,
            release_s: self.release_s,
            ..Default::default()
        };
        let v = &mut self.voices[idx];
        v.active_key = Some(key_id);
        v.midi_pitch = midi_pitch;
        v.velocity = velocity.clamp(0.05, 1.0);
        v.age = self.age_counter;
        v.env.trigger(velocity, 0.45, &ep);
    }
}

impl Default for SubharmonicSwarmSynth {
    fn default() -> Self {
        Self::new()
    }
}

impl UniversalSynth for SubharmonicSwarmSynth {
    fn manifest(&self) -> InstrumentManifest {
        InstrumentManifest {
            id: "subharmonic_swarm".into(),
            display_name: "Subharmonic-Swarm Undertone & 8-Osc Cloud".into(),
            category: "oddball_swarm".into(),
            max_polyphony: SWARM_VOICES as u8,
            controls: vec![
                c(
                    "swarm_spread",
                    "Swarm Ribbon Spread",
                    "swarm",
                    self.swarm_spread,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "undertone_mix",
                    "Undertone Series Mix",
                    "subharmonic",
                    self.undertone_mix,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "sub_div3",
                    "f/3 Undertone Level",
                    "subharmonic",
                    self.sub_div3,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "sub_div5",
                    "f/5 Undertone Level",
                    "subharmonic",
                    self.sub_div5,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "sub_div7",
                    "f/7 Undertone Level",
                    "subharmonic",
                    self.sub_div7,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "cutoff_hz",
                    "24dB Ladder Cutoff",
                    "filter",
                    self.cutoff_hz,
                    80.0,
                    12_000.0,
                    "Hz",
                ),
                c(
                    "resonance",
                    "Ladder Resonance",
                    "filter",
                    self.resonance,
                    0.0,
                    0.88,
                    "",
                ),
                c("attack_s", "Attack", "env", self.attack_s, 0.005, 2.5, "s"),
                c(
                    "release_s",
                    "Release",
                    "env",
                    self.release_s,
                    0.04,
                    4.0,
                    "s",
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
            probes: vec![
                ProbeSpec {
                    id: "swarm_spread_cents".into(),
                    label: "Active Swarm Detune Spread".into(),
                    unit: "cents".into(),
                    channels: 1,
                },
                ProbeSpec {
                    id: "voice_env".into(),
                    label: "Peak Voice Envelope".into(),
                    unit: "norm".into(),
                    channels: 1,
                },
            ],
        }
    }

    fn note_on(&mut self, note: u8, velocity: f32, _seed: u64) {
        self.trigger_voice(note, f64::from(note), velocity);
    }

    fn note_on_microtonal(&mut self, key_id: u8, midi_pitch: f64, velocity: f32, _seed: u64) {
        self.trigger_voice(key_id, midi_pitch, velocity);
    }

    fn note_off(&mut self, note: u8) {
        for v in &mut self.voices {
            if v.active_key == Some(note) {
                v.env.release();
                v.active_key = None;
            }
        }
    }

    fn set_param(&mut self, param_id: &str, value: &ControlValue) -> bool {
        let Some(v) = value.as_f64() else {
            return false;
        };
        match param_id {
            "swarm_spread" => self.swarm_spread = v.clamp(0.0, 1.0),
            "undertone_mix" => self.undertone_mix = v.clamp(0.0, 1.0),
            "sub_div3" => self.sub_div3 = v.clamp(0.0, 1.0),
            "sub_div5" => self.sub_div5 = v.clamp(0.0, 1.0),
            "sub_div7" => self.sub_div7 = v.clamp(0.0, 1.0),
            "cutoff_hz" => self.cutoff_hz = v.clamp(80.0, 12_000.0),
            "resonance" => self.resonance = v.clamp(0.0, 0.88),
            "attack_s" => self.attack_s = v.clamp(0.005, 2.5),
            "release_s" => self.release_s = v.clamp(0.04, 4.0),
            "output_gain" => self.output_gain = v.clamp(0.0, 2.0),
            _ => return false,
        }
        true
    }

    fn process_block(&mut self, sample_rate: u32, out_l: &mut [f32], out_r: &mut [f32]) {
        let sr = f64::from(sample_rate.max(8_000));
        let dt = 1.0 / sr;
        let ep = DahdsrParams {
            attack_s: self.attack_s,
            decay_s: 0.5,
            sustain: 0.85,
            release_s: self.release_s,
            ..Default::default()
        };
        const OFFSETS: [f64; SWARM_OSCS] = [-1.0, -0.71, -0.43, -0.15, 0.15, 0.43, 0.71, 1.0];
        const SUB_DIVS: [f64; 5] = [2.0, 3.0, 4.0, 5.0, 7.0];
        let sub_weights = [0.75, self.sub_div3, 0.45, self.sub_div5, self.sub_div7];

        let max_cents = self.swarm_spread * 65.0;
        let frames = out_l.len().min(out_r.len());

        for i in 0..frames {
            let mut sum_l = 0.0f64;
            let mut sum_r = 0.0f64;

            for v in &mut self.voices {
                if !v.env.is_active() {
                    continue;
                }
                let e = v.env.tick(&ep, sr);
                let f0 = midi_note_to_hz(v.midi_pitch);

                // 8-oscillator wide stereo PolyBLEP saw swarm!
                let mut sw_l = 0.0f64;
                let mut sw_r = 0.0f64;
                for (oi, &off) in OFFSETS.iter().enumerate() {
                    let cents = off * max_cents;
                    let hz = (f0 * 2.0f64.powf(cents / 1200.0)).clamp(15.0, sr * 0.44);
                    let inc = hz * dt;
                    v.swarm_phases[oi] = (v.swarm_phases[oi] + inc).fract();
                    let p = v.swarm_phases[oi];
                    let saw = (2.0 * p - 1.0) - poly_blep(p, inc);
                    let pan = 0.5 + off * 0.42;
                    sw_l += saw * (1.0 - pan);
                    sw_r += saw * pan;
                }
                sw_l *= 0.28;
                sw_r *= 0.28;

                // Undertone subharmonic series (f/2, f/3, f/4, f/5, f/7 — warm sine+soft-saw!)
                let mut sub = 0.0f64;
                for (si, &div) in SUB_DIVS.iter().enumerate() {
                    let w = sub_weights[si];
                    if w <= 0.01 {
                        continue;
                    }
                    let hz = (f0 / div).clamp(18.0, sr * 0.4);
                    v.sub_phases[si] = (v.sub_phases[si] + hz * dt).fract();
                    let p = v.sub_phases[si];
                    let wave = 0.65 * (p * TAU).sin() + 0.35 * (2.0 * p - 1.0);
                    sub += wave * w * 0.26;
                }

                let in_l = sw_l * (1.0 - self.undertone_mix * 0.35) + sub * self.undertone_mix;
                let in_r = sw_r * (1.0 - self.undertone_mix * 0.35) + sub * self.undertone_mix;
                let cut = (self.cutoff_hz * (0.35 + 0.65 * e)).clamp(60.0, sr * 0.42);
                v.ladder_l.cutoff_hz = cut;
                v.ladder_l.resonance = self.resonance;
                v.ladder_r.cutoff_hz = cut;
                v.ladder_r.resonance = self.resonance;
                let fl = v.ladder_l.tick(in_l);
                let fr = v.ladder_r.tick(in_r);

                let amp = e * f64::from(v.velocity);
                sum_l += fl * amp;
                sum_r += fr * amp;
            }

            let l = self
                .dc_l
                .process((sum_l * self.output_gain * 0.85).tanh(), sr);
            let r = self
                .dc_r
                .process((sum_r * self.output_gain * 0.85).tanh(), sr);
            out_l[i] += l as f32;
            out_r[i] += r as f32;
        }
    }

    fn read_probe(&self, probe_id: &str) -> Option<Vec<f32>> {
        match probe_id {
            "swarm_spread_cents" => Some(vec![(self.swarm_spread * 65.0) as f32]),
            "voice_env" => {
                let pk = self
                    .voices
                    .iter()
                    .map(|v| v.env.level() as f32)
                    .fold(0.0f32, f32::max);
                Some(vec![pk])
            }
            _ => None,
        }
    }

    fn reset(&mut self) {
        self.age_counter = 0;
        self.dc_l.reset();
        self.dc_r.reset();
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
