# Imaginarium Audio Forge — Addendum A: Virtual Analog Engine & `Forge-37` Spec

## 1. Architecture Strategy: Reusable VA Primitives + `NativeInstrument` Trait

Never build a vintage synth as a monolith. Split `crates/audio-va/` into two layers:

```text
crates/audio-va/
├── src/
│   ├── trait_api.rs         # NativeInstrument trait + ParamDescriptor (matches CLAP schema!)
│   ├── primitives/          # Reusable across ALL future synths
│   │   ├── oversample.rs    # 2x / 4x / 8x polyphase half-band IIR/FIR oversampling
│   │   ├── osc_blep.rs      # PolyBLEP / PolyBLAMP continuous-morph VCO + Hard Sync + Analog Drift
│   │   ├── ladder_zdf.rs    # Nonlinear 4-pole ZDF/TPT Transistor Ladder (6/12/18/24 dB taps)
│   │   ├── saturator.rs     # ADAA (Antiderivative Anti-Aliasing) & WDF diode/OTA clippers
│   │   ├── env_dahdsr.rs    # Looping, BPM-syncable DAHDSR with analog RC curves
│   │   ├── lfo.rs           # 0.01 Hz – 1 kHz audio-rate LFOs + S&H + slew
│   │   ├── glide.rs         # Const-Time, Const-Rate, Exponential portamento
│   │   └── voice_alloc.rs   # Mono (Low/High/Last), Duo (2-note paraphonic), Unshackled Poly
│   ├── instruments/
│   │   ├── forge37.rs       # Flagship Subsequent 37-class paraphonic analog synth
│   │   └── mod.rs           # Registry: future Acid303, Juno106, Prophet5, BuchlaFold plug in here
│   └── tests/
│       └── dsp_bench.rs     # Automated FFT aliasing, filter slope, self-osc tuning & blowup tests

```

Because `NativeInstrument` exposes the **exact same `ParamDescriptor` metadata** (ID, name, unit, range, skew, modulation capability) as `clack-host` CLAP plugins, dropping a brand-new synth into `instruments/` gives it **instant** MCP parameter discovery, sample-accurate automation, checkpoint diffing, and auto-generated Vue controls with zero glue code.

---

## 2. Permissive Open-Source Reference Arsenal (100% Commercial-Safe)

Pure Rust handrolling is the primary path, using these license-verified repos strictly as mathematical references, circuit primitives, and verification benchmarks:

