//! `Eigen-Mesh` — Live-Sculpted 32×32 2D FDTD Acoustic Matter (Phase 9).
//!
//! Pure-Rust 2D Finite-Difference Time-Domain (FDTD) wave-equation physical plate/membrane
//! (`32 × 32 = 1,024` float cells — L1-cache resident, zero heap allocations per block):
//! - Per-cell spatially sculpted tension/wave-speed map, damping map, and cubic metallic
//!   nonlinearity (`tension_nl`) for authentic pitch-glide under hard strikes.
//! - 5 live-morphable material topologies (`drumhead`, `cathedral_plate`, `liquid_mercury`,
//!   `hollow_frame`, `split_bridge`) + interactive brush (`stiff_x`, `stiff_y`, `stiff_brush`).
//! - 4 physical exciters (`felt_mallet`, `rosin_bow`, `air_jet`, `plucked_wire`) plus
//!   live external cross-track audio excitation via `feed_sidechain_block` (`preset: "exciter:<track_id>"`).
//! - Orbiting stereo virtual pickups (`pickup_orbit_hz`, `pickup_radius`) with bilinear
//!   mesh readout for true acoustic Doppler spatialization.
//! - Live `mesh_grid_8x8` (64-float) telemetry probe powering the Vue 2D Ripple Tank!

use std::f32::consts::TAU;

use audio_core::{
    ControlSpec, ControlValue, InstrumentManifest, MacroSpec, ProbeSpec, SeededRng, UniversalSynth,
};

use crate::primitives::{midi_note_to_hz, Dahdsr, DahdsrParams, DcBlocker};

pub const MESH_N: usize = 32;
pub const MESH_CELLS: usize = MESH_N * MESH_N;
const WG_MAX: usize = 2048;

pub struct EigenMeshSynth {
    // 2D FDTD wave state (32x32)
    u_prev: [f32; MESH_CELLS],
    u_curr: [f32; MESH_CELLS],
    u_next: [f32; MESH_CELLS],
    // Spatially sculpted local wave speed^2 (CFL <= 0.46) & local damping factor
    c2_map: [f32; MESH_CELLS],
    damp_map: [f32; MESH_CELLS],
    // Sympathetic pitch-locking stereo waveguide coupler (tunes 2D modes musically to MIDI/microtonal pitch)
    wg_l: [f32; WG_MAX],
    wg_r: [f32; WG_MAX],
    wg_pos: usize,

    // Parameters
    material_map: u8, // 0=drumhead, 1=cathedral_plate, 2=liquid_mercury, 3=hollow_frame, 4=split_bridge
    exciter_mode: u8, // 0=felt_mallet, 1=rosin_bow, 2=air_jet, 3=plucked_wire
    tension: f32,
    damping: f32,
    tension_nl: f32,
    strike_x: f32,
    strike_y: f32,
    stiff_x: f32,
    stiff_y: f32,
    stiff_brush: f32, // -1 (soft damper) .. +1 (rigid steel pin)
    pickup_orbit_hz: f32,
    pickup_radius: f32,
    pitch_couple: f32,
    tone_lp_hz: f32,
    output_gain: f32,
    map_dirty: bool,

    // Active excitation & voice state
    active_key: Option<u8>,
    midi_pitch: f64,
    velocity: f32,
    env: Dahdsr,
    strike_env: f32,
    bow_phase: f32,
    orbit_phase: f32,
    rng: SeededRng,

    // External sidechain exciter ring
    sc_buf: [f32; 256],
    sc_len: usize,

    // Output polish & DC blocking
    lp_l: f32,
    lp_r: f32,
    dc_l: DcBlocker,
    dc_r: DcBlocker,

    // Probes
    last_energy: f32,
    last_pickup_xy: [f32; 4],
    last_grid_8x8: [f32; 64],
}

