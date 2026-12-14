//! Pure-Rust Wave Digital Filter (WDF) Nonlinear Primitives (Phase 8):
//! - `WdfDiodeClipper`: Passive RC + antiparallel Shockley diode pair solved in wave-variable
//!   space (incident wave `a`, reflected wave `b`) via fast 3-step Newton-Raphson / hyperbolic
//!   Lambert-W approximation — genuine circuit impedance memory for warm analog overdrive.
//! - `WdfOpticalVactrol`: Nonlinear CdS photoresistor / LED optical vactrol RC model + 2-pole
//!   Low-Pass Gate (`Both | Lpf | Vca`) capturing classic West-Coast organic dual-stage decay.

/// Wave Digital Filter RC + Antiparallel Diode Pair Clipper (Fettweis WDF port topology).
#[derive(Debug, Clone)]
pub struct WdfDiodeClipper {
    /// Capacitor reflected wave memory (`b_c[n-1]`).
    cap_state: f64,
    /// Series resistance (Ohms) setting port impedance `R_s`.
    r_series: f64,
    /// Shunt capacitance (Farads) setting ultrasonic soft-knee rolloff.
    c_shunt: f64,
    /// Diode thermal voltage `eta * V_t` (typical silicon ~0.045V, germanium ~0.028V).
    vt: f64,
    /// Reverse saturation current `I_s` (Amps).
    is_sat: f64,
}

impl Default for WdfDiodeClipper {
    fn default() -> Self {
        Self::new(2_200.0, 4.7e-9)
    }
}

impl WdfDiodeClipper {
    pub fn new(r_series: f64, c_shunt: f64) -> Self {
        Self {
            cap_state: 0.0,
            r_series: r_series.max(100.0),
            c_shunt: c_shunt.clamp(1e-10, 1e-6),
            vt: 0.042,
            is_sat: 2.52e-9,
        }
    }

    pub fn reset(&mut self) {
        self.cap_state = 0.0;
    }

    /// Process one audio sample with `drive` (`0.0..=1.0`) and `asymmetry` (`-0.5..=0.5`).
    #[inline]
    pub fn process(&mut self, input: f64, drive: f64, asymmetry: f64, sample_rate: f64) -> f64 {
        let sr = sample_rate.max(8_000.0);
        let gain = 1.0 + drive.clamp(0.0, 1.0) * 14.0;
        let vin = (input * gain + asymmetry.clamp(-0.5, 0.5) * 0.18).clamp(-12.0, 12.0);

        // Parallel adaptor combining Voltage Source (R_s) and Shunt Capacitor (R_c = 1 / (2 * sr * C))
        let g_s = 1.0 / self.r_series;
        let g_c = 2.0 * sr * self.c_shunt;
        let g_p = g_s + g_c;
        let r_p = 1.0 / g_p;

        // Incident wave `a_d` arriving at the antiparallel diode port
        let a_d = (g_s * vin + g_c * self.cap_state) * r_p;

        // Solve Shockley antiparallel diode voltage `v` where `v + 2 * R_p * I_s * sinh(v / V_t) = a_d`
        // via 3-step clamped Newton-Raphson in log-safe domain.
        let mut v = a_d.clamp(-0.75, 0.75);
        let k = 2.0 * r_p * self.is_sat;
        for _ in 0..3 {
            let x = (v / self.vt).clamp(-22.0, 22.0);
            let s = x.sinh();
            let c = x.cosh();
            let f = v + k * s - a_d;
            let df = 1.0 + (k / self.vt) * c;
            v = (v - f / df.max(1.0)).clamp(-1.2, 1.2);
        }

        // Reflected wave back into the parallel RC junction & capacitor state update
        let b_d = 2.0 * v - a_d;
        self.cap_state = (2.0 * v - self.cap_state).clamp(-4.0, 4.0);
        let _ = b_d;

        // Normalize output smoothly back toward unity regardless of drive
        let norm = 1.0 / (0.65 + drive.clamp(0.0, 1.0) * 0.55);
        (v * norm * 1.45).tanh()
    }
}

/// Operating mode for `WdfOpticalVactrol` Low-Pass Gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VactrolMode {
    /// Simultaneous nonlinear Low-Pass Filter + VCA (classic West-Coast wooden pluck/ring!).
    Both,
    /// Low-Pass Filter only (signal stays audible at low cutoff).
    Lpf,
    /// VCA only (bright amplitude gate with vactrol lag).
    Vca,
}

