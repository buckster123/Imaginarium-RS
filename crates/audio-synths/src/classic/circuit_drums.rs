//! `Circuit-Drums` — Pure-Circuit 808/909-Class Analog Drum Synthesizer (zero samples!).
//!
//! Synthesizes every percussion voice algorithmically at 48 kHz:
//! - Kick (MIDI 35/36): Bridged-T damped pitch-swept sine/sub + transient click + drive
//! - Rimshot (MIDI 37): Dual-mode woody resonant click
//! - Snare (MIDI 38/40): Dual detuned bridged-T body tones + high-passed snappy noise
//! - Handclap (MIDI 39): 4-tap micro-delayed bandpass noise burst (0/10/21/32 ms) + tail
//! - Closed Hat (MIDI 42/44) & Open Hat (MIDI 46, choked by CH): 6-oscillator inharmonic
//!   Schmitt-trigger square-wave metallic network through resonant bandpass + highpass
//! - Low/Mid/High Toms (MIDI 41/43, 45/47, 48/50): Tuned bridged-T pitch-drop drums
//! - Cowbell (MIDI 56): Classic dual 540 Hz + 800 Hz square-wave bandpass metallic bell

use audio_core::{
    ControlSpec, ControlValue, InstrumentManifest, ProbeSpec, SeededRng, UniversalSynth,
};

#[derive(Debug, Clone)]
struct KickVoice {
    active: bool,
    t: f64,
    phase: f64,
    vel: f64,
}

#[derive(Debug, Clone)]
struct SnareVoice {
    active: bool,
    t: f64,
    ph1: f64,
    ph2: f64,
    hp_z: f64,
    vel: f64,
}

#[derive(Debug, Clone)]
struct ClapVoice {
    active: bool,
    t: f64,
    bp1: f64,
    bp2: f64,
    vel: f64,
}

#[derive(Debug, Clone)]
struct HatVoice {
    active: bool,
    is_open: bool,
    t: f64,
    phases: [f64; 6],
    hp1: f64,
    hp2: f64,
    vel: f64,
}

#[derive(Debug, Clone)]
struct TomVoice {
    active: bool,
    t: f64,
    phase: f64,
    base_hz: f64,
    pan: f64,
    vel: f64,
}

#[derive(Debug, Clone)]
struct MetallicVoice {
    active: bool,
    is_rim: bool,
    t: f64,
    ph1: f64,
    ph2: f64,
    bp1: f64,
    bp2: f64,
    vel: f64,
}

/// Pure-circuit 808/909-inspired analog drum machine implementing `UniversalSynth`.
pub struct CircuitDrumsSynth {
    kick: KickVoice,
    snare: SnareVoice,
    clap: ClapVoice,
    hat: HatVoice,
    toms: [TomVoice; 3],
    metal: MetallicVoice,
    rng: SeededRng,
    base_seed: u64,
    // Tunable circuit parameters
    kick_tune_hz: f64,
    kick_decay_s: f64,
    kick_punch: f64,
    kick_drive: f64,
    snare_tone_hz: f64,
    snare_snappy: f64,
    snare_decay_s: f64,
    clap_spread_ms: f64,
    clap_decay_s: f64,
    hat_tone: f64,
    hat_closed_decay_s: f64,
    hat_open_decay_s: f64,
    tom_tune: f64,
    tom_decay_s: f64,
    output_gain: f64,
    last_env: f32,
}

const METAL_FREQS: [f64; 6] = [205.3, 304.4, 369.6, 522.7, 540.0, 800.0];