impl EigenMeshSynth {
    pub fn new(seed: u64) -> Self {
        let mut s = Self {
            u_prev: [0.0; MESH_CELLS],
            u_curr: [0.0; MESH_CELLS],
            u_next: [0.0; MESH_CELLS],
            c2_map: [0.22; MESH_CELLS],
            damp_map: [0.996; MESH_CELLS],
            wg_l: [0.0; WG_MAX],
            wg_r: [0.0; WG_MAX],
            wg_pos: 0,
            material_map: 1,
            exciter_mode: 0,
            tension: 0.56,
            damping: 0.24,
            tension_nl: 0.25,
            strike_x: 0.38,
            strike_y: 0.42,
            stiff_x: 0.5,
            stiff_y: 0.5,
            stiff_brush: 0.0,
            pickup_orbit_hz: 0.65,
            pickup_radius: 0.26,
            pitch_couple: 0.52,
            tone_lp_hz: 6800.0,
            output_gain: 0.9,
            map_dirty: true,
            active_key: None,
            midi_pitch: 60.0,
            velocity: 0.0,
            env: Dahdsr::new(),
            strike_env: 0.0,
            bow_phase: 0.0,
            orbit_phase: 0.0,
            rng: SeededRng::new(seed ^ 0x4549_4745_4E4D_4553),
            sc_buf: [0.0; 256],
            sc_len: 0,
            lp_l: 0.0,
            lp_r: 0.0,
            dc_l: DcBlocker::default(),
            dc_r: DcBlocker::default(),
            last_energy: 0.0,
            last_pickup_xy: [0.35, 0.5, 0.65, 0.5],
            last_grid_8x8: [0.0; 64],
        };
        s.rebuild_material_maps();
        s
    }

    fn rebuild_material_maps(&mut self) {
        // Mk1.1 Exact 2D Wave-Equation Pitch Calibration:
        // Fundamental standing mode of an N×N Dirichlet plate is f_{1,1} = c * sr * sqrt(2) / (2*(N-1)).
        // Solving for c^2 gives exact musical pitch alignment while respecting strict 2D CFL (c^2 <= 0.44)!
        let hz = (midi_note_to_hz(self.midi_pitch) as f32).clamp(36.0, 2400.0);
        let c_exact = (hz * 2.0 * (MESH_N - 1) as f32) / (48_000.0 * std::f32::consts::SQRT_2);
        let base_c2 = (c_exact * c_exact * (0.85 + self.tension * 0.30)).clamp(0.012, 0.42);
        let base_damp = (0.9994 - self.damping * 0.0085).clamp(0.980, 0.9994);

        let bx = self.stiff_x * (MESH_N - 1) as f32;
        let by = self.stiff_y * (MESH_N - 1) as f32;

        for y in 0..MESH_N {
            let yn = y as f32 / (MESH_N - 1) as f32;
            let dy_c = yn - 0.5;
            for x in 0..MESH_N {
                let xn = x as f32 / (MESH_N - 1) as f32;
                let dx_c = xn - 0.5;
                let r = (dx_c * dx_c + dy_c * dy_c).sqrt();
                let idx = y * MESH_N + x;

                let (mut c2, mut dp) = match self.material_map {
                    // 0: Circular stretched drumhead (clamped outside r > 0.46)
                    0 => {
                        if r > 0.46 {
                            (0.02, 0.85)
                        } else {
                            (base_c2 * (1.0 - 0.12 * r), base_damp)
                        }
                    }
                    // 1: Cathedral bronze/wood plate (radial harmonic stiffness gradient)
                    1 => {
                        let rim = 1.0 + 0.18 * (r * std::f32::consts::PI).cos();
                        (base_c2 * rim, base_damp + 0.0003)
                    }
                    // 2: Liquid mercury (rippling sinusoidal density waves)
                    2 => {
                        let wave = 1.0 + 0.24 * (xn * 12.566).sin() * (yn * 9.424).cos();
                        (base_c2 * wave, base_damp)
                    }
                    // 3: Hollow frame (central acoustic hole creates exotic dual-ring modes)
                    3 => {
                        if r < 0.16 {
                            (0.015, 0.86)
                        } else {
                            (base_c2 * 1.06, base_damp)
                        }
                    }
                    // 4: Split bridge (stiff diagonal rib dividing two resonant chambers)
                    _ => {
                        let rib = (xn - yn).abs();
                        if rib < 0.055 {
                            (base_c2 * 1.25, base_damp - 0.003)
                        } else {
                            (base_c2 * (0.88 + 0.22 * xn), base_damp)
                        }
                    }
                };

                // Interactive Vue Ripple-Tank brush: paint stiff/soft zone anywhere on the plate!
                if self.stiff_brush.abs() > 0.01 {
                    let dbx = x as f32 - bx;
                    let dby = y as f32 - by;
                    let g = (-(dbx * dbx + dby * dby) / 14.0).exp();
                    if self.stiff_brush > 0.0 {
                        c2 *= 1.0 + self.stiff_brush * 0.65 * g;
                    } else {
                        dp -= (-self.stiff_brush) * 0.08 * g;
                        c2 *= 1.0 - (-self.stiff_brush) * 0.45 * g;
                    }
                }

                // Dirichlet rim damping on outer border
                if x == 0 || x == MESH_N - 1 || y == 0 || y == MESH_N - 1 {
                    c2 = 0.0;
                    dp = 0.0;
                }

                self.c2_map[idx] = c2.clamp(0.0, 0.44);
                self.damp_map[idx] = dp.clamp(0.0, 0.9995);
            }
        }
        self.map_dirty = false;
    }

