# Imaginarium Visual Forge — Addendum D: Agent-Native VJ & Effect-Clip OS (Mk2 Trailing Plan)

> **Execution Positioning (Trailing Plan):** Build this **after** Audio Forge Mk1 is operational (or spin up its first phases once Mk1 Phase 6 ships). During Mk1, reserve only the lightweight `LiveTelemetryFrame` + `LookaheadCue` struct in `crates/audio-core/`. When starting Mk2, execute **Phase V0** first to reconcile paths, WebSocket hubs, asset stores, and video encoders against whatever actually shipped in `Imaginarium-RS` Mk1.

---

## 1. Core Concept: Single-Codebase GPU Engine (`wgpu` Native + Embedded WASM)

Visual Forge is the real-time visual twin of Audio Forge—designed from day one so an autonomous LLM (text-only or omni-modal Gemini) and a human collaborator can co-pilot live shows, living-room TV stages, and deterministic AI video effect-clips from one unified Rust codebase.

By building the entire renderer on **`wgpu` + `naga**` (pure Rust + WGSL), a single visual engine compiles cleanly to **three runtime targets with zero external runtime website dependencies**:

1. **Native Desktop Stage (Vulkan / Metal / D3D12):** Borderless 60–120 fps fullscreen output on a nearby TV or projector, with direct zero-copy GPU texture sharing to pro VJ suites (Syphon / Spout2 / OMT) and LAN lighting control (sACN / Art-Net / OSC).
2. **Embedded Browser Stage (WASM + WebGPU, automatic WebGL2 fallback):** Compiled to `.wasm` and bundled directly inside Imaginarium's embedded Vue UI (`/vj/stage`). Any browser, tablet, or smart-TV box on your LAN opens the URL and renders the full live show locally on its own GPU while streaming lightweight 60 Hz telemetry frames over WebSocket.
3. **Headless Deterministic Clip Forge (`visual_render_clip`):** Offscreen `wgpu` rendering (runs even on headless Linux servers via Vulkan/lavapipe) exporting frame-exact 60 fps clips—including **RGBA with Alpha, Z-Depth, Optical Flow, and Edge/Mask passes**—directly into Imaginarium's AI video generation pipeline as ControlNet guides, background plates, or composited VFX overlays.

---

## 2. Verified Permissive Open-Source Arsenal & Visual License Firewall

All crates below follow the strict commercial-safe policy established in `AUDIO_FORGE_MASTER_INDEX.md`:

