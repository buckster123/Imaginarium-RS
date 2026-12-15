# Imaginarium Visual Forge (Mk2) — Phase V0 Reconciliation & Implementation Plan

> **Status:** **SHIPPED END-TO-END (Phases V0–V5 · PRs #67–#73 · `master @ 7155528`)!** See the live operator handbook in [`docs/VISUAL_FORGE.md`](VISUAL_FORGE.md).
> **Origin:** Phase V0 Reconciliation audited against `Imaginarium-RS` `master @ 831e17c`, Audio Forge Mk1.2, and live `crates.io` / Vulkan 1.4.341 on `2026-12-15` (superseding draft crate assumptions in [`docs/audio-forge/VISUAL_FORGE_TRAILING_PLAN.md`](audio-forge/VISUAL_FORGE_TRAILING_PLAN.md)). Note: Phase V2 delivered a zero-WASM dual-backend `naga 30` browser shader bundler (raw WGSL + WebGL2 GLSL ES 3.00) directly inside `visual-engine`, avoiding a separate `visual-wasm` build artifact while achieving smooth 60 fps even on Raspberry Pi 5 over plain HTTP LAN.

---

## 1. Executive Reality Check (Draft vs. Shipped `Imaginarium-RS` Mk1.2)

Every single assumption from `VISUAL_FORGE_TRAILING_PLAN.md` was audited directly against `master @ 831e17c`, `crates.io`, and local laptop hardware:

| Draft Assumption | Shipped Repo / Crates.io Truth | Locked Mk2 Decision |
|---|---|---|
| `crates/visual-bridge` using `rmcp` | `Imaginarium-RS` uses handrolled JSON-RPC stdio in `crates/imaginarium-mcp`, Axum in `crates/imaginarium-server`, CLI in `crates/imaginarium-cli`, and orchestration in `crates/imaginarium-core`. No `audio-bridge` or `rmcp` exists. | **Drop `visual-bridge`.** Wire Visual Forge directly into existing `imaginarium-core`, `imaginarium-mcp`, `imaginarium-server`, and `imaginarium-cli` (exact Audio Forge Mk1 pattern). |
| `frontend/public/wasm/` | Embedded Vue 3.5 + Vite 6.0 app lives at `ui-web/` (`crates/imaginarium-server/src/static_files.rs` embeds `../../ui-web/dist` via `rust-embed`). | Compile `crates/visual-wasm` into `ui-web/public/wasm/` so Vite copies it cleanly into `ui-web/dist/wasm/` with zero external CDN dependencies. |
| `wgpu` + `naga` + `vello` (unversioned) | Live `crates.io` (`2026-12-15`): `wgpu 31.0.1` is newest, **but `vello 0.12.1` (`2026-12-07`) depends on `wgpu ^30.0.0`!** Mixing `wgpu 31` + `vello 0.12` would duplicate the entire GPU stack and break texture sharing. | **Pin `wgpu = "30"`, `naga = "30"`, `vello = "0.12"`, `bytemuck = "1.25"`, `glam = "0.34"`, `pollster = "1.0"`.** Single unified `wgpu 30` graph across native + WASM + Vello! |
| `nannou-org/isf` crate | `isf 0.1.0` on `crates.io` was last updated **`2020-03-22`** (6.5 years unmaintained). | **Do NOT depend on `isf 0.1.0`.** Write a clean ~180-line zero-dep pure-Rust ISF v2.0 JSON header + GLSL→`naga` (`glsl-in` + `wgsl-out`) transpiler inside `visual-engine`. |
| `tpt-av-control` crate | **HTTP 404 — does not exist on `crates.io`.** | **Drop `tpt-av-control`.** Use verified live permissive crates directly: `rosc 0.11.4`, `sacn 0.12.0`, `artnet_protocol 0.4.4`, `midir 0.11.2`. |
| `openmediatransport` + `vmx-rs` + `syphon-wgpu` + `spout` | **All REAL & actively maintained (late 2026)!** `openmediatransport 0.4.0` (`MIT`), `vmx 0.3.1` (`MIT`), `syphon-wgpu 0.4.3` (`MIT`), `spout 0.2.1` (`MIT/Apache-2.0`) / `spout-rs 0.2.0` (`BSD-2-Clause`). | Feature-gate behind optional `crates/visual-io` (`#[cfg(target_os = ...)]`) in **Phase V5** so headless Linux & WASM builds stay fast and clean. |
| Local GPU & WASM readiness | **Verified live:** Vulkan `1.4.341` on **AMD Radeon 840M (`RADV KRACKAN1`, Mesa 26.2.4)** + **`llvmpipe`** CPU Vulkan fallback + `wasm32-unknown-unknown` already installed in `rustup` + `node`/`npm` available. | Hardware Vulkan headless rendering works out of the box on laptop AND automatically falls back to `llvmpipe` on headless CI/servers! |

---

## 2. Target Workspace Layout (Layered Cleanly Onto 10 Existing Crates)

Only **3 new default-member crates** (+ 1 optional native-I/O crate in Phase V5), keeping compile times snappy and all headless crates 100% MIT/Apache-2.0:

```text
crates/
├── visual-core/      # Phase V1: VisualProject, VisualCommand bus, Checkpoints, LockMode,
│                     # VisualManifest, SignalBinding (Audio Telemetry -> Uniforms),
│                     # PhotosensitivityPolicy (ITU-R BT.1702 / WCAG 2.3.1), DuplexEvents
├── visual-engine/    # Phase V1/V3/V4: wgpu 30 render graph (native + wasm32!), ping-pong
│                     # feedback buffers, naga 30 WGSL self-healing validator + ISF v2.0
│                     # transpiler, Vello 0.12 2D vector/scope layer, 4 SynthAnatomy GPU
│                     # modes, multi-pass Beauty/Alpha/Depth/Edge/Flow renderer
├── visual-wasm/      # Phase V2 (not in default-members; built for wasm32-unknown-unknown):
│                     # thin wasm-bindgen entrypoint -> ui-web/public/wasm/
├── visual-io/        # Phase V5 (optional feature-gated native protocols):
│                     # borderless wgpu TV window, OMT (openmediatransport+vmx),
│                     # Syphon (macOS), Spout2 (Windows), OSC (rosc), DMX (sacn+artnet), MIDI
├── imaginarium-core/ # Wires VisualForgeStore, visual_render_clip -> ffmpeg stdin -> library:{job_id}
├── imaginarium-mcp/  # Registers imaginarium_visual_* MCP tools (parallel to imaginarium_forge_*)
├── imaginarium-server/# Adds /v1/visual-forge/* HTTP routes + /ws/visual/{id} WebSocket hub
└── imaginarium-cli/  # Adds `imaginarium visual ...` subcommands
```

---

## 3. Seam Reconciliation

### 3.1 Audio Telemetry Seam (`crates/audio-core` + `crates/audio-analyze`)
`crates/audio-core/src/telemetry.rs` **already defines** `LiveTelemetryFrame` (`project_id`, `beat_pos`, `bpm`, `master_peak_db`, `master_bands_7`, `track_envelopes`, `synth_probes`, `lookahead: Option<LookaheadCue>`) and `crates/audio-core/src/engine.rs` already reads every synth's `read_probe(&probe.id)` into `synth_probes`!

**Two small, zero-breaking Mk2 seam additions (in Phase V1):**
1. **`audio_core::render_telemetry_track(project, start_beat, end_beat, fps) -> Vec<LiveTelemetryFrame>`:**
   - Emits one `LiveTelemetryFrame` per video frame (`24`/`30`/`60` fps) during offline rendering, including live per-frame `track_envelopes`, `master_bands_7`, `synth_probes` (`eigen_mesh.mesh_grid_8x8`, `partial_flock.*`, `airway_vox.*`, `hyper_matrix.*`), and deterministic `LookaheadCue` (`beats_to_next_section`, `next_section_energy_delta`, `upcoming_onsets_ms`) computed non-causally from the full arrangement!
2. **`audio_analyze::extract_telemetry_from_audio(wav_path, fps, bpm_hint) -> Vec<LiveTelemetryFrame>`:**
   - Generates the **exact same `Vec<LiveTelemetryFrame>`** from ANY standalone `library:{job_id}` WAV/MP3 (Suno, MiniMax-Music3, ACE Music v1 Flash, ACE-Step, or user audio!) using `realfft` 7-band energy + onset detection + lookahead energy-delta pre-pass!
   - **Result:** Visual Forge can render 60 fps Vulkan music videos and drive live TV stages for **BOTH** pure-Rust Audio Forge projects AND any Suno/Music3/ACE-Music track in the library!

### 3.2 Embedded WASM + Vue Build Seam (`ui-web/` & `imaginarium-server`)
- `crates/imaginarium-server/src/static_files.rs` embeds `../../ui-web/dist` via `rust-embed`.
- Build pipeline for Phase V2:
  ```bash
  wasm-pack build crates/visual-wasm --target web --release --out-dir ../../ui-web/public/wasm
  cd ui-web && npm run build
  ```
- Vue routes added inside `ui-web/src/`:
  - **`/#/vj/stage/:id`** — zero-chrome fullscreen WebGPU/WebGL2 TV/projector stage consuming `/ws/visual/{id}` (and optional `/ws/audio/{audio_id}` telemetry) with zero external network calls.
  - **`/#/vj/:id`** — full-duplex VJ Control Deck (live preview canvas, auto-generated `@param` uniform sliders from `VisualManifest`, layer stack + blend modes, crossfader, binding patcher, `LockMode` pins, WGSL shader editor with live `naga` diagnostics).
- LAN TV ergonomics: `--allow-lan-review-no-auth` (or dedicated `--allow-lan-stage-no-auth`) allows read-only `/#/vj/stage/:id` viewing on living-room TVs without typing a 48-char bearer token on a TV remote, while keeping mutation routes token-protected.

### 3.3 Deterministic Multi-Pass Video Export Seam (`imaginarium-core`)
- **Never dump 8,000 PNGs to `/tmp`!** `visual_render_clip` reads back `wgpu` staging buffers frame-by-frame and streams raw `rgba` / `rgb24` bytes directly into `ffmpeg` stdin:
  - **`beauty` pass:** H.264 `High` `yuv420p` (`-crf 16`) MP4 → imported into `library:{job_id}` (chains directly into `imaginarium_craft_video` and `imaginarium_review_create`).
  - **`beauty_alpha` pass:** VP9 `yuva420p` transparent `.webm` (exact same format as `imaginarium_craft_svg`!) → chains directly into `craft_video` `image_overlays`.
  - **`depth` / `edges` / `flow` passes:** H.264 `High` MP4 → chains directly into MiniMax H3 `Ref2VA` (`<Video 1>: attribute_transfer`), `imaginarium_video_edit` V2V, and `imaginarium_video_qa` reference motion matching!
- **Optional Audio Mux:** If `audio_source` (`library:{job_id}` or `audio_project_id`) is supplied, `visual_render_clip` muxes the audio slice cleanly (EBU R128 optional) in one pass so a single MCP call outputs a ready-to-post 60 fps audio-visual clip!

### 3.4 Mandatory Photosensitivity Governor (`PhotosensitivityPolicy`)
Enforced inside `visual-engine`'s final compositor pass (cannot be disabled by agent shader mutations; configurable only within safe ITU-R BT.1702 / WCAG 2.3.1 ceilings):
- Tracks rolling 1-second relative-luminance transitions (`|ΔY| >= 0.10` with darker frame `< 0.80`) and saturated-red transitions across a lightweight downsampled luminance reduction pass.
- Caps general flashes and red flashes strictly at **`< 3 flashes/sec`** by smoothly slewing compositor exposure gain (`safety_attenuation`) whenever an autonomous shader attempts rapid strobing, and reports `safety_clamps_triggered` in frame/render diagnostics.

---

## 4. Visual License Firewall (`deny.toml`)

Verified permissive crates only (`MIT`, `Apache-2.0`, `BSD-2-Clause`, `BSD-3-Clause`, `ISC`, `Zlib`, `CC0-1.0`):

- **Allowed Core Stack:** `wgpu 30` (`MIT OR Apache-2.0`), `naga 30` (`MIT OR Apache-2.0`), `vello 0.12` (`Apache-2.0 OR MIT`), `bytemuck 1.25` (`Zlib/Apache-2.0/MIT`), `glam 0.34` (`MIT/Apache-2.0`), `pollster 1.0` (`MIT/Apache-2.0`), `wasm-bindgen 0.2` (`MIT/Apache-2.0`).
- **Allowed Phase V5 I/O Stack:** `openmediatransport 0.4` (`MIT`), `vmx 0.3` (`MIT`), `syphon-wgpu 0.4` (`MIT`), `spout 0.2` (`MIT/Apache-2.0`), `rosc 0.11` (`MIT/Apache-2.0`), `sacn 0.12` (`MIT/Apache-2.0`), `artnet_protocol 0.4` (`MIT`), `midir 0.11` (`MIT`).
- **Explicitly Banned in `deny.toml`:** `ableton-link`, `ableton-link-rs`, `rusty_link` (GPL), `ndi`, `grafton-ndi` (proprietary SDK), `hydra-synth` / `ghost-arcade` (AGPL-3.0), `isf` (stale 2020 unmaintained crate), plus **Shadertoy CC BY-NC-SA policy** (agents author original WGSL or import explicitly MIT/CC0 ISF shaders only).

---

## 5. MCP Tool Surface (Consistent `imaginarium_visual_*` Naming)

Matching our existing `imaginarium_forge_*` namespace cleanly (avoiding generic unprefixed tool names):

| MCP Tool | Phase | Purpose |
|---|---|---|
| `imaginarium_visual_project` | V1 | `create` / `get` / `list` Visual Forge projects (resolution, fps, seed, linked audio project/track) |
| `imaginarium_visual_command` | V1 | Dispatch ordered `VisualCommand` mutations (layers, blend modes, params, bindings, camera, macro cues, `LockMode`) |
| `imaginarium_visual_checkpoint` | V1 | Atomic `create` / `list` / `rollback` visual checkpoints |
| `imaginarium_visual_eval_wgsl` | V1 | Off-thread `naga 30` WGSL validation + `@param(...)` `VisualManifest` extraction + atomic pipeline hot-swap (returns structured `{ line, col, message }` on error!) |
| `imaginarium_visual_capture` | V1 | Headless 1-frame GPU render → PNG (`library:{job_id}`) + JSON Vision Telemetry (luminance histogram, 5-color hex palette, contrast, edge density, `gpu_frame_ms`, photosensitivity status) |
| `imaginarium_visual_render` | V1 / V4 | Deterministic offline GPU clip render (`beauty`, `beauty_alpha`, `depth`, `edges`, `flow`) synced to Audio Forge or any `library:{job_id}` audio track → `library:{job_id}` |
| `imaginarium_visual_events` | V1 / V2 | Read/drain full-duplex `DuplexEvents` (human Vue fader/knob gestures, lock rejections, GPU frame-time warnings) |
| `imaginarium_visual_isf` | V3 | Load & transpile MIT/CC0 ISF v2.0 shaders (GLSL → `naga` → WGSL) with auto-extracted `VisualManifest` knobs |
| `imaginarium_visual_evolve` | V4 | Parallel palette/uniform evolutionary look discovery against visual contrast, motion energy, and color-harmony targets |
| `imaginarium_visual_io` | V5 | Control native TV stage window, OMT/Syphon/Spout2 texture sharing, OSC send, and sACN/Art-Net DMX512 / WLED strips |

---

## 6. Atomic, PR-Sized Phased Implementation Roadmap

### Phase V1 — Headless `wgpu 30` Core, Self-Healing `naga` WGSL & Clip Forge *(Target: 2 clean PRs)*
- **PR V1a (`visual-core` + Audio Telemetry Track Seam):**
  - Scaffold `crates/visual-core` (`VisualProject`, `VisualCommand`, `VisualManifest`, `SignalBinding`, `PhotosensitivityPolicy`, checkpoints, `LockMode`, `DuplexEvent`, JSON project store under `~/.local/share/imaginarium/visual-forge/`).
  - Add `render_telemetry_track` (`audio-core`) + `extract_telemetry_from_audio` (`audio-analyze`) so BOTH Audio Forge projects and any `library:{job_id}` MP3/WAV emit frame-exact `Vec<LiveTelemetryFrame>` with `LookaheadCue`!
  - Unit tests for command bus, lock enforcement, signal-binding curves, and ITU-R BT.1702 strobe clamping.
- **PR V1b (`visual-engine` + Core/MCP/HTTP/CLI Wiring):**
  - Scaffold `crates/visual-engine` (`wgpu 30` headless Vulkan/llvmpipe device, standard `@group(0) @binding(0)` uniform block `time_sec`, `beat_pos`, `bpm`, `resolution`, `bands_7`, `lookahead_drop_urgency`, ping-pong `prev_frame_tex`, `naga 30` WGSL validator + `@param(...)` parser, compositor + `PhotosensitivityPolicy` governor, Vision Telemetry JSON analyzer, stdin-piped `ffmpeg` MP4 encoder).
  - Ship **4 built-in original MIT/Apache WGSL showcase presets** (`obsidian_meridian`, `liquid_chrome_wave`, `aurora_ribbon`, `cyber_sub_reactor`) so newcomers get instant jaw-dropping visuals in 1 command.
  - Wire `imaginarium_visual_{project,command,checkpoint,eval_wgsl,capture,render,events}` across `imaginarium-core`, `imaginarium-mcp`, `imaginarium-server`, and `imaginarium-cli`.
  - **Exit Gate:** Agent intentionally submits broken WGSL → self-heals from `naga` `{ line, col, message }` → renders a 60 fps audio-reactive clip of *Meridian Drift v3.2* or *Fjord Crusher A* on local Radeon 840M Vulkan in seconds → passes strobe safety & visual QC!

### Phase V2 — Embedded WASM WebGPU Stage & Vue 3 Full-Duplex VJ Deck *(1–2 PRs)*
- Add `crates/visual-wasm` (`wasm32-unknown-unknown`, WebGPU + WebGL2 fallback) compiling into `ui-web/public/wasm/`.
- Add `/ws/visual/{id}` WebSocket hub in `imaginarium-server` (mirroring `forge_ws.rs`).
- Build Vue 3 `/#/vj/stage/:id` (zero-chrome fullscreen LAN TV stage) + `/#/vj/:id` (multiplayer VJ control deck with auto-generated `@param` knobs, crossfader, binding patcher, `LockMode`, live WGSL editor).
- **Exit Gate:** Open `/#/vj/stage/<id>` on a second LAN device/TV rendering 60 fps WebGPU synced to audio playback; drag a knob in Vue and observe `DuplexEvent::HumanGesture` arrive in `imaginarium_visual_events`.

### Phase V3 — Pure-Rust ISF v2.0 Transpiler, `vello 0.12` Vector/Scopes & 4 Post-Human `SynthAnatomy` Modes *(1–2 PRs)*
- Pure-Rust ISF v2.0 parser (`INPUTS` / `PASSES` / `PERSISTENT`) + `naga` (`glsl-in` → `wgsl-out`) hot-loader.
- `vello 0.12` GPU 2D layer sharing `wgpu 30` device for crisp oscilloscopes, MIDI piano rolls, 5-limit lattices, and kinetic typography.
- All 4 **Sub-Audio Anatomy** GPU modes wired to `LiveTelemetryFrame.synth_probes`: `EigenHeightfield`, `PartialFlock3D`, `AirwaySculpture`, `HyperMatrixNet` + retrocausal `Chrono-Visuals` (`LookaheadCue`).

### Phase V4 — Multi-Pass AI Video Bridge & Evolutionary Look Discovery *(1 PR)*
- Extend `visual_render_clip` with `beauty_alpha` (VP9 `.webm`), `depth`, `edges`, and `flow` passes straight into `library:{job_id}` for MiniMax H3 `Ref2VA` (`<Video 1>: attribute_transfer`), `video_edit` V2V, and `craft_video`.
- Add `imaginarium_visual_evolve` (`rayon`/headless GPU uniform & palette evolution against contrast, motion, and palette-harmony objectives).

### Phase V5 — Native Pro VJ Protocols & Room Lighting (`crates/visual-io`) *(1 PR)*
- Native borderless `wgpu` Display-2 fullscreen stage; feature-gated **OMT** (`openmediatransport 0.4` + `vmx 0.3`), **Syphon** (`syphon-wgpu 0.4`, macOS), **Spout2** (`spout 0.2`, Windows); bidirectional **OSC** (`rosc 0.11`), **MIDI** (`midir 0.11`), and **DMX512 / WLED** (`sacn 0.12` + `artnet_protocol 0.4`).

---

## 7. Verification Gate (Every Phase V1–V5 PR)

```bash
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
# Plus whenever dependencies change:
# cargo deny check --exclude imaginarium-slint
```