    fn inject_gaussian(&mut self, fx: f32, fy: f32, amp: f32, radius: f32) {
        let cx = fx.clamp(0.08, 0.92) * (MESH_N - 1) as f32;
        let cy = fy.clamp(0.08, 0.92) * (MESH_N - 1) as f32;
        let inv_2r2 = 1.0 / (2.0 * radius * radius).max(0.5);
        for y in 1..(MESH_N - 1) {
            let dy = y as f32 - cy;
            if dy.abs() > radius * 3.0 {
                continue;
            }
            for x in 1..(MESH_N - 1) {
                let dx = x as f32 - cx;
                if dx.abs() > radius * 3.0 {
                    continue;
                }
                let g = (-(dx * dx + dy * dy) * inv_2r2).exp();
                let idx = y * MESH_N + x;
                self.u_curr[idx] = (self.u_curr[idx] + amp * g).clamp(-2.5, 2.5);
            }
        }
    }

    #[inline]
    fn sample_bilinear(&self, fx: f32, fy: f32) -> f32 {
        let gx = fx.clamp(0.04, 0.96) * (MESH_N - 1) as f32;
        let gy = fy.clamp(0.04, 0.96) * (MESH_N - 1) as f32;
        let x0 = (gx.floor() as usize).min(MESH_N - 2);
        let y0 = (gy.floor() as usize).min(MESH_N - 2);
        let tx = gx - x0 as f32;
        let ty = gy - y0 as f32;
        let v00 = self.u_curr[y0 * MESH_N + x0];
        let v10 = self.u_curr[y0 * MESH_N + x0 + 1];
        let v01 = self.u_curr[(y0 + 1) * MESH_N + x0];
        let v11 = self.u_curr[(y0 + 1) * MESH_N + x0 + 1];
        let a = v00 + (v10 - v00) * tx;
        let b = v01 + (v11 - v01) * tx;
        a + (b - a) * ty
    }

    fn trigger_note(&mut self, key_id: u8, midi_pitch: f64, velocity: f32, seed: u64) {
        self.active_key = Some(key_id);
        self.midi_pitch = midi_pitch;
        self.velocity = velocity.clamp(0.05, 1.0);
        self.rng = SeededRng::new(seed ^ 0x4549_4745_4E32_4446);
        let ep = DahdsrParams {
            attack_s: 0.008,
            decay_s: 0.35,
            sustain: if matches!(self.exciter_mode, 1 | 2) {
                0.78
            } else {
                0.22
            },
            release_s: 0.45,
            ..Default::default()
        };
        self.env.trigger(self.velocity, 0.75, &ep);
        self.strike_env = self.velocity;
        self.rebuild_material_maps();

        // Inject crisp physical mallet/pluck impulse right onto the 2D surface
        let radius = match self.exciter_mode {
            0 => 2.1, // felt mallet (warm, rounded)
            3 => 1.1, // plucked wire (bright, crisp)
            _ => 1.6,
        };
        self.inject_gaussian(self.strike_x, self.strike_y, 0.55 * self.velocity, radius);
    }

    fn update_grid_probe(&mut self) {
        // Downsample 32x32 -> 8x8 (4x4 cell averages) for Vue Ripple Tank telemetry
        for gy in 0..8 {
            for gx in 0..8 {
                let mut acc = 0.0f32;
                for dy in 0..4 {
                    let row = (gy * 4 + dy) * MESH_N;
                    for dx in 0..4 {
                        acc += self.u_curr[row + gx * 4 + dx];
                    }
                }
                self.last_grid_8x8[gy * 8 + gx] = (acc / 16.0).clamp(-1.0, 1.0);
            }
        }
    }
}