| Repo / Resource | License | What to Take / Study |
| --- | --- | --- |
| **[ddiakopoulos/MoogLadders](https://github.com/ddiakopoulos/MoogLadders)** | **The Unlicense** *(public domain; check per-file headers)* | C++ implementations of classic 4-pole Moog ladder topologies (Stilson, Oberheim/ZDF, Krajeski, Hyperion, Huovilainen, RKSimulation) plus a **Python filter verification & response dashboard suite** for validating your Rust port. *(Skip the single `MusicDSP` file tagged CC-BY-SA.)* |
| **[gpasquero/rusted-moog](https://github.com/gpasquero/rusted-moog)** | **MIT** | Pure-Rust, allocation-free Minimoog/Subsequent 37-inspired synth featuring a Huovilainen 24 dB/oct ladder filter, Paul Kellet pink noise, arpeggiator, and 37 classic hardware patch charts to adapt as starter presets. |
| **[mkaudio-company/libmksim](https://github.com/mkaudio-company/libmksim)** | **MIT** | Zero-dependency, zero-allocation pure-Rust **Wave Digital Filter (WDF)** library with BJT (Ebers-Moll), Shockley diode, MOSFET, op-amp models, SIMD math, and oversampling. Goldmine for modeling the **Multidrive** asymmetric distortion circuit in pure Rust. |
| **[Chowdhury-DSP/chowdsp_wdf](https://github.com/Chowdhury-DSP/chowdsp_wdf)** | **BSD-3-Clause** | Reference C++ header-only WDF circuit modeling library (includes MIT-licensed Wright Omega diode solver). *(Warning: ONLY use `chowdsp_wdf`; do NOT touch `chowdsp_dsp_utils` which is GPLv3.)* |
| **Vadim Zavalishin — *[The Art of VA Filter Design**](https://noisehack.com/research/VAFilterDesign_1.0.3.pdf)* | Free reference textbook | The industry bible for Topology-Preserving Transform (TPT) / Zero-Delay Feedback (ZDF) nonlinear filters and oversampling math. |

> **Hard License Exclusion List:** Do **not** pull DSP code from Surge XT, Vital, Odin 2, OB-Xd, or `chowdsp_dsp_utils` (all GPLv3). Handroll cleanly from first-principles math + the permissive refs above.

---

## 3. `Forge-37` Full Signal Path & Feature Parity Spec

A real Subsequent 37 isn't magic because of a basic saw-into-lowpass—it's iconic because of **paraphonic voice mechanics, continuous waveshape morphing, four-stage nonlinear gain staging, and audio-rate modulation**.

### Signal Chain Diagram (Per Voice, Core Nonlinear Loop at 4x Oversampling)

```text
[Osc 1: Tri→Saw→Sqr→Pulse] ─┐
[Sub Osc: -1 Oct Square]    ├─► [High-Headroom Asymmetric Mixer] ──┐
[Osc 2: Morph + Hard Sync]  │         ▲                           ▼
[Noise: White / Pink]       ┘         │                  [4-Pole ZDF Nonlinear
                                      │                   Transistor Ladder]
                       [Post-Filter Feedback Loop]◄────── (Tap 6/12/18/24 dB)
                        (DC-blocked + soft clip)                  │
                                                                  ▼
                                                   [Multidrive: Extended Asymmetric
                                                    OTA / Diode WDF/ADAA Distortion]
                                                                  │
                                                                  ▼
                                                   [Analog VCA + Soft Output Limiter]

```

### Subsystem Checklist (Full Subsequent 37 Parity + Agent Superpowers)

1. **Voice Modes (`Mono` / `Duo Paraphonic` / `Unshackled Poly`):**
* **Mono:** Low, High, or Last note priority.
* **Duo Mode (2-Note Paraphonic):** Holding two notes assigns Note A to Osc 1 (+ Sub) and Note B to Osc 2, summed into the **single shared Mixer → Ladder Filter → Multidrive → VCA** so the two intervals intermodulate inside the filter saturation.
* **Audio Forge Bonus (`Poly 4/8`):** Optional switch that instantiates N full `Forge37Voice` structs for massive analog chords (zero extra DSP work since voices are already encapsulated!).


2. **Oscillator Bank:**
* **Osc 1 & Osc 2:** Continuously morphable waveshape (`0.0` Triangle → `0.33` Saw → `0.66` Square → `1.0` Narrow Pulse) using **PolyBLEP + PolyBLAMP** anti-aliasing so smooth sweeps and PWM stay razor-clean.
* **Hard Sync:** Osc 2 phase resets when Osc 1 wraps—using fractional-sample PolyBLEP/BLAMP residual injection at the exact subsample reset point to avoid metallic digital aliasing.
* **Beat Frequency (Linear Hz Detune):** Adds a constant `±Hz` offset to Osc 2 independent of note pitch (classic Moog bass trick for steady phasing across octaves), alongside standard semitone/cent detune.
* **KB Reset + Seeded Analog Drift:** Optional phase reset on note-on for punchy, repeatable bass transients, plus subtle per-oscillator thermal pitch drift driven by a deterministic seeded slow random walk.
* **Sub Oscillator & Noise:** Phase-locked `-1 octave` square wave synced to Osc 1, plus switchable White / Paul Kellet Pink noise.


3. **The 4-Stage Nonlinear Gain Architecture (Where the Tone Lives):**
* **Stage 1 — High-Headroom Mixer Drive:** Clean up to `0.50` gain (leaving Duo Mode headroom); pushing `0.50..1.0` smoothly drives asymmetric soft-clipping straight into the ladder input.
* **Stage 2 — Filter Feedback Loop:** Routes post-filter output back into the mixer input (with a 1-pole DC blocker at ~12 Hz + soft `tanh` clamp) for sub-weight thickening and aggressive growl.
* **Stage 3 — 4-Pole ZDF Nonlinear Transistor Ladder (`6 / 12 / 18 / 24 dB/oct`):**
* Each of the 4 one-pole TPT integrators includes a `tanh` transistor nonlinearity, solved per oversampled tick via Mystran's pivotal approximation or 2-iteration Newton-Raphson for accurate self-oscillation and zero-delay tuning.
* **Selectable Slope:** Taps pole 1 (6 dB), pole 2 (12 dB), pole 3 (18 dB), or pole 4 (24 dB)—matching the Subsequent 37's `MULTIPOLE` switch.
* **Resonance & Bass Comp:** Authentic resonance self-oscillation tracking 100% chromatically with KB Track (0–200%), plus an optional *Bass Compensation* macro knob to blend back low-end loss at high resonance.


* **Stage 4 — Extended Multidrive:** Post-filter asymmetric saturation circuit (implemented first with **2nd-order ADAA asymmetric waveshaping + pre-emphasis tilt EQ**, with a Phase 2 upgrade option to a true **WDF OTA/diode circuit** modeled after `libmksim`/`chowdsp_wdf`).


4. **Dual Looping DAHDSR Envelopes (Filter EG & Amp EG):**
* Full **Delay → Attack → Hold → Decay → Sustain → Release** stages with musical analog exponential RC shapes.
* Supports **Loop**, **Latch**, **Reset**, **Multi-Trigger**, **BPM Sync**, **Velocity Amount**, and **KB Track**.


5. **Dual Audio-Rate Mod Buses (Mod 1 & Mod 2):**
* LFOs covering **0.01 Hz to 1 kHz** (allowing true audio-rate filter FM and vibrato!), with Tri, Square, Saw, Ramp, S&H, and Filter EG sources, BPM sync, and KB Reset.
* Each bus routes to **Pitch Amt**, **Filter Amt**, and a **Programmable Destination** (Waveshape 1/2, Sub Level, Feedback, Multidrive, Slope Morph, Env Decay, etc.), scaled by Mod Wheel, Velocity, Aftertouch, or Pressure.


6. **Glide Engine:**
* Linear Constant Time, Linear Constant Rate, and Exponential modes; Legato-only and Gated options; assignable to Osc 1, Osc 2, or Both.



---

## 4. Core Rust Pseudo-Code (Extensible Trait + 4x ZDF Ladder)

```rust
/// Every handrolled synth in crates/audio-va/ implements this exact trait.
/// Mirrors CLAP's parameter introspection so MCP, Automation, and Vue Auto-Rack work automatically.
pub trait NativeInstrument: Send {
    fn model_id(&self) -> &'static str; // e.g., "forge37", "acid303", "juno106"
    fn param_descriptors(&self) -> &'static [ParamDescriptor];
    fn set_param(&mut self, param_id: u32, normalized_val: f64);
    fn get_param(&self, param_id: u32) -> f64;

    fn note_on(&mut self, note: u8, velocity: f32, expression: Option<NoteExpression>);
    fn note_off(&mut self, note: u8);
    fn pitch_bend(&mut self, semitones: f32);
    fn aftertouch(&mut self, pressure: f32);
    fn set_transport(&mut self, bpm: f64, beat_pos: f64);

    /// Deterministic, zero-allocation block render (canonical 48 kHz stereo)
    fn process_block(&mut self, out_l: &mut [f32], out_r: &mut [f32]);
    fn reset(&mut self, seed: u64);
}

/// Core 4-pole ZDF Nonlinear Transistor Ladder (runs inside 4x oversampled loop @ 192 kHz)
pub struct ZdfMoogLadder {
    s: [f64; 4],           // 4 integrator states (1-pole stages)
    cutoff_hz: f64,
    resonance: f64,        // 0.0..1.05 (>1.0 pushes aggressive self-oscillation)
    drive: f64,            // Input saturation scaling
    slope_poles: u8,       // 1=6dB, 2=12dB, 3=18dB, 4=24dB
    bass_comp: f64,        // 0.0 = pure vintage bass drop, 0.5 = compensated
    fs_oversampled: f64,   // e.g., 48_000.0 * 4.0 = 192_000.0
}

impl ZdfMoogLadder {
    #[inline(always)]
    pub fn tick(&mut self, input: f64) -> f64 {
        // Pre-warped TPT integrator gain g = tan(pi * fc / fs_os)
        let fc = self.cutoff_hz.clamp(16.0, self.fs_oversampled * 0.42);
        let g = (std::f64::consts::PI * fc / self.fs_oversampled).tan();
        let g_div = g / (1.0 + g);
        let k = self.resonance * 3.98; // Self-oscillation threshold ~4.0

        // Mystran / cheap-ZDF linearized estimate + 2 Newton-Raphson refinement steps
        let u_in = (input * self.drive).tanh();
        let mut y4 = self.s[3];

        for _ in 0..2 {
            // Feedback from 4th pole (with optional bass compensation term)
            let fb_input = u_in - k * (y4 - self.bass_comp * u_in);
            let mut x = fb_input.tanh();
            let mut y = [0.0f64; 4];

            for i in 0..4 {
                let v = (x - self.s[i]) * g_div;
                y[i] = (v + self.s[i]).tanh();
                x = y[i];
            }
            y4 = y[3];
        }

        // Commit trapezoidal integrator state updates
        let fb_input = u_in - k * (y4 - self.bass_comp * u_in);
        let mut x = fb_input.tanh();
        let mut poles = [0.0f64; 4];
        for i in 0..4 {
            let v = (x - self.s[i]) * g_div;
            let out = (v + self.s[i]).tanh();
            self.s[i] = out + v;
            poles[i] = out;
            x = out;
        }

        // Tap 6 / 12 / 18 / 24 dB/oct output directly
        poles[(self.slope_poles.clamp(1, 4) - 1) as usize]
    }
}

```

---

## 5. Automated DSP Verification Harness (How the AGY Twin Iterates Like a Pro DSP Engineer)

Handrolling analog DSP iteratively with AI agents works dramatically better when the agent can **measure its own circuits mathematically** on every `cargo test`. Include `crates/audio-va/tests/dsp_bench.rs` from day one:

1. **Aliasing Floor Test (`realfft`):** Render a `1760 Hz` sawtooth + Hard Sync sweep at 48 kHz (4x internal oversampling) and assert non-harmonic alias spurs stay below **`-75 dBc`**.
2. **Filter Slope Verification:** Feed white noise through `ZdfMoogLadder` at `cutoff = 1000 Hz`, `res = 0.0`, and verify FFT rolloff matches `-6`, `-12`, `-18`, and `-24 dB/oct` (±1.5 dB) across all 4 `slope_poles` settings.
3. **Self-Oscillation Chromatic Tracking Test:** Mute oscillators, set `resonance = 0.99`, `kb_track = 100%`, play C2 → C5, run `pitch-core` (`SWIPE'`) on the output, and assert self-oscillation stays within **±3 cents** across 3 octaves.
4. **Chaos Stability Torture Test:** Max out `feedback = 1.0`, `multidrive = 1.0`, `resonance = 1.05`, and `1 kHz` audio-rate filter FM for 10 seconds—assert **zero `NaN`s, zero `Inf`s, zero DC latch-up** (mean absolute DC offset less than `0.02`), and peak output cleanly bounded.

---

## 6. Agent-Native Sound Design Tools & Vue Hardware Panel

Beyond raw parameter tweaking, give agents high-level analog sound-design powers via MCP:

* `audio_va_list_models`: Lists registered native synths (`forge37`, plus future models).
* `audio_va_load_preset` / `audio_va_save_preset`: Semantic JSON patches tagged with character descriptors (`"squelchy_acid_bass"`, `"duo_fifth_lead"`, `"sub_feedback_growl"`).
* `audio_va_morph_presets`: Interpolates smoothly between two named presets (`alpha: 0.0..1.0`) so agents can evolve timbres across a track or discover hybrid patches.
* `audio_va_patch_macro`: Lets text-only agents request acoustic adjustments or inspect current gain-staging headroom (e.g., warning the agent if Mixer Drive + Feedback + Multidrive are pinning the VCA into flat-line clipping).

In the **Vue UI**, `Forge-37` renders immediately via the **Auto-Generated Rack** on day one, and later earns a dedicated dark-panel hardware-inspired Vue component (Oscillators | Mixer + Feedback | Ladder Filter + Multidrive | Dual DAHDSR | Dual Mod Buses) with live glowing rings showing which knobs the agent is currently turning!

---

## 7. Phased Iterative Roadmap (Plugs Into Main Blueprint Phase 3+)

1. **Phase VA-1 — `crates/audio-va` Core & Verification Harness:** Build `NativeInstrument` trait, 4x polyphase oversampler, PolyBLEP/BLAMP morphing oscillator with Hard Sync, 4-pole `ZdfMoogLadder` (6/12/18/24 dB), DAHDSR, and the 4 automated DSP verification tests.
2. **Phase VA-2 — Complete `Forge-37` Engine:** Assemble Mono/Duo/Poly allocator, Sub Osc, Beat Frequency, High-Headroom Mixer Drive, Feedback Loop, ADAA Multidrive, Dual 0.01 Hz–1 kHz Mod Buses, Glide, and 30+ starter JSON presets. Wire into `SoundSource::NativeSynth` and MCP.
3. **Phase VA-3 — WDF Multidrive Upgrade & Tactile Vue Panel:** Upgrade Multidrive to a pure-Rust Wave Digital Filter asymmetric diode/OTA circuit (referencing `libmksim` / `chowdsp_wdf`), add `audio_va_morph_presets`, and build the live-synced Vue synth panel.
4. **Phase VA-4+ — Expanding the Analog Fleet:** Because `primitives/` and `NativeInstrument` are already built, future synths drop in fast—e.g., **`Acid-303`** (diode ladder + accent/slide), **`Juno-106`** (DCO + BBD stereo chorus), **`Prophet-5`** (poly-mod + SSM/CEM filter), or a **`WestCoast-Fold`** (Buchla-style wavefolder + lowpass gate).
