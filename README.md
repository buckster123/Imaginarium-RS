<div align="center">

<img src="assets/banner.jpg" alt="Imaginarium-RS" width="100%">

<h1>Imaginarium-RS</h1>

<p><strong>A local-first Rust creative studio for humans &amp; AI agents.</strong><br>
Generate images &amp; cinema video, compose &amp; master music in a pure-Rust AI DAW, perform &amp; render 60 fps audio-reactive GPU visuals + room lighting, run open-weight audio/video models on your own GPUs, and review takes from the couch on your LAN.</p>

<p>
<img alt="license" src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue">
<img alt="rust" src="https://img.shields.io/badge/rust-12%20crates-orange?logo=rust&logoColor=white">
<img alt="capabilities" src="https://img.shields.io/badge/33%20models%20%C2%B7%2053%20MCP%20tools%20%C2%B7%2021%20synths%20%2B%20SFZ%20%C2%B7%20Visual%20%26%20Video%20Forge-22c55e">
<img alt="spdx" src="https://img.shields.io/badge/workspace-100%25%20MIT%2FApache--2.0%20permissive%20SPDX-14b8a6">
</p>

<p>
<a href="#60-second-quick-start">Quick Start</a> ·
<a href="#what-you-can-build">What You Can Build</a> ·
<a href="#how-it-fits-together">Architecture</a> ·
<a href="docs/AUDIO_FORGE.md">Audio Forge DAW</a> ·
<a href="docs/VISUAL_FORGE.md">Visual Forge Mk2</a> ·
<a href="docs/AGENTS.md">Agent &amp; MCP Guide</a> ·
<a href="#deep-dives-for-builders--nerds">Nerd Deep-Dives</a>
</p>

</div>

---

> [!TIP]
> **Your keys, your files, your pace.** Run with cloud API keys (xAI, Google Gemini, `fal.ai`), run **100% open-weight models at `$0` marginal API cost** on your own hardware or rented Vast.ai GPUs, or compose completely offline in pure Rust. Every file saves directly to your local disk library — upstream URLs expire, your work never does.

## What You Can Build

Whether you're a solo creator opening a browser tab or an autonomous AI agent directing a full music video, **Imaginarium-RS** puts the entire modern creative pipeline in **one fast Rust binary** — no Python dependency hell, no ComfyUI spaghetti, no SaaS lock-in:

