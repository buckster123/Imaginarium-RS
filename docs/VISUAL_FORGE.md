# Visual Forge Mk2 — Pure-Rust GPU VJ, Generative Visualizer & AI Video Bridge

> **`wgpu 30` + `naga 30` + `vello 0.12` · Dual-Backend WebGPU/WebGL2 Browser Stage · Pure-Rust ISF v2.0 Transpiler · 4 Post-Human `SynthAnatomy` Modes · 5-Pass AI Video Bridge · GPU Evolutionary Look Discovery · OSC / Art-Net 4 / sACN / WLED DDP / MIDI**

**Visual Forge Mk2** is Imaginarium-RS's built-in, zero-copyleft, 100% pure-Rust real-time GPU synthesizer, multiplayer browser VJ deck, faster-than-realtime 1080p60 visualizer renderer, and multi-pass AI video control bridge — built to pair directly with **Audio Forge Mk2** or **any standalone audio track** (Lyria 4, Suno, MiniMax-Music3, ACE Music v1 Flash, ACE-Step, or local WAV/MP3).

Like Audio Forge, every primitive — shader layers, audio-reactive signal bindings, custom WGSL & ISF v2.0 code, GPU vector overlays, ITU-R BT.1702 photosensitivity governance, evolutionary look discovery, multi-pass rendering, and room-lighting I/O — flows through one **full-duplex command bus** shared by both the live browser VJ Deck (`/ws/visual/{id}`) and **10 native MCP tools** (`imaginarium_visual_*`).

---

## 1. Architecture & Commercial License Firewall

All three Visual Forge crates (`visual-core`, `visual-engine`, `visual-io`) plus the 5 `audio-*` crates and 4 headless `imaginarium-*` crates are strictly **MIT OR Apache-2.0** and audited via [`deny.toml`](../deny.toml) (blocking GPL/AGPL/LGPL, `ableton-link`, `ndi`, `hydra-synth`, `ghost-arcade`, and unmaintained `isf`):

```text
crates/
├── visual-core/     # VisualProject DAG, SignalBinding, PhotosensitivityGovernor (ITU-R BT.1702),
│                    # DuplexCommandBus (HardLock / SoftGuard), WGSL @param parser, checkpoints
├── visual-engine/   # Shared wgpu 30 headless GPU renderer, naga 30 WGSL self-healing validator +
│                    # browser WGSL/WebGL2 GLSL ES 3.00 transpiler, pure-Rust ISF v2.0 transpiler,
│                    # 4 MIT WGSL presets, 4 Post-Human SynthAnatomy modes, vello 0.12 2D vector
│                    # overlays, 5-pass AI Video Bridge, GPU Evolutionary Look Discovery
└── visual-io/       # Native Pro VJ & Room Lighting I/O: bidirectional OSC (rosc), Art-Net 4 DMX512,
                     # sACN E1.31, WLED DDP (pure Rust), CI-safe MIDI discovery (+ optional midir),
                     # stage sharing capability surface (LAN TV Stage + feature-gated OMT/Syphon/Spout2)
```

---

## 2. Quick Start (Browser VJ Deck, LAN TV Stage, CLI & MCP)

```bash
# 1. Start the LAN Studio (requiresIMAGINARIUM_TOKEN on non-loopback binds; --allow-lan-review-no-auth opens RFC1918 Screening Room)
export IMAGINARIUM_TOKEN=$(openssl rand -hex 32)
imaginarium serve --bind 0.0.0.0:8792 --allow-lan-review-no-auth

# 2. Create a Visual Forge project bound to any library audio track (or Audio Forge project!)
imaginarium visual new "Filth Meridian" --audio-source library:<audio_job_id> --fps 60 --preset obsidian_meridian

# 3. Open the live 60fps multiplayer VJ Deck or zero-chrome LAN TV Stage:
#    VJ Deck:      http://<host>:8792/#/vj/<project_id>
#    LAN TV Stage: http://<host>:8792/?token=$IMAGINARIUM_TOKEN#/vj/stage/<project_id>

# 4. Evolve 80 GPU visual looks in ~104 ms and auto-mount the #1 winner:
imaginarium visual evolve <project_id> --generations 8 --population 10

# 5. Render 1080p60 MP4 (or simultaneous 5-pass AI Video Bridge!) straight into library:{job_id}:
imaginarium visual render <project_id> --start-s 0 --dur-s 15 --width 1920 --height 1080 --fps 60
imaginarium visual render <project_id> --start-s 0 --dur-s 8 --width 1280 --height 720 --fps 24 \
  --extra-pass beauty_alpha --extra-pass edges --extra-pass depth --extra-pass flow
```

