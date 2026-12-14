# Imaginarium Audio Forge — Master AGY Handoff Index

---

## 1. Document Map

| File Path | Scope | Key Deliverables |
| --- | --- | --- |
| **`docs/audio-forge/AUDIO_FORGE_MASTER_INDEX.md`** *(this file)* | Canonical entry point | Spec reconciliation, license firewall, unified crate tree, master phased roadmap, AGY handoff prompt |
| **`docs/AUDIO_FORGE_WIRING_PLAN.md`** | **Phase 0 Repo Wiring Plan (AUTHORITATIVE)** | Live `Imaginarium-RS` codebase reconciliation (MCP, CLI, Axum WS, `library:{job_id}`, Vue `ForgeShell`, verified `crates.io` matrix, Phase 1 atomic build plan) |
| **`docs/audio-forge/AUDIO_FORGE_BLUEPRINT.md`** | Core OS & Sample Forge | `AudioProject`, unified `AudioCommand` bus, deterministic 48 kHz offline engine, Sample Forge (mic, STFT slicer, `signalsmith-stretch`, `pitch-core`), `clack-host` CLAP hosting, `fundsp`/headless `lapis` live DSP, `ebur128-stream`/FFT MIR telemetry, Vue multiplayer viewport |
| **`docs/audio-forge/AUDIO_FORGE_VA_SYNTH_ADDENDUM.md`** | Reusable VA Core & `Forge-37` | `primitives/` (4x oversampling, PolyBLEP/BLAMP + Hard Sync, 4-pole ZDF Transistor Ladder, ADAA/WDF Multidrive, looping DAHDSR, audio-rate LFOs), flagship `Forge-37`, automated DSP verification harness |
| **`docs/audio-forge/AUDIO_FORGE_SYNTH_FLEET_AND_DUPLEX_ADDENDUM.md`** | Fleet & Full-Duplex Protocol | Legal boundaries, `UniversalSynth` + `InstrumentManifest` + `ControlValue` + `ProbeSpec` + `DuplexEvent`, sub-50ms `audio_audition_patch`, classic & oddball fleet (`Acid-Diode`, `FM-6Op`, `Chip-FM`, `Juno-BBD`, `Phase-Warp`, `Circuit-Drums`, `Airway-Vox`, `WestCoast-Fold`, `Resonator-Modal`, `Aether-Cloud`, `Subharmonic-Swarm`, `Chaos-Attractor`) |
| **`docs/audio-forge/AUDIO_FORGE_NOVEL_INSTRUMENTS_ADDENDUM.md`** | Post-Human AI-Native Synths | `Hyper-Matrix` (16×16 self-rewiring network) + `rayon` `audio_evolve_instrument`, `Partial-Flock` (256-partial Boids + cross-track FFT anti-collision), `Eigen-Mesh` (32×32 SIMD 2D FDTD wave matter), `Chimera-Splice` (4-gene acoustic DNA), `Chrono-Fold` (retrocausal FX) & `Ratio-Gravity` (spring-physics microtonal/BPM-beating tuning) |
| **`docs/audio-forge/VISUAL_FORGE_TRAILING_PLAN.md`** | Mk2 Trailing Plan (VJ & Clip OS) | `wgpu` native + embedded WASM WebGPU renderer, `VisualCommand` + `naga` live WGSL/ISF engine, `PhotosensitivityPolicy`, Synth Anatomy visuals, `Chrono-Visuals`, OMT/Syphon/Spout/OSC/sACN/Art-Net, multi-pass AI video clip export |
| **`deny.toml`** *(repo root)* | Automated License Firewall | `cargo-deny` enforcement blocking GPL/AGPL/LGPL/CC-BY-SA and banned audio/visual crates across Mk1 and Mk2 (excluding GPL desktop app `imaginarium-slint`) |

---

## 2. Canonical Reconciliation & Target Workspace Layout

Because the architecture evolved across four specs, treat the following names and boundaries as canonical when writing code:

