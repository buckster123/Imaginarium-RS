# Imaginarium Audio Forge — Agent-Native Music & Sample OS Blueprint

---

## 1. Core Concept: Beyond a DAW or Tracker

Traditional DAWs optimize for a human dragging rectangles with a mouse. Trackers optimize for keyboard entry on a fixed grid. **Imaginarium Audio Forge** is an **Agent-Native Audio Operating System** built for two equally first-class operators—autonomous LLMs (both text-only and omni-modal like Gemini) and a human collaborator watching or jumping in live:

* **Declarative Hybrid Composition:** Pattern/tracker blocks (notes, microtiming offsets, probability, ratchets, per-note pitch/timbre expression) arranged on a non-linear timeline, paired with sample-accurate continuous automation curves and a full modulation matrix (LFOs, envelopes, sidechain followers, macro knobs).
* **Live Runtime DSP Synthesis (`fundsp` + `lapis`):** Agents aren't trapped inside static presets. They can write and hot-evaluate algebraic DSP code strings at runtime to invent custom synths, chaotic FX chains, and hybrid instruments on the fly.
* **Built-In Sample Forge:** A complete, non-destructive sample creator, editor, slicer, pitch-tracker, time-stretcher, and resampler. Feed it disk packs, live mic recordings from the Vue UI, internal bus bounces, or AI-generated stems—and let the agent sculpt them into playable chromatic instruments, granular clouds, or chopped drum kits.
* **Deterministic Offline + Live Real-Time Parity:** One shared Rust `render_block()` engine drives both bit-identical offline WAV/stem exports (for ref-audio conditioning or final masters) and optional live `cpal` / Web Audio playback.
* **Closed-Loop Perception for Every Model Tier:** Every render outputs raw WAV/stems (for omni-modal models like Gemini to listen directly), optional waveform/mel-spectrogram PNGs (for vision models), and a rich psychoacoustic/MIR JSON report (LUFS, 7-band spectrum, frequency-clash detection, stereo correlation, onset density, detected key/pitch) so text-only models can mix with surgical precision.
* **Unified Command Bus + Multiplayer Vue Viewport:** Every MCP tool call, CLI command, HTTP request, and human UI gesture dispatches the exact same `AudioCommand` enum—with full undo/redo, branching project checkpoints, and live WebSocket state deltas.

---

## 2. Verified Permissive Open-Source Arsenal (100% Commercial-Safe)

Every repository and crate below has been license-checked. Loot code freely from Apache-2.0 / MIT repos, and depend on crates cleanly via Cargo.