---

## 3. Built-In Shaders, ISF v2.0 Transpiler, SynthAnatomy & Vello 2D

### 4 Original MIT WGSL Presets (`crates/visual-engine/src/presets.rs`)
- **`obsidian_meridian`** — Rotating obsidian, brushed-gold & cyan 5-limit harmonic rings orbiting a crystalline SDF core with retrocausal drop FOV pull.
- **`liquid_chrome_wave`** — 3D raymarched liquid-obsidian & molten-copper wave horizon displaced by live sub/bass/mid harmonic interference.
- **`aurora_ribbon`** — Luminous Nordic aurora silk curtains flowing with mid/presence/air bands and silky ping-pong persistence trails.
- **`cyber_sub_reactor`** — High-voltage industrial hexagonal tunnel & seismic sub-bass shockwave core pulsing molten copper & electric cyan.

### Pure-Rust ISF v2.0 Shader Transpiler (`imaginarium_visual_isf`)
Import any standard Interactive Shader Format (`.fs`) shader with a `/*{ ... }*/` JSON metadata block — Visual Forge parses `INPUTS`, injects compatibility uniforms (`AUDIO_SUB`, `AUDIO_BASS`, `AUDIO_MID`, `AUDIO_PRESENCE`, `AUDIO_AIR`, `DROP_URGENCY`, `EXPOSURE_GAIN`), and transpiles GLSL → validated WGSL via `naga 30` (`glsl-in` → `wgsl-out`) in pure Rust with zero Python or C++ dependencies. Ships 2 built-in MIT ISF presets (`isf_chromatic_vortex`, `isf_plasma_lattice`).

### 4 Post-Human `SynthAnatomy` GPU Modes + 8 Telemetry Probes
Directly visualizes Audio Forge's Post-Human synths (or any standalone audio track's spectral/probe envelope via `u_probe(0..7)`):
- **`EigenHeightfield`** — 3D displaced acoustic wave-equation topography driven by `eigen_mesh` ripple grids & bass energy.
- **`PartialFlock3d`** — Living 256-particle harmonic Boids swarm pulsing with spectral centroids & transient hits.
- **`AirwaySculpture`** — Sculpted vocal-tract formant rings reacting to `airway_vox` vowel envelopes & midrange vocals.
- **`HyperMatrixNet`** — Glowing 128-parameter evolutionary matrix lattice driven by `hyper_matrix` probes.

### `vello 0.12` GPU 2D Vector Overlays
Hardware-accelerated 2D vector layers composited directly over any 3D/WGSL shader pass:
- **`Oscilloscope`** · **`SpectrumBars`** · **`RingPulse`** · **`TextBanner`** (zero-font geometric vector typography for instant artist/track cards).

---

## 4. Dual-Backend Browser Stage & Universal Audio Reactivity

