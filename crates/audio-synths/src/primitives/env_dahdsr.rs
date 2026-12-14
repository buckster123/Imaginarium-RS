//! Looping, BPM-syncable DAHDSR envelope with musical analog exponential RC curves.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Idle,
    Delay,
    Attack,
    Hold,
    Decay,
    Sustain,
    Release,
}

#[derive(Debug, Clone)]
pub struct DahdsrParams {
    pub delay_s: f64,
    pub attack_s: f64,
    pub hold_s: f64,
    pub decay_s: f64,
    pub sustain: f64,
    pub release_s: f64,
    pub loop_env: bool,
    pub reset_on_trigger: bool,
}

impl Default for DahdsrParams {
    fn default() -> Self {
        Self {
            delay_s: 0.0,
            attack_s: 0.004,
            hold_s: 0.0,
            decay_s: 0.25,
            sustain: 0.65,
            release_s: 0.14,
            loop_env: false,
            reset_on_trigger: true,
        }
    }
}

/// Zero-allocation analog-curved DAHDSR envelope generator.
#[derive(Debug, Clone)]
pub struct Dahdsr {
    stage: Stage,
    level: f64,
    stage_timer: f64,
    velocity_scale: f64,
}

impl Default for Dahdsr {
    fn default() -> Self {
        Self::new()
    }
}

impl Dahdsr {
    pub fn new() -> Self {
        Self {
            stage: Stage::Idle,
            level: 0.0,
            stage_timer: 0.0,
            velocity_scale: 1.0,
        }
    }

    pub fn reset(&mut self) {
        self.stage = Stage::Idle;
        self.level = 0.0;
        self.stage_timer = 0.0;
        self.velocity_scale = 1.0;
    }

    pub fn trigger(&mut self, velocity: f32, vel_amount: f64, params: &DahdsrParams) {
        self.velocity_scale = (1.0 - vel_amount.clamp(0.0, 1.0))
            + vel_amount.clamp(0.0, 1.0) * f64::from(velocity.clamp(0.0, 1.0));
        if params.reset_on_trigger {
            self.level = 0.0;
        }
        self.stage_timer = 0.0;
        self.stage = if params.delay_s > 1e-4 {
            Stage::Delay
        } else {
            Stage::Attack
        };
    }

    pub fn release(&mut self) {
        if self.stage != Stage::Idle {
            self.stage = Stage::Release;
        }
    }

    pub fn is_active(&self) -> bool {
        self.stage != Stage::Idle
    }

    pub fn level(&self) -> f64 {
        self.level * self.velocity_scale
    }

    /// Advance one sample at `sample_rate` and return scaled envelope in `0.0..=1.0`.
    #[inline(always)]
    pub fn tick(&mut self, params: &DahdsrParams, sample_rate: f64) -> f64 {
        let dt = 1.0 / sample_rate.max(1.0);
        match self.stage {
            Stage::Idle => {}
            Stage::Delay => {
                self.stage_timer += dt;
                if self.stage_timer >= params.delay_s {
                    self.stage_timer = 0.0;
                    self.stage = Stage::Attack;
                }
            }
            Stage::Attack => {
                // Analog RC charging toward 1.25 so it reaches 1.0 briskly with exponential curve
                let t = params.attack_s.max(0.0005);
                let coeff = 1.0 - (-dt / (t * 0.45)).exp();
                self.level += (1.15 - self.level) * coeff;
                if self.level >= 1.0 {
                    self.level = 1.0;
                    self.stage_timer = 0.0;
                    self.stage = if params.hold_s > 1e-4 {
                        Stage::Hold
                    } else {
                        Stage::Decay
                    };
                }
            }
            Stage::Hold => {
                self.level = 1.0;
                self.stage_timer += dt;
                if self.stage_timer >= params.hold_s {
                    self.stage_timer = 0.0;
                    self.stage = Stage::Decay;
                }
            }
            Stage::Decay => {
                let sus = params.sustain.clamp(0.0, 1.0);
                let t = params.decay_s.max(0.001);
                let coeff = 1.0 - (-dt / (t * 0.35)).exp();
                self.level += (sus - self.level) * coeff;
                if (self.level - sus).abs() < 1e-3 {
                    self.level = sus;
                    if params.loop_env {
                        self.stage_timer = 0.0;
                        self.stage = Stage::Attack;
                    } else {
                        self.stage = Stage::Sustain;
                    }
                }
            }
            Stage::Sustain => {
                let sus = params.sustain.clamp(0.0, 1.0);
                self.level += (sus - self.level) * 0.01;
                if params.loop_env {
                    self.stage = Stage::Attack;
                }
            }
            Stage::Release => {
                let t = params.release_s.max(0.001);
                let coeff = 1.0 - (-dt / (t * 0.35)).exp();
                self.level *= 1.0 - coeff;
                if self.level < 1e-4 {
                    self.level = 0.0;
                    self.stage = Stage::Idle;
                }
            }
        }
        (self.level * self.velocity_scale).clamp(0.0, 1.0)
    }
}