| Repo / Crate | License | Role in Audio Forge | Loot vs. Depend & Specific Nuggets |
| --- | --- | --- | --- |
| **[transit-audio/transit](https://github.com/transit-audio/transit)** | **Apache-2.0** | Reference Rust DAW architecture | **Loot patterns/modules:** latency-aligned sidechain routing, bus/send graph cycle detection, background CLAP plugin scanning, and **ADR 0033** on clean-room Mutable Instruments porting. Skip its `egui` UI. |
| **[prokopyl/clack](https://github.com/prokopyl/clack)** (`clack-host`, `clack-extensions`) | **MIT / Apache-2.0** | Headless & GUI CLAP plugin hosting | **Depend:** Memory-safe Rust wrapper over the MIT-licensed CLAP C API. Exposes full parameter discovery (ID, name, min/max/default) as JSON for both MCP schemas and auto-generated Vue racks, plus polyphonic modulation and state save/restore. |
| **[BillyDM/Firewheel](https://github.com/BillyDM/firewheel)** | **MIT / Apache-2.0** | Modular DAG audio graph | **Depend or loot graph design:** Lock-free directed acyclic graph supporting 1-to-many / many-to-one routing, custom nodes, and zero-buffer silence optimizations. |
| **[SamiPerttu/fundsp](https://github.com/SamiPerttu/fundsp)** | **MIT / Apache-2.0** | Built-in algebraic DSP & FX | **Depend:** Oscillators, Moog/SVF filters, reverbs, FFT convolution, waveshapers, and composable audio networks. |
| **[tomara-x/lapis](https://github.com/tomara-x/lapis)** | **MIT / Apache-2.0** | **Runtime FunDSP script interpreter** | **Loot/adapt:** Evaluates FunDSP expressions at runtime without Rust recompilation (`Net`, `Shared` parameters, `Sequencer`). Strip its GUI; expose an `eval_dsp_patch` MCP tool so agents can invent brand-new synths/FX live! |
| **[sourcebox/mi-plaits-dsp-rs](https://github.com/sourcebox/mi-plaits-dsp-rs)** | **MIT** | 24-engine macro synthesizer | **Fork/vendor (git dep):** Pure Rust `no_std` port of Émilie Gillet's MIT Plaits 1.2 firmware (VA, 2-op/6-op FM, grain, additive, wavetable, chords, speech, swarm, particle, Karplus-Strong, modal resonator, analog drums, wave terrain, chiptune). *Note: targets 48 kHz; use brand-free naming and retain both Émilie Gillet and Oliver Rockstedt MIT notices.* |
| **[sinshu/rustysynth](https://github.com/sinshu/rustysynth)** | **MIT** | SoundFont (`.sf2`) synthesizer | **Depend:** Instant pure-Rust playback of `.sf2` orchestral, acoustic, drum, and vintage synth banks. |
| **[colinmarc/signalsmith-stretch-rs](https://github.com/colinmarc/signalsmith-stretch-rs)** + **[Signalsmith-Audio/dsp](https://github.com/Signalsmith-Audio/dsp)** | **MIT** | Pro time-stretching & pitch-shifting | **Depend:** Independent tempo warping and pitch/formant shifting for the Sample Forge so mic recordings and AI stems lock seamlessly to project BPM & key. |
| **[gzivdo/pitch-core](https://github.com/gzivdo/pitch-core)** | **MIT / Apache-2.0** | Streaming `f0` pitch detection | **Depend:** Pure-DSP pitch trackers (`SWIPE'`, `pYIN`, `Praat-AC`) with zero neural overhead, plus optional permissive ONNX backends (`SwiftF0`, `CREPE`, `RMVPE`, `FCPE`) for vocal-to-MIDI and sample root-note detection. |
| **[ebur128-stream](https://crates.io/crates/ebur128-stream)** / **[ebur128](https://crates.io/crates/ebur128)** | **MIT / Apache-2.0** | Loudness & True Peak metering | **Depend (`ebur128-stream` preferred):** Pure-Rust, zero-allocation ITU-R BS.1770-4 K-weighting, R128 gating (Momentary, Short-Term, Integrated, LRA), and 4x oversampled True Peak (dBTP). |
| **[realfft](https://docs.rs/realfft)** + **rustfft** | **MIT / Apache-2.0** | STFT spectral analysis & onset detection | **Depend:** Powers the 7-band mix analyzer, frequency-clash detector, transient slicer (spectral flux), and mel-spectrogram PNG generator. |
| **[rubato](https://crates.io/crates/rubato)** | **MIT** | Sample-rate conversion | **Depend:** High-precision resampling when mixing 44.1 / 48 / 96 kHz samples into the engine's canonical internal rate (48 kHz recommended). |
| **[midly](https://crates.io/crates/midly)** | **MIT** | `.mid` import/export & MIDI events | **Depend:** Import existing MIDI libraries or export agent compositions for external DAWs. |
| **[pdeljanov/Symphonia](https://github.com/pdeljanov/symphonia)** | **MPL-2.0** | Universal audio decoding | **Depend:** Pure Rust WAV, FLAC, MP3, OGG, AAC, ALAC decoding. *(File-level weak copyleft, commercially safe as an unmodified crate; if you want zero MPL, swap in `hound` + `claxon` + `lewton`.)* |
| **[RustAudio/cpal](https://github.com/RustAudio/cpal)** (or `transit-audio/cpal`) | **Apache-2.0** | Optional live audio I/O & local mic | **Depend:** Real-time preview output and local hardware mic capture when running desktop-native. |
| **[modelcontextprotocol/rust-sdk](https://github.com/modelcontextprotocol/rust-sdk)** (`rmcp`) | **Apache-2.0 / MIT** | MCP server (`stdio` + Streamable HTTP) | **Depend:** Mount directly on Imaginarium's existing HTTP/Axum router alongside stdio transport. |

> **License Landmines to Keep Out of Cargo.toml:** Never copy DSP from VCV Rack's Audible Instruments (**GPLv3**), `aubio` (**GPLv3**), Rubber Band (**GPLv2**), or enable `pitch-core`'s optional `pesto` feature (**LGPL-3.0 weights**). Stay **CLAP-first** to avoid Steinberg VST3 SDK licensing friction.

---

## 3. Workspace Module Layout & Core Rust Architecture

Design this as a clean workspace subtree (or crate family) inside `Imaginarium-RS` so the existing server/CLI/MCP binaries wire into it without tight coupling:

```text
crates/
├── audio-core/          # Project schema, Command Bus, Undo/Branch snapshots, Transport
├── audio-dsp/           # Graph runner, MacroSynth (Plaits), FunDSP + Lapis live interpreter, RustySynth, Built-in FX
├── audio-sample-forge/  # Ingest, non-destructive edit recipes, transient slicer, pitch-core, signalsmith-stretch, loop finder
├── audio-clap/          # clack-host scanner, param schema extractor, headless offline + live plugin wrapper
├── audio-analyze/       # ebur128-stream, 7-band FFT, clash detector, stereo correlation, spectrogram PNG export
└── audio-bridge/        # MCP tools (rmcp), CLI subcommands, HTTP/WS handlers for Vue UI, AI-gen ref-audio hooks

```

### Core Project Model & Unified Command Bus (Pseudo-Code)

```rust
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Canonical internal sample rate = 48_000 Hz (aligns cleanly with mi-plaits-dsp & video pipelines)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioProject {
    pub id: String,
    pub name: String,
    pub sample_rate: u32,
    pub bpm_map: Vec<TempoPoint>,
    pub time_sig: (u8, u8),
    pub key_hint: Option<String>, // e.g., "F# minor"
    pub sample_vault: BTreeMap<SampleId, SampleAsset>,
    pub patterns: BTreeMap<PatternId, Pattern>,
    pub tracks: BTreeMap<TrackId, Track>,
    pub buses: BTreeMap<BusId, Bus>,
    pub master_fx: Vec<FxSlot>,
    pub locked_paths: Vec<String>, // Human-pinned parameters/tracks agents must not overwrite
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SoundSource {
    /// Chromatic multi-sampler or granular cloud backed by Sample Forge
    Sampler {
        sample_id: SampleId,
        root_note: u8,
        mode: SamplerMode, // OneShot, SustainedLoop, Granular { grain_ms, density, spray, pitch_jitter }
        adsr: Adsr,
    },
    /// Auto-sliced drum break / vocal chop kit mapped across MIDI notes
    SlicedKit {
        sample_id: SampleId,
        slices: Vec<SlicePad>, // start_frame, end_frame, pitch_st, gain_db, pan, reverse, choke_group
    },
    /// 24-engine MIT macro-oscillator (mi-plaits-dsp-rs) with voice allocator
    MacroSynth {
        engine: u8, // 0..23
        harmonics: f32,
        timbre: f32,
        morph: f32,
        polyphony: u8,
        adsr: Adsr,
    },
    /// NOVEL: Agent-authored live DSP script evaluated via Lapis/FunDSP interpreter!
    LiveDspScript {
        expression: String, // e.g., "sine_hz(f) * f * m + f >> sine() >> moog_hz(cutoff, res)"
        params: BTreeMap<String, ParamSpec>, // Auto-exposed as knobs in Vue + automatable by agent
        polyphony: u8,
    },
    /// Pure-Rust SoundFont player (rustysynth)
    SoundFont {
        sf2_path: String,
        bank: i32,
        preset: i32,
    },
    /// External CLAP synthesizer hosted via clack-host
    ClapInstrument {
        plugin_id: String,
        plugin_path: String,
        params: BTreeMap<u32, f64>,
        state_b64: Option<String>, // Opaque binary preset blob
    },
}

/// Hybrid Tracker + Piano-Roll Pattern (super clean for LLMs to read/diff/write)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pattern {
    pub id: PatternId,
    pub length_beats: f64,
    pub steps_per_beat: u8, // e.g., 4 = 16th-note grid, supports microtiming offsets
    pub events: Vec<NoteEvent>,
    pub automation: BTreeMap<ParamPath, Vec<AutomationPoint>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NoteEvent {
    pub beat: f64,             // Exact musical position (allows microtiming / swing / tuplets)
    pub duration_beats: f64,
    pub note: u8,              // MIDI 0..127 (or slice index for SlicedKit)
    pub velocity: f32,         // 0.0..1.0
    pub probability: f32,      // 0.0..1.0 generative trigger chance (seeded deterministically!)
    pub ratchet: u8,           // 1 = normal, 2..8 = sub-step retriggers
    pub expression: Option<NoteExpression>, // Per-note pitch bend, slide, timbre, pan (CLAP/MPE-ready)
}

/// SINGLE MUTATION BUS — MCP, CLI, HTTP, and Vue UI all dispatch this exact enum
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum AudioCommand {
    // Checkpointing & Experimentation (lets agents branch/test/rollback wild ideas)
    CreateCheckpoint { label: String },
    RollbackCheckpoint { checkpoint_id: String },

    // Composition
    UpsertPattern { pattern: Pattern },
    PatchPatternEvents { pattern_id: PatternId, remove_range: Option<(f64, f64)>, add: Vec<NoteEvent> },
    PlaceClip { track_id: TrackId, pattern_id: PatternId, start_beat: f64, repeats: u32 },
    SetAutomation { target: ParamPath, points: Vec<AutomationPoint> },

    // Sound Design & Live DSP
    CreateTrack { track_id: TrackId, name: String, source: SoundSource },
    SetParam { target: ParamPath, value: f64 },
    EvalLiveDsp { track_id: TrackId, expression: String, params: BTreeMap<String, ParamSpec> },

    // Sample Forge
    ImportSample { sample_id: SampleId, source: SampleIngestSource },
    ApplySampleRecipe { sample_id: SampleId, ops: Vec<SampleOp> },
    AutoSliceSample { sample_id: SampleId, sensitivity: f32, min_slice_ms: f32 },
    BounceToSample { target_sample_id: SampleId, source_tracks: Vec<TrackId>, start_beat: f64, end_beat: f64 },

    // Mixing, Routing & Human Locks
    SetMixer { track_id: TrackId, gain_db: Option<f32>, pan: Option<f32>, mute: Option<bool>, solo: Option<bool> },
    SetSidechain { target_fx: FxPath, key_source: RouteSource, pre_fader: bool },
    ToggleLock { path: String, locked: bool }, // Human pins an edit so agents respect it
}

```

**Deterministic Seed Rule:** Every probabilistic trigger (`probability`), granular spray, or noise generator derives its RNG seed from `(project_seed, bar_index, track_id, event_index)`. That guarantees an agent hears the **exact** same audio across repeated renders unless it explicitly asks to re-roll the seed.

---

## 4. The Sample Forge (Capture, Sculpt, Slice & Resample)

The Sample Forge turns *any* raw sound into an agent-controllable musical asset—non-destructively. Each `SampleAsset` stores an immutable raw audio file plus an ordered **Recipe Chain (`Vec<SampleOp>`)** and cached cooked buffer + metadata.

### Ingestion Paths

1. **Local Disk / Sample Packs:** Batch index local folders of WAV/FLAC/MP3/OGG via `Symphonia`, automatically tagging duration, peak, RMS, estimated pitch (`pitch-core`), and BPM.
2. **Live Mic Capture (Vue UI & Local `cpal`):** A one-click record button in Vue captures microphone audio via Web Audio / `MediaRecorder`, uploads WAV straight to the Rust backend, runs automatic noise-floor trim + pitch/transient analysis, and notifies the active agent: *"User just recorded `mic_take_04.wav` (3.2s, detected melody F#3→A3→B3, 6 transients)."*
3. **Internal Resampling ("Bounce to Sample"):** Any track, bus, or live FunDSP synth chain can be bounced to a new `SampleAsset`, sliced, reversed, pitched, and fed back into a granular sampler—enabling true sound-design recursion.
4. **AI-Gen Bridge:** Ingest audio stems or textures generated by Imaginarium's music/video gen stack, chop the best 2-bar motif or texture, warp it to project BPM, and build an arrangement around it (or render a clean pre-composed guide track to feed *back* into AI music generation as ref-audio).

### Agent-Controllable `SampleOp` Recipe Operations

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum SampleOp {
    Trim { start_ms: f32, end_ms: f32, snap_zero_crossing: bool },
    StripSilence { threshold_db: f32, pad_ms: f32 },
    Normalize { target_lufs: Option<f32>, target_peak_db: Option<f32> },
    Fade { fade_in_ms: f32, fade_out_ms: f32, curve: CurveType },
    Reverse,
    /// Powered by signalsmith-stretch-rs (independent time & pitch + formant lock)
    StretchAndPitch {
        time_ratio: f32,      // e.g., 1.25 or derived from source_bpm -> project_bpm
        semitones: f32,
        preserve_formants: bool,
    },
    /// Powered by pitch-core (SWIPE'/pYIN) + signalsmith-stretch
    AutoTuneToScale { root_midi: u8, scale: ScaleKind, strength: f32 },
    /// Finds seamless autocorrelation loop points + equal-power crossfade
    BuildSeamlessLoop { min_loop_ms: f32, crossfade_ms: f32 },
    /// Run any Lapis/FunDSP expression offline over the sample buffer!
    ApplyDspScript { expression: String, wet_mix: f32 },
    /// Run a local CLAP effect offline over the sample
    BakeClapFx { plugin_id: String, params: BTreeMap<u32, f64> },
}

```

### Pure-Rust Onset / Transient Slicer (~150 LoC, Zero GPL)

Instead of touching GPL `aubio`, hand-roll a clean STFT onset detector using `realfft`:

1. Compute overlapping Hann-windowed magnitude spectra (1024-sample window, 256-sample hop at 48 kHz = 5.3 ms time resolution).
2. Compute **half-wave rectified spectral flux** weighted slightly toward high frequencies (catches snare snaps, hi-hats, and vocal plosives).
3. Apply an adaptive local-median threshold scaled by `sensitivity` + minimum inter-onset distance (`min_slice_ms`).
4. Snap each detected slice boundary backward to the nearest zero-crossing to eliminate clicks.

### Vocal / Hum-to-MIDI Pipeline

When you hum a bassline or melody into the mic, `pitch-core` (`pYIN` or `SWIPE'`) extracts frame-by-frame `(timestamp, f0_hz, voiced_prob)`. A short Rust post-processor quantizes stable voiced segments into `Vec<NoteEvent>` (with optional microtiming preserved) and drops them directly into a `Pattern` for the agent to orchestrate, harmonize, or re-synthesize.

---

## 5. Agent Tool Surface & Closed-Loop Perception

Expose the exact same capabilities via **`rmcp` (MCP Server)**, **CLI**, and **HTTP API**.

### Core MCP Tool Groups

* **Project & Experimentation:** `audio_project_get_state`, `audio_checkpoint_create`, `audio_checkpoint_rollback`, `audio_checkpoint_diff`.
* **Composition:** `audio_pattern_upsert`, `audio_pattern_patch`, `audio_arrange_clips`, `audio_automation_set`, `audio_midi_import`, `audio_midi_export`.
* **Sound Design & Plugins:** `audio_track_create`, `audio_dsp_eval_script` (FunDSP/Lapis live synth/FX), `audio_clap_scan`, `audio_clap_inspect_params` (returns JSON schema of every knob on a plugin), `audio_param_set`.
* **Sample Forge:** `sample_ingest`, `sample_inspect` (returns pitch, BPM, transients, spectrum), `sample_edit_recipe`, `sample_auto_slice`, `sample_pitch_to_midi`, `sample_bounce_tracks`.
* **Mixing & Routing:** `audio_mixer_set`, `audio_bus_route`, `audio_sidechain_set`.
* **Render, Analysis & Ref-Audio Bridge:** `audio_render_range` (full mix + individual stems to WAV/OGG), `audio_analyze_render`, `audio_export_spectrogram_png`, `audio_send_to_gen_pipeline` (passes rendered ref-audio directly into Imaginarium's AI music/video gen nodes).

### The Text-Only Perception Payload (`RenderAnalysisReport`)

Every `audio_render_range` call can return this compact JSON alongside the WAV path. Omni-modal Gemini listens to the WAV *and* reads the exact dB/LUFS telemetry; text-only LLMs use the telemetry to iterate like an engineer with a meter bridge:

```json
{
  "render_path": "renders/proj_01_bars_9_16.wav",
  "spectrogram_png": "renders/proj_01_bars_9_16_spec.png",
  "duration_sec": 16.0,
  "master": {
    "integrated_lufs": -13.8,
    "loudness_range_lu": 5.4,
    "true_peak_dbtp": -0.9,
    "crest_factor_db": 10.2,
    "clipping_samples": 0,
    "stereo_correlation": 0.74,
    "stereo_width": 0.61,
    "bands_db": {
      "sub_20_60": -16.2,
      "bass_60_250": -11.4,
      "low_mid_250_500": -15.8,
      "mid_500_2k": -14.1,
      "upper_mid_2k_6k": -17.5,
      "presence_6k_12k": -21.0,
      "air_12k_20k": -27.4
    },
    "spectral_centroid_hz": 1840.0
  },
  "stems": [
    {
      "track_id": "kick",
      "integrated_lufs": -16.5,
      "true_peak_dbtp": -3.1,
      "dominant_band": "bass_60_250",
      "onsets_per_bar": [4, 4, 4, 5, 4, 4, 4, 8]
    },
    {
      "track_id": "sub_bass",
      "integrated_lufs": -18.2,
      "true_peak_dbtp": -4.8,
      "dominant_band": "sub_20_60",
      "detected_pitch_range_midi": [30, 42]
    }
  ],
  "diagnostics": [
    {
      "severity": "warn",
      "code": "frequency_masking",
      "tracks": ["kick", "sub_bass"],
      "band": "bass_60_250",
      "detail": "Simultaneous energy overlap (+3.4 dB) on beats 1 and 3; consider sidechain ducking or high-pass trim."
    },
    {
      "severity": "info",
      "code": "low_end_stereo_spread",
      "tracks": ["sub_bass"],
      "detail": "Sub energy below 100 Hz has correlation 0.42; mono-sum recommended."
    }
  ]
}

```

---

## 6. Vue "Follow-Along + Manual Override" UI Contract

Your existing embedded Vue frontend connects to `/ws/audio` and acts as a real-time multiplayer viewport over the Rust engine.

### WebSocket Protocol

* **Server → Vue:**
* `StateSnapshot` / `StateDelta` (emitted on every applied `AudioCommand`, tagged with `actor: "agent" | "human"`).
* `AgentActivity` (`{ track_id, param_path, message }` — highlights in real time which knob, sample slice, or pattern cell the agent is touching!).
* `MeterFrame` (30 Hz peak/LUFS/spectrum frames during live playback).
* `RenderReady` (`{ wav_url, spectrogram_url, analysis }`).


* **Vue → Server:**
* Sends the exact same `AudioCommand` JSON payloads whenever you drag a fader, move a slice marker, edit a tracker cell, or click **Lock**.



### 4 Core Vue Views

1. **Live Arrangement & Hybrid Tracker Grid:** Watch patterns appear block-by-block as the agent composes. Click any step to override velocity, microtiming, or probability; toggle a **Lock** icon on any track or parameter so the agent sees it in `locked_paths` and builds around your edit instead of overwriting it.
2. **Auto-Generated Instrument & DSP Rack:** Dynamically renders knobs, sliders, and XY pads from `clack-host` CLAP parameter schemas, `MacroSynth` controls, or `LiveDspScript` `params`—zero hand-coded per-plugin UI needed. Includes a live code pane showing the agent's FunDSP expression!
3. **Sample Forge Workbench:** HTML5 Canvas waveform display with draggable trim/loop handles, transient slice flags, pitch contour overlay, and a **Record Mic → Send to Agent** capture bar.
4. **Mix & Telemetry HUD:** Real-time 7-band analyzer, LUFS/True Peak meters, diagnostic warnings (clickable to jump to the clashing tracks), A/B checkpoint switcher, and a **Send to Ref-Audio Pipeline** button.

---

## 7. Phased Build Roadmap for the AGY Coding Twin

Have your AGY twin execute these phases sequentially, keeping every phase shippable and tested end-to-end:

1. **Phase 0 — Repo Audit & Wiring (In-Repo Discovery):** Inspect `Imaginarium-RS`'s current Cargo workspace, existing MCP (`rmcp` or custom) tool registration, Axum/HTTP/WS routes, asset storage layout, and Vue store/router conventions. Align crate names and storage paths before writing engine code.
2. **Phase 1 — Core Engine, Command Bus & Offline Sampler:** Implement `audio-core` (`AudioProject`, `AudioCommand`, checkpoints/undo) + deterministic 48 kHz stereo offline renderer + polyphonic WAV/FLAC sampler (`Symphonia`, `rubato`, `hound`) + basic bus/mixer routing + `midly` import/export. Verify end-to-end: agent creates a 4-bar beat via MCP and renders WAV + stems.
3. **Phase 2 — Sample Forge & Mic Ingestion:** Add `audio-sample-forge` with non-destructive `SampleOp` recipe chain, pure-Rust STFT transient slicer, `signalsmith-stretch-rs` time/pitch warping, `pitch-core` pure-DSP `f0` tracker + hum-to-MIDI converter, seamless loop finder, bounce-to-sample, and Vue mic upload endpoint.
4. **Phase 3 — Maxed-Out Built-In Synthesis & Live Runtime DSP:** Integrate `mi-plaits-dsp-rs` (24-engine `MacroSynth` with polyphonic voice allocator), `rustysynth` (`.sf2` SoundFonts), `fundsp` built-in FX rack, and a stripped/sandboxed `lapis` FunDSP interpreter so agents can write and hot-run custom DSP patches. Add latency-aligned sidechain routing (referencing `transit`'s routing rules).
5. **Phase 4 — CLAP Plugin Host (`clack-host`):** Implement plugin folder scanning, `audio_clap_inspect_params` JSON schema extraction, state serialization, and deterministic offline block processing via `clack-host`.
6. **Phase 5 — MIR Analysis Engine & Ref-Audio Bridge:** Build `audio-analyze` (`ebur128-stream` LUFS/True Peak, `realfft` 7-band spectrum, frequency-masking detector, stereo correlation, onset counter, spectrogram PNG renderer). Hook rendered stems/mixes directly into Imaginarium's AI music & video ref-audio inputs.
7. **Phase 6 — Vue Multiplayer Viewport & Optional Live `cpal` Transport:** Build the WebSocket-synced Vue views (Tracker/Arrangement, Auto-Rack, Sample Forge Workbench, Mix HUD + Lock toggles) with instant Web Audio preview first, then layer in `cpal` (or `Firewheel`) for ultra-low-latency local real-time playback and hardware mic monitoring.

---

### AGY Twin Handoff Prompt (Copy-Paste When You Drop This Into the Repo)

> *"Read `docs/AUDIO_FORGE_BLUEPRINT.md` and run Phase 0 against the current `Imaginarium-RS` codebase. Map out exactly where the new `crates/audio-*` workspace members, MCP tools, HTTP/WebSocket routes, ref-audio pipeline hooks, and Vue views should plug into our existing architecture. Propose any refinements where our current code already solves a piece (e.g., MCP transport, WS hub, or asset store), then generate the concrete implementation plan for Phase 1."*