impl UniversalSynth for EigenMeshSynth {
    fn manifest(&self) -> InstrumentManifest {
        InstrumentManifest {
            id: "eigen_mesh".into(),
            display_name: "Eigen-Mesh 32×32 2D FDTD Acoustic Matter".into(),
            category: "post_human".into(),
            max_polyphony: 1,
            controls: vec![
                ControlSpec {
                    id: "material_map".into(),
                    label: "Material Topology".into(),
                    group: "Matter".into(),
                    default: ControlValue::Float { value: 1.0 },
                    min: Some(0.0),
                    max: Some(4.0),
                    unit: None,
                    variants: vec![
                        "drumhead".into(),
                        "cathedral_plate".into(),
                        "liquid_mercury".into(),
                        "hollow_frame".into(),
                        "split_bridge".into(),
                    ],
                },
                ControlSpec {
                    id: "exciter_mode".into(),
                    label: "Physical Exciter".into(),
                    group: "Exciter".into(),
                    default: ControlValue::Float { value: 0.0 },
                    min: Some(0.0),
                    max: Some(3.0),
                    unit: None,
                    variants: vec![
                        "felt_mallet".into(),
                        "rosin_bow".into(),
                        "air_jet".into(),
                        "plucked_wire".into(),
                    ],
                },
                c("tension", "Surface Tension", "Matter", 0.56, 0.05, 1.0, ""),
                c("damping", "Surface Damping", "Matter", 0.24, 0.02, 1.0, ""),
                c(
                    "tension_nl",
                    "Metallic Nonlinearity",
                    "Matter",
                    0.25,
                    0.0,
                    1.0,
                    "",
                ),
                c("strike_x", "Strike X", "Exciter", 0.38, 0.08, 0.92, ""),
                c("strike_y", "Strike Y", "Exciter", 0.42, 0.08, 0.92, ""),
                c(
                    "stiff_x",
                    "Brush Zone X",
                    "Sculpt Brush",
                    0.5,
                    0.08,
                    0.92,
                    "",
                ),
                c(
                    "stiff_y",
                    "Brush Zone Y",
                    "Sculpt Brush",
                    0.5,
                    0.08,
                    0.92,
                    "",
                ),
                c(
                    "stiff_brush",
                    "Stiff / Soft Brush",
                    "Sculpt Brush",
                    0.0,
                    -1.0,
                    1.0,
                    "",
                ),
                c(
                    "pickup_orbit_hz",
                    "Doppler Orbit Rate",
                    "Pickups",
                    0.65,
                    0.0,
                    6.0,
                    "Hz",
                ),
                c(
                    "pickup_radius",
                    "Pickup Orbit Radius",
                    "Pickups",
                    0.26,
                    0.04,
                    0.42,
                    "",
                ),
                c(
                    "pitch_couple",
                    "Sympathetic Pitch Lock",
                    "Tone",
                    0.52,
                    0.0,
                    1.0,
                    "",
                ),
                c(
                    "tone_lp_hz",
                    "Velvet LP Polish",
                    "Tone",
                    6800.0,
                    400.0,
                    18000.0,
                    "Hz",
                ),
                c("output_gain", "Output Gain", "Output", 0.9, 0.0, 2.0, ""),
            ],
            macros: vec![MacroSpec {
                id: "mercury_morph".into(),
                label: "Mercury Morph".into(),
                description: "Warps tension, metallic nonlinearity, and orbiting pickup speed."
                    .into(),
                targets: vec![
                    "tension".into(),
                    "tension_nl".into(),
                    "pickup_orbit_hz".into(),
                ],
            }],
            probes: vec![
                ProbeSpec {
                    id: "mesh_energy".into(),
                    label: "2D FDTD Kinetic Energy".into(),
                    unit: "rms".into(),
                    channels: 1,
                },
                ProbeSpec {
                    id: "pickup_xy".into(),
                    label: "Stereo Virtual Pickup Coords [Lx,Ly,Rx,Ry]".into(),
                    unit: "norm".into(),
                    channels: 4,
                },
                ProbeSpec {
                    id: "mesh_grid_8x8".into(),
                    label: "Downsampled 8×8 Ripple Tank Grid".into(),
                    unit: "disp".into(),
                    channels: 64,
                },
                ProbeSpec {
                    id: "voice_env".into(),
                    label: "Exciter Envelope".into(),
                    unit: "norm".into(),
                    channels: 1,
                },
            ],
        }
    }

