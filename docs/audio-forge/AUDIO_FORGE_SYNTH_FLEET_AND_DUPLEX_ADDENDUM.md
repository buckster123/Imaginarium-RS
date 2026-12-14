# Imaginarium Audio Forge — Addendum B: The Synth Fleet & Full-Duplex Agent Control Loop

## 1. Quick Legal Sanity Check: What You Can Build Freely

Building software synths inspired by iconic hardware is completely legal when you stick to four bright lines:

1. **Math & Classic Topologies Are Free:** Unpatented circuit topologies from the 1960s–90s (transistor/diode ladders, FM phase modulation, phase distortion, wavefolders, BBD delays, physical waveguides, bridged-T drums) and clean-room DSP math are fair game.
2. **No Trademarks or Trade Dress:** Never use protected brand/model names (*Moog, Roland, TB-303, Yamaha, DX7, Buchla, Mutable Instruments, Clouds, Rings*) in your code-facing product names or marketing, and design original Vue panels instead of cloning faceplate art.
3. **No Factory ROMs or Samples:** Synthesize everything algorithmically or use your own / CC0 / permissive wavetables—never bundle ripped ROM dumps.
4. **Strict License Hygiene:** Stick to **MIT / Apache-2.0 / BSD-3-Clause / Unlicense** references and preserve copyright notices. Keep GPL/LGPL DSP completely out of the workspace.

---

## 2. The Synth Fleet: Classics, Oddballs & Alien Sound Machines

All of these implement the same `UniversalSynth` trait from `crates/audio-va/` (renamed to `crates/audio-synths/` as the fleet grows), so every new synth automatically unlocks MCP tools, automation, telemetry probes, and Vue UI panels.

### Tier 1 — Iconic Classics (Immediate Musical Firepower)

