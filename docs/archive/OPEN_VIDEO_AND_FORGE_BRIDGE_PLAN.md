# Imaginarium-RS Open Video Stack + Visual Forge 5-Pass Bridge Plan

> **Status:** **Phases 1–4 Shipped & Verified** (PR #79 + PR #88, 2026-12-16) — `LicenseTier` 4-tier Firewall, unified `vLLM-Omni` client (`wan22-*`, `wan-vace-14b`, `ltx-2.5`, `minimax-h3-omni`), Visual Forge 5-Pass `visual_bridge.rs`, Apache-2.0 `Wan2.2-Animate-2` sidecar, H3 `timeline_guides`, multi-model single-rig `prefetch`/`switch` hot-swap, and `VideoStudio.vue` Web UI live.
> **Target Crate Surface:** `imaginarium-core` (`models.rs`, `estimate.rs`, `config.rs`, `client.rs`, `types.rs`, `vllm_omni.rs`, `visual_bridge.rs`, `wan_animate.rs`), `imaginarium-cli`, `imaginarium-server`, `imaginarium-mcp`, `scripts/`, and `.agents/skills/imaginarium/`.
> **License Firewall Invariant:** Preserve the workspace's **100% zero-copyleft (`MIT` / `Apache-2.0`)** Rust dependency wall (`deny.toml`), and classify every model in `CATALOG` with a first-class filterable `LicenseTier` (`Apache2`, `IndieSafe`, `CustomRestricted`, `CommercialApi`).

---

## 1. License Firewall & 4-Tier Model Taxonomy (`models.rs`)

Add `pub enum LicenseTier` to every `ModelInfo` entry in `crates/imaginarium-core/src/models.rs` and expose `--license-tier <apache2|indie-safe|custom-restricted|commercial-api>` across CLI, HTTP `/v1/models`, and `imaginarium_models` MCP:

| `LicenseTier` | Model Families | License Summary | Commercial Safety | Serving Runtime |
|---|---|---|---|---|
| **`Apache2`** *(Default Clean Open)* | `wan22-ti2v-5b`, `wan22-t2v-a14b`, `wan22-i2v-a14b`, `wan-vace-14b`, `wan-animate-2` (plus MIT `acestep-1.5` / `1.5-xl`, `local-tts`) | Pure Apache 2.0 / MIT | **100% unrestricted** — no geo exclusions, no revenue cap, no output claims | Self-hosted `vLLM-Omni` (`/v1/videos`) + `:8817` `diffusers` sidecar (`wan-animate-2`) |
| **`IndieSafe`** *(Free under revenue cap)* | `ltx-2.5` (Lightricks LTX-2.5, free < $10M/yr), `ace-music-v1-flash` (< $500k/yr), `stable-audio-3-*` (< $1M/yr) | Indie-friendly community license | **Free commercial & production use under revenue threshold**, no EU ban | Self-hosted `vLLM-Omni` (`LTX2*Pipeline`) / `:8816` / `:23765` |
| **`CustomRestricted`** *(Opt-In / Tagged)* | `minimax-h3-omni`, `minimax-music-3` (plus optional `MiniMax-H3-Fun-Controlnet-Union` & `Open-H3-Regenerate-2K`) | MiniMax Community License ($20M/yr cap, attribution, territory clauses) | Opt-in & clearly flagged in catalog / CLI / MCP | Self-hosted `vLLM-Omni` / `SGLang-Omni` |
| **`CommercialApi`** *(Paid Cloud)* | xAI Grok Imagine (`image`, `2.0`, `video`, `1.5`, `1.5-lite`, `grok-tts`), Google (`nb3`, `gemini-2.1`, `omni`, `gemini-tts`, `lyria-4`), fal.ai (`h3-lipsync`, `h3-max`) | Paid provider API ToS | Commercial usage per paid API terms | Direct HTTPS provider clients |
| **`Excluded`** *(Never Add)* | `HunyuanVideo` / `FramePack` weights, `WanGP` / `mmgp` code | EU/UK/SK territorial bans or non-OSI Community License + CLA | **Blocked by License Firewall** — never serve or copy code | — |

---

## 2. Phase 1 — Open Video Models & Unified `vLLM-Omni` Client

Refactor `crates/imaginarium-core/src/minimax_omni.rs` into a unified `vllm_omni` client (preserving `MinimaxOmniClient` as a backwards-compatible alias/wrapper!) serving **H3, Wan2.2, Wan-VACE, and LTX-2.5** over OpenAI-compatible `/v1/videos` multipart + JSON `extra_params`:

### Exact Wire, Cadence & Canvas Guards (Unit-Tested in `models.rs` & `vllm_omni.rs`)

| Canonical Model ID (Aliases) | `LicenseTier` | Frame Cadence Rule | Canvas Grid Alignment | Native Audio | Key `extra_params` / Defaults |
|---|---|---|---|---|---|
| `wan22-ti2v-5b` (`wan22-5b`, `wan-ti2v`) | `Apache2` | **`4k + 1`** (`81`, `121` @ 24 fps) | Multiples of **16 px** (`1280×704` / `704×1280`) | Silent | `flow_shift=5.0` (720p) / `12.0` (480p), `guidance_scale=4.5` |
| `wan22-t2v-a14b` (`wan22-t2v`) | `Apache2` | **`4k + 1`** | **16 px** (`1280×704` / `704×1280`) | Silent | MoE `boundary_ratio=0.875`, `guidance_scale=4.5` |
| `wan22-i2v-a14b` (`wan22-i2v`) | `Apache2` | **`4k + 1`** | **16 px** (`1280×704` / `704×1280`) | Silent | MoE `boundary_ratio=0.875`, `guidance_scale=4.5` |
| `wan-vace-14b` (`vace`, `wan-vace`) | `Apache2` | **`4k + 1`** | **16 px** (`1280×704` / `704×1280`) | Silent | Control video + mask + ref image conditioning (`Wan22VACEPipeline`) |
| `ltx-2.5` (`ltx25`, `ltx`) | `IndieSafe` | **`8k + 1`** (auto-snap when overridden; omit `num_frames` to let `duration_head` size dynamically) | **32 px** (1-stage `960×544`) / **64 px** (2-stage `1920×1088`) | **48 kHz stereo** | Distilled schedule (`8` steps 1-stage, `8+3` 2-stage), `CFG=1.0`, 1 image auto-selects I2V |
| `wan-animate-2` (`animate2`) | `Apache2` | **`4k + 1`** | **16 px** | Silent | Dedicated `:8817` `diffusers` sidecar (`Wan2.2-Animate-2-14B`, 10-step distilled `CFG=1.0`) |
| `minimax-h3-omni` (`h3-omni`) | `CustomRestricted` | **`17k + 5`** (`24 fps`, `4–15s`) | **32 px** (`1344×768`, `1536×672`, `768×1344`) | **32 kHz stereo** | `CFG=1.0`, `8` steps, optional `MiniMax-H3-Fun-Controlnet-Union` mode |

---

## 3. Phase 2 — Visual Forge Mk2 5-Pass Bridge (`ControlConditioning` + `visual_bridge.rs`)

`crates/visual-engine/src/passes.rs` ALREADY emits `beauty.mp4`, `beauty_alpha.webm` (VP9 alpha), `edges.mp4` (Sobel), `depth.mp4` (Z-map), and `flow.mp4` (Lucas-Kanade HSV).

1. **Unified `ControlConditioning` struct (`types.rs` / `client.rs`):**
   - `control_type`: `Canny | Edges | Depth | Flow | Pose | Inpaint`
   - `control_reference`: `MediaRef` (`library:{job_id}` pointing to Visual Forge Mk2 pass or Blender guide)
   - `source_reference`: `Option<MediaRef>` (e.g., `beauty.mp4` for V2V restyle/inpaint)
   - `mask_reference`: `Option<MediaRef>` (static PNG or `beauty_alpha.webm`)
   - `control_context_scale`: `Option<f32>` (default `1.0`)
2. **`crates/imaginarium-core/src/visual_bridge.rs` (Pure-Rust `ffmpeg` pass-prep):**
   - **Nearest-neighbor / frame-select 60 fps → 24 fps downsampler** for `edges` and `depth` (prevents optical blending from smearing crisp Sobel lines or Z-depth silhouettes!).
   - **Alpha-to-binary-luma mask extractor:** Automatically converts `beauty_alpha.webm` (`yuva420p`) into an opaque `yuv420p` white=regenerate / black=preserve mask video whenever attached to `mask_reference`.
   - **Dimension aligner:** Pads/scales control passes to exact model canvas alignment (`16` / `32` / `64` px).
3. **Multipart Wire Mapping (`vllm_omni.rs`):**
   - Sends `control_reference`, `source_reference`, and `mask_reference` multipart binary parts + `extra_params.control_type` / `control_context_scale` to both `Wan22VACEPipeline` (`wan-vace-14b`) and `MiniMax-H3-Fun-Controlnet-Union` (`minimax-h3-omni`).

---

## 4. Phase 3 — Apache-2.0 Full-Body Dance & Character Transfer (`Wan2.2-Animate-2-14B`)

- **Rust HTTP Client (`wan_animate.rs`):** Posts `reference_image` + `driving_video` + objective prompt (`steps=10`, `guidance_scale=1.0`, `seed`) to `IMAGINARIUM_WAN_ANIMATE_URL` (default `http://127.0.0.1:8817`) and saves MP4 straight into `library:{job_id}`.
- **Prompt Linter (`validate_wan_animate_prompt` in `models.rs`):** Enforces/warns on the decoupled zero-action two-part format (`Character appearance description: ...` + `Background description: ...` with no conflicting motion/camera verbs fighting the driving choreography video).
- **Turnkey Sidecar & Vast.ai Launchers (`scripts/`):**
  - `scripts/vast_open_video.sh` — Turnkey Vast.ai launcher for `wan22-ti2v-5b`, `wan22-t2v-a14b`, `wan22-i2v-a14b`, `wan-vace-14b`, and `ltx25-distilled` (`--exclude "transformer_full/*"` → 72 GB instead of 110 GB!) over `vLLM-Omni` on `:8813` (plus documented `ApexRouter-RS` recipe definitions for future `ApexRouter-RS` integration).
  - `scripts/wan_animate2_server.py` — Thin FastAPI `:8817` sidecar for `Wan-AI/Wan2.2-Animate-2-14B` (10-step distilled, `CFG=1.0`).

---

## 5. Phase 4 — Power-User Extensions & Web UI (Shipped)

1. **`vLLM-Omni` H3 `timeline_guides` (`types.rs` / `minimax_omni.rs` / HTTP / MCP / CLI):** Beat-pinned keyframe anchors (`frame_index`, `upload_index`, up to 8 entries / 16 uploads, `timeline_guide_quality: "lossless"`, CLI `--timeline-guide frame:upload`) serialized into `extra_params` for `FastH3-Omni`.
2. **Multi-Model Single-Rig Hot-Swap (`scripts/vast_open_video.sh` + 2s TTL `/v1/models` discovery):** `prefetch <r1> <r2> ...`, `switch <recipe>`, `list`, plus gated `h3-regen-2k` (`CustomRestricted`, 2× H200 SP2 warning) so multiple weights stay cached on one big-disk Vast.ai rig with ~20s VRAM swaps and zero `imaginarium serve` restarts.
3. **Browser Studio UI (`ui-web/src/components/VideoStudio.vue`):** 1-click `LicenseTier` filter bar, all 6 open video models, Visual Forge 5-Pass `ControlBridge` panel, and `Wan2.2-Animate-2` decoupled prompt template helper.
4. **Closed-Loop Music Video Skill Recipe (`.agents/skills/imaginarium-music-video/SKILL.md` + `models-and-params.md` + `open-video-models.md`):** Documented end-to-end **Audio Forge Mk2 → Visual Forge Mk2 5-Pass → Wan-VACE / Wan 2.2 / LTX-2.5 / Wan2.2-Animate-2 → `craft_video` → Screening Room v2** loop.

---

## 6. Verification Gates

- `cargo fmt --check`
- `cargo clippy --workspace --exclude imaginarium-slint --all-targets -- -D warnings`
- `cargo test --workspace` (unit tests for `LicenseTier` filtering, `4k+1` / `8k+1` / `17k+5` cadence snapping, `16`/`32`/`64` px canvas alignment, `ControlConditioning` serialization, `visual_bridge` filtergraph builder, and `Wan2.2-Animate-2` prompt linter)
- Zero-copyleft SPDX audit across all workspace crates
- Updated `.agents/skills/imaginarium/` (`SKILL.md`, `references/models-and-params.md`, NEW `references/open-video-models.md`) & `README.md`.