    fn note_on(&mut self, note: u8, velocity: f32, seed: u64) {
        self.trigger_note(note, f64::from(note), velocity, seed);
    }

    fn note_on_microtonal(&mut self, key_id: u8, midi_pitch: f64, velocity: f32, seed: u64) {
        self.trigger_note(key_id, midi_pitch, velocity, seed);
    }

    fn note_off(&mut self, note: u8) {
        if self.active_key == Some(note) {
            self.env.release();
            self.active_key = None;
        }
    }

    fn set_param(&mut self, param_id: &str, value: &ControlValue) -> bool {
        if let ControlValue::Point2D { x, y } = value {
            match param_id {
                "strike_xy" => {
                    self.strike_x = (*x as f32).clamp(0.08, 0.92);
                    self.strike_y = (*y as f32).clamp(0.08, 0.92);
                    self.inject_gaussian(self.strike_x, self.strike_y, 0.42, 1.7);
                    return true;
                }
                "stiff_xy" => {
                    self.stiff_x = (*x as f32).clamp(0.08, 0.92);
                    self.stiff_y = (*y as f32).clamp(0.08, 0.92);
                    self.map_dirty = true;
                    return true;
                }
                _ => {}
            }
        }
        let Some(v) = value.as_f64() else {
            return false;
        };
        match param_id {
            "material_map" => {
                self.material_map = (v.round() as i32).clamp(0, 4) as u8;
                self.map_dirty = true;
            }
            "exciter_mode" => self.exciter_mode = (v.round() as i32).clamp(0, 3) as u8,
            "tension" => {
                self.tension = (v as f32).clamp(0.05, 1.0);
                self.map_dirty = true;
            }
            "damping" => {
                self.damping = (v as f32).clamp(0.02, 1.0);
                self.map_dirty = true;
            }
            "tension_nl" => self.tension_nl = (v as f32).clamp(0.0, 1.0),
            "strike_x" => self.strike_x = (v as f32).clamp(0.08, 0.92),
            "strike_y" => self.strike_y = (v as f32).clamp(0.08, 0.92),
            "stiff_x" => {
                self.stiff_x = (v as f32).clamp(0.08, 0.92);
                self.map_dirty = true;
            }
            "stiff_y" => {
                self.stiff_y = (v as f32).clamp(0.08, 0.92);
                self.map_dirty = true;
            }
            "stiff_brush" => {
                self.stiff_brush = (v as f32).clamp(-1.0, 1.0);
                self.map_dirty = true;
            }
            "pickup_orbit_hz" => self.pickup_orbit_hz = (v as f32).clamp(0.0, 6.0),
            "pickup_radius" => self.pickup_radius = (v as f32).clamp(0.04, 0.42),
            "pitch_couple" => self.pitch_couple = (v as f32).clamp(0.0, 1.0),
            "tone_lp_hz" => self.tone_lp_hz = (v as f32).clamp(400.0, 18_000.0),
            "output_gain" => self.output_gain = (v as f32).clamp(0.0, 2.0),
            _ => return false,
        }
        true
    }

    fn feed_sidechain_block(&mut self, _sample_rate: u32, sc_l: &[f32], sc_r: &[f32]) {
        let n = sc_l.len().min(sc_r.len()).min(self.sc_buf.len());
        for i in 0..n {
            let m = 0.5 * (sc_l[i] + sc_r[i]);
            self.sc_buf[i] = if m.is_finite() { m } else { 0.0 };
        }
        self.sc_len = n;
    }