impl CircuitDrumsSynth {
    pub fn new(seed: u64) -> Self {
        Self {
            kick: KickVoice {
                active: false,
                t: 0.0,
                phase: 0.0,
                vel: 0.0,
            },
            snare: SnareVoice {
                active: false,
                t: 0.0,
                ph1: 0.0,
                ph2: 0.0,
                hp_z: 0.0,
                vel: 0.0,
            },
            clap: ClapVoice {
                active: false,
                t: 0.0,
                bp1: 0.0,
                bp2: 0.0,
                vel: 0.0,
            },
            hat: HatVoice {
                active: false,
                is_open: false,
                t: 0.0,
                phases: [0.0; 6],
                hp1: 0.0,
                hp2: 0.0,
                vel: 0.0,
            },
            toms: [
                TomVoice {
                    active: false,
                    t: 0.0,
                    phase: 0.0,
                    base_hz: 82.0,
                    pan: -0.35,
                    vel: 0.0,
                },
                TomVoice {
                    active: false,
                    t: 0.0,
                    phase: 0.0,
                    base_hz: 118.0,
                    pan: 0.0,
                    vel: 0.0,
                },
                TomVoice {
                    active: false,
                    t: 0.0,
                    phase: 0.0,
                    base_hz: 168.0,
                    pan: 0.35,
                    vel: 0.0,
                },
            ],
            metal: MetallicVoice {
                active: false,
                is_rim: false,
                t: 0.0,
                ph1: 0.0,
                ph2: 0.0,
                bp1: 0.0,
                bp2: 0.0,
                vel: 0.0,
            },
            rng: SeededRng::new(seed),
            base_seed: seed,
            kick_tune_hz: 52.0,
            kick_decay_s: 0.36,
            kick_punch: 0.72,
            kick_drive: 0.32,
            snare_tone_hz: 185.0,
            snare_snappy: 0.78,
            snare_decay_s: 0.19,
            clap_spread_ms: 10.5,
            clap_decay_s: 0.24,
            hat_tone: 0.75,
            hat_closed_decay_s: 0.055,
            hat_open_decay_s: 0.34,
            tom_tune: 1.0,
            tom_decay_s: 0.26,
            output_gain: 0.92,
            last_env: 0.0,
        }
    }
}