/// Nonlinear CdS Photoresistor / LED Optical Vactrol + WDF 2-Pole Low-Pass Gate.
#[derive(Debug, Clone)]
pub struct WdfOpticalVactrol {
    /// Fast LED/photo-carrier charge state (`0..1`).
    fast_charge: f64,
    /// Slow CdS dark-resistance memory tail (`0..1`) giving the iconic organic dual-stage decay!
    slow_tail: f64,
    /// Two cascaded WDF/TPT filter integrators (12 dB/oct warm resonant LPG).
    s1: f64,
    s2: f64,
    last_conductance: f32,
}

impl Default for WdfOpticalVactrol {
    fn default() -> Self {
        Self::new()
    }
}

impl WdfOpticalVactrol {
    pub fn new() -> Self {
        Self {
            fast_charge: 0.0,
            slow_tail: 0.0,
            s1: 0.0,
            s2: 0.0,
            last_conductance: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.fast_charge = 0.0;
        self.slow_tail = 0.0;
        self.s1 = 0.0;
        self.s2 = 0.0;
        self.last_conductance = 0.0;
    }

    /// Ping the optical LED with a short percussive strike (`velocity` in `0..1`).
    pub fn strike(&mut self, velocity: f64) {
        let v = velocity.clamp(0.0, 1.0);
        self.fast_charge = (self.fast_charge + v * 1.15).min(1.0);
        self.slow_tail = (self.slow_tail + v * 0.75).min(1.0);
    }

    /// Current normalized photoresistor conductance (`0..1`, exposed as diagnostic probe).
    pub fn conductance(&self) -> f32 {
        self.last_conductance
    }

    /// Tick the vactrol RC model + 2-pole LPG filter for one sample.
    /// - `gate_cv`: sustained gate/envelope CV (`0..1`)
    /// - `damp`: decay damping (`0.0` = long wooden ring ~1.2s, `1.0` = tight bongo ~0.06s)
    /// - `resonance`: subtle warm LPG resonance (`0.0..=0.85`)
    #[inline]
    pub fn process(
        &mut self,
        input: f64,
        gate_cv: f64,
        damp: f64,
        resonance: f64,
        mode: VactrolMode,
        sample_rate: f64,
    ) -> f64 {
        let sr = sample_rate.max(8_000.0);
        let d = damp.clamp(0.0, 1.0);
        let cv = gate_cv.clamp(0.0, 1.0);

        // Asymmetric LED attack (~2.5 ms) vs dual-stage CdS photo-recovery decay
        let atk_coeff = 1.0 - (-1.0 / (0.0025 * sr)).exp();
        let fast_tau = 0.016 + (1.0 - d) * 0.14;
        let slow_tau = 0.055 + (1.0 - d) * 0.62;
        let fast_rel = 1.0 - (-1.0 / (fast_tau * sr)).exp();
        let slow_rel = 1.0 - (-1.0 / (slow_tau * sr)).exp();

        if cv > self.fast_charge {
            self.fast_charge += (cv - self.fast_charge) * atk_coeff;
        } else {
            self.fast_charge += (cv - self.fast_charge) * fast_rel;
        }
        if self.fast_charge > self.slow_tail {
            self.slow_tail += (self.fast_charge - self.slow_tail) * (atk_coeff * 0.35);
        } else {
            self.slow_tail += (self.fast_charge - self.slow_tail) * slow_rel;
        }

        // Nonlinear CdS conductance curve (snappy bright transient + silky warm tail)
        let cond = (0.62 * self.fast_charge + 0.38 * self.slow_tail).clamp(0.0, 1.0);
        self.last_conductance = cond as f32;

        // Map conductance to cutoff (70 Hz dark -> 11.5 kHz wide open)
        let cutoff_hz = 70.0 * (165.0f64).powf(cond.powf(0.85));
        let g = (std::f64::consts::PI * cutoff_hz.clamp(40.0, sr * 0.42) / sr).tan();
        let k = resonance.clamp(0.0, 0.85) * 1.65;

        // 2-pole TPT/WDF resonant low-pass gate
        let hp = (input - (k + g) * self.s1 - self.s2) / (1.0 + g * (g + k));
        let bp = g * hp + self.s1;
        self.s1 = (g * hp + bp).clamp(-4.0, 4.0);
        let lp = g * bp + self.s2;
        self.s2 = (g * bp + lp).clamp(-4.0, 4.0);

        match mode {
            VactrolMode::Both => lp * cond.powf(1.25),
            VactrolMode::Lpf => lp,
            VactrolMode::Vca => input * cond,
        }
    }
}