| Repo / Crate | License | Role in Visual Forge | Loot vs. Depend & Notes |
| --- | --- | --- | --- |
| **[gfx-rs/wgpu](https://github.com/gfx-rs/wgpu)** + **`naga`** | **MIT / Apache-2.0** | Unified Native + WASM GPU engine & live shader compiler | **Depend:** Single rendering core for Vulkan/Metal/D3D12/WebGPU/WebGL2. `naga` validates WGSL and transpiles ISF GLSL → WGSL at runtime without external C compilers. |
| **[sulram/vybe](https://github.com/sulram/vybe)** | **MIT / Apache-2.0** | Composable visual signal chains & GPU particles | **Study / loot patterns:** Hydra-inspired Rust/`wgpu` creative-coding engine with feedback ping-pong buffers, 150k+ compute particles, and live named uniform knobs. |
| **[linebender/vello](https://github.com/linebender/vello)** | **MIT / Apache-2.0** | GPU 2D vector, oscilloscopes & kinetic typography | **Depend:** Crisp GPU-rendered SVG paths, synth waveform scopes, lyric/title overlays, and procedural vector geometry over `wgpu`. |
| **[nannou-org/isf](https://github.com/nannou-org/isf)** | **MIT** | Pro VJ **ISF v2.0** shader parser | **Depend:** Parses Interactive Shader Format JSON headers (`INPUTS`, `PASSES`, `PERSISTENT`) so existing MIT/CC0 ISF libraries auto-map into MCP schemas and Vue sliders. |
| **[openmediatransport](https://crates.io/crates/openmediatransport)** + **[vmx-rs](https://github.com/MikanseiLaboratory/vmx-rs)** | **MIT** | Network video/audio (**OMT**) | **Depend:** Pure-Rust, zero-DLL implementation of Open Media Transport (the MIT-licensed alternative to proprietary NDI) with direct `wgpu` texture encode/decode. |
| **[BlueJayLouche/syphon-rs](https://github.com/BlueJayLouche/syphon-rs)** (`syphon-wgpu`) | **MIT** *(framework: BSD-3-Clause)* | macOS GPU texture sharing | **Depend (macOS cfg):** Zero-copy Metal/IOSurface sharing straight from `wgpu` into Resolume, VDMX, OBS, or TouchDesigner. |
| **[spout-rs](https://crates.io/crates/spout-rs)** | **BSD-2-Clause** | Windows **Spout2** texture sharing | **Depend (Windows cfg):** Zero-copy DirectX shared GPU texture output/input to Resolume, TouchDesigner, OBS, and VVVV. |
| **[klingtnet/rosc](https://github.com/klingtnet/rosc)** | **MIT / Apache-2.0** | **OSC 1.0** bidirectional control | **Depend:** Universal studio/VJ bridge for Resolume, TouchDesigner, Max/MSP, and tablet controllers. |
| **[RustLight/sacn](https://github.com/RustLight/sacn)** & **[artnet_protocol](https://crates.io/crates/artnet_protocol)** | **MIT / Apache-2.0** & **MIT** | **DMX512 over IP** (sACN & Art-Net v4) | **Depend:** Drives pro stage lighting rigs *and* living-room WLED smart LED strips natively over Wi-Fi/LAN. |
| **[tpt-solutions/tpt-av-control](https://github.com/tpt-solutions/tpt-av-control)** & **[midir](https://github.com/boddlnagg/midir)** | **MIT / Apache-2.0** & **MIT** | Unified AV control & MIDI hardware | **Depend:** Hardware VJ controllers (APC40, Launchpad, fader banks) and MIDI Clock sync. |

> **Visual License Firewall (Strictly Banned from Cargo.toml and Shaders):**
> * **`hydra` / `hydra-synth**` — AGPL-3.0.
> * **`riskcapital/ghost-arcade`** — AGPL-3.0.
> * **`ableton-link-rs` / `rusty_link**` — GPLv2+/GPL-3.0 (commercial license required from Ableton). Use OSC, MIDI Clock, or Imaginarium's WebSocket beat clock instead.
> * **Proprietary NDI SDK** — skip in favor of MIT **OMT** (`openmediatransport`).
> * **Copied Shadertoy shaders without explicit MIT/CC0 headers** — default Shadertoy license is CC BY-NC-SA (non-commercial). Agents write original WGSL or import explicitly MIT/CC0 ISF shaders only.
> 
> 

---

## 3. Target Workspace Layout (Layered Cleanly Onto Mk1)

```text
crates/
├── visual-core/         # VisualProject, VisualCommand bus, Checkpoints/LockMode, VisualManifest,
│                        # Patchable Signal Bindings (Audio Telemetry -> Uniforms/Buffers), Photosensitivity Governor
├── visual-engine/       # wgpu render graph (native + wasm32 target!), ping-pong feedback passes,
│                        # naga WGSL/ISF live compiler + hot-swapper, Vello 2D vector layer, Post-Human GPU kernels
├── visual-wasm/         # Thin wasm-bindgen entrypoint compiled into frontend/public/wasm/ for zero-dep Vue WebGPU
├── visual-io/           # Native-only (feature-gated): Syphon, Spout2, OMT (openmediatransport),
│                        # OSC (rosc), sACN/Art-Net DMX512, MIDI, headless multi-pass clip encoder
└── visual-bridge/       # rmcp MCP tools, CLI subcommands, HTTP/WS state deltas, Vision Critic frame capture,
                         # Direct bridge into Imaginarium's AI video gen pipeline

```

---

## 4. Unified Full-Duplex Contract (`VisualCommand`, `VisualManifest` & `DuplexEvent`)

Visual Forge uses the exact same architectural laws as Audio Forge so agents and humans share one live canvas with zero forks:

* **Canonical Addressable Everything:** Every visual knob, layer blend mode, camera coordinate, shader uniform, modulation curve, and DMX fixture channel lives at a deterministic path:
* `scene.layer.bg_raymarch.uniform.fold_scale`
* `scene.layer.flock_3d.camera.fov_deg`
* `scene.layer.title_vello.text`
* `scene.routing.bind[0]` (`audio.probe.eigen_mesh.grid` → `layer.mercury.tex_heightfield`)
* `lighting.universe_1.wled_desk.rgb`


* **Auto-Extracted `VisualManifest`:** Whenever an agent writes a WGSL shader or loads an ISF file, `naga` / `isf` inspects its uniforms/annotations and emits a `VisualManifest` (identical in spirit to `InstrumentManifest`) so MCP schemas and Vue parameter racks update automatically.
* **Cooperative `LockMode` & `DuplexEvent`:** If you grab a crossfader, freeze a camera angle, or tweak a color palette in Vue, Visual Forge emits a `DuplexEvent::HumanTweak` into the agent's inbox and honors `SoftGuard` / `HardLock`.

### Core Rust Schema & Command Bus (Pseudo-Code)

```rust
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisualProject {
    pub id: String,
    pub resolution: (u32, u32),          // e.g., (1920, 1080) or (3840, 2160)
    pub target_fps: u32,                 // 60 or 120
    pub seed: u64,                       // Guarantees bit-deterministic offline clip renders
    pub safety: PhotosensitivityPolicy,  // Hard WCAG / ITU-R BT.1702 flash & strobe limiter
    pub layers: Vec<VisualLayer>,
    pub bindings: Vec<SignalBinding>,    // Maps Audio Forge telemetry/probes -> GPU uniforms/textures
    pub dmx_fixtures: Vec<DmxFixture>,
    pub locked_paths: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LayerSource {
    /// Live agent-authored WGSL fragment or compute+render shader (validated by naga)
    LiveWgsl {
        code: String,
        entry_point: String,
        feedback_taps: u8, // 0 = stateless, 1..2 = ping-pong persistence buffers
        uniforms: BTreeMap<String, VisualValue>,
    },
    /// Pro VJ ISF v2.0 shader (GLSL -> naga -> WGSL with auto-extracted INPUTS)
    IsfShader {
        isf_path: String,
        inputs: BTreeMap<String, VisualValue>,
    },
    /// Post-Human GPU modes wired directly to Audio Forge synth physics
    SynthAnatomy {
        mode: AnatomyVisualMode, // EigenHeightfield, PartialFlock3D, AirwaySculpture, HyperMatrixNet
        source_track: String,
        palette: [String; 4],
        camera: CameraRig,
    },
    /// GPU 2D Vector / Oscilloscope / Kinetic Typography via Vello
    VectorOverlay {
        elements: Vec<VectorNode>,
    },
    /// Video clip, AI-generated plate, or live OMT/Syphon/Spout texture input
    MediaFeed {
        source_uri: String, // "asset://...", "omt://...", "syphon://...", "spout://..."
        time_stretch_to_bpm: bool,
    },
}

/// Maps any Audio Forge telemetry value or retrocausal LookaheadCue onto a GPU uniform
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignalBinding {
    pub id: String,
    pub source_signal: String, // e.g. "audio.band.sub", "audio.probe.airway.f1_hz", "lookahead.beats_to_drop"
    pub target_path: String,   // e.g. "scene.layer.bg.uniform.warp_amt"
    pub curve: MappingCurve,   // Linear, Exp, Smoothstep, AttackRelease { attack_ms, release_ms }
    pub range: (f32, f32),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum VisualCommand {
    CreateCheckpoint { label: String },
    RollbackCheckpoint { checkpoint_id: String },

    UpsertLayer { layer: VisualLayer },
    RemoveLayer { layer_id: String },
    SetLayerBlend { layer_id: String, opacity: f32, blend_mode: BlendMode },
    SetParam { path: String, value: VisualValue },

    /// Compiles WGSL via naga; returns structured line/col compiler errors on failure,
    /// or atomically hot-swaps pipeline on next vsync on success!
    EvalWgslShader { layer_id: String, code: String, feedback_taps: u8 },
    LoadIsfShader { layer_id: String, isf_path: String },

    UpsertBinding { binding: SignalBinding },
    SetCamera { layer_id: String, camera: CameraRig },
    TriggerMacroCue { cue_name: String, transition_beats: f32 }, // Smooth crossfade scenes on beat!
    SetDmxFixture { fixture_id: String, channels: Vec<u8> },
    ToggleLock { path: String, mode: LockMode },
}

```

---

## 5. Live WGSL / ISF Shader Engine & Self-Healing Compiler Loop

To let both Gemini and text-only models invent live visuals safely without ever crashing the render thread or black-screening your TV:

1. **Standard Uniform Header Injection:** Every agent-authored WGSL shader automatically receives a standard `@group(0) @binding(0)` uniform block (`time_sec`, `beat_pos`, `bpm`, `resolution`, `bands_7[7]`, `lookahead_drop_urgency`, `prev_frame_tex`, plus any custom `@param(name, min, max, default)` comments parsed into live knobs!).
2. **Off-Thread `naga` Validation & Compilation:** `visual_eval_wgsl` parses and validates the WGSL on a worker thread.
* **If invalid:** The current running frame stays untouched at 60/120 fps, and the MCP tool immediately returns `{ "compiled": false, "diagnostics": [{ "line": 42, "col": 14, "message": "type mismatch: expected vec3<f32>, found f32" }] }` so the agent fixes and retries in less than 1 second.
* **If valid:** `wgpu` compiles the new `RenderPipeline` / `ComputePipeline` and crossfades cleanly on the next vsync (with an optional 1-beat smooth dissolve so live shows never jump-cut harshly).


3. **GPU Budget & Watchdog:** Shaders are wrapped with static loop-bound checks (`naga` validation) and frame-time telemetry (`gpu_frame_ms`). If a raymarcher pushes frame time above `14 ms` (at 60 fps), Visual Forge emits a `DuplexEvent::EngineDiagnostic` advising the agent to reduce march steps or render resolution scale.

---

## 6. Post-Human VJ Capabilities (Impossible Without an AI Audio OS)

### 1. Sub-Audio Anatomy Binding (Zero-Latency Physics-to-GPU)

Instead of reacting only to sluggish master FFT bars, Visual Forge binds GPU compute buffers directly to the internal state of your Audio Forge synths via `LiveTelemetryFrame.synth_probes`:

* **`EigenHeightfield` (`Eigen-Mesh`):** Streams the live `32 × 32` FDTD wave-equation grid into a `R32Float` `wgpu` texture—raymarched or displaced as liquid chrome, glowing topographical waves, or refracting glass that physically ripples from every virtual strike.
* **`PartialFlock3D` (`Partial-Flock`):** Uploads all `256` live harmonic boids `(log_freq, amp, stereo_pan, velocity)` into a GPU storage buffer driving instanced 3D ribbons and light trails—each overtone you hear is a visible creature swarming in 3D space.
* **`AirwaySculpture` (`Airway-Vox`):** Maps vocal-tract tongue `(X, Y)`, lip aperture, and formants `(F1, F2, F3)` directly into a signed-distance-field (SDF) organic resonator that physically shapes every vowel and alien syrinx sweep.
* **`HyperMatrixNet` (`Hyper-Matrix`):** Visualizes the live `16 × 16` audio-rate feedback weights and node energy as a glowing 3D neural circuit whose filaments ignite with bloom as the synth approaches edge-of-chaos saturation.

### 2. Retrocausal Visual Choreography (`Chrono-Visuals`)

Because Audio Forge knows the full arrangement ahead of time, `LookaheadCue` tells Visual Forge *what is about to happen* 1–4 bars in advance:

* **Anticipation Pull:** Camera FOV tightens, particle swarms contract inward, color saturation drains toward monochrome, and room WLED/DMX lights dim slowly over the 4 beats *leading into* a drop—detonating into full kinetic motion on the exact millisecond of beat 1.
* **Zero-Lag Transient Pre-Glow:** Upcoming snare/kick onsets (`upcoming_onsets_ms`) trigger subtle 40 ms pre-flash ripples that culminate right on impact, eliminating the "slightly late audio-reactive" look of traditional VJ apps.

### 3. Closed-Loop Vision Critic & Mandatory Photosensitivity Governor

* **Vision Telemetry (`visual_analyze_frame`):** For text-only models (and as quantitative backup for Gemini), headless GPU readback computes compact JSON frame analytics: luminance histogram, dominant 5-color hex palette + contrast ratio, edge/clutter density, optical-flow motion energy, and GPU frame time. Omni-modal Gemini also inspects the rendered PNG/MP4 directly.
* **Hard Safety Limiter (`PhotosensitivityPolicy`):** Enforced automatically at the final compositor pass (cannot be bypassed by wild agent mutations!). Tracks rolling 1-second frame luminance deltas and red-saturation flashes against **ITU-R BT.1702 / WCAG 2.3.1** thresholds (strictly less than 3 general/red flashes per second above luminance threshold) and smoothly clamps exposure slew if an autonomous shader tries to strobe unsafely.

### 4. Dual-Mode Output: Living-Room TV Stage + AI Video FX-Clip Forge

* **Personal TV / Live Stage:** Open `http://<imaginarium-host>/vj/stage` fullscreen on a nearby TV (zero external dependencies, pure local WASM WebGPU) or launch a native `wgpu` borderless window on Display 2. Pair with Art-Net/sACN to bathe your room's WLED strips in the exact edge colors of the live shader.
* **Multi-Pass AI Video Effect-Clip Export (`visual_render_clip`):** Renders deterministic bar-synced clips (e.g., bars 17–24 at 60 fps) exporting:
* `beauty.mp4` / `beauty_alpha.mov` (transparent overlay for video compositing)
* `depth.mp4` (normalized Z-depth map for AI video Depth-ControlNet conditioning!)
* `edges.mp4` / `flow.mp4` (structural motion guides so Imaginarium's closed/open AI video generators can paint photorealistic or stylized worlds moving in *sample-accurate lockstep* with your Audio Forge music!)



---

## 7. MCP Tool Surface (`crates/visual-bridge`)

* **Scene & Checkpoints:** `visual_project_get_state`, `visual_checkpoint_create`, `visual_checkpoint_rollback`.
* **Live Shaders & Layers:** `visual_layer_upsert`, `visual_eval_wgsl` (with self-healing `naga` diagnostics), `visual_load_isf`, `visual_param_set`, `visual_macro_cue`.
* **Audio-Visual Bindings:** `visual_bind_signal` (connect any `LiveTelemetryFrame` band, synth probe, or `LookaheadCue` to any GPU uniform/texture), `visual_list_available_signals`.
* **Post-Human & Vision Loop:** `visual_capture_frame` (returns PNG + telemetry JSON), `visual_evolve_look` (mutates shader uniforms/palettes against visual contrast/motion targets), `visual_poll_duplex_events`.
* **Pro Protocols & AI Video Bridge:** `visual_io_toggle_output` (Syphon / Spout2 / OMT / Native TV Window), `visual_osc_send`, `visual_dmx_configure`, `visual_render_clip` (exports beauty/alpha/depth/edge clips straight into Imaginarium's video pipeline).

---

## 8. Phased Mk2 Roadmap (Trailing Plan)

Execute after Audio Forge Mk1 is running (or begin Phase V0 once Mk1 Phase 6 is complete):

| Phase | Focus & Crates | Core Deliverables | Exit Gate (Definition of Done) |
| --- | --- | --- | --- |
| **Phase V0** | **Mk1 Reconciliation Audit** | Audit live `Imaginarium-RS` Mk1 codebase: verify `LiveTelemetryFrame` / `LookaheadCue` stream, existing WebSocket hub, `rmcp` tool registration, Vue router/store, and AI video generator input formats. Write `docs/VISUAL_FORGE_WIRING_PLAN.md`. | Wiring plan reconciles all crate paths and verifies `cargo deny` includes the Visual License Firewall. |
| **Phase V1** | **Headless `wgpu` Core, Command Bus & `naga` Live Shaders** (`visual-core`, `visual-engine`, `visual-bridge`) | `VisualProject`, `VisualCommand`, checkpoints, `LockMode`, `naga`-validated `visual_eval_wgsl` with ping-pong feedback buffers, `PhotosensitivityPolicy` safety pass, headless PNG/clip capture + `visual_analyze_frame` telemetry, MCP + CLI parity. | Agent writes a reactive WGSL shader via MCP, intentionally introduces a syntax error, self-heals from the `naga` diagnostic, renders a 4-bar 60 fps clip synced to an Audio Forge track, and passes strobe safety checks. |
| **Phase V2** | **Embedded WASM WebGPU Stage & Vue VJ Deck** (`visual-wasm`, `frontend/`) | Compile `visual-engine` to `wasm32` (WebGPU + WebGL2 fallback) bundled locally in Vue with zero external CDN deps; build `/vj/stage` fullscreen TV view + Vue VJ control deck (auto-generated shader knobs, crossfader, binding patcher, `LockMode` pins). | Nearby browser/TV opens `/vj/stage` over LAN and renders live 60 fps WebGPU visuals synchronized to Audio Forge playback; human drags a knob in Vue and agent receives `DuplexEvent`. |
| **Phase V3** | **ISF Pro Shaders, Vello 2D & Post-Human Synth Anatomy** (`visual-engine`, `visual-core`) | `nannou-org/isf` GLSL→WGSL pipeline, `vello` GPU vector/oscilloscope/kinetic-text layer, `Chrono-Visuals` lookahead bindings, and all 4 `SynthAnatomy` modes (`EigenHeightfield`, `PartialFlock3D`, `AirwaySculpture`, `HyperMatrixNet`). | Live `Eigen-Mesh` + `Partial-Flock` jam drives real-time 3D wave displacement and 256-boid trails with retrocausal pre-drop convergence 2 bars before the drop. |
| **Phase V4** | **Effect-Clip Forge & AI Video Pipeline Bridge** (`visual-engine`, `visual-bridge`) | Deterministic multi-pass `visual_render_clip` outputting Beauty RGBA, Alpha, Z-Depth, and Edge/Flow passes directly into Imaginarium's AI video generation nodes + `visual_evolve_look` palette/uniform explorer. | Agent renders a 4-bar Depth + Beauty clip from an Audio Forge track and feeds it directly into Imaginarium's AI video generator to produce a beat-locked music video segment. |
| **Phase V5** | **Native Pro VJ Protocols & Room Lighting** (`visual-io`) | Native borderless `wgpu` Display-2 stage; zero-copy **Syphon** (macOS) / **Spout2** (Windows) / **OMT** (`openmediatransport` + `vmx-rs`) texture sharing; bidirectional **OSC** (`rosc`), **MIDI** (`midir`), and **DMX512** (`sacn` / `artnet_protocol` for stage fixtures & WLED strips). | Live `wgpu` output streams cleanly into OBS/Resolume via Syphon/Spout/OMT while syncing living-room WLED LED strips over Art-Net/sACN in real time. |

---

## 9. Mk2 AGY Handoff Prompt (Run After Mk1 Ships)

```text
Audio Forge Mk1 is now live in `Imaginarium-RS`. We are initiating the Mk2 Trailing Plan: **Imaginarium Visual Forge**.

Read `docs/AUDIO_FORGE_MASTER_INDEX.md` and `docs/VISUAL_FORGE_TRAILING_PLAN.md` completely.

### Step 1 — Execute Phase V0 (Mk1 Reconciliation & Wiring Plan)
Do NOT write GPU code yet. Inspect the actual shipped Mk1 implementation in `Imaginarium-RS` and write `docs/VISUAL_FORGE_WIRING_PLAN.md` covering:
1. **Audio Telemetry Seam:** Inspect how `LiveTelemetryFrame` and `LookaheadCue` are currently produced and broadcast in `crates/audio-core` and `crates/audio-bridge`—note any adjustments needed to stream `synth_probes` (Eigen-Mesh grid, Partial-Flock boids, Airway formants, Hyper-Matrix weights) at 60–120 Hz without blocking audio rendering.
2. **WASM & Vue Build Pipeline:** Inspect how the embedded Vue frontend is built and served by the Rust binary, and specify the exact `wasm-pack` / `trunk` / Vite build integration so `crates/visual-wasm` compiles cleanly with zero runtime internet dependencies.
3. **Video Pipeline Integration:** Inspect Imaginarium's existing video encoding and AI video-gen nodes to wire `visual_render_clip` (Beauty/Alpha/Depth/Edge passes) cleanly without duplicating encoders.
4. **License Firewall Update:** Update `deny.toml` to enforce all Visual License Firewall rules (explicitly blocking `hydra-synth`, `ghost-arcade`, Ableton Link, proprietary NDI, and any GPL/AGPL/LGPL crates).
5. **Phase V1 Concrete Implementation Plan:** Break Phase V1 (`visual-core` + `visual-engine` headless `wgpu`/`naga` + `PhotosensitivityPolicy` + MCP `visual_eval_wgsl` self-healing loop) into atomic, testable PR-sized steps.

```