* **`crates/audio-synths/` supersedes `crates/audio-va/`:** All native instruments—VA classics, oddball physical models, circuit drums, and post-human synths—live under one crate organized into `primitives/`, `classic/`, `oddball/`, and `novel/`.
* **`UniversalSynth` supersedes `NativeInstrument`:** Every built-in instrument implements `UniversalSynth` and emits an `InstrumentManifest` (controls, mod sources/targets, internal `ProbeSpec`s, semantic macros). `audio-clap` wraps external `.clap` plugins behind the exact same parameter/manifest adapter so MCP, CLI, automation, and the Vue Auto-Rack treat native synths, live `lapis` DSP scripts, and CLAP plugins identically.
* **Canonical Engine Constants:** `48_000 Hz` internal stereo `f32` (with `f64` inside nonlinear filter/WDF inner loops), deterministic seeded RNG derived from `(project_seed, bar_index, track_id, event_index)`, zero-allocation `process_block()`.
* **Early Perception Pull-Forward:** `audio-analyze` and `audio_audition_patch` are pulled forward into **Phase 2** (earlier than Blueprint's original Phase 5) so both the AGY coding agent and music agents have closed-loop FFT/LUFS/probe verification before building synths.

```text
crates/
├── audio-core/          # AudioProject, AudioCommand bus, Checkpoints/Undo, LockMode, DuplexEvent inbox,
│                        # Deterministic 48 kHz offline graph runner, Ratio-Gravity & Chrono-Fold hooks
├── audio-analyze/       # ebur128-stream, realfft 7-band spectrum, clash detector, stereo correlation,
│                        # onset counter, spectrogram PNG export, sub-50ms audio_audition_patch runner
├── audio-sample-forge/  # Symphonia ingest, non-destructive SampleOp recipes, STFT spectral-flux slicer,
│                        # signalsmith-stretch-rs, pitch-core f0 + hum-to-MIDI, seamless loops, bounce-to-sample
├── audio-synths/        # UniversalSynth trait + InstrumentManifest + Probes
│   ├── primitives/      # Oversampler, PolyBLEP/BLAMP, ZDF Ladder, ADAA/WDF (libmksim), DAHDSR, LFO, VoiceAlloc
│   ├── live_dsp/        # fundsp FX rack + sandboxed lapis runtime script interpreter + mi-plaits-dsp-rs + rustysynth
│   ├── classic/         # Forge-37, Circuit-Drums, Acid-Diode, FM-6Op, Phase-Warp, Juno-BBD, Chip-FM
│   ├── oddball/         # Airway-Vox, WestCoast-Fold, Resonator-Modal, Aether-Cloud, Subharmonic-Swarm, Chaos-Attractor
│   └── novel/           # Hyper-Matrix (+ rayon audio_evolve_instrument), Partial-Flock, Eigen-Mesh, Chimera-Splice
├── audio-clap/          # clack-host scanner, param schema extractor, state save/restore, offline block wrapper
└── audio-bridge/        # rmcp MCP tools + DuplexEvent subscriptions, CLI subcommands, HTTP/WS routes for Vue,
                         # Ref-Audio bridge into Imaginarium's AI music & video generation pipelines

```

---

## 3. Non-Negotiable Engineering & Legal Guardrails

1. **Commercial License Firewall:**
* **Allowed:** MIT, Apache-2.0, BSD-3-Clause, The Unlicense, and unmodified MPL-2.0 (`Symphonia`, or swap for `hound` + `claxon` + `lewton` if strict zero-MPL is desired). Retain upstream copyright notices (e.g., Émilie Gillet, Oliver Rockstedt, Robin Schmidt, Google `msfa`).
* **Strictly Banned:** Any code, weights, or headers under GPL, AGPL, LGPL, or CC-BY-SA. Specifically exclude: `openDAW`, `Synkopa`, `DawDreamer`, `aubio`, Rubber Band, `pitch-core`'s `pesto` feature, VCV Rack Audible Instruments, Surge XT, Vital, Odin 2, OB-Xd, `chowdsp_dsp_utils`, Dexed's JUCE shell, JC-303's JUCE wrapper, `MoogLadders`'s single CC-BY-SA `MusicDSP` file, and AVR folders inside `pichenettes/eurorack` (STM32F folders only).
* **Visual Forge Mk2 Exclusions (Enforced in `deny.toml`):** Also ban `hydra` / `hydra-synth` (AGPL-3.0), `riskcapital/ghost-arcade` (AGPL-3.0), Ableton Link crates (`ableton-link*`, `rusty_link` — GPLv2+/GPLv3), proprietary NDI SDKs (use MIT `openmediatransport`), and Shadertoy code lacking explicit MIT/CC0 headers (default Shadertoy is CC BY-NC-SA).
* **Brand Hygiene:** Never use trademarked hardware names (*Moog, Roland, TB-303, Yamaha, DX7, Buchla, Mutable Instruments, Plaits, Rings, Clouds, Beads*) in user-facing product names, crate UI labels, or faceplate clones. Never bundle factory ROMs.


2. **Zero-Fork Full-Duplex Contract:** Every audible parameter lives at a single canonical path (`track.<id>.inst.<param>`) writable via MCP, CLI, HTTP, WebSocket, Automation, and Vue UI through `AudioCommand`. Respect `LockMode` (`Unlocked`, `SoftGuard`, `HardLock`) and emit `DuplexEvent` on every human gesture so agents adapt immediately without restarting or branching.
3. **Automated DSP Gates:** Every synth and DSP primitive ships with deterministic `cargo test` checks (aliasing floor below `-75 dBc`, filter slope accuracy, chromatic self-oscillation tracking within `±3 cents`, and 10-second maxed-feedback chaos stability with zero `NaN`/`Inf`/DC latch-up).

---

## 4. Unified Master Phased Build Order

Execute sequentially; every phase ends with a concrete **Exit Gate** verified by automated tests and an end-to-end agent run.

| Phase | Focus & Crates | Core Deliverables | Exit Gate (Definition of Done) |
| --- | --- | --- | --- |
| **Phase 0** | **In-Repo Audit & Wiring** | Inspect `Imaginarium-RS` workspace, existing MCP server, Axum/HTTP/WS hub, asset store, ref-audio pipeline, and Vue frontend. Lock exact integration seams. | Written `docs/AUDIO_FORGE_WIRING_PLAN.md` approved before writing engine code. |
| **Phase 1** | **Core Engine & Full-Duplex Spine** (`audio-core`, wired into `imaginarium-mcp` / `imaginarium-cli` / `imaginarium-server`) | `AudioProject`, `AudioCommand`, checkpoints/rollback, `LockMode`, `DuplexEvent` inbox, `UniversalSynth` + `InstrumentManifest` + `ProbeSpec`, deterministic 48 kHz offline graph, polyphonic WAV/FLAC sampler, mixer/buses, `midly` I/O, MCP + CLI parity. **Mk1 → Mk2 Reserved Hook:** Define and publish read-only `LiveTelemetryFrame` (`beat_pos`, `bpm`, `master_bands_7`, `track_envelopes`, `synth_probes: BTreeMap<String, Vec<f32>>`) and optional `LookaheadCue` (`beats_to_next_section`, `next_section_energy_delta`, `upcoming_onsets_ms`) so Vue Mix HUD consumes it in Mk1 and `crates/visual-forge` subscribes in Mk2 with zero refactoring. | Agent creates a 4-bar multi-track sample beat via MCP, commits a checkpoint, modifies a pattern, and renders bit-identical WAV + stems into `library:{job_id}`. |
| **Phase 2** | **MIR Perception, Audition & Ref-Audio Bridge** (`audio-analyze`, `audio-bridge`) | `ebur128-stream` LUFS/True Peak, `realfft` 7-band FFT, frequency-masking clash detector, stereo correlation, onset counter, spectrogram PNG export, sub-50ms `audio_audition_patch`, direct hook to Imaginarium's AI music/video ref-audio nodes. | Text-only LLM reads `RenderAnalysisReport` JSON, spots a deliberately planted kick/bass clash or clip, fixes it via MCP, and feeds clean ref-audio to the gen pipeline. |
| **Phase 3** | **Sample Forge & Mic Capture** (`audio-sample-forge`, `audio-bridge`) | Non-destructive `SampleOp` recipe chain, pure-Rust STFT spectral-flux slicer, `signalsmith-stretch-rs` time/pitch/formant warp, `pitch-core` (`SWIPE'`/`pYIN`) root-note & hum-to-MIDI converter, seamless loop finder, bounce-to-sample, Vue mic upload endpoint. | Raw mic humming uploads → auto-trims → converts to MIDI pattern → slices a drum break to BPM → bounces back to a playable chromatic sampler instrument. |
| **Phase 4** | **VA Primitives, `Forge-37` & Live Runtime DSP** (`audio-synths`) | `primitives/` (4x oversampler, PolyBLEP/BLAMP + Hard Sync, 4-pole `ZdfMoogLadder` 6/12/18/24 dB, DAHDSR, audio-rate LFOs, ADAA Multidrive), full `Forge-37` (Mono/Duo/Poly + 30 presets + preset morphing), `mi-plaits-dsp-rs`, `rustysynth`, `fundsp` FX + sandboxed `lapis` live DSP script evaluator, latency-aligned sidechains. | All 4 automated DSP verification tests pass (`dsp_bench.rs`); agent hot-evaluates a custom `lapis` DSP synth and sidechains a `Forge-37` bass to a kick. |
| **Phase 5** | **Self-Sufficient Classic Fleet & CLAP Hosting** (`audio-synths/classic`, `audio-clap`) | `Circuit-Drums` (808/909 pure circuit), `Acid-Diode` (MIT Open303 port), `FM-6Op` (Apache-2.0 `msfa` + `.syx` loader), `Phase-Warp` (CZ PD + XY wavetable), `Juno-BBD`, plus `clack-host` CLAP scanner, JSON parameter introspection, and deterministic offline block host. | Agent composes a complete multi-genre track with zero external samples using native classics AND separately loads/automates a local `.clap` plugin via discovered JSON params. |
| **Phase 6** | **Multiplayer Vue Viewport & Live Preview** (`frontend/`, `audio-bridge`) | `/ws/audio` live sync (`StateDelta`, `AgentActivity` knob glow, `MeterFrame`, `DuplexEvent`), 4 Vue views (Hybrid Tracker/Arrangement + `LockMode` pins, Auto-Generated Synth/CLAP/Live-DSP Rack, Sample Forge Canvas + Mic button, Mix & Telemetry HUD), Web Audio instant preview + optional `cpal` desktop live output. | Human watches agent compose live in Vue, grabs a filter knob mid-loop and flips `HardLock`, and the agent receives the `DuplexEvent` and adapts around the locked edit seamlessly. |
| **Phase 7** | **Post-Human Tier 1: Self-Rewiring, Retrocausal & Microtonal** (`audio-synths/novel`, `audio-core`) | `Hyper-Matrix` (16×16 continuous-topology audio-rate network + Lyapunov RMS governor) + `rayon` `audio_evolve_instrument` evolutionary search; `Chrono-Fold` (suction pre-reverb, zero-phase predictive spectral carving); `Ratio-Gravity` (spring-physics just intonation & BPM-locked acoustic beating). | Agent evolves 3 brand-new mutant instruments against acoustic targets in under 2 seconds, locks chord beating to 16th-note triplets, and renders a retrocausal pre-reverb drop. |
| **Phase 8** | **Oddball, Physical & WDF Upgrade Fleet** (`audio-synths/oddball`, `primitives/`) | `Airway-Vox` (`chimera-vocal-synth` MIT), `WestCoast-Fold` (wavefolder + optical vactrol), pure-Rust WDF upgrade for Multidrive & vactrols (`libmksim`), `Resonator-Modal` & `Aether-Cloud` (STM32F-only MIT `eurorack` ports), `Chip-FM` (`ymfm` + SID 8580), `Subharmonic-Swarm`, `Chaos-Attractor`. | Full fleet passes manifest introspection, probe telemetry (formants, RT60, headroom), and chaos stability tests with zero license violations (`cargo deny` clean). |
| **Phase 9** | **Post-Human Tier 2 & Tactile Vue Canvases** (`audio-synths/novel`, `frontend/`) | `Partial-Flock` (256-partial Boids + cross-track FFT spectral anti-collision repulsors), `Eigen-Mesh` (32×32 SIMD 2D FDTD mutable wave matter + orbiting pickups), `Chimera-Splice` (4-gene sinusoidal/residual/cepstral DNA breeding), plus custom Vue canvases (`Forge-37` panel, Topology DNA Map, Partial Starfield, FDTD Ripple Tank). | Agent breeds a hybrid mic+bowl instrument via `Chimera-Splice`, runs zero-EQ anti-collision between `Partial-Flock` and `Forge-37`, and streams live canvas telemetry to Vue. |

---

## 5. Master AGY Implementation Prompt (Copy-Paste Into Repo Session)

```text
You are implementing **Imaginarium Audio Forge** inside `Imaginarium-RS` — an agent-native, commercially safe (MIT/Apache-2.0/BSD/Unlicense) Rust audio OS, Sample Forge, Virtual Analog & Oddball Synth Fleet, and Post-Human Instrument lab with full-duplex MCP/CLI/HTTP/Vue multiplayer control.

Start by reading all five specification documents in `docs/` in this exact order:
1. `docs/AUDIO_FORGE_MASTER_INDEX.md` (canonical names, license firewall, unified phased build order)
2. `docs/AUDIO_FORGE_BLUEPRINT.md` (Core OS, Command Bus, Sample Forge, CLAP, MIR, Vue)
3. `docs/AUDIO_FORGE_VA_SYNTH_ADDENDUM.md` (VA primitives, Forge-37, automated DSP tests)
4. `docs/AUDIO_FORGE_SYNTH_FLEET_AND_DUPLEX_ADDENDUM.md` (UniversalSynth, Full-Duplex DuplexEvent/Probes, Classic & Oddball fleet)
5. `docs/AUDIO_FORGE_NOVEL_INSTRUMENTS_ADDENDUM.md` (Hyper-Matrix, Partial-Flock, Eigen-Mesh, Chimera-Splice, Chrono-Fold, Ratio-Gravity)

### Step 1 — Execute Phase 0 (In-Repo Discovery & Wiring Plan)
Do NOT write engine code yet. First inspect the live `Imaginarium-RS` codebase and produce `docs/AUDIO_FORGE_WIRING_PLAN.md` answering:
1. **Cargo Workspace & Dependencies:** Current workspace layout, Rust edition/MSRV, async runtime, serialization/error conventions, and whether `cargo-deny` or license checking is configured (if not, propose adding `deny.toml` enforcing the Master Index license firewall).
2. **MCP, CLI & HTTP/WS Seams:** Exactly how existing MCP tools, CLI subcommands, Axum/HTTP routes, and WebSockets are structured so `crates/audio-bridge/` reuses them instead of duplicating transport infrastructure.
3. **Asset Store & Ref-Audio Hooks:** How Imaginarium currently stores generated media and passes reference audio into closed/open AI music and video generation nodes—map the exact integration seam for `audio_send_to_gen_pipeline` and Sample Forge ingestion.
4. **Vue Frontend Seams:** Existing Vue state management (Pinia/composables), router, WebSocket client, and component styling patterns where the 4 multiplayer Audio Forge views and live mic recorder will mount.
5. **Phase 1 Concrete Implementation Plan:** Break Phase 1 (`audio-core` + `audio-bridge` minimal spine + polyphonic sampler + deterministic 48 kHz offline renderer + MCP/CLI parity + unit/integration tests) into atomic, testable PR-sized steps.

### Hard Constraints Throughout Every Phase
- **Zero License Violations:** Strictly obey Section 3 of `AUDIO_FORGE_MASTER_INDEX.md`. Never introduce GPL/AGPL/LGPL/CC-BY-SA crates, headers, or weights. Keep all synth naming brand-free.
- **Canonical Full-Duplex Architecture:** Every audible parameter must be addressable via `AudioCommand`, self-described via `InstrumentManifest`, respect `LockMode`, and emit `DuplexEvent`s. Never build UI-only or agent-only backdoors.
- **Determinism & Safety:** All offline renders must be bit-reproducible from `(project_seed, bar, track, event)` with zero `NaN`/`Inf`/unbounded clipping in audio callbacks.
- **Gate Discipline:** Do not move to Phase N+1 until Phase N's Exit Gate tests and end-to-end MCP verification pass cleanly.
- **Automated Firewall & Mk2 Readiness:** Verify `cargo deny check` (scoped to MIT/Apache-2.0 members, excluding GPL `imaginarium-slint`) passes cleanly against root `deny.toml` at every phase gate, and reserve the lightweight `LiveTelemetryFrame` + `LookaheadCue` struct in `crates/audio-core` during Phase 1 so `docs/audio-forge/VISUAL_FORGE_TRAILING_PLAN.md` (Mk2) plugs in later without refactoring Audio Forge. Do NOT implement any Mk2 `visual-*` crates until Audio Forge Mk1 is complete.
- **Authoritative Repo Reconciliations:** Always follow `docs/AUDIO_FORGE_WIRING_PLAN.md` wherever the older brainstorm docs differ from live `Imaginarium-RS` (e.g., reuse existing custom `imaginarium-mcp` instead of `rmcp`, use `signalsmith-stretch` crate name, embed into existing `ui-web/` Vue 3 tab shell, and bounce directly to `library:{job_id}`).

Inspect the repository now and output `docs/AUDIO_FORGE_WIRING_PLAN.md` along with any sharp architectural adjustments based on what already exists in `Imaginarium-RS`.

```