- **Dual-Backend `naga 30` Browser Shader Bundler:** Every project compiles its active shader layer into **both** raw WGSL (WebGPU) and `#version 300 es` WebGL2 GLSL ES 3.00 (with vertically aligned ping-pong FBO UVs) — delivering smooth 60 fps live playback over plain-HTTP LAN even on a **Raspberry Pi 5** or smart TV browser.
- **Per-Band Adaptive Dynamic Contrast (`crates/audio-analyze/src/telemetry_track.rs`):** Brick-walled mastered tracks (`-5 LUFS` Suno / dubstep / EDM) normally saturate raw FFT meters. Visual Forge normalizes every frequency band across a sliding `p15..p98` percentile window plus transient onset punch so drops, hats, and wobbles visibly pump across `0.05..1.0`.
- **Post-Compositor ITU-R BT.1702 / WCAG 2.3.1 Photosensitivity Governor:** Monitors frame-to-frame luminance delta and `4×4` spatial-tile turning points (`< 3 flashes/s`) and enforces `apply_post_compositor_gain_rgba` after final layer/Vello compositing so even custom shaders ignoring `u_gain()` cannot emit unsafe strobes.

---

## 5. Multi-Pass AI Video Bridge & GPU Evolutionary Look Discovery

### Simultaneous 5-Pass Render (`imaginarium_visual_render(..., extra_passes: [...])`)
In **one single GPU pass sweep** on the shared `wgpu 30` device (`HeadlessVisualRenderer::with_shared`), Visual Forge exports up to **5 synchronized library assets**:

| Pass | Format | Downstream Use |
|---|---|---|
| `beauty` | H.264 `yuv420p` MP4 | Direct release visualizer / B-roll segment |
| `beauty_alpha` | VP9 `yuva420p` (`alpha_mode=1`) WebM | Transparent reactive HUD/aura overlay inside `imaginarium_craft_video` `image_overlays` |
| `edges` | Sobel luminance edge map MP4 | Structure / line-art conditioning for V2V / ControlNet / `Ref2VA` |
| `depth` | Radial/luminance Z-depth map MP4 | Depth-guided AI video restyling & parallax compositing |
| `flow` | Lucas-Kanade HSV optical flow MP4 | Motion-vector transfer & camera/warp guidance |

### GPU Evolutionary Look Discovery (`imaginarium_visual_evolve`)
Evaluates **80+ shader/color/motion genomes in ~104 ms** on local Vulkan GPU (AMD Radeon 840M) against target aesthetic metrics (`luminance`, `saturation`, `contrast`, `edge_density`, `dominant_hue`, mood presets) — returning top ranked candidates with preview PNGs and one-click `--apply-best` mutation (works across all layer types, including `SynthAnatomy` via uniform overrides!).

---

## 6. Native Pro VJ Protocols & Room Lighting (`crates/visual-io`)

| Protocol | Transport / Crate | License | Usage |
|---|---|---|---|
| **OSC** | UDP (`rosc 0.11`) | MIT/Apache-2.0 | Bidirectional `/visual/param`, `/visual/cue` & custom outbound OSC messages |
| **Art-Net 4** | UDP:6454 (`artnet_protocol 0.4`) | MIT | 512-channel DMX512 universes (unicast & broadcast) |
| **sACN E1.31** | UDP:5568 (`sacn 0.12`) | MIT/Apache-2.0 | Multi-universe ANSI E1.31 stage lighting |
| **WLED DDP** | UDP:4048 (pure Rust) | MIT/Apache-2.0 | Zero-latency smart RGB LED strip sync (`0x41` DDP PUSH) |
| **MIDI** | Linux rawmidi default + `--features visual-io/midi` (`midir 0.11`) | MIT | Controller discovery & CC → `VisualCommand` parameter mapping |
| **Stage Sharing** | Live LAN TV Stage (`/#/vj/stage/:id`) + optional `OMT`, `Syphon` (macOS), `Spout2` (Windows) | MIT/Apache-2.0 | Broadcast 60 fps canvas to TVs, Pi-5s, Resolume, OBS, or TouchDesigner |

**GPU → Room Lights Sync (`imaginarium visual io sync-lights` / `POST /v1/visual-forge/projects/{id}/sync-lights`):** Renders a live frame at `time_sec`, extracts the frame's dominant RGB color via `VisionTelemetry`, and pushes synchronized lighting packets directly to your WLED strip, Art-Net 4 fixtures, or sACN rig.

---

## 7. All 10 Visual Forge MCP Tools (`imaginarium mcp`)