    fn process_block(&mut self, sample_rate: u32, out_l: &mut [f32], out_r: &mut [f32]) {
        if self.map_dirty {
            self.rebuild_material_maps();
        }
        let sr = f64::from(sample_rate.max(8_000));
        let sr32 = sr as f32;
        let ep = DahdsrParams {
            attack_s: 0.008,
            decay_s: 0.35,
            sustain: if matches!(self.exciter_mode, 1 | 2) {
                0.78
            } else {
                0.22
            },
            release_s: 0.45,
            ..Default::default()
        };
        let hz = (midi_note_to_hz(self.midi_pitch) as f32).clamp(32.0, 4200.0);
        // Subtract 0.28-sample group delay of the 1-pole loop damping filter for razor-accurate pitch!
        let wg_delay = (sr32 / hz - 0.28).clamp(8.0, (WG_MAX - 4) as f32);
        let lp_a = (1.0 - (-TAU * self.tone_lp_hz.clamp(400.0, sr32 * 0.44) / sr32).exp())
            .clamp(0.005, 0.99);

        let strike_cx =
            ((self.strike_x * (MESH_N - 1) as f32).round() as usize).clamp(2, MESH_N - 3);
        let strike_cy =
            ((self.strike_y * (MESH_N - 1) as f32).round() as usize).clamp(2, MESH_N - 3);
        let strike_idx = strike_cy * MESH_N + strike_cx;

        let frames = out_l.len().min(out_r.len());
        let mut energy_acc = 0.0f32;

        for i in 0..frames {
            let env_amp = self.env.tick(&ep, sr) as f32;
            let active = self.env.is_active() || self.last_energy > 1e-4 || self.sc_len > 0;

            if active {
                // Continuous physical excitation (bow / air jet / strike tail / external sidechain!)
                let mut ex = 0.0f32;
                if self.strike_env > 1e-4 {
                    ex += (self.rng.next_f32() * 2.0 - 1.0) * self.strike_env * 0.12;
                    self.strike_env *= 0.965;
                }
                if self.exciter_mode == 1 && env_amp > 1e-4 {
                    // Rosin bow: harmonic stick-slip friction synchronized to fundamental pitch
                    self.bow_phase = (self.bow_phase + hz / sr32).fract();
                    let bow_drive =
                        (self.bow_phase * TAU).sin() + 0.35 * (self.bow_phase * 2.0 * TAU).sin();
                    ex += bow_drive * env_amp * self.velocity * 0.065;
                } else if self.exciter_mode == 2 && env_amp > 1e-4 {
                    // Air jet: breathy jet turbulence + gentle flute-like tone
                    self.bow_phase = (self.bow_phase + hz / sr32).fract();
                    let breath = (self.rng.next_f32() * 2.0 - 1.0) * 0.045
                        + (self.bow_phase * TAU).sin() * 0.035;
                    ex += breath * env_amp * self.velocity;
                }
                if i < self.sc_len {
                    ex += self.sc_buf[i] * 0.35;
                }

                if ex.abs() > 1e-6 {
                    self.u_curr[strike_idx] = (self.u_curr[strike_idx] + ex).clamp(-2.5, 2.5);
                }

                // 32x32 2D FDTD wave equation update (inner 30x30 cells)
                let nl = self.tension_nl;
                let mut step_e = 0.0f32;
                for y in 1..(MESH_N - 1) {
                    let row = y * MESH_N;
                    for x in 1..(MESH_N - 1) {
                        let idx = row + x;
                        let u = self.u_curr[idx];
                        let lap = self.u_curr[idx - 1]
                            + self.u_curr[idx + 1]
                            + self.u_curr[idx - MESH_N]
                            + self.u_curr[idx + MESH_N]
                            - 4.0 * u;
                        // Cubic tension nonlinearity (authentic metallic gong shimmer, strictly CFL-clamped)
                        let c2_eff = (self.c2_map[idx] * (1.0 + nl * (u * u).min(0.6))).min(0.46);
                        let next = (2.0 * u - self.u_prev[idx] + c2_eff * lap) * self.damp_map[idx];
                        let safe = if next.is_finite() {
                            next.clamp(-2.5, 2.5)
                        } else {
                            0.0
                        };
                        self.u_next[idx] = safe;
                        step_e += safe * safe;
                    }
                }
                std::mem::swap(&mut self.u_prev, &mut self.u_curr);
                std::mem::swap(&mut self.u_curr, &mut self.u_next);
                energy_acc += (step_e / (MESH_CELLS as f32)).sqrt();
            }

            // Orbiting stereo virtual pickups across the 2D surface (true Doppler motion!)
            self.orbit_phase = (self.orbit_phase + self.pickup_orbit_hz / sr32).fract();
            let ang = self.orbit_phase * TAU;
            let rad = self.pickup_radius;
            let lx = (0.5 + rad * ang.cos()).clamp(0.06, 0.94);
            let ly = (0.5 + rad * ang.sin()).clamp(0.06, 0.94);
            let rx = (0.5 - rad * ang.cos()).clamp(0.06, 0.94);
            let ry = (0.5 - rad * ang.sin()).clamp(0.06, 0.94);
            self.last_pickup_xy = [lx, ly, rx, ry];

            let mesh_l = self.sample_bilinear(lx, ly) * 2.2;
            let mesh_r = self.sample_bilinear(rx, ry) * 2.2;

            // Sympathetic stereo pitch-locking waveguide resonator (blends physical mesh with tuned pitch)
            let read_f = (self.wg_pos as f32 + WG_MAX as f32 - wg_delay) % (WG_MAX as f32);
            let r0 = read_f.floor() as usize % WG_MAX;
            let r1 = (r0 + 1) % WG_MAX;
            let frac = read_f - read_f.floor();
            let dl = self.wg_l[r0] + (self.wg_l[r1] - self.wg_l[r0]) * frac;
            let dr = self.wg_r[r0] + (self.wg_r[r1] - self.wg_r[r0]) * frac;

            let fb = (0.993 - self.damping * 0.022).clamp(0.94, 0.996);
            // Smooth 1-pole loop damping + wideband strike excitation directly into the tuned resonator
            // so pitch_couple locks dead-on concert pitch while the 2D FDTD plate adds organic Doppler body!
            let dl_soft = dl * 0.72 + self.wg_l[(r0 + WG_MAX - 1) % WG_MAX] * 0.28;
            let dr_soft = dr * 0.72 + self.wg_r[(r0 + WG_MAX - 1) % WG_MAX] * 0.28;
            let mallet_exc = if self.strike_env > 0.02 {
                (self.rng.next_f32() * 2.0 - 1.0) * self.strike_env * 0.22
            } else {
                0.0
            };
            let wl = (mallet_exc + mesh_l * 0.24 + dl_soft * fb).tanh();
            let wr = (mallet_exc + mesh_r * 0.24 + dr_soft * fb).tanh();
            self.wg_l[self.wg_pos] = wl;
            self.wg_r[self.wg_pos] = wr;
            self.wg_pos = (self.wg_pos + 1) % WG_MAX;

            // Blend raw 2D FDTD surface Doppler texture with the pitch-locked sympathetic resonator
            let raw_w = (1.0 - self.pitch_couple * 0.88).clamp(0.06, 1.0);
            let mix_l = mesh_l * raw_w + wl * (0.20 + self.pitch_couple * 1.05);
            let mix_r = mesh_r * raw_w + wr * (0.20 + self.pitch_couple * 1.05);

            let sat_l = (mix_l * self.output_gain).tanh();
            let sat_r = (mix_r * self.output_gain).tanh();
            self.lp_l += lp_a * (sat_l - self.lp_l);
            self.lp_r += lp_a * (sat_r - self.lp_r);

            out_l[i] += self.dc_l.process(f64::from(self.lp_l), sr) as f32;
            out_r[i] += self.dc_r.process(f64::from(self.lp_r), sr) as f32;
        }

        self.sc_len = 0;
        self.last_energy = energy_acc / frames.max(1) as f32;
        self.update_grid_probe();
    }

    fn read_probe(&self, probe_id: &str) -> Option<Vec<f32>> {
        match probe_id {
            "mesh_energy" => Some(vec![self.last_energy]),
            "pickup_xy" => Some(self.last_pickup_xy.to_vec()),
            "mesh_grid_8x8" => Some(self.last_grid_8x8.to_vec()),
            "voice_env" => Some(vec![self.env.level() as f32]),
            _ => None,
        }
    }

    fn reset(&mut self) {
        self.u_prev.fill(0.0);
        self.u_curr.fill(0.0);
        self.u_next.fill(0.0);
        self.wg_l.fill(0.0);
        self.wg_r.fill(0.0);
        self.wg_pos = 0;
        self.active_key = None;
        self.env = Dahdsr::new();
        self.strike_env = 0.0;
        self.bow_phase = 0.0;
        self.orbit_phase = 0.0;
        self.sc_len = 0;
        self.lp_l = 0.0;
        self.lp_r = 0.0;
        self.dc_l = DcBlocker::default();
        self.dc_r = DcBlocker::default();
        self.last_energy = 0.0;
        self.last_grid_8x8.fill(0.0);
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