- 🎨 **Studio Images & Cinema Video (Cloud OR Self-Hosted)** — Generate, edit, mask, decompose into RGBA layers, upscale to 8K, lip-sync singing/talking characters (`MiniMax H3`), and animate storyboards across **xAI Grok**, **Google Gemini (Nano Banana 3 & Omni 1.2)**, and **MiniMax H3** (`fal.ai` or self-hosted `vLLM-Omni` via [`ApexRouter-RS`](https://github.com/buckster123/ApexRouter-RS)).
- 🎛️ **Audio Forge Mk2 — A Pure-Rust AI-Native DAW** — Multiplayer 48 kHz DAW built from the ground up for humans and AI agents to compose together live in the browser (`/ws/audio/{id}`). Ships **21 pure-Rust synthesizers + SFZ** (including `wavetable_pro`, `sfz_sampler`, classic analog & 6-op FM, a 256-partial Boids harmonic flock, a 32×32 2D acoustic wave tank, and a 4-gene sub-acoustic DNA cross-breeder), crash-isolated **CLAP + MIT VST3** plugin hosting, **Airwindows / NAM / IR / Mastering v2 FX**, acoustic **MIR ears**, and a closed-loop **Reference Calibration** engine.
- 🌌 **Visual Forge Mk2 — Pure-Rust GPU VJ, 60fps Visualizer & AI Video Bridge (`$0` API)** — Built on unified `wgpu 30` + `naga 30` + `vello 0.12` (100% MIT/Apache-2.0). Renders faster-than-realtime **1080p60** audio-reactive visualizers, dual-backend **WebGPU + WebGL2** browser VJ Deck & zero-chrome LAN TV Stage (smooth even on a **Raspberry Pi 5**!), pure-Rust **ISF v2.0** shader transpiler, 4 Post-Human **`SynthAnatomy`** GPU modes, simultaneous **5-pass AI Video Bridge** (`beauty`, `beauty_alpha` WebM, `edges`, `depth`, `flow`), **GPU Evolutionary Look Discovery** (80 genomes in ~104 ms), and native **OSC · Art-Net 4 · sACN · WLED DDP · MIDI** room lighting sync.
- 🎵 **Open-Weight Commercial Music & SFX (`$0` API)** — Run **MiniMax-Music3**, **[ACE Music](https://acemusic.ai) v1 Flash** (48 kHz lossless up to 10 min on a single 24 GB GPU), **ACE-Step 1.5 / XL** (MIT), and **Stable Audio 3.0** (CPU-capable foley & film scores) straight into your local library.
- 🎬 **Local 3D, Motion Graphics, Video QA & Mastering (`$0` API)** — Headless **Blender 5.2** 3D worlds & camera/dance guides, offline animated **SVG** overlays, a **3-Stage Hybrid Musical Engine** (beat/breath-locked lip-sync storyboarding), a **3-Tier Video Quality & Motion Gate** (pure-Rust optical flow + optional **V-JEPA 2** physics sidecar + VLM), and zero-drift `ffmpeg` cinema mastering with EBU R128 loudness.
- 🛋️ **Local LAN Screening Room** — Push audio takes, videos, images, or storyboards straight to a zero-login local web page (`--allow-lan-review-no-auth`) so you can audition candidates on your big living-room speakers or tablet and click approve/comment right back to your agent.

---

## 60-Second Quick Start

```bash
# 1. Clone & build the release binary
git clone https://github.com/buckster123/Imaginarium-RS.git
cd Imaginarium-RS
cargo build --release --bin imaginarium

# 2. Add whichever keys you want (all optional — Audio Forge, local Blender, SVG & open weights work with ZERO keys!)
export XAI_API_KEY=...            # optional: xAI Grok Imagine & Grok TTS
export GEMINI_API_KEY=...         # optional: Google Nano Banana 3, Omni 1.2, Gemini TTS & Musical Director
export FAL_KEY=...                # optional: fal.ai MiniMax H3 Lip-Sync / Max / Turbo

# 3. Launch the browser Studio+, Audio Forge DAW & LAN Screening Room
export IMAGINARIUM_TOKEN=$(openssl rand -hex 24)
imaginarium serve --bind 127.0.0.1:8791
# Open http://127.0.0.1:8791 in your browser (or use --bind 0.0.0.0:8791 --allow-lan-review-no-auth for your home LAN!)
```

**Using an AI coding/creative agent?** Point Antigravity CLI, Claude Code, Cursor, Hermes, or ApexOS at the built-in **53-tool MCP server** — no HTTP daemon required:

```bash
imaginarium mcp                                      # local stdio MCP server
imaginarium mcp --proxy http://192.168.0.10:8791     # or thin edge proxy to your fat node (no keys on edge)
```

---

## Six Ways to Drive It

| Surface | Best For | How to Open / Use |
|---|---|---|
| **Browser Studio+** | Everyday creating, zero install | Open `http://<host>:8791/` — Image, Video, Voice, Open Audio Studio, Craft/Mask, Library, Jobs |
| **Audio Forge Viewport** | Live human + AI music jamming | Open `http://<host>:8791/#/forge/<project_id>` — real-time WebSocket DAW + 5 interactive synth canvases |
| **Visual Forge VJ Deck &amp; LAN TV Stage** | Live 60 fps shaders, Pi-5 TVs &amp; room lights | Open `/#/vj/<project_id>` (VJ Deck + Pass Picker + `🧬 Evolve` + `💡 I/O`) or `/#/vj/stage/<project_id>` (zero-chrome TV Stage) |
| **LAN Screening Room Co-Op v2** | Big-speaker &amp; tablet A/B review | Open `http://<host>:8791/#/screening/<review_id>` — synced A/B audio/video audition, timestamped cues &amp; atomic Co-Op merge |
| **53-Tool MCP Server** | Autonomous AI agents | `imaginarium mcp` (stdio) + plug-and-play multi-file Agent Skills in [`.agents/skills/`](.agents/skills/) |
| **CLI &amp; 117-Op HTTP/WS API** | Scripts, pipelines, ApexOS Imagine | `imaginarium <image\|video\|audio\|forge\|visual\|video-forge\|blender\|svg\|review>` · `/v1/*` + `/ws/{audio,visual}/{id}` (`openapi/imaginarium-v1.yaml`) |

---

## How It Fits Together

One **fat node** holds your keys, local library (`~/.local/share/imaginarium/library/YYYY/MM/DD/<job_id>/`), pure-Rust Audio Forge engine, and `ffmpeg`/Blender/SVG renderers. Everything else — your laptop browser, big-speaker Pi, AI agents, or burst Vast.ai GPU rigs — connects cleanly over LAN or SSH tunnels:

```mermaid
flowchart LR
    subgraph Clients["Clients (Zero Keys Needed)"]
        Browser["Browser Studio+, Audio Forge &amp; VJ Deck<br/>Vue 3 · WebGPU/WebGL2 · WebSocket"]
        Screen["LAN Screening Room &amp; Pi-5 TV Stage<br/>Big Speakers / TV / WLED &amp; DMX"]
        Agent["AI Agents<br/>53-Tool MCP · Skills"]
        Edge["Edge Node / ApexOS Imagine"]
    end

    subgraph Node["Imaginarium-RS Fat Node (Rust)"]
        API["Axum HTTP + WS :8791<br/>Bearer Auth · Rate Limits"]
        Forge["Audio Forge Mk2<br/>21 Synths+SFZ · MIR · CLAP/VST3 · Calibration"]
        Visual["Visual Forge Mk2 (wgpu 30)<br/>WGSL · ISF · Vello · 5-Pass · OSC/DMX"]
        Craft["Local Craft &amp; QA ($0)<br/>ffmpeg · Blender 5.2 · SVG · Optical Flow"]
        Lib[("Local Library + WAL SQLite<br/>library:{job_id}")]
        Router["Lazy ProviderRouter<br/>33 Registered Models"]
    end

    subgraph Backends["Optional Cloud & Self-Hosted Backends"]
        Cloud["Cloud APIs (BYOK)<br/>xAI · Google Gemini · fal.ai"]
        Vast["Self-Hosted Open Weights ($0 API)<br/>Vast.ai via ApexRouter-RS<br/>H3 · Music3 · ACE Music · SA3 · V-JEPA 2"]
    end

    Browser & Screen & Agent & Edge --> API
    API --> Forge & Visual & Craft & Router
    Forge & Visual & Craft & Router --> Lib
    Router --> Cloud & Vast
```

Every generated, imported, sliced, or rendered asset receives a durable **`library:{job_id}`** handle (and `library:{job_id}#N` for multi-take / layer batches) that chains cleanly across every tool without ever re-uploading base64 blobs.

---

## Studio Highlights

### 🎛️ Audio Forge Mk2 — Pure-Rust AI-Native DAW
Built across 5 zero-copyleft Rust crates (`audio-core`, `audio-analyze`, `audio-sample-forge`, `audio-synths`, `audio-clap` — **`500/500` workspace crates SPDX-clean** via `deny.toml`):
- **Full-Duplex Multiplayer Bus:** Humans tweak knobs in the Vue 3 viewport (`/ws/audio/{id}`) while AI agents compose patterns, sculpt patches, and audit mixes via 17 `imaginarium_forge_*` MCP tools — with descendant-aware `HardLock` / `SoftGuard` human-override protection and atomic checkpoints.
- **21 Native Pure-Rust Synths + SFZ + CLAP/VST3 Host:** Classic analog/FM/wavetable (`forge37`, `juno_bbd`, `acid_diode`, `fm_6op`, `phase_warp`, `circuit_drums`, `macro24`, `wavetable_pro`), physical/acoustic/oddball (`airway_vox`, `westcoast_fold`, `resonator_modal`, `aether_cloud`, `chip_fm`, `subharmonic_swarm`, `chaos_attractor`), **Post-Human AI-Native Synths** (`hyper_matrix`, `partial_flock`, `eigen_mesh`, `chimera_splice`), plus `live_dsp`, `soundfont`, `sfz_sampler`, and crash-isolated `.clap` + MIT `.vst3` hosting.
- **Acoustic MIR Ears & Closed-Loop Calibration:** Built-in ITU-R BS.1770-4 LUFS/True Peak, parabolic pitch & harmonicity tuning ear, stem clash detector, Airwindows / NAM / IR / Mastering Chain v2 (`dynamic_eq3` + `eq3` + `air_exciter` + `aw_totape`/`tape_glue` + `tp_limiter`), and `imaginarium_forge_compare` logging every datapoint to `calibration_log.jsonl`.
- **Deep Guide:** See [`docs/AUDIO_FORGE.md`](docs/AUDIO_FORGE.md) and [`docs/archive/audio-forge/`](docs/archive/audio-forge/).

### 🌌 Visual Forge Mk2 — Pure-Rust GPU VJ, 60fps Visualizer & AI Video Bridge
Built across 3 zero-copyleft Rust crates (`visual-core`, `visual-engine`, `visual-io` — **100% MIT / Apache-2.0** via `deny.toml` Visual License Firewall):
- **Unified `wgpu 30` + `naga 30` + `vello 0.12` Engine:** Faster-than-realtime 1080p60 headless MP4 rendering on Vulkan/Metal/DX12 (with automatic `llvmpipe` fallback), 4 original MIT WGSL presets (`obsidian_meridian`, `liquid_chrome_wave`, `aurora_ribbon`, `cyber_sub_reactor`), pure-Rust **ISF v2.0** shader transpiler, 4 Post-Human **`SynthAnatomy`** GPU modes (`EigenHeightfield`, `PartialFlock3d`, `AirwaySculpture`, `HyperMatrixNet`), and GPU 2D `vello` vector overlays (`Oscilloscope`, `SpectrumBars`, `RingPulse`, `TextBanner`).
- **Dual-Backend Browser Stage &amp; Adaptive Audio Punch:** Transpiles live shaders to both **WebGPU WGSL** and **WebGL2 GLSL ES 3.00** (smooth 60 fps even on a Raspberry Pi 5 over plain-HTTP LAN!) over `/ws/visual/{id}`, with per-band `p15..p98` adaptive dynamic contrast for mastered `-5 LUFS` tracks and an automatic **ITU-R BT.1702** Photosensitivity Governor.
- **5-Pass AI Video Bridge &amp; GPU Look Evolution:** Single-sweep export of `beauty` MP4, `beauty_alpha` VP9 `yuva420p` transparent WebM (ready for `craft_video` overlays!), `edges` (Sobel), `depth` (Z-map), and `flow` (Lucas-Kanade HSV) — plus **GPU Evolutionary Look Discovery** evaluating 80 visual genomes in ~104 ms (`imaginarium_visual_evolve`).
- **Native Pro VJ &amp; Room Lighting I/O (`visual-io`):** Bidirectional **OSC** (`rosc`), **Art-Net 4** DMX512 (`UDP:6454`), **sACN E1.31** (`UDP:5568`), pure-Rust **WLED DDP** (`UDP:4048`) with one-click GPU dominant-color room lighting sync, CI-safe **MIDI** discovery (`+ --features visual-io/midi`), and zero-chrome LAN TV Stage (+ optional `OMT`/`Syphon`/`Spout2`).
- **Deep Guide:** See [`docs/VISUAL_FORGE.md`](docs/VISUAL_FORGE.md).

### 🎬 Autonomous Music Videos, Short Films & 3-Tier Video QA
1. **Track Intake or Creation:** Compose in **Audio Forge**, generate `$0`-API open-weight songs (`minimax-music-3`, `ace-music-v1-flash`, `acestep-1.5-xl`, `stable-audio-3`), or import any MP3/WAV (including from [`Sonus-RS`](https://github.com/buckster123/Sonus-RS)).
2. **3-Stage Hybrid Musical Engine (`imaginarium_analyze_audio --semantic`):** Combines offline pure-Rust DSP (BPM, downbeats, 50 ms Center/Side vocal-pause VAD) with Gemini Native-Audio direction (`gemini-4-neon`) to emit unbroken stanza-locked `lipsync_blocks` and facial acting cues — never cutting mid-sentence.
3. **Hybrid Rendering:** Combine `nb3` Two-Tier Character Reference Kits, MiniMax H3 Lip-Sync & `Ref2VA` (cloud `fal.ai` or self-hosted `vLLM-Omni`), local `$0` **Blender 5.2** `motion_guide` / `subject_proxy` dance & DJ choreographies, animated **SVG** alpha overlays, and Grok `1.5` / `1.5-lite` B-roll.
4. **3-Tier Video Quality Gate (`imaginarium_video_qa`):** Screen every clip with `$0` local Tier-0 pure-Rust optical-flow motion & freeze/jump detection, optional Tier-1 **V-JEPA 2** GPU physics surprise sidecar, and optional Tier-2 Gemini VLM escalation before mastering.
5. **Zero-Drift Mastering (`imaginarium_craft_video`):** Up to 96 content-cached segments, `auto_pad_xfade` & zero-overlap `dip_black`/`flash_white` transitions (`0.000ms` lip-sync drift), up to 32 audio tracks & 32 RGBA overlays, musical-event FX, centered `bg_box` subtitles, and two-pass EBU R128 `loudnorm`.

### 🧠 Plug-and-Play Multi-File Agent Skills
Ship ready-to-use progressive-disclosure field manuals in [`.agents/skills/`](.agents/skills/) (compact enough for local 27B models on offline ApexOS nodes):
- **[`imaginarium`](.agents/skills/imaginarium/SKILL.md)** — core studio routing hub + 8 on-demand manuals (`models-and-params`, `audio-forge`, `visual-forge`, `open-audio-music-and-sfx`, `character-lock-and-refs`, `minimax-h3-and-self-hosted`, `minimax-h3-prompt-mastery`, `blender-3d-and-v2v`)
- **[`imaginarium-music-video`](.agents/skills/imaginarium-music-video/SKILL.md)** — end-to-end music video production (Audio Forge / Open Music / Sonus → HME → H3 + Blender + Grok → V-JEPA 2 & contact-sheet QC → `craft_video`)
- **[`imaginarium-short-film`](.agents/skills/imaginarium-short-film/SKILL.md)** — 5-mode cinema storytelling (talking/lip-synced character shorts, narrated transmissions, 2.5D/3D Blender parallax, surreal latent-space shorts, ambient foley mini-docs)

```bash
mkdir -p ~/.agents/skills
ln -s "$(pwd)/.agents/skills/imaginarium" ~/.agents/skills/imaginarium
ln -s "$(pwd)/.agents/skills/imaginarium-music-video" ~/.agents/skills/imaginarium-music-video
ln -s "$(pwd)/.agents/skills/imaginarium-short-film" ~/.agents/skills/imaginarium-short-film
```

---

## Deep-Dives for Builders & Nerds

Expand any section below for exact models, pricing, CLI recipes, all 53 MCP tools, Audio Forge, Visual Forge &amp; Video-Forge specs, all 117 HTTP/SSE/WS operations, and security architecture.

<details>
<summary><strong>📊 Full 33-Model Capability, Cost &amp; License Firewall Matrix</strong> (xAI · Google Gemini &amp; Lyria 4 · Apache-2.0 Wan2.2/VACE/Animate-2 · Indie-Safe LTX-2.5 · MiniMax H3 · Open Audio · Local TTS)</summary>

The capability matrix lives once in `crates/imaginarium-core/src/models.rs` and drives CLI, HTTP API, MCP, and Vue Studio+ validation. Providers initialize lazily on first use — configure only what you need.

#### xAI Grok Imagine &amp; Voice (`XAI_API_KEY`)
| Model | Aliases | Modes &amp; Highlights | Max Res | ~Cost |
|---|---|---|---|---|
| `grok-imagine-image-2.0` | `2.0`, `image-2.0` | T2I · edit (≤5 refs) · `1k`/`1.5k`/`2k` · `21:9` &amp; `5:2` · `quality=low\|medium` | `2k` | ~$0.04 / img |
| `grok-imagine-image` | `image` | T2I · edit (≤3 refs) | `2k` | ~$0.02 / img |
| `grok-imagine-image-quality` | `quality` | Retired alias (upstream redirects to `2.0` `quality=low`) | `2k` | ~$0.05 / img |
| `grok-imagine-video-1.5` | `1.5`, `video-1.5` | Default video · T2V · I2V · R2V · `last_frame` · ≤4 `keyframes` · ≤14 refs + 3 voices · `21:9` &amp; `5:2` | `1080p`* | ~$0.08 / $0.14 / $0.25 / s |
| `grok-imagine-video-1.5-lite` | `1.5-lite`, `lite` | Budget T2V · I2V · 1–15s · native audio · `21:9` &amp; `5:2` | `1080p`* | **~$0.02 / $0.03 / $0.14 / s** |
| `grok-imagine-video` | `video` | Legacy T2V/I2V/R2V · **required for `video_edit` V2V (≤8.4s) &amp; `video_extend` (2–10s)** | `720p` | ~$0.05–$0.07 / s |
| `grok-tts` | `xai-tts`, `grok-voice` | Voices (`eve`, `ara`, `rex`, `sal`, `leo` + clones) with `[pause]`/`[whisper]`/`[sigh]` | audio | $0.015 / 1k chars |

*\*`1080p` on Grok `1.5`/`1.5-lite` is solo T2V/I2V only; attaching refs, voices, or pinned frames caps at `720p`.*

#### Google Gemini (`GEMINI_API_KEY` or `GOOGLE_API_KEY`)
| Model | Aliases | Modes &amp; Highlights | Max Res | ~Cost |
|---|---|---|---|---|
| `gemini-nano-banana-3` | `nb3`, `nano-banana` | **Flagship Google image** · ≤14 refs · RGBA `--transparent` · hard binary `--mask` · layer `decompose` · layered `--svg` · direct `upscale` (2K–8K) · Search grounding · `continue_job` | **`8k`** | ~$0.034 (1K) – $0.34 (8K) |
| `gemini-nano-banana-2.1` | `nb-2.1` | Previous-gen multi-ref stills (≤14 refs) | `4k` | ~$0.04 / img |
| `gemini-3.1-flash-lite-image` | `nb-lite` | Fast/budget T2I &amp; edit (≤14 refs) | `4k` | ~$0.02 / img |
| `gemini-3-pro-image` | `nb-pro` | Premium multi-ref T2I &amp; edit (≤14 refs) | `4k` | ~$0.08 / img |
| `gemini-omni-1.2-flash` | `omni`, `google-video` | T2V · I2V · first+last frame (3–10s) · ≤6 refs · edit · extend · rich native ambient foley | **`4k`** | ~$0.05–$0.25 / s |
| `gemini-3.8-flash-tts` | `gemini-tts`, `tts` | 30 voices (`Despina`, `Aoede`, `Kore`, …) + acting-directed `style` + `<short pause>`/`<breath>` | audio | ~$0.018 / 1k chars |
| `gemini-3.8-flash-lite-tts` | `tts-lite` | Fast/budget acting-directed TTS | audio | ~$0.010 / 1k chars |
| `lyria-4` | `lyria`, `google-music` | **Studio music co-production** · 48 kHz stereo (45s–5m) · upfront Song Plan (`song_plan.txt`) · `reference_audio` seed (Audio Forge!) · stateful stem/section edits (`continue_job`) | 48 kHz audio | $0.10 / track |
| *Audio Director (`--semantic`)* | `gemini-4-neon` (default), `gemini-3.8-flash` | Stage-2 Native-Audio Musical Director (`MM:SS.t` sections, lyrics, emotional peaks, facial acting cues) | audio | ~$0.02–$0.15 / song |

#### Artist-Safe Open Video &amp; Visual Forge 5-Pass Bridge (Self-Hosted `$0` API · Filterable via `--license-tier`)
| Model | Aliases | Default Port | `LicenseTier` | Highlights |
|---|---|---|---|---|
| `wan22-ti2v-5b` | `wan22-5b`, `wan-ti2v` | `:8813` (`vLLM-Omni`) | **`apache2`** | Unrestricted Apache 2.0 T2V/I2V workhorse (`~21 GiB` VRAM, 16px grid, `4k+1` frames) |
| `wan22-t2v-a14b` / `wan22-i2v-a14b` | `wan22-t2v`, `wan22-i2v` | `:8813` (`vLLM-Omni`) | **`apache2`** | Unrestricted Apache 2.0 28B/14B MoE flagship T2V &amp; I2V (`boundary_ratio=0.875`) |
| `wan-vace-14b` | `vace`, `wan-vace` | `:8813` (`vLLM-Omni`) | **`apache2`** | **Apache-2.0 Visual Forge Mk2 5-Pass Bridge** (`edges`/`depth`/`flow`/`beauty_alpha` via `control_type` + `control_reference`) |
| `ltx-2.5` | `ltx25`, `ltx` | `:8813` (`vLLM-Omni`) | **`indie_safe`** | Free <$10M/yr, no EU ban · **native 48 kHz stereo A/V**, `8k+1` frames, 32px 1-stage (`960×544`) / 64px 2-stage (`1920×1088`), `CFG=1.0` |
| `wan-animate-2` | `animate2` | `:8817` (`diffusers`) | **`apache2`** | Unrestricted Apache 2.0 full-body dance &amp; character transfer (10-step distilled `CFG=1.0`, `scripts/wan_animate2_server.py`) |

#### MiniMax H3 (`FAL_KEY` Cloud OR Self-Hosted `vLLM-Omni`) &amp; Local TTS
| Model | Aliases | Provider | Highlights | Max Res | ~Cost |
|---|---|---|---|---|---|
| `minimax-h3-lipsync` | `h3-lipsync`, `lipsync` | `fal.ai` | Portrait + audio (**5s–15m**, native `21:9` → `1536×672`), 1-frame exact lip-sync | `1080p` | $0.05 / $0.08 / $0.16 / s |
| `minimax-h3-max` | `h3-max` | `fal.ai` | `T2VA` / `I2VA` / **`Ref2VA`** (≤9 img, ≤3 vid, ≤3 audio; max 12 combined), 32 kHz stereo | `2k` | $0.05 / $0.08 / $0.16 / s |
| `minimax-h3-turbo` | `h3-turbo` | `fal.ai` | Budget `T2VA` / `I2VA` (5–15s) | `768p` | $0.025 / $0.04 / s |
| `minimax-h3-omni` | `h3`, `h3-omni` | **Self-hosted `vLLM-Omni`** | Zero-ComfyUI open weights on `:8813` (Vast.ai via `ApexRouter-RS`), auto `t2va`/`fl2va`/`ref2va` + `FastH3` | `2k` | **`$0.00` API** (~$0.007/s GPU) |
| `local-tts` | `kokoro`, `pocket-tts` | Local HTTP | ApexOS Kokoro-82M (`:8770/synth`) or OpenAI `/v1/audio/speech` Pocket-TTS | audio | **`$0.00`** |

#### Open-Weight Commercial Music &amp; SFX (Self-Hosted `$0` API)
| Model | Aliases | Default Port | Commercial License | Highlights |
|---|---|---|---|---|
| `minimax-music-3` | `music3` | `:8814` (`SGLang-Omni`) | MiniMax Community (<$20M/yr) | Flagship raw vocal singles (up to 6m, 32 kHz); native 13-subkey captions + `dit_steps=45` |
| `ace-music-v1-flash` | `ace-flash`, `acemusic` | `:23765` | [ACE Music](https://acemusic.ai) (<$500k/yr) | **48 kHz lossless WAV up to 10 min** on 8–24 GB VRAM (`~48s` on 4090 ≈ `$0.006/song`) |
| `acestep-1.5-xl` | `acestep-xl` | `:8815` | **MIT** | 4B DiT vocal/instrumental music up to 10 min (50+ languages, covers, LoRAs) |
| `acestep-1.5` | `acestep` | `:8815` | **MIT** | Ultra-fast turbo (`acestep.cpp` runs 48 kHz vocal songs locally on laptop CPU/Vulkan!) |
| `stable-audio-3-medium` | `sa3-medium`, `sa3` | `:8816` | Stability Community (<$1M/yr) | 1.4B licensed Freesound/AudioSparx film scores, stems &amp; SFX up to 380s (`44.1 kHz`) |
| `stable-audio-3-small-music` | `sa3-music` | `:8816` | Stability Community (<$1M/yr) | Compact CPU-capable instrumental loops &amp; stems |
| `stable-audio-3-small-sfx` | `sa3-sfx`, `sfx` | `:8816` | Stability Community (<$1M/yr) | **433M CPU-capable foley, risers &amp; impacts** (~2 GB RAM, 5s SFX in ~0.7s) |

</details>

<details>
<summary><strong>🎛️ Audio Forge Mk2 Spec</strong> (21 Pure-Rust Synths + SFZ · Airwindows/NAM/IR/Mastering v2 · CLAP &amp; MIT VST3 · MIR Calibration Loop)</summary>

All 5 `audio-*` crates enforce a strict **Commercial License Firewall** via `deny.toml` (`233/233` crates MIT / Apache-2.0 / BSD / Unlicense; zero GPL/LGPL/AGPL).

- **Classic &amp; Analog Fleet (7):** `forge37` (Ladder VA + 30 presets), `juno_bbd` (BBD Chorus Polysynth), `acid_diode` (303 Diode Bass), `fm_6op` (6-Op DX FM + `.syx` import), `phase_warp` (PD / XY Vector), `circuit_drums` (Analog TR Kit), `macro24` (24-Engine Macro Synth)
- **Physical, Acoustic &amp; Oddball Fleet (7):** `airway_vox` (3-Singer Nordic Chamber Choir + Vowel XY), `westcoast_fold` (Wavefolder + Vactrol LPG), `resonator_modal` (Modal Rosewood Marimba / Bell), `aether_cloud` (Granular Pad Cloud), `chip_fm` (Chiptune FM), `subharmonic_swarm` (Undertone Drone), `chaos_attractor` (Lorenz / Rössler Attractor)
- **Post-Human Native AI Instruments (4):**
  - `hyper_matrix` — 128-parameter continuous FM+Wavetable+Filter+Velvet LP matrix bred across CPU cores via `rayon` (`imaginarium_forge_evolve`)
  - `partial_flock` — 256-partial Boids harmonic ecology with real-time 512-pt sliding FFT **Zero-EQ Anti-Collision Repulsor** (`repulsor:<track_id>`)
  - `eigen_mesh` — 32×32 pure-Rust 2D FDTD wave-equation acoustic matter with orbiting stereo Doppler pickups &amp; live 8×8 ripple telemetry
  - `chimera_splice` — 4-gene sub-acoustic DNA cross-breeder (`transient_from` + `pitch_from` + `body_from` + `overtones_from` via `imaginarium_forge_chimera`)
- **Live DSP, SoundFont &amp; Plugins (2 + CLAP):** `live_dsp` (sandboxed algebraic DSP scripts), `soundfont` (pure-Rust SF2), plus pure-Rust **`audio-clap`** (`clack-host` scanner &amp; parameter introspector).
- **Studio Mastering &amp; FX Rack:** `eq3` / `baxandall` (3-band mastering console EQ), `air_exciter` / `silk_air` (6–18 kHz psychoacoustic tube sheen + program-gated stereo room air), `tape_glue` / `bus_glue`, `master_bus`, dark cathedral `reverb`, `sidechain_comp`, `chorus`, `delay`, `distortion`, `lowpass` / `highpass`.
- **MIR Acoustic Ears &amp; Calibration Loop:** BS.1770-4 LUFS/LRA/4× True Peak, 7-band FFT, parabolic `detected_pitch_hz` &amp; `tuning_error_cents`, Wiener `spectral_flatness`, stem clash detector, `boxy_mid_buildup` / `dark_air_vacuum` coaches, and `imaginarium_forge_compare` persisting every seed-vs-cover run to `calibration_log.jsonl`.
- **5 Tactile Vue 3 Canvases (`/ws/audio/{id}`):** Hyper-Matrix 2D DNA Map, Partial-Flock Starfield, Eigen-Mesh Ripple Tank, Airway-Vox Vowel XY, Chimera-Splice 4-Gene Helix.

</details>

<details>
<summary><strong>🌌 Visual Forge Mk2 Spec</strong> (wgpu 30 · ISF v2.0 · SynthAnatomy · Vello 2D · 5-Pass Bridge · GPU Evolution · OSC/DMX/WLED)</summary>

All 3 `visual-*` crates enforce the **Visual License Firewall** via `deny.toml` (100% MIT / Apache-2.0 / BSD / Zlib / CC0; blocks GPL/AGPL/LGPL, `ableton-link`, `ndi`, `hydra-synth`, `ghost-arcade`, unmaintained `isf`).

- **Built-In MIT Shaders &amp; Transpilers:** 4 WGSL presets (`obsidian_meridian`, `liquid_chrome_wave`, `aurora_ribbon`, `cyber_sub_reactor`) + 2 MIT ISF v2.0 presets (`isf_chromatic_vortex`, `isf_plasma_lattice`) + pure-Rust ISF v2.0 → `naga 30` WGSL transpiler + dual-backend browser bundler (WebGPU WGSL + WebGL2 GLSL ES 3.00).
- **4 Post-Human `SynthAnatomy` GPU Modes + 8 Probes (`u_probe(0..7)`):** `EigenHeightfield`, `PartialFlock3d`, `AirwaySculpture`, `HyperMatrixNet`.
- **`vello 0.12` GPU 2D Vector Overlays:** `Oscilloscope`, `SpectrumBars`, `RingPulse`, `TextBanner` (zero-font geometric vector type).
- **5-Pass Simultaneous AI Video Bridge:** `beauty` (H.264 MP4), `beauty_alpha` (VP9 `yuva420p` `alpha_mode=1` WebM), `edges` (Sobel), `depth` (Z-map), `flow` (Lucas-Kanade HSV) in one GPU sweep.
- **GPU Evolutionary Look Discovery (`imaginarium_visual_evolve`):** Evaluates 80 visual genomes in ~104 ms on local Vulkan GPU against `VisionTelemetry` targets across all layer kinds.
- **Pro VJ &amp; Room Lighting I/O (`crates/visual-io`):** Bidirectional OSC (`rosc 0.11`), Art-Net 4 DMX512 (`UDP:6454`), sACN E1.31 (`UDP:5568`), WLED DDP (`UDP:4048`), live GPU dominant-color → Room Lights sync, CI-safe MIDI discovery (`+ --features visual-io/midi`), LAN TV Stage (`/#/vj/stage/:id`), and feature-gated `OMT` / `Syphon` / `Spout2`.

</details>

<details>
<summary><strong>⌨️ CLI Cookbook</strong> (Images · Video · H3 · Audio Forge · Open Music/SFX · Blender · SVG · Video QA)</summary>

```bash
# Images (xAI 2.0 + Google Nano Banana 3)
imaginarium image gen       -p "Nordic basalt sound sanctuary" --model 2.0 --ar 21:9 --res 1.5k
imaginarium image gen       -p "minimalist obsidian monolith emblem" --model nb3 --transparent --res 1k
imaginarium image gen       -p "retro sci-fi synth poster CASTOR" --model nb3 --svg
imaginarium image decompose library:<job_id> --res 1k
imaginarium image upscale   library:<job_id> --res 4k

# Video & MiniMax H3 (Cloud fal.ai OR $0-API self-hosted vLLM-Omni on :8813)
imaginarium video gen    -p "slow dolly across misty basalt cliffs" --model 1.5-lite --duration 8 --res 720p --ar 21:9
imaginarium audio slice  library:<track_id> --start 62.09 --duration 14.0 --json
imaginarium video ref    --model minimax-h3-omni --ref library:<face_id> --ref-video library:<blender_guide_id> \
                         --ref-audio library:<slice_id> --res 768p --duration 14 -p "..."

# 3-Tier Video Quality Gate ($0 optical flow + optional V-JEPA 2 sidecar + optional VLM)
imaginarium video qa library:<clip_id> --ref-video library:<blender_guide_id> --json

# Audio Forge Mk2 Pure-Rust DAW
imaginarium forge new "Meridian Drift" --bpm 108 --key "D dorian"
imaginarium forge synth models
imaginarium forge render <project_id> --start-beat 0 --end-beat 256 --analyze --spectrogram
imaginarium forge compare --seed library:<seed_id> --reference ./suno_cover.wav --model suno-v5.5 --audio-weight 0.50

# Visual Forge Mk2 Pure-Rust GPU VJ, 5-Pass AI Video Bridge & Room Lighting ($0)
imaginarium visual new "Filth Meridian" --audio-source library:<track_id> --fps 60 --preset cyber_sub_reactor
imaginarium visual evolve <project_id> --generations 8 --population 10
imaginarium visual render <project_id> --start-s 0 --dur-s 15 --width 1920 --height 1080 --fps 60 \
  --extra-pass beauty_alpha --extra-pass edges --extra-pass depth --extra-pass flow
imaginarium visual io status
imaginarium visual io sync-lights <project_id> 192.168.0.50:4048 --protocol wled_ddp --brightness 1.0

# Open-Weight Music & SFX ($0 API; includes ACE Music — https://acemusic.ai)
imaginarium audio music --model minimax-music-3 --style "Global Metadata..." --lyrics-file ./lyrics.txt --duration 180 -n 2
imaginarium audio music --model ace-music-v1-flash --style "Nocturnal UK garage, 134 BPM" --instrumental --bpm 134 --duration 150
imaginarium audio sfx   --model stable-audio-3-small-sfx -p "TrackType: SFX, heavy steel vault slam, concrete chamber" --duration 4

# Local $0 3D (Blender 5.2) & Animated SVG Motion Graphics
imaginarium blender render --preset motion_guide --scene dj_booth_orbit --engine workbench --dur 10 --ar 16:9
imaginarium svg render     --preset lower_third --theme vhs --title "TRANSMISSION 03" --transparent --dur 4 --ar 16:9

# 3-Stage Hybrid Musical Engine & Speech TTS
imaginarium audio analyze library:<track_id> --semantic --lyrics-file ./lyrics.txt --lipsync-max-shot-s 14
imaginarium audio speak   -t "Signal locked. <short pause> Ready to transmit." --model gemini-tts --voice Despina
```

</details>

<details>
<summary><strong>🔌 All 53 MCP Tools &amp; 117-Operation HTTP / SSE / WebSocket Surface</strong> (see <code>docs/AGENTS.md</code> &amp; <code>openapi/imaginarium-v1.yaml</code>)</summary>

**MCP Tools (53 total via `imaginarium mcp`):**
- **Discovery &amp; Jobs (5):** `imaginarium_models`, `imaginarium_estimate`, `imaginarium_job_status`, `imaginarium_job_wait`, `imaginarium_jobs_list`
- **Images (4):** `imaginarium_image_generate`, `imaginarium_image_edit`, `imaginarium_image_decompose`, `imaginarium_image_upscale`
- **Video &amp; QA (5):** `imaginarium_video_generate`, `imaginarium_video_edit`, `imaginarium_video_extend`, `imaginarium_extract_frame`, `imaginarium_video_qa`
- **Local Craft &amp; Import (4):** `imaginarium_craft_video`, `imaginarium_craft_blender`, `imaginarium_craft_svg`, `imaginarium_import_media`
- **Audio, Music, SFX &amp; HME (5):** `imaginarium_speech_generate`, `imaginarium_music_generate`, `imaginarium_sfx_generate`, `imaginarium_analyze_audio`, `imaginarium_slice_audio`
- **LAN Screening Room (2):** `imaginarium_review_create`, `imaginarium_review_wait`
- **Audio Forge Mk2 Pure-Rust DAW (17):** `imaginarium_forge_project`, `imaginarium_forge_command`, `imaginarium_forge_checkpoint`, `imaginarium_forge_render`, `imaginarium_forge_analyze`, `imaginarium_forge_audition`, `imaginarium_forge_sample`, `imaginarium_forge_synth`, `imaginarium_forge_clap`, `imaginarium_forge_plugin_scan`, `imaginarium_forge_plugin_inspect`, `imaginarium_forge_plugin_load`, `imaginarium_forge_plugin_set`, `imaginarium_forge_evolve`, `imaginarium_forge_chimera`, `imaginarium_forge_compare`, `imaginarium_forge_events`
- **Visual Forge Mk2 Pure-Rust GPU VJ &amp; I/O (10):** `imaginarium_visual_project`, `imaginarium_visual_command`, `imaginarium_visual_checkpoint`, `imaginarium_visual_eval_wgsl`, `imaginarium_visual_capture`, `imaginarium_visual_render`, `imaginarium_visual_events`, `imaginarium_visual_isf`, `imaginarium_visual_evolve`, `imaginarium_visual_io`
- **Pure-Rust Video-Forge (1):** `imaginarium_video_forge` (H3 `.safetensors` LoRA surgeon/composer, `5+17k` timeline &amp; sigmas, `(1,4,4,4,4)` audio envelope, `O(W*H)` 2D EDT mask profiler, Gemini FFLF auto-prompt, `[S_i] ⇄ [B_k]` multi-clip chain &amp; non-cascading Screening Room rerolls)

**HTTP &amp; WebSocket Routes:**
`GET /health` · `GET /v1/models` · `POST /v1/estimate` · `POST /v1/images/{generations,edits,decompose,upscale}` · `POST /v1/videos/{generations,edits,extensions,extract-frame,qa}` · `POST /v1/audio/{analyze,slice,speech,music,sfx}` · `GET|POST /v1/craft/{video/render,blender/presets,blender/render,svg/presets,svg/render}` · `GET|POST /v1/jobs[/{id}[/wait]]` · `GET|POST /v1/library[/{id}/{content,thumb}|/import]` · `GET|POST|DELETE /v1/reviews[/{id}[/decide|/items/{i}/content]|/events]` · `/v1/audio-forge/*` (28 DAW/Sample/Synth/CLAP/Evolve/Chimera/Compare/Calibration endpoints) · `/v1/visual-forge/*` (projects, commands, checkpoints, presets, shader-bundle, wgsl/eval, isf, capture, render, evolve, events, io/{status,midi,osc,dmx}, sync-lights) · `WS /ws/audio/{id}` · `WS /ws/visual/{id}` · `GET|POST|DELETE /v1/tokens[/{id}]`.

Auth on `/v1/*`: `Authorization: Bearer <token>`, `X-Imaginarium-Token: <token>`, or `?token=<token>` (scopes: `read` · `write` · `admin`). Optional `--allow-lan-review-no-auth` relaxes auth **only** for local RFC1918 Screening Room review routes.

</details>

<details>
<summary><strong>🧱 Repository Layout (12 Pure MIT/Apache-2.0 Crates), Configuration &amp; Security Posture</strong></summary>

```text
crates/
  audio-core/          # Deterministic 48 kHz Audio Forge engine, duplex command bus, MIDI/WAV, checkpoints
  audio-analyze/       # Pure-Rust MIR: BS.1770 LUFS/TP, 7-band FFT, pitch/harmonicity, clash & adaptive telemetry
  audio-sample-forge/  # Non-destructive SampleOp recipes, STFT slicer, WSOLA BPM warp, SFZ, hum-to-MIDI
  audio-synths/        # 21 native pure-Rust synths (Classic, Wavetable-Pro, Physical/WDF, Post-Human) + Airwindows/NAM/IR FX
  audio-clap/          # Pure-Rust CLAP (`clack-host`) + clean-room MIT VST3 (`vst3 0.3`) scanner & crash-isolated worker
  visual-core/         # Visual Forge DAG, SignalBinding, ITU-R BT.1702 Photosensitivity Governor, checkpoints
  visual-engine/       # wgpu 30 + naga 30 + vello 0.12, WGSL/WebGL2 bundler, ISF v2.0, SynthAnatomy, 5-pass, evolve
  visual-io/           # Native Pro VJ & lighting I/O: OSC, Art-Net 4, sACN E1.31, WLED DDP, MIDI, stage sharing
  imaginarium-core/    # MediaProvider, ProviderRouter, 33-model catalog, HME, Blender, SVG, Video QA, Craft, Forges
  imaginarium-cli/     # Unified `imaginarium` binary                                         (MIT/Apache-2.0)
  imaginarium-mcp/     # 53-tool MCP stdio server (+ thin fat-node proxy)                     (MIT/Apache-2.0)
  imaginarium-server/  # Axum 117-op API, Audio/Visual WS sync, SSE Screening Room, Studio+ UI (MIT/Apache-2.0)
ui-web/                # Vue 3 Studio+, Audio Forge, Visual Forge VJ Deck, Video-Forge & Screening Room (embedded dist/)
openapi/               # imaginarium-v1.yaml (CI-enforced 117-operation HTTP/SSE/WS contract)
scripts/               # Backup/install helpers + Vast.ai bootstrappers (Open Video, Audio Studio, V-JEPA 2, SA3)
docs/                  # Charter, Gotchas, Architecture, Audio Forge, Visual Forge, Agent/MCP guide, Licensing
.agents/skills/        # Portable multi-file Agent Skills (progressive disclosure, 27B-friendly)
```

#### Key Environment &amp; Config Paths
| Setting | Env / Default |
|---|---|
| Config &amp; Data | `$IMAGINARIUM_CONFIG` (`~/.config/imaginarium/config.toml`) · `$IMAGINARIUM_HOME` (`~/.local/share/imaginarium/`) |
| Cloud Keys (optional) | `XAI_API_KEY`, `GEMINI_API_KEY` / `GOOGLE_API_KEY`, `FAL_KEY` |
| Self-Hosted Video / QA | `IMAGINARIUM_MINIMAX_OMNI_URL` (`:8813`), `IMAGINARIUM_JEPA_URL` (V-JEPA 2 sidecar) |
| Self-Hosted Open Audio | `IMAGINARIUM_MINIMAX_MUSIC_URL` (`:8814`), `IMAGINARIUM_ACE_MUSIC_FLASH_URL` (`:23765`), `IMAGINARIUM_ACESTEP_URL` (`:8815`), `IMAGINARIUM_STABLE_AUDIO_URL` (`:8816`), `IMAGINARIUM_LOCAL_TTS_URL` (`:8770/synth`) |
| Auth &amp; Spend Guardrails | `IMAGINARIUM_TOKEN`, `[limits] max_usd_per_job`, `max_usd_per_day`, `paid_rpm` (default `30`), `paid_burst` (`10`) |

#### Security Posture
- Loopback bind (`127.0.0.1:8791`) by default; non-loopback binds refuse to start without a token.
- Tokens are stored hashed; upstream keys never leave the fat node and are never logged.
- Network callers accept only `data:` / `http(s):` / `library:{job_id}` refs — bare local paths stay local CLI/MCP only.
- Paid endpoints are token-bucketed (`429` + `Retry-After`); Audio Forge, local Blender/SVG, Tier-0 Video QA, Screening Room, offline DSP analysis, slicing, and `craft_video` are **free**.
- See [`SECURITY.md`](SECURITY.md), [`docs/MULTI_NODE.md`](docs/MULTI_NODE.md), [`docs/LICENSING.md`](docs/LICENSING.md), and [`BACKLOG.md`](BACKLOG.md).

</details>

---

## Contributing &amp; Licensing

Feature branch off `master` → PR → merge (`cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`).

- **Entire 12-crate workspace (`audio-*`, `visual-*`, `core`, `cli`, `mcp`, `server`) &amp; embedded Vue 3 `ui-web/`:** **100% pure `MIT OR Apache-2.0`** (`500/500` dependency crates verified permissive via `deny.toml` — zero GPL/LGPL/AGPL/MPL; native Slint Imagine UI lives in sibling [`ApexOS-RS`](https://github.com/buckster123/ApexOS-RS)).

See [`docs/LICENSING.md`](docs/LICENSING.md) for details.

---

<div align="center">
<sub>Built in Rust for creators, home labs, and autonomous agents.</sub>
</div>