| Tool | Purpose |
|---|---|
| `imaginarium_visual_project` | Create, get, or list Visual Forge GPU projects (bind Audio Forge project or any `library:{job_id}` audio track) |
| `imaginarium_visual_command` | Dispatch ordered `VisualCommand` mutations (layers, presets, WGSL source, params, signal bindings, vector overlays, blend modes, lock modes) |
| `imaginarium_visual_checkpoint` | Create, list, or rollback atomic visual project checkpoints |
| `imaginarium_visual_eval_wgsl` | Compile & validate custom WGSL via `naga 30` with exact user line numbers for self-healing shader authoring |
| `imaginarium_visual_capture` | Render a single GPU frame PNG + `VisionTelemetry` (luminance, dominant RGB/hex, edge density, flash safety) |
| `imaginarium_visual_render` | Faster-than-realtime headless GPU MP4 render + optional simultaneous 5-pass AI Video Bridge (`beauty_alpha`, `edges`, `depth`, `flow`) → `library:{job_id}` |
| `imaginarium_visual_events` | Read/drain full-duplex `VisualDuplexEvent` stream (human VJ Deck slider/toggle gestures, lock changes, checkpoints) |
| `imaginarium_visual_isf` | List built-in MIT ISF presets (`list_builtin`), transpile ISF v2.0 `.fs` shaders to WGSL via `naga 30` (`transpile`), or hot-load onto a layer (`load`) |
| `imaginarium_visual_evolve` | GPU Evolutionary Look Discovery — evaluate 80+ visual genomes in ~104 ms, score with `VisionTelemetry`, optionally `mount_winner` |
| `imaginarium_visual_io` | Pro VJ & Room Lighting I/O: `status`, `midi_devices`, `osc_send`, `dmx_send` (`artnet`/`sacn`/`wled_ddp`), and `sync_lights` |

---

## 8. Field-Tested Production Playbook (Lessons from 7 Full-Length 60 fps Releases)

Verified across 40 bespoke 60 fps acts (`95,000+` local Radeon 840M GPU frames, `$0.00` API spend):

- **Split Full Songs Into 4 Downbeat-Locked Acts:** `visual_render_clip` caps single calls at `180s`, and switching visual architecture (custom WGSL → `SynthAnatomy` → ISF v2.0 → GPU-evolved finale) on DSP-detected downbeats near `25% / 50% / 75%` with `+1.0s` overlap and `0.85s` `xfade` transitions eliminates 4-minute visual fatigue while holding `±0.01s` audio sync.
- **Capture a 2-Second Contact Sheet First:** Previewing custom WGSL/ISF shaders before launching full renders instantly catches wgpu top-down `uv.y = 0` horizon inversions, overexposed centers (aim for `mean_relative_luminance ~ 0.20–0.34` with soft Reinhard tone-mapping), and tight camera framing.
- **Motion, Framing & Retro Taste Rules:**
  - High-BPM colour-bass/riddim tracks need continuous forward depth flow (`1.25 / r + t * 2.6`) and `min_motion_energy: 0.12–0.15` in `imaginarium_visual_evolve`.
  - Retro/synthwave horizons read best with wide-angle framing (`scale ~ 1.35–1.45`), silhouetted horizon depth, and sweeping twilight beams — avoid close-up wave ceilings.
  - For arcade/chiptune aesthetics, keep the base tunnel razor-smooth and fire intermittent 8-bit glitch/sprite bursts strictly on sharp snare/presence peaks rather than quantizing the full screen.
- **60 fps Encoding & Throughput Sweetspot:** `1280×720 @ 60fps` renders at **`1.7×–3.05×` realtime** on integrated Vulkan (`~1.06×` at `1080p60`). Encode mastered full-length shaders with VBV rate control (`-crf 21 -maxrate 6500k -bufsize 13000k -movflags +faststart`) so high-entropy glowing frames stay crisp at `110–185 MB` instead of ballooning past `360 MB`, and register large `>40 MB` masters directly by local path in `POST /v1/reviews` for instant LAN Screening Room playback.