| Forge Codename | Inspired Topology & Sound | Why Agents Love It | Legal / Permissive Reference & Pure-Rust Path |
| --- | --- | --- | --- |
| **`Acid-Diode`** | **TB-303** 18 dB/oct diode ladder + resonant accent sweep + constant-time slide | Slide/accent flags map 1:1 onto your hybrid tracker `NoteEvent`—agents generate hypnotic acid lines instantly. | **[RobinSchmidt/Open303](https://github.com/RobinSchmidt/Open303)** (**MIT**) — port its clean C++ diode ladder, accent capacitor decay, and slide math straight to Rust. *(Ignore JC-303's JUCE wrapper, which is GPLv3.)* |
| **`FM-6Op`** | **Yamaha DX7** 6-operator phase modulation (32 algorithms, feedback, rate/level EGs) | Unmatched glassy bells, metallic percussion, woody basses, and hyper-alien timbres—and agents can read/mutate `.syx` banks directly! | Google's **`msfa`** engine (**Apache-2.0**, lives inside [asb2m10/dexed](https://github.com/asb2m10/dexed) `src/msfa`, keep away from Dexed's GPLv3 JUCE shell) + **[synthahol-dx7](https://lib.rs/crates/synthahol-dx7)** (**Apache-2.0**, pure-Rust `.syx` cartridge parser). |
| **`Chip-FM`** | **OPM / OPN / OPL3** (Genesis, Arcade, AdLib grit) + **SID 8580** (C64 ring-mod/sync/filter) | Gritty low-bit hardware crunch, nostalgic chiptune leads, and aggressive FM bass with raw register-level control. | **[aaronsgiles/ymfm](https://github.com/aaronsgiles/ymfm)** (**BSD-3-Clause** Yamaha FM chip cores) + `sidera` Rust SID 8580 core referenced in **[kyorohiro/tetorica-soundchip-native](https://github.com/kyorohiro/tetorica-soundchip-native)** (**MIT**). |
| **`Juno-BBD`** | **DCO + Sub + HPF + OTA LPF + Stereo BBD Chorus** | Instant lush pads, synthwave chords, and wide stereo warmth that sits in a mix effortlessly. | Pure-Rust handroll reusing `audio-va` PolyBLEP oscillators + ZDF 4-pole OTA filter + dual-LFO modulated BBD delay line (reference **[1yos/aether-dsp](https://github.com/1yos/aether-dsp)** for Rust BBD-style delay design). |
| **`Phase-Warp`** | **Casio CZ Phase Distortion** + **PPG/Vector 4-Corner XY Wavetable** | Continuous phase-kink warping (Saw/Square/Resonant peaks without a filter!) + 2D XY vector morphing between 4 custom wavetables—trivial to handroll, zero aliasing headaches. | 100% clean-room pure Rust (~300 LoC). Agents can even **generate custom wavetables mathematically** at runtime via Fourier harmonic arrays or sampled slices from Sample Forge. |
| **`Circuit-Drums`** | **808 / 909 Analog Circuit Drum Lab** | Zero sample packs required—agents directly tune kick pitch-drop decay, bridged-T resonance, 6-oscillator metallic Schmitt-trigger hi-hat ratios, and handclap burst spacing per hit! | 100% clean-room pure Rust: bridged-T resonant oscillators (kick/toms), 6 square-wave metallic network (hats/cymbal), dual-osc snare + filtered noise, multi-tap clap envelope. |

---

### Tier 2 — Oddballs, Physical Models & Unheard-Of Instruments

This is where AI music leaves "sounds like a splice pack" behind and enters uncharted territory:

| Forge Codename | Concept & Sound World | Why It's Insane Under Agent Control | Legal / Permissive Reference & Pure-Rust Path |
| --- | --- | --- | --- |
| **`Airway-Vox`** | **Physical-Modeling Vocal Tract & Bird Syrinx** (lungs, vocal folds, branched acoustic throat/mouth/nose—zero samples, zero neural weights) | Agents control *physical anatomy* (lung pressure, vocal fold tension, tongue X/Y, lip rounding, nasal coupling) to Sing, Speak, Beatbox, or morph smoothly from a human choir into a 12-foot alien syrinx. | **[jamesondh/chimera-vocal-synth](https://github.com/jamesondh/chimera-vocal-synth)** (**MIT**, pure Rust, deterministic, real-time-safe, native CLI + WASM/CLAP)! |
| **`WestCoast-Fold`** | **Buchla 259/292 Spirit** (Complex Dual Oscillator + Linear TZFM + Multi-Stage Wavefolder + Vactrol Low-Pass Gate) | Instead of subtracting harmonics with a filter, it *folds* pure sines into liquid, woody, metallic overtones and rings them through an organic optical vactrol decay—classic West-Coast bongo plucks and sci-fi percussion. | Clean-room pure Rust: Chebyshev / Lock-in trigonometric wavefolder with ADAA anti-aliasing + nonlinear optical vactrol RC curve (or WDF via `libmksim`). |
| **`Resonator-Modal`** | **Sympathetic Strings, Bowed Tubes & Struck Plates** (physical modal + waveguide resonator) | Feed *any* impulse (a mic snap, a hi-hat, white noise, or a `Forge-37` spike) into a 64-mode physical body—turning drum loops into shimmering marimbas, cellos, or glass caves. | Clean-room Rust port of STM32F-only DSP from **[pichenettes/eurorack](https://github.com/pichenettes/eurorack)** (`rings` / `elements` algorithms — **MIT**). *(Strict rule: ONLY STM32F folders are MIT; NEVER touch AVR folders like `grids`/`branches`/`edges`, which are GPL-3.0.)* |
| **`Aether-Cloud`** | **Real-Time Granular Texture & Freeze Processor** | Lets agents freeze a 100 ms sliver of a vocal or synth chord, scatter micro-grains in pitch/stereo, and turn any track into a cinematic drone or glitch cloud. | Clean-room Rust port of STM32F-only `clouds` / `beads` algorithms from **[pichenettes/eurorack](https://github.com/pichenettes/eurorack)** (**MIT**, Beads source released Oct 2026), plus your Sample Forge granular engine. |
| **`Subharmonic-Swarm`** | **Trautonium Subharmonic Generator + Swarmatron 8-Osc Cloud** | Combines **undertone series dividers** (`f/2, f/3, f/4, f/5, f/7`—dark, eerie non-Western bass harmonics) with an 8-oscillator detuned ribbon swarm that converges/diverges on a single spread knob. | 100% clean-room pure Rust (~250 LoC). Pure mathematical gold for film scoring, industrial, and ambient AI compositions. |
| **`Chaos-Attractor`** | **Audio-Rate Lorenz / Rössler / Chua Chaotic Oscillator** | Runs differential equation strange attractors at audio rate (4x oversampled) with a musical pitch-locking resonator—produces organic evolving drones, glitch percussion, and living textures no traditional synth can make. | 100% clean-room pure Rust (~150 LoC RK4 integrator + DC blocker + optional pitch-synced resonator). |

---

## 3. The "Morse-Code-Blink" Full-Duplex Agent ↔ System Loop

Your core requirement—**maximum agent control with zero hidden knobs and zero human/agent workflow forks**—boils down to eliminating the usual "one-way wall" where agents blindly fire parameters and humans edit in a separate lane.

Build the entire engine around **Four Non-Negotiable Laws**:

### Law 1: Canonical Addressable Everything (Zero Hidden State)

Every piece of state in the entire Audio Forge—whether a continuous float, an FM routing matrix cell, a vocal-tract tongue position, a custom wavetable array, a virtual patch cable, or a sample slice—lives at a deterministic hierarchical path:

* `track.bass.inst.filter.cutoff_hz` (Float)
* `track.lead.inst.fm.algo_matrix[2][0]` (Matrix cell: Op 3 → Op 1 depth)
* `track.vox.inst.airway.tongue_xy` (2D Point)
* `track.pad.inst.wt.harmonics` (Float Array `[f32; 64]`)
* `track.modular.patch_bay` (List of `PatchCable { from, to, gain, polarity }`)

If it affects the sound, it is addressable by that exact path across **MCP, CLI, HTTP, WebSocket, Automation Lanes, and Vue UI**. Nothing is "UI-only" and nothing is "agent-only."

### Law 2: Self-Describing Topology Manifests (Plug-and-Play Oddball Synths)

When you add a weird new synth like `Airway-Vox` or `WestCoast-Fold`, you should **never** have to rewrite agent prompts or Vue components. Every synth emits an `InstrumentManifest` JSON schema on load:

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstrumentManifest {
    pub model_id: String,            // e.g., "airway_vox", "forge37", "fm_6op"
    pub category: String,            // "virtual_analog", "physical_vocal", "west_coast"
    pub signal_flow_summary: String, // 2-sentence plain-English topology for LLMs
    pub controls: Vec<ControlSpec>,  // Floats, Enums, Bools, XY pads, Matrices, Arrays
    pub mod_sources: Vec<String>,    // Patchable outputs (e.g., "env_filter", "lfo_1", "chaos_x")
    pub mod_targets: Vec<String>,    // Patchable inputs (e.g., "osc2.sync_pitch", "wavefolder.sym")
    pub probes: Vec<ProbeSpec>,      // Internal tap points agents can listen/measure!
    pub semantic_macros: Vec<MacroHint>, // Optional high-level groupings (e.g., "growl", "brightness")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ControlValue {
    Float(f64),
    Bool(bool),
    Enum(String),
    Vec2([f64; 2]),          // Vector XY, Tongue X/Y
    Array(Vec<f32>),         // Harmonic spectrum, wavetable frame, step seq
    Matrix(Vec<Vec<f64>>),   // 6x6 FM modulation matrix, pin matrix
    BlobRef(String),         // .syx bank, sample_id, FunDSP script
}

```

### Law 3: Full-Duplex Internal Probes (The System Talks Back *During* Sound Design)

Standard audio APIs only let an agent hear the final mixed WAV. In a **full-duplex loop**, an agent can tap **internal probes** inside any synth or bus during a render and get back lightweight time-series telemetry alongside the audio:

* **Gain-Staging & Headroom Probes:** `pre_filter_peak_db`, `post_multidrive_thd_pct`, `vca_clip_ratio` — tells a text-only agent *immediately* if the mixer is starving the ladder filter or crushing it into a brick wall.
* **Modulation Telemetry:** `effective_cutoff_hz_min_max` — tells the agent *"your cutoff knob is at 400 Hz, but Filter Env + LFO 1 actually swept it from 180 Hz to 6,400 Hz."*
* **Physical/Acoustic Probes:** On `Airway-Vox`, returns actual simulated formant frequencies `(F1, F2, F3)` and glottal voicing ratio; on `Resonator-Modal`, returns energy decay time (`RT60`); on `Acid-Diode`, reports accent saturation bursts per bar.
* **Micro-Audition Loop (`audio_audition_patch`):** A sub-50ms headless MCP call that plays a 1-second test phrase (e.g., C2 bass riff, C3–E3–G3 chord, or 16th-note glide test) through a single synth in isolation, returning WAV + spectrogram + probe report—so an agent can sculpt a sound in 3–5 lightning iterations before dropping it into the full arrangement.

### Law 4: Zero-Fork Co-Editing (Live Human Nudges Feed Straight Into Agent Context)

To make sure you never get locked out—and the agent never fights your hands—every parameter carries **provenance + cooperative locking**:

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum LockMode {
    Unlocked,   // Agent and human both write freely
    SoftGuard,  // Agent can propose changes via diff/preview, must not silently overwrite
    HardLock,   // Engine rejects agent writes to this path with a clear hint
}

/// Emitted over WebSocket AND appended to the Agent's duplex event inbox
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum DuplexEvent {
    HumanTweak {
        path: String,
        old_val: ControlValue,
        new_val: ControlValue,
        lock_mode: LockMode,
        at_beat: Option<f64>,
    },
    HumanLiveGesture {
        // e.g., user recorded a 4-bar knob sweep, hummed a melody, or tapped a rhythm
        gesture_kind: String, // "automation_recording", "mic_take", "morse_trigger", "midi_jam"
        artifact_ref: String,
        summary: String,
    },
    EngineDiagnostic {
        path: String,
        code: String, // "self_osc_clipping", "dc_offset", "frequency_masking", "voice_steal"
        measured_value: f64,
        suggestion: String,
    },
}

```

How this feels in practice:

* You're watching the agent build a track using `Forge-37` + `Airway-Vox` + `Circuit-Drums`.
* Mid-loop, you grab the `Wavefolder Symmetry` knob in Vue (or record a 2-second beatbox into the mic, or literally tap a rhythm on a pad).
* The Rust Command Bus applies your gesture instantaneously, updates the live engine, and pushes a `DuplexEvent` into the agent's MCP event inbox (`audio_poll_duplex_events` or MCP resource subscription).
* On its very next turn, the agent sees *exactly* what you touched, respects any `HardLock`/`SoftGuard` you flipped, adapts the other tracks to fit your move, and keeps rolling—**zero restarts, zero branches, zero friction**.

---

## 4. Recommended Fleet Build Order (Layered Onto the Existing Roadmap)

Keep the build incremental so every milestone immediately expands the palette while stress-testing the full-duplex contract:

1. **Milestone F1 — Universal Contract + `Forge-37` (VA Flagship):** Lock down `UniversalSynth`, `InstrumentManifest`, `ControlValue`, `ProbeSpec`, and `DuplexEvent` while building `Forge-37`.
2. **Milestone F2 — `Circuit-Drums` + `Acid-Diode` (Instant Full-Track Self-Sufficiency):** With a VA mono/duo lead+bass, an acid diode line, and pure-circuit 808/909 drums, agents can synthesize full electronic tracks with **zero external samples or plugins**.
3. **Milestone F3 — `FM-6Op` (`msfa` + `.syx`) + `Phase-Warp` (Digital & Vector Contrast):** Adds crystalline metallic FM, `.syx` preset ecosystems, and agent-authored mathematical wavetables.
4. **Milestone F4 — The Oddball Lab (`Airway-Vox` + `WestCoast-Fold` + `Subharmonic-Swarm` + `Chaos-Attractor`):** Plug in `chimera-vocal-synth`'s Rust core and handrolled West-Coast/chaotic generators—this is the moment the system starts making sounds nobody has ever heard before.
5. **Milestone F5 — Physical & Granular FX/Synths (`Resonator-Modal` + `Aether-Cloud` + `Chip-FM`):** Port STM32F-only MIT modal/granular DSP and retro FM/SID cores to finish the arsenal.
