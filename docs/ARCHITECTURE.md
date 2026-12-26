# Imaginarium-RS — Architecture Plan (v3, defaults folded)
Date: 2026-07-28 (locked plan) · as-built rematch **2026-08-12** · full-tree rematch **2026-08-17** (`docs/audit/`) · Dec 2026 Gemini-era full makeover **2026-12-26** (PRs #21–#99)
Status: **SHIPPED** as a local-first, **12-crate pure `MIT OR Apache-2.0`** multi-provider studio + pure-Rust Audio Forge Mk2 DAW + Visual Forge Mk2 GPU VJ engine + pure-Rust Video-Forge H3 subsystem. Live governance: [`docs/CHARTER.md`](CHARTER.md) (`D1`–`D14`) · [`docs/gotchas.md`](gotchas.md) · [`openapi/imaginarium-v1.yaml`](../openapi/imaginarium-v1.yaml) (109 paths / 117 operations) · Audio Forge: [`docs/AUDIO_FORGE.md`](AUDIO_FORGE.md) · Visual Forge: [`docs/VISUAL_FORGE.md`](VISUAL_FORGE.md) · MCP catalog: [`docs/AGENTS.md`](AGENTS.md).

> [!NOTE]
> ### As-Built Expansion Snapshot (Dec 2026 · PRs #24–#105)
> Since the original v1 xAI/Google plan below was locked, `Imaginarium-RS` expanded into a **12-crate pure `MIT OR Apache-2.0` workspace** (`500/500` dependency crates permissive; standalone GPL `imaginarium-slint` retired in `S0` / `D3` since `../ApexOS-RS` embeds the native Slint Imagine app) with **33 registered models**, **53 MCP tools**, and **117 HTTP/SSE/WS operations**:
> - **Audio Forge Mk2 (5 zero-copyleft crates):** `audio-core`, `audio-analyze`, `audio-sample-forge` (non-destructive `SampleOp`, WSOLA BPM warp, SFZ), `audio-synths` (**21 pure-Rust synths** across Classic, `wavetable_pro`, Physical/WDF, Post-Human Tier 1 &amp; 2 + Airwindows/NAM/IR/Mastering v2 FX), and `audio-clap` (crash-isolated pure-Rust CLAP + clean-room MIT VST3 host), wired to 17 `imaginarium_forge_*` MCP tools, `/v1/audio-forge/*`, `/ws/audio/{id}`, and closed-loop `calibration_log.jsonl`. See [`docs/AUDIO_FORGE.md`](AUDIO_FORGE.md) &amp; [`docs/archive/audio-forge/`](archive/audio-forge/).
> - **Visual Forge Mk2 (3 zero-copyleft crates, PRs #67–#73, 100% MIT/Apache-2.0):** `visual-core` (DAG, `SignalBinding`, ITU-R BT.1702 Photosensitivity Governor, `DuplexCommandBus`), `visual-engine` (shared `wgpu 30` + `naga 30` + `vello 0.12`, 4 MIT WGSL presets, dual-backend WGSL/WebGL2 browser shader bundler running smoothly on Pi-5, pure-Rust ISF v2.0 transpiler, 4 Post-Human `SynthAnatomy` modes, simultaneous 5-pass AI Video Bridge, GPU Evolutionary Look Discovery), and `visual-io` (OSC, Art-Net 4 DMX512, sACN E1.31, WLED DDP, CI-safe MIDI + optional `midir`, LAN TV Stage + feature-gated OMT/Syphon/Spout2) — wired to 10 `imaginarium_visual_*` MCP tools, `/v1/visual-forge/*`, `/ws/visual/{id}`, and Vue 3 VJ Deck (`/#/vj/:id`, `/#/vj/stage/:id`). See [`docs/VISUAL_FORGE.md`](VISUAL_FORGE.md).
> - **Open-Weight Commercial Audio Studio (`$0` API):** `minimax-music-3` (`:8814`), `ace-music-v1-flash` (`:23765`, 48 kHz up to 10 min), `acestep-1.5` / `1.5-xl` (`:8815`), and `stable-audio-3` (`:8816`, CPU-capable SFX + GPU film scores).
> - **MiniMax H3 (`fal.ai` + Self-Hosted `vLLM-Omni 0.34+` on `:8813`), Pure-Rust `Video-Forge` &amp; 3-Stage Hybrid Musical Engine:** Unbroken stanza `lipsync_blocks`, `H3-Context-IR` linter, `FastH3` auto-model, pure-Rust `.safetensors` H3 LoRA surgeon &amp; rank-concatenated composer (`208` DiT/refiner targets), `5+17k` / `40 Hz` timeline &amp; sigma planner, 5-mode `(1,4,4,4,4)` audio-reactive envelope, `O(W*H)` 2D EDT spatial mask profiler, SQLite-cached Gemini `FFLF`/`Img2Vid` auto-prompt batching, and `[S_i] ⇄ [B_k]` multi-clip chain projects with 4 seam-bridging strategies (`endpoint_fl2va`, `continue_from_chain`, `timeline_guide_clips`, `latent_mask_seam`) &amp; non-cascading Screening Room selective rerolls (`imaginarium_video_forge`, `/v1/video-forge/*`, `imaginarium video-forge`).
> - **Local Craft &amp; 3-Tier Video Quality Gate:** Headless **Blender 5.2** (with articulated `subject_proxy` dance/DJ choreographies), offline animated **SVG** motion graphics, `craft_video` (`auto_pad_xfade`, 32 audio tracks, 32 overlays, musical-event FX), **`imaginarium_video_qa`** (Tier-0 pure-Rust optical flow + Tier-1 V-JEPA 2 sidecar + Tier-2 VLM), and zero-login RFC1918 **LAN Screening Room** (`/#/screening/{id}`, SSE live updates, synced A/B compare).

Repo target: `~/Projects/Imaginarium-RS` (GH: `buckster123/Imaginarium-RS`)
CLI bin: `imaginarium` only (no short alias in v1)

---

## 0. Locked decisions

| # | Decision | Lock |
|---|---|---|
| 1 | Name | **Imaginarium-RS** — avoid bare “imagine”/“grok-imagine” branding |
| 2 | Language | **Rust workspace** |
| 3 | OAuth | **Defer** until after MCP MVP (BYOK only in v1) |
| 4 | UI | **Dual surface**: (A) zero-dep **Vue 3** browser SPA embedded by API node, (B) native **Slint** app (winit + linuxkms) |
| 4b | Licenses | **Core/cli/mcp/server = MIT OR Apache-2.0**; **`imaginarium-slint` = GPL-3.0** (clean separation) |
| 5 | Persistence | **Local-first auto-download**; xAI Files / public_url = **opt-in** profile |
| 6 | Server | **LAN + bearer token** multi-node; fat node holds key + library |
| 6b | Default bind | **`127.0.0.1:8791`**; non-loopback (`0.0.0.0` / LAN IP) only via explicit flag, and **requires** token |
| 6c | Job IDs | **Local `job_id` (ULID) always primary**; upstream `request_id` secondary field |
| 7 | Next step | **Andre read-over of this plan**, then Phase 0+1 scaffold on go |

---

## 1. Goal

Fully standalone creative studio toolkit for the xAI Imagine API (image + video), usable by:

- Agents via **MCP** (stdio) and/or **HTTP API**
- Humans via **browser UI** (no install on client) and **native Slint app**
- Multi-node home/lab meshes: one Imaginarium node holds the xAI key + disk cache; others call it with a LAN token

Not a Hermes plugin. Hermes is a client, same as Claude Code / custom systems.

Primary auth to xAI: **BYOK `XAI_API_KEY`** (or key held only on the server node).
Optional later: SuperGrok OAuth (experimental, tier-gated) — out of v1 scope.

---

## 2. Upstream Provider Surfaces (source of truth, Dec 2026)

Routed through the async `MediaProvider` trait + lazy `ProviderRouter` (`crates/imaginarium-core/src/provider.rs`):

- **xAI Imagine (`XAI_API_KEY`):** `https://api.x.ai/v1` · `Authorization: Bearer $XAI_API_KEY`
- **Google Gemini Interactions (`GEMINI_API_KEY` / `GOOGLE_API_KEY`):** `https://generativelanguage.googleapis.com/v1beta/interactions` · `x-goog-api-key: $GEMINI_API_KEY` + `Api-Revision: 2026-05-20` *(Veo 3.1 Preview was shut down Oct 22, 2026; live GA replacements are `gemini-omni-1.2-flash` + Nano Banana models on Interactions)*

### 2.1 Endpoints

| Provider | Op | Method | Path | Sync? |
|---|---|---|---|---|
| xAI | Image generate | POST | `/v1/images/generations` | sync |
| xAI | Image edit (1–5 on 2.0, 1–3 on 1.x) | POST | `/v1/images/edits` | sync |
| xAI | Video generate (T2V/I2V/R2V/pinned) | POST | `/v1/videos/generations` | async → `request_id` |
| xAI | Video edit | POST | `/v1/videos/edits` | async |
| xAI | Video extend | POST | `/v1/videos/extensions` | async |
| xAI | Video poll | GET | `/v1/videos/{request_id}` | — |
| Google | Image / Video generate, edit, extend | POST | `/v1beta/interactions` | sync or `background: true` → `id` |
| Google | Interaction poll | GET | `/v1beta/interactions/{id}` | — |

### 2.2 Models (10 shipped)

| Model | Provider | Modes | Notes |
|---|---|---|---|
| `grok-imagine-image` | `xai` | T2I, edit (3) | Fast / cheaper ($0.02) |
| `grok-imagine-image-quality` | `xai` | T2I, edit (3) | Retired Nov 2, 2026 (redirects to `2.0` `quality=low`) |
| `grok-imagine-image-2.0` | `xai` | T2I, edit (**5**) | `1k`/`1.5k`/`2k`, `21:9` & `5:2`, `quality=low\|medium` ($0.04) |
| `grok-imagine-video` | `xai` | T2V, I2V, R2V (7 refs, 10s), edit, extend | Legacy; max `720p`; no voices or pinned frames ($0.05–$0.07/s) |
| `grok-imagine-video-1.5` | `xai` | T2V, I2V, R2V, **`last_frame`**, **4 `keyframes`** | Default generate. Up to **14** `reference_images` + **3** preset voices, all combinable; `1080p` solo T2V/I2V, `720p` w/ refs/pins ($0.08/$0.14/$0.25/s) |
| `grok-imagine-video-1.5-lite` | `xai` | T2V, I2V | Budget 1–15s, `480p`/`720p`/`1080p` (upscaled), native speech, no refs/pins ($0.02/$0.03/$0.14/s) |
| `gemini-nano-banana-2.1` | `google` | T2I, edit (**14**) | Workhorse Gemini image, `1k`/`2k`/`4k` ($0.04) |
| `gemini-3.1-flash-lite-image` | `google` | T2I, edit (3) | Fast/budget Gemini image, `1k`/`2k` ($0.02) |
| `gemini-3-pro-image` | `google` | T2I, edit (**14**) | Premium Gemini image, `1k`/`2k`/`4k` ($0.08) |
| `gemini-omni-1.2-flash` | `google` | T2V, I2V, first+last (3–10s), R2V (6), edit, extend | Live GA Gemini video, 3–15s, `360p`/`720p`/`1080p`/`4k`, native audio (~$0.05–$0.25/s) |

### 2.3 Parameter rules (encoded in `models.rs` capability matrix)

**Images**
- `prompt`, `model`, `n` (1–10), `aspect_ratio` (incl. `21:9`, `5:2`, `auto`, phone ratios), `resolution` (`1k`|`1.5k`|`2k`|`4k`, gated per model max)
- `quality`: `low` | `medium` — **Image 2.0 only** (omit for upstream default `medium`)
- edits: up to **14** source images on Google Nano Banana 3 / 2.1 / Pro / Lite, **5** on xAI Image 2.0, **3** on xAI 1.x

**Video**
- **Video 1.5 (`grok-imagine-video-1.5`):** freely combines `image` (`<IMAGE_0>`), `last_frame`, up to **4** `keyframes` (`0 < timestamp_s < duration`, distinct slots on the `1/3s` grid), up to **14** `reference_images`, and up to **3** preset `voice_id`s (`reference_audios`). `prompt` is optional whenever any frame is pinned. `1080p` is solo T2V/I2V only; refs/voices/pinned extras cap at `720p`.
- **Video 1.5 Lite (`grok-imagine-video-1.5-lite`):** T2V and I2V only (1–15s, 480p/720p/1080p); rejects refs/voices/pinned frames/edit/extend.
- **Legacy `grok-imagine-video`:** mutual exclusion between `image` and `reference_images`; R2V capped at 7 images & 10s; edit & extend (2–10s, default 6s, out-of-range rejected).
- **Google `gemini-omni-1.2-flash`:** 3–15s (3–10s for first+last frame interpolation and video extend), up to 6 `reference_images`, `360p`/`720p`/`1080p`/`4k` (rejects `480p`), no mid-video `keyframes` or xAI `reference_audios`.
- AR: `1:1`, `16:9`, `9:16`, `4:3`, `3:4`, `3:2`, `2:3`, `21:9`, `5:2`
- `GET /v1/jobs/{id}` polls upstream once for a non-terminal video (so `no_wait` works over HTTP / MCP proxy)
- assets: `content_url=/v1/library/{id}/content[?i=N]` only when a local file landed; `auto_download` miss is `Done` + `ok=false` + `error_type=download`.

Docs: https://docs.grok.com/developers/model-capabilities/video/overview · https://ai.google.dev/gemini-api/docs/omni

---

## 3. Auth model (two layers)

### 3.1 Upstream (Imaginarium → xAI)

| Mode | v1 | Notes |
|---|---|---|
| API key env / config / keyring | **yes** | `XAI_API_KEY` or config |
| Per-request pass-through header | **yes** | `X-XAI-Key` from trusted LAN clients overrides server default (optional policy) |
| OAuth SuperGrok | **no (v1)** | P2+ experimental |

Server policy knobs:
- `upstream.key_source = server | client | either`
- Default for multi-node mesh: **server holds key** so edge nodes never see it

### 3.2 Downstream (agents/UI/nodes → Imaginarium)

LAN bearer token auth (matches your mesh pairing pattern):

```
Authorization: Bearer <IMAGINARIUM_TOKEN>
# or
X-Imaginarium-Token: <token>
```

- Generate on first `imaginarium serve` / `imaginarium token create`
- Store hash at rest (argon2/blake3); show plaintext once
- Multiple tokens with labels + scopes later (`image:write`, `video:write`, `admin`)
- Localhost may allow tokenless in dev (`--allow-localhost-no-auth`) — **off** when binding non-loopback
- TLS optional later (or rely on mesh/tailscale/wireguard); v1 = HTTP over trusted LAN is OK if documented

### 3.3 TOS posture

- BYOK / server-held API key = clean official path
- Tool is a client of xAI API; user responsible for xAI usage policy
- Do not market as “unofficial SuperGrok unlock”
- OAuth (if ever): local single-user only, feature-flagged, big warnings

---

## 4. Persistence strategy (local-first)

### Default profile: `local`

1. Call xAI with normal response URLs (no `storage_options`)
2. On success, **immediately download** media to local library
3. Return **local paths + original ephemeral URL** (URL may die; path is canonical)
4. Job DB records paths, prompts, params, costs, upstream ids

Library layout:
```
$IMAGINARIUM_HOME/              # default ~/.local/share/imaginarium
  config.toml
  tokens.db                     # or sqlite all-in-one
  imaginarium.db                # jobs, assets metadata
  library/
    2026/07/28/
      <job_id>/
        meta.json
        prompt.txt
        00.png | 00.mp4
        thumb.webp              # optional
  cache/                        # temp downloads / uploads
```

### Optional profile: `xai_files`

- Set `storage_options` (private and/or public_url)
- Useful when:
  - chaining edit/extend across nodes without re-uploading bytes
  - sharing a stable URL outside the LAN
- Still **also** local-download by default (belt + suspenders)
- Explicit CLI/UI toggle; never silent

### Optional profile: `direct_upload`

- Client/edge uploads bytes to the **Imaginarium node** (`POST /v1/library/upload`)
- Node may base64/data-URI or re-host for xAI
- Edge never needs public ingress for media

**Principle:** drop cloud deps where possible; cloud is a selectable power tool.

---

## 5. Multi-node topology

```
┌─────────────────────────────┐
│  Imaginarium NODE (fat)     │
│  - XAI_API_KEY              │
│  - disk library             │
│  - axum :8791               │
│  - MCP stdio (local agents) │
│  - browser UI static        │
└────────────▲────────────────┘
             │ LAN + bearer token
    ┌────────┼────────┬──────────────┐
    │        │        │              │
 Hermes   Edge-Pi   Claude     Slint desktop
 (MCP     (HTTP     (HTTP      (HTTP client
  local    API)      API)       to node)
  or HTTP)
```

Roles:
- **Node**: runs `imaginarium serve`
- **Client CLI**: `imaginarium --remote https://node:8791 --token … video gen …`
- **Native app**: Slint talks HTTP to local or remote node
- **Browser**: opens `http://node:8791/` — zero client install
- **MCP on edge**: either
  - (preferred) run MCP on fat node, agents connect remotely if MCP-HTTP enabled, **or**
  - edge MCP is a thin proxy forwarding to node HTTP API (no xAI key on edge)

MCP-HTTP (streamable HTTP) is valuable for multi-node; stdio remains default for single-machine Hermes.

---

## 6. UI strategy (dual surface)

You asked for: dependency-free browser **and** Slint (winit + kms). That’s the right split.

### 6.1 Browser UI — “zero dep client”

**Goal:** any machine on the LAN with a browser can operate the studio. No npm on the client.

**Locked call:** Browser = **embedded Vue 3 SPA** (Vite build → `rust-embed` into server). Slint stays **native only**. Shared design tokens where practical, but **not** one codebase forced into both.

Rejected alternatives (kept for archaeology):
- HTMX/SSR — viable fallback if SPA build ever becomes painful; not v1
- Slint → WASM — not primary web path (poor general-web fit; weak `<video>`/DOM UX)

Browser must work as pure static files against the API (CORS + token in sessionStorage / header). Features:

1. Image studio (prompt, model, AR, res, n, multi-ref drop)
2. Video studio (mode tabs: T2V / I2V / R2V / Edit / Extend)
3. Job board (live SSE/WS status, cost, download, chain actions)
4. Library browser (local assets on the node)
5. Settings (only what token scope allows; admin token for key/token mgmt)

Auth UX: paste LAN token once; stored in sessionStorage (not localStorage by default).

### 6.2 Native Slint app — “app-windows”

Backends:
- **winit** — desktop (Wayland/X11/Windows/macOS)
- **linuxkms** — direct KMS/DRM embedded / appliance / no display server (your Pi/kiosk path)

App modes:
- **Connected**: HTTP client to `imaginarium serve` (local or remote). Thin UI. Preferred.
- **Embedded runtime** (optional later): link `imaginarium-core` in-process for single-binary offline-ish workstation (still needs network to xAI)

Slint strengths here:
- Real native windowing, keyboard, file dialogs
- KMS for headless-display appliances
- Rust-native event loop alongside async jobs

Slint cautions:
- App crate is **GPL-3.0** (locked); headless stack stays MIT/Apache — see §0 / `docs/LICENSING.md`
- Media playback: prefer shell-open / external player / `ffmpeg` thumbnails rather than in-widget GPU video on day one
- Don’t use (and we won’t use) Slint-WASM as the browser strategy

**License (locked):**
- `imaginarium-core`, `imaginarium-cli`, `imaginarium-mcp`, `imaginarium-server`, and server-embedded `ui-web` assets: **MIT OR Apache-2.0** (dual)
- `imaginarium-slint` (native app only): **GPL-3.0**
- Distributors can ship headless node binaries under permissive terms; shipping `imaginarium-app` means GPL obligations for that binary
- egui/iced is a parachute only if Slint becomes untenable — not planned

### 6.3 UI feature parity matrix

| Feature | Browser | Slint | CLI | MCP |
|---|---|---|---|---|
| Image gen/edit | yes | yes | yes | yes |
| All video modes | yes | yes | yes | yes |
| Job live status | SSE | poll/async | wait/status | status/wait |
| Library browse | yes | yes | ls | list tools |
| Token admin | yes (admin) | yes | yes | limited |
| KMS / no compositor | no | **yes** | n/a | n/a |
| Zero install client | **yes** | no | binary | binary |

---

## 7. Crate architecture

```
Imaginarium-RS/
├── Cargo.toml                          # workspace
├── crates/
│   ├── imaginarium-core/               # MIT/Apache — pure logic
│   │   ├── provider.rs                 # MediaProvider trait + lazy ProviderRouter
│   │   ├── client.rs                   # xAI Imagine HTTP client
│   │   ├── google.rs                   # Google Gemini Interactions client (NB3, Omni)
│   │   ├── fal.rs                      # fal.ai MiniMax H3 client (lipsync, max, turbo)
│   │   ├── minimax_omni.rs             # self-hosted zero-ComfyUI vLLM-Omni client (:8813)
│   │   ├── models.rs                   # 19-model catalog + capability matrix
│   │   ├── audio_analysis.rs           # Stage-1 pure-Rust FFT BPM/downbeats/stereo VAD + Stage-3 fusion
│   │   ├── audio_semantic.rs           # Stage-2 Gemini Native-Audio Musical Director (gemini-4-neon)
│   │   ├── blender.rs                  # optional local Blender 4.2+/5.2 LTS 3D engine ($0)
│   │   ├── speech.rs                   # multi-provider TTS (Gemini 3.8, Grok, Local Kokoro/Pocket)
│   │   ├── craft_video.rs              # local ffmpeg timeline (96 segs, default_transition, audio_tracks, loudnorm)
│   │   ├── library.rs                  # local asset store + library:{job_id} resolver
│   │   ├── jobs.rs                     # sqlite job records
│   │   ├── estimate.rs                 # resolution-aware cost estimator
│   │   ├── rate_limit.rs               # per-identity paid-request token bucket
│   │   ├── tokens.rs                   # LAN bearer token auth
│   │   └── config.rs                   # xAI + Google + fal + vLLM-Omni + Blender + limits config
│   ├── imaginarium-server/             # axum — API + static browser UI + SSE
│   ├── imaginarium-mcp/                # stdio MCP (+ optional HTTP MCP feature)
│   ├── imaginarium-cli/                # clap binary `imaginarium`
│   └── imaginarium-slint/              # native app (winit + kms features)
├── ui-web/                             # Vue 3 + Vite SPA → dist embedded by server
├── openapi/imaginarium-v1.yaml
├── docs/
│   ├── ARCHITECTURE.md
│   ├── MULTI_NODE.md
│   ├── AGENTS.md                       # Hermes/Claude snippets
│   └── LICENSING.md                    # MIT/Apache core vs GPL Slint app
├── fixtures/                           # wiremock JSON from docs
└── README.md
```

### 7.1 Binary entrypoints

| Binary | Role |
|---|---|
| `imaginarium` | CLI + `mcp` + `serve` subcommands (fat binary OK) |
| `imaginarium-app` | Slint native (separate so headless servers don’t pull GUI deps) |

Features on CLI binary:
- default: cli + mcp + serve
- `serve` pulls axum + embedded web
- GUI never required on a headless node

### 7.2 CLI sketch

```bash
imaginarium config init
imaginarium config set upstream.api_key-stdin
imaginarium token create --label hermes-krkn

# default: loopback only (token optional in pure local dev if --allow-localhost-no-auth)
imaginarium serve
# => http://127.0.0.1:8791

# multi-node / LAN: explicit bind + token required
imaginarium serve --bind 0.0.0.0:8791
# refuses to start without at least one token configured

imaginarium image gen -p "..." --model quality --ar 16:9 -n 4
imaginarium image edit --image ./a.png -p "noir"
imaginarium video gen -p "..." --duration 10 --res 720p
imaginarium video i2v --image ./s.png -p "..." --model 1.5 --res 1080p
imaginarium video ref --ref a.png --ref b.png -p "..."
imaginarium video edit --video ./v.mp4 -p "..."
imaginarium video extend --video ./v.mp4 --duration 6 -p "..."
imaginarium video status <job_id>
imaginarium video wait <job_id>
imaginarium library ls
imaginarium library open <job_id>
imaginarium jobs ls
imaginarium mcp
imaginarium mcp --proxy http://fat-node:8791   # edge thin MCP
```

Remote mode:
```bash
export IMAGINARIUM_URL=http://192.168.0.10:8791
export IMAGINARIUM_TOKEN=...
imaginarium video gen -p "..."    # hits remote node, no local xAI key
```

---

## 8. HTTP API (node)

Versioned under `/v1`. **`openapi/imaginarium-v1.yaml` is the shipped-route source of truth** (rematched 2026-08-12). The sketch in §8.1 is the original design — some entries (SSE `/v1/jobs/{id}/events`, library list/get/delete/upload, `GET /v1/videos/{id}` poll) are **not yet implemented**; see the "Not in v1" note in `docs/APEXOS_IMAGINARIUM.md`. Per-token paid-request rate limits **are** shipped (`[limits] paid_rpm` / `paid_burst`, HTTP 429).

### 8.1 Core

```
GET  /health
GET  /v1/models
POST /v1/estimate

POST /v1/images/generations
POST /v1/images/edits

POST /v1/videos/generations
POST /v1/videos/edits
POST /v1/videos/extensions
GET  /v1/videos/{upstream_or_local_id}
POST /v1/videos/{id}/wait

GET  /v1/jobs
GET  /v1/jobs/{id}
GET  /v1/jobs/{id}/events          # SSE

GET  /v1/library
POST /v1/library/upload
GET  /v1/library/{id}
GET  /v1/library/{id}/content      # bytes
DELETE /v1/library/{id}

POST /v1/tokens                    # admin
GET  /v1/tokens
DELETE /v1/tokens/{id}
```

### 8.2 Response shape (stable for agents)

```json
{
  "ok": true,
  "job_id": "job_...",
  "upstream_request_id": "..." ,
  "status": "done",
  "mode": "image_generate",
  "model": "grok-imagine-image",
  "assets": [
    {
      "id": "asset_...",
      "kind": "image",
      "local_path": "/home/.../library/.../00.png",
      "content_url": "/v1/library/asset_.../content",
      "upstream_url": "https://imgen.x.ai/...",
      "file_id": null,
      "public_url": null
    }
  ],
  "usage": { "estimated_usd": 0.02, "upstream_ticks": null },
  "error": null
}
```

Rules:
- Never inline multi-MB base64 into JSON for agents
- Set `content_url` **only when a local file landed** (`/v1/library/{job_id}/content[?i=N]`). Download miss → `Done` + `ok=false` + `error_type=download`, `content_url` null — caller can still try `upstream_url`
- `local_path` only meaningful on the node filesystem (omit or null for remote clients)

---

## 9. MCP tool surface

Granular tools (better for LLMs than one mega-tool):

| Tool | Notes |
|---|---|
| `imaginarium_models` | 19-model capability matrix (xAI + Google + `fal.ai` H3 + self-hosted `vLLM-Omni` + Local TTS) + live provider statuses |
| `imaginarium_estimate` | cost before spend (resolution-aware up to `8k`) |
| `imaginarium_image_generate` | xAI (`image`/`2.0`) + Google (`nb3`/`nb-2.1`/`nb-lite`/`nb-pro`; `transparent`, `svg`, `continue_job`) |
| `imaginarium_image_edit` | up to 14 images (Google), 5 (xAI 2.0), 3 (xAI 1.x); NB3 hard binary `mask`; `library:{job_id}` preferred |
| `imaginarium_image_decompose` | NB3 multi-layer scene decomposition (`#0` BG + `#1..#N` RGBA cutouts) |
| `imaginarium_image_upscale` | NB3 direct `2k`/`4k`/`8k` super-resolution (preserves alpha) |
| `imaginarium_video_generate` | `1.5`, `1.5-lite`, `omni`, `minimax-h3-lipsync`, `minimax-h3-max`, `minimax-h3-turbo`, `minimax-h3-omni`, `video` |
| `imaginarium_video_edit` | V2V restyle (`video` ≤8.4s or Google `omni`) |
| `imaginarium_video_extend` | `video` (2–10s) or Google `omni` (3–10s) |
| `imaginarium_craft_blender` | local `$0` Blender 5.2 (`parallax_3d`, `motion_guide`, `audio_reactive`, `emblem_3d`) |
| `imaginarium_import_media` | import local MP3/WAV/PNG/MP4 or base64 into `library:{job_id}` (free) |
| `imaginarium_speech_generate` | Google 3.8 TTS, Grok TTS, or free Local Kokoro/Pocket-TTS → `library:{job_id}` |
| `imaginarium_analyze_audio` | 3-Stage Hybrid Musical Engine: offline DSP + stereo VAD (free) + optional `semantic: true` (`gemini-4-neon` `lipsync_blocks`) |
| `imaginarium_slice_audio` | sample-accurate `ffmpeg` audio window slice → `library:{job_id}` WAV/MP3 (free) |
| `imaginarium_extract_frame` | lossless PNG frame (`first`/`last`/`timestamp_s`) → `library:{job_id}` (free) |
| `imaginarium_craft_video` | local ffmpeg assembly (96 segs, `style.default_transition`, `audio_tracks`, RGBA `image_overlays`, EBU R128 `loudnorm`, free) |
| `imaginarium_job_status` | non-blocking; HTTP GET also polls pending video |
| `imaginarium_job_wait` | blocking w/ timeout (`ping` / `tools/list` stay live) |
| `imaginarium_jobs_list` | recent local jobs (capped at 100) |

Long video: agents should `generate` → poll `job_status` unless client timeout ≥ 600s.

Hermes snippet:
```yaml
mcp_servers:
  imaginarium:
    command: imaginarium
    args: [mcp]
    env:
      XAI_API_KEY: ${XAI_API_KEY}          # local node
      # or:
      # IMAGINARIUM_URL: http://192.168.0.10:8791
      # IMAGINARIUM_TOKEN: ${IMAGINARIUM_TOKEN}
    timeout: 600
```

Edge thin MCP:
```yaml
args: [mcp, --proxy, http://192.168.0.10:8791]
env:
  IMAGINARIUM_TOKEN: ...
```

---

## 10. Capability matrix (single source of truth)

Implemented once in `imaginarium-core::models`, consumed by CLI/API/MCP/UI.

| Model | Provider | T2I | Edit img | T2V | I2V | R2V | Pinned | Edit vid | Extend | Max res |
|---|---|---|---|---|---|---|---|---|---|---|
| `grok-imagine-image` | xai | ✓ | ✓ (3) | | | | | | | `2k` |
| `grok-imagine-image-quality` | xai | ✓ | ✓ (3) | | | | | | | `2k` |
| `grok-imagine-image-2.0` | xai | ✓ | ✓ (5) | | | | | | | `2k` |
| `grok-imagine-video` | xai | | | ✓ | ✓ | ✓ (7) | | ✓ | ✓ | `720p` |
| `grok-imagine-video-1.5` | xai | | | ✓ | ✓ | ✓ (14) | ✓ (`last_frame` + 4 `keyframes`) | | | **`1080p`** (`720p` w/ refs/pins) |
| `grok-imagine-video-1.5-lite` | xai | | | ✓ | ✓ | | | | | `1080p` (upscaled) |
| `gemini-nano-banana-2.1` | google | ✓ | ✓ (14) | | | | | | | **`4k`** |
| `gemini-3.1-flash-lite-image` | google | ✓ | ✓ (3) | | | | | | | `2k` |
| `gemini-3-pro-image` | google | ✓ | ✓ (14) | | | | | | | **`4k`** |
| `gemini-omni-1.2-flash` | google | | | ✓ | ✓ | ✓ (6) | ✓ (`last_frame`) | ✓ | ✓ | **`4k`** |

Generate modes default to `grok-imagine-video-1.5`. Edit/extend default to legacy `grok-imagine-video` unless a Google model (`omni`) is selected.

Reject early with structured error:
`{ ok:false, error_type:"invalid_mode", message:"1080p is not supported with reference_images, reference_audios, last_frame, or keyframes on xAI (max 720p)" }`

Images: `validate_image` rejects a video model, unknown AR, unknown/over-cap resolution (`1k`/`1.5k`/`2k`/`4k`), `n` outside 1–10, `quality` off 2.0, and edit source-count vs `max_source_images`.

---

## 11. Security

- Non-loopback bind ⇒ token required (hard error if none configured)
- Default listen: `127.0.0.1:8791`; LAN requires explicit `--bind 0.0.0.0:8791` (or interface IP)
- Admin routes (token mint, upstream-key presence) need admin-scoped token
- Upstream xAI key never returned by API
- Path traversal guard on library (safe asset-id; remote callers cannot pass bare paths)
- Optional spend caps in config (`[limits] max_usd_per_job`, `max_usd_per_day`; omit or `0` = off). Estimated USD is checked **before** the upstream POST. Daily sum is pending+running+done jobs.
- Per-token **paid-request** token bucket (`[limits] paid_rpm` default 30, `paid_burst` default 10; `paid_rpm = 0` = off). Keys: `minted:{id}`, `node` (`IMAGINARIUM_TOKEN`), `local` (CLI / MCP in-process). Counts only image/video generate/edit/extend. Polls, wait, craft, import, estimate are free. HTTP 429 + `Retry-After` + `error_type=rate_limit`. Localhost bypass is not throttled. Process-local (a `serve` and a `mcp` each have their own buckets).
- Redact tokens in logs (TraceLayer is method+path only)
- CORS is not `Any` on `/v1/*`

---

## 12. Phased delivery

### Phase 0 — Scaffold
- workspace, licenses, CI (fmt/clippy/test)
- config + dirs
- static model catalog command
- OpenAPI stub

### Phase 1 — Core + CLI images (local-first)
- upstream client
- image gen/edit
- library download
- sqlite jobs
- wiremock fixtures

### Phase 2 — Video full surface
- T2V/I2V/R2V/edit/extend
- poll/wait
- auto model route
- cost estimator + `--yes` / confirm

### Phase 3 — Server + LAN auth
- axum API
- token mint/auth middleware
- SSE job events
- remote CLI mode
- library content routes

### Phase 4 — MCP
- stdio tools
- `--proxy` thin mode
- Hermes/Claude docs
- timeout guidance

### Phase 5 — Browser UI
- Vite SPA embedded
- full studio + job board + library
- token gate screen

### Phase 6 — Slint native
- winit desktop MVP (connect to node)
- job list + generate forms
- linuxkms feature flag / CI build note
- licensing doc finalized

### Phase 7 — Optional power features
- xai_files profile
- MCP-over-HTTP
- OAuth experimental
- batch API helper
- daily spend caps dashboard
- tailscale-oriented install notes

**Agent-complete MVP = end of Phase 4.**  
**Human studio MVP = end of Phase 5.**  
**Appliance/kiosk = Phase 6.**

---

## 13. Risks & mitigations

| Risk | Mitigation |
|---|---|
| Ephemeral URL expiry | local-first download always |
| MCP timeouts | status/wait split; server-side jobs |
| Mode/model illegal combos | core capability matrix |
| Agent cost runaway | estimate tool + optional `[limits]` USD caps; per-token paid-request bucket (`paid_rpm`) |
| Slint license vs MIT core | separate crate; LICENSE clarity before publish |
| Huge base64 in LLM context | content_url only; never dump b64 in MCP results |
| Edge node disk full | library LRU/quota config |
| Schema drift upstream | fixtures + `--print-curl` + version pin notes |
| Browser token theft on shared machine | sessionStorage; short-lived tokens; admin rotation |

---

## 14. Reference code (read-only)

Hermes (patterns, not dependency):
- `~/.hermes/hermes-agent/plugins/video_gen/xai/__init__.py`
- `~/.hermes/hermes-agent/plugins/image_gen/xai/__init__.py`
- `~/.hermes/hermes-agent/tools/xai_http.py`

Official:
- https://docs.x.ai/developers/model-capabilities/imagine
- https://docs.x.ai/developers/rest-api-reference/inference/videos
- https://docs.x.ai/developers/rest-api-reference/inference/images
- https://docs.x.ai/developers/model-capabilities/imagine/files

---

## 15. Locked defaults checklist (folded 2026-07-28)

| Topic | Locked choice |
|---|---|
| Slint license | GPL-3.0 app crate; MIT OR Apache-2.0 headless stack |
| Browser SPA | Vue 3 + Vite, embedded via `rust-embed` |
| Default bind | `127.0.0.1:8791`; LAN bind explicit + token mandatory |
| Binary name | `imaginarium` only (no `imgr` alias in v1) |
| Job identity | Local ULID `job_id` primary; upstream `request_id` secondary |
| Scaffold timing | **After Andre read-over + explicit go** — not before |

No product forks left open for v1. Optional later (not blockers): MCP-over-HTTP details, token scope enum exact names, OpenAPI field-level draft (can land in Phase 0/3).

---

## 16. Read-over guide

When you review, focus on:

1. Multi-node auth + “server holds key” vs pass-through `X-XAI-Key` policy
2. Local-first library paths and whether edge clients only ever see `content_url`
3. MCP tool list granularity
4. Phase order (agent MVP = Phase 4; browser = 5; Slint = 6)
5. Anything missing for your existing LAN mesh pairing model

Then say go (or mark deltas) → Phase 0+1 scaffold at `~/Projects/Imaginarium-RS`.

---

## 17. One-sentence product definition

**Imaginarium-RS** is a local-first, multi-provider Rust media studio and agent gateway for xAI Imagine and Google Gemini Interactions — CLI + 14-tool MCP + LAN-token HTTP API + pure-Rust music-video production toolkit + zero-install Vue browser UI + optional GPL Slint native/kiosk app — with upstream keys living on a fat node and assets landing on disk by default.