impl UniversalSynth for CircuitDrumsSynth {
    fn manifest(&self) -> InstrumentManifest {
        InstrumentManifest {
            id: "circuit_drums".into(),
            display_name: "Circuit-Drums Analog Drum Lab".into(),
            category: "va_drums".into(),
            max_polyphony: 8,
            controls: vec![
                c(
                    "kick_tune_hz",
                    "Kick Tune",
                    "kick",
                    self.kick_tune_hz,
                    32.0,
                    95.0,
                    "Hz",
                ),
                c(
                    "kick_decay_s",
                    "Kick Decay",
                    "kick",
                    self.kick_decay_s,
                    0.08,
                    1.4,
                    "s",
                ),
                c(
                    "kick_punch",
                    "Kick Punch",
                    "kick",
                    self.kick_punch,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "kick_drive",
                    "Kick Drive",
                    "kick",
                    self.kick_drive,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "snare_tone_hz",
                    "Snare Body",
                    "snare",
                    self.snare_tone_hz,
                    110.0,
                    320.0,
                    "Hz",
                ),
                c(
                    "snare_snappy",
                    "Snare Snappy",
                    "snare",
                    self.snare_snappy,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "snare_decay_s",
                    "Snare Decay",
                    "snare",
                    self.snare_decay_s,
                    0.06,
                    0.7,
                    "s",
                ),
                c(
                    "clap_spread_ms",
                    "Clap Burst Spread",
                    "clap",
                    self.clap_spread_ms,
                    4.0,
                    22.0,
                    "ms",
                ),
                c(
                    "clap_decay_s",
                    "Clap Tail Decay",
                    "clap",
                    self.clap_decay_s,
                    0.08,
                    0.8,
                    "s",
                ),
                c(
                    "hat_tone",
                    "Hat Metallic Tone",
                    "hat",
                    self.hat_tone,
                    0.1,
                    1.0,
                    "",
                ),
                c(
                    "hat_closed_decay_s",
                    "Closed Hat Decay",
                    "hat",
                    self.hat_closed_decay_s,
                    0.015,
                    0.18,
                    "s",
                ),
                c(
                    "hat_open_decay_s",
                    "Open Hat Decay",
                    "hat",
                    self.hat_open_decay_s,
                    0.12,
                    1.2,
                    "s",
                ),
                c(
                    "tom_tune",
                    "Tom Tune Ratio",
                    "toms",
                    self.tom_tune,
                    0.5,
                    2.0,
                    "x",
                ),
                c(
                    "tom_decay_s",
                    "Tom Decay",
                    "toms",
                    self.tom_decay_s,
                    0.08,
                    0.8,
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
            probes: vec![ProbeSpec {
                id: "voice_env".into(),
                label: "Drum Kit Peak Level".into(),
                unit: "norm".into(),
                channels: 1,
            }],
        }
    }

    fn note_on(&mut self, note: u8, velocity: f32, seed: u64) {
        let vel = f64::from(velocity.clamp(0.05, 1.0));
        self.rng = SeededRng::new(self.base_seed ^ seed);
        match note {
            35 | 36 => {
                self.kick.active = true;
                self.kick.t = 0.0;
                self.kick.phase = 0.0;
                self.kick.vel = vel;
            }
            37 => {
                self.metal.active = true;
                self.metal.is_rim = true;
                self.metal.t = 0.0;
                self.metal.ph1 = 0.0;
                self.metal.ph2 = 0.0;
                self.metal.vel = vel;
            }
            38 | 40 => {
                self.snare.active = true;
                self.snare.t = 0.0;
                self.snare.ph1 = 0.0;
                self.snare.ph2 = 0.0;
                self.snare.vel = vel;
            }
            39 => {
                self.clap.active = true;
                self.clap.t = 0.0;
                self.clap.vel = vel;
            }
            42 | 44 => {
                // Closed hat chokes open hat cleanly!
                self.hat.active = true;
                self.hat.is_open = false;
                self.hat.t = 0.0;
                self.hat.vel = vel;
            }
            46 => {
                self.hat.active = true;
                self.hat.is_open = true;
                self.hat.t = 0.0;
                self.hat.vel = vel;
            }
            41 | 43 => {
                self.toms[0].active = true;
                self.toms[0].t = 0.0;
                self.toms[0].phase = 0.0;
                self.toms[0].vel = vel;
            }
            45 | 47 => {
                self.toms[1].active = true;
                self.toms[1].t = 0.0;
                self.toms[1].phase = 0.0;
                self.toms[1].vel = vel;
            }
            48 | 50 => {
                self.toms[2].active = true;
                self.toms[2].t = 0.0;
                self.toms[2].phase = 0.0;
                self.toms[2].vel = vel;
            }
            56 => {
                self.metal.active = true;
                self.metal.is_rim = false;
                self.metal.t = 0.0;
                self.metal.ph1 = 0.0;
                self.metal.ph2 = 0.0;
                self.metal.vel = vel;
            }
            _ => {
                // Default fallback maps pitched notes >= 57 to tuned high tom
                let idx = (note as usize) % 3;
                self.toms[idx].active = true;
                self.toms[idx].t = 0.0;
                self.toms[idx].phase = 0.0;
                self.toms[idx].vel = vel;
            }
        }
    }

    fn note_off(&mut self, _note: u8) {
        // Analog circuit drums are one-shot trigger voices
    }

    fn set_param(&mut self, param_id: &str, value: &ControlValue) -> bool {
        let Some(v) = value.as_f64() else {
            return false;
        };
        match param_id {
            "kick_tune_hz" => self.kick_tune_hz = v.clamp(32.0, 95.0),
            "kick_decay_s" => self.kick_decay_s = v.clamp(0.08, 1.4),
            "kick_punch" => self.kick_punch = v.clamp(0.0, 1.0),
            "kick_drive" => self.kick_drive = v.clamp(0.0, 1.0),
            "snare_tone_hz" => self.snare_tone_hz = v.clamp(110.0, 320.0),
            "snare_snappy" => self.snare_snappy = v.clamp(0.0, 1.0),
            "snare_decay_s" => self.snare_decay_s = v.clamp(0.06, 0.7),
            "clap_spread_ms" => self.clap_spread_ms = v.clamp(4.0, 22.0),
            "clap_decay_s" => self.clap_decay_s = v.clamp(0.08, 0.8),
            "hat_tone" => self.hat_tone = v.clamp(0.1, 1.0),
            "hat_closed_decay_s" => self.hat_closed_decay_s = v.clamp(0.015, 0.18),
            "hat_open_decay_s" => self.hat_open_decay_s = v.clamp(0.12, 1.2),
            "tom_tune" => self.tom_tune = v.clamp(0.5, 2.0),
            "tom_decay_s" => self.tom_decay_s = v.clamp(0.08, 0.8),
            "output_gain" => self.output_gain = v.clamp(0.0, 2.0),
            _ => return false,
        }
        true
    }

    fn process_block(&mut self, sample_rate: u32, out_l: &mut [f32], out_r: &mut [f32]) {
        let sr = f64::from(sample_rate.max(8_000));
        let dt = 1.0 / sr;
        let tau = 2.0 * std::f64::consts::PI;
        let mut peak = 0.0f32;

        for i in 0..out_l.len().min(out_r.len()) {
            let mut sum_l = 0.0f64;
            let mut sum_r = 0.0f64;
            let noise = f64::from(self.rng.next_bipolar());

            // 1. Bridged-T Analog Kick
            if self.kick.active {
                let t = self.kick.t;
                let env = (-t / (self.kick_decay_s * 0.42)).exp();
                let pitch_env = (-t / 0.022).exp();
                let hz = self.kick_tune_hz + self.kick_punch * 195.0 * pitch_env;
                self.kick.phase += tau * hz * dt;
                let click = (-t / 0.0022).exp() * self.kick_punch * 0.45 * (noise * 0.35 + 0.65);
                let raw = (self.kick.phase.sin() * env + click) * (1.0 + self.kick_drive * 2.2);
                let s = raw.tanh() * self.kick.vel * 0.92;
                sum_l += s;
                sum_r += s;
                self.kick.t += dt;
                if env < 1e-4 {
                    self.kick.active = false;
                }
            }

            // 2. Dual-Oscillator + Snappy Noise Snare
            if self.snare.active {
                let t = self.snare.t;
                let body_env = (-t / 0.055).exp();
                let nz_env = (-t / (self.snare_decay_s * 0.48)).exp();
                self.snare.ph1 += tau * self.snare_tone_hz * dt;
                self.snare.ph2 += tau * (self.snare_tone_hz * 1.78) * dt;
                let body = (0.65 * self.snare.ph1.sin() + 0.35 * self.snare.ph2.sin()) * body_env;
                // 1-pole HP on noise for crisp snare wires
                self.snare.hp_z += 0.22 * (noise - self.snare.hp_z);
                let hp_nz = (noise - self.snare.hp_z) * nz_env * self.snare_snappy * 0.85;
                let s = ((body * 0.72 + hp_nz) * 1.15).tanh() * self.snare.vel * 0.78;
                sum_l += s * 0.97;
                sum_r += s * 1.03;
                self.snare.t += dt;
                if nz_env < 1e-4 && body_env < 1e-4 {
                    self.snare.active = false;
                }
            }

            // 3. 4-Tap Multi-Burst Handclap
            if self.clap.active {
                let t = self.clap.t;
                let sp = self.clap_spread_ms * 0.001;
                let mut burst = 0.0f64;
                for k in 0..3 {
                    let tk = t - f64::from(k) * sp;
                    if tk >= 0.0 && tk < sp {
                        burst += (-tk / 0.0045).exp();
                    }
                }
                let tail_t = t - 3.0 * sp;
                let tail = if tail_t >= 0.0 {
                    (-tail_t / (self.clap_decay_s * 0.45)).exp() * 0.85
                } else {
                    0.0
                };
                // Bandpass noise around ~1.2 kHz
                let f_bp = 0.14;
                self.clap.bp1 += f_bp * (noise - self.clap.bp1 - 0.55 * self.clap.bp2);
                self.clap.bp2 += f_bp * self.clap.bp1;
                let s = (self.clap.bp1 * 2.2 * (burst + tail)).tanh() * self.clap.vel * 0.68;
                sum_l += s * 1.06;
                sum_r += s * 0.94;
                self.clap.t += dt;
                if tail_t > self.clap_decay_s * 3.5 {
                    self.clap.active = false;
                }
            }

            // 4. 6-Oscillator Schmitt-Trigger Metallic Hi-Hat (CH / OH)
            if self.hat.active {
                let t = self.hat.t;
                let dec = if self.hat.is_open {
                    self.hat_open_decay_s
                } else {
                    self.hat_closed_decay_s
                };
                let env = (-t / (dec * 0.42)).exp();
                let mut metal = 0.0f64;
                for (k, &base_f) in METAL_FREQS.iter().enumerate() {
                    let f = base_f * (0.75 + 0.55 * self.hat_tone);
                    self.hat.phases[k] = (self.hat.phases[k] + f * dt).fract();
                    metal += if self.hat.phases[k] < 0.5 { 1.0 } else { -1.0 };
                }
                metal = metal / 6.0 + noise * 0.18;
                // 2-stage highpass to isolate crisp metallic shimmer (> 6 kHz)
                let a = 0.55;
                self.hat.hp1 += a * (metal - self.hat.hp1);
                let h1 = metal - self.hat.hp1;
                self.hat.hp2 += a * (h1 - self.hat.hp2);
                let h2 = h1 - self.hat.hp2;
                let s = (h2 * 1.8 * env).tanh() * self.hat.vel * 0.52;
                sum_l += s * 0.92;
                sum_r += s * 1.08;
                self.hat.t += dt;
                if env < 1e-4 {
                    self.hat.active = false;
                }
            }

            // 5. Low / Mid / High Tuned Toms
            for tom in &mut self.toms {
                if !tom.active {
                    continue;
                }
                let t = tom.t;
                let env = (-t / (self.tom_decay_s * 0.45)).exp();
                let hz = tom.base_hz * self.tom_tune * (1.0 + 0.65 * (-t / 0.03).exp());
                tom.phase += tau * hz * dt;
                let s = (tom.phase.sin() * env * 1.15).tanh() * tom.vel * 0.72;
                sum_l += s * (1.0 - tom.pan * 0.5);
                sum_r += s * (1.0 + tom.pan * 0.5);
                tom.t += dt;
                if env < 1e-4 {
                    tom.active = false;
                }
            }

            // 6. Rimshot / Metallic Cowbell
            if self.metal.active {
                let t = self.metal.t;
                let dec = if self.metal.is_rim { 0.018 } else { 0.18 };
                let env = (-t / dec).exp();
                let (f1, f2) = if self.metal.is_rim {
                    (465.0, 1680.0)
                } else {
                    (540.0, 800.0)
                };
                self.metal.ph1 = (self.metal.ph1 + f1 * dt).fract();
                self.metal.ph2 = (self.metal.ph2 + f2 * dt).fract();
                let sq = (if self.metal.ph1 < 0.5 { 0.5 } else { -0.5 })
                    + (if self.metal.ph2 < 0.5 { 0.5 } else { -0.5 });
                let f_bp = if self.metal.is_rim { 0.18 } else { 0.10 };
                self.metal.bp1 += f_bp * (sq - self.metal.bp1 - 0.35 * self.metal.bp2);
                self.metal.bp2 += f_bp * self.metal.bp1;
                let s = (self.metal.bp1 * 1.8 * env).tanh() * self.metal.vel * 0.62;
                sum_l += s;
                sum_r += s;
                self.metal.t += dt;
                if env < 1e-4 {
                    self.metal.active = false;
                }
            }

            let l = (sum_l * self.output_gain).tanh() as f32;
            let r = (sum_r * self.output_gain).tanh() as f32;
            out_l[i] += l;
            out_r[i] += r;
            peak = peak.max(l.abs()).max(r.abs());
        }
        self.last_env = peak.min(1.0);
    }

    fn read_probe(&self, probe_id: &str) -> Option<Vec<f32>> {
        if probe_id == "voice_env" {
            Some(vec![self.last_env])
        } else {
            None
        }
    }

    fn reset(&mut self) {
        self.kick.active = false;
        self.snare.active = false;
        self.clap.active = false;
        self.hat.active = false;
        for t in &mut self.toms {
            t.active = false;
        }
        self.metal.active = false;
        self.last_env = 0.0;
        self.rng = SeededRng::new(self.base_seed);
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
