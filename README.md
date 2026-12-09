<div align="center">

<img src="assets/banner.jpg" alt="Imaginarium-RS" width="100%">

<h1>Imaginarium-RS</h1>

<p><strong>A local-first, multi-provider Rust media studio &amp; agent gateway for xAI Imagine and Google Gemini Interactions.</strong><br>
One Rust workspace — CLI · MCP · LAN-token HTTP API · pure-Rust music-video assembly · zero-install browser studio · optional native app.</p>

<p>
<img alt="license" src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue">
<img alt="app license" src="https://img.shields.io/badge/native%20app-GPL--3.0-8A2BE2">
<img alt="rust" src="https://img.shields.io/badge/rust-2021-orange?logo=rust&logoColor=white">
<img alt="status" src="https://img.shields.io/badge/status-v0.1%20%C2%B7%20local--first-brightgreen">
</p>

</div>

---

> [!NOTE]
> **Bring your own keys.** Your `XAI_API_KEY` and/or `GEMINI_API_KEY` live on **one** fat node; every other surface — edge Pi, laptop, agent — reaches it over a LAN bearer token and never sees the keys. Generated media is downloaded to your **local library** by default: ephemeral upstream URLs may expire, your files won't.

## Why

**Imaginarium-RS** wraps modern image and video APIs behind a single trait-backed Rust engine (`MediaProvider` + lazy `ProviderRouter`) and pairs them with a zero-Python `ffmpeg` production toolkit:

- **agents** — 18 granular MCP tools (stdio or thin fat-node proxy) + HTTP API,
- **humans** — CLI, zero-install Vue 3 Studio+ Obsidian & Gold desktop workstation (Image, Video, **Voice**, Craft/Mask + optional **3D Scene Blender**, Visual Library Gallery, Jobs, Settings), or optional native Slint desktop/kiosk app,
- **optional local Blender 3D engine** — auto-detects Blender 4.2+ / 5.2 LTS (`$0` API spend, completely invisible when absent) for 4 declarative presets: `parallax_3d` (true 3D Z-planes from NB3 `decompose`), `motion_guide` (deterministic 3D choreography + optional `depth`/`normal` passes to feed directly into `video_edit` V2V restyling), `audio_reactive` (beat/energy-driven Chladni grids, copper filaments, orbital rings), and `emblem_3d` (metallic 3D reveals from transparent PNG/SVG),
- **music videos & short-film storytelling** — pure-Rust beat/section/downbeat audio analyzer, multi-provider TTS narration (**Google Gemini 3.8 Flash TTS**, **xAI Grok TTS**, **Local Kokoro / Pocket-TTS**), lossless frame extraction, and content-cached 96-segment `ffmpeg` timelines with beat-synced transitions, transparent RGBA `image_overlays` (2.5D parallax / watermarks), multi-track `audio_tracks` (VO + score + SFX), auto-centered `bg_box` cinema subtitles, and two-pass EBU R128 loudness mastering,
- **a home lab** — one node holds the keys + disk cache; the rest of the mesh calls it with a bearer token.

Local-first by design, honest about failure, and small enough to run on a spare board.

## Surfaces

| Surface | For | How |
|---|---|---|
| **CLI** | scripts &amp; you | `imaginarium image gen …` / `video i2v …` / `audio analyze …` |
| **MCP** | agents (Antigravity, Claude Code, Hermes, ApexOS) | stdio server (`imaginarium mcp`), or thin proxy to a fat node |
| **HTTP API** | anything on the LAN | `POST /v1/images/generations` + a bearer token |
| **Browser studio** | humans, no install | open `http://<node>:8791/`, paste a token once |
| **Native app** | desktop &amp; kiosk | Slint (`winit` + `linuxkms`) — separate GPL binary |

## Quick start

```bash
cd ~/Projects/Imaginarium-RS
cargo build --release --bin imaginarium
export XAI_API_KEY=...            # xAI Grok Imagine models
export GEMINI_API_KEY=...         # optional: Google Nano Banana & Omni 1.2 Flash

# Images (xAI Image 2.0 + Google Nano Banana 3)
imaginarium image gen       -p "Nordic stone cathedral sound sanctuary" --model 2.0 --ar 21:9 --res 1.5k
imaginarium image edit      --image library:<job_id> --image ./ref.png --model 2.0 -p "blend subject into scene"
imaginarium image gen       -p "minimalist obsidian monolith emblem" --model nb3 --transparent --res 1k
imaginarium image gen       -p "retro sci-fi synth poster with title CASTOR" --model nb3 --svg
imaginarium image edit      --image library:<opaque_id> --mask ./mask.png --model nb3 -p "glowing amber rune"
imaginarium image decompose library:<job_id> --res 1k
imaginarium image upscale   library:<job_id> --res 4k

# Video (xAI Video 1.5 + budget 1.5-lite + Google Omni 1.2 Flash)
imaginarium video gen    -p "slow dolly across misty basalt cliffs" --model 1.5-lite --duration 8 --res 720p --ar 21:9
imaginarium video i2v    --image library:<job_id> --ref library:<cast_id> --last-frame library:<end_id> \
                         --keyframe 2.5=library:<mid_id> --res 720p --duration 8 -p "camera glides around <IMAGE_1>"
imaginarium video i2v    --image ./start.png --last-frame ./end.png --model omni --duration 8 --res 1080p
imaginarium video extend --video library:<clip_id> --duration 6 -p "continue the dolly push"

# Speech / Narration TTS (Google Gemini 3.8 TTS, xAI Grok TTS, or Local Kokoro/Pocket-TTS)
imaginarium audio speak -t "The copper line is humming again." --model gemini-tts --voice Aoede --style "intimate midnight radio"
imaginarium audio speak -t "Signal locked. [pause] Ready to transmit." --model grok-tts --voice eve --lang en
imaginarium audio speak -t "Offline narration test." --model local-tts --voice af_sky

# Music-video & short-film toolkit (local, free — ffmpeg + pure Rust)
imaginarium library import ./track.mp3 --note "master audio"
imaginarium audio analyze ./track.mp3 --min-shot-s 4 --max-shot-s 10
imaginarium video extract-frame library:<clip_id> --position last

# Optional local Blender 3D engine (auto-detected Blender 4.2+ / 5.2 LTS — $0 API spend)
imaginarium blender status
imaginarium blender render --preset parallax_3d --source library:<decompose_id> --camera-move push_in --dur 8 --ar 21:9
imaginarium blender render --preset motion_guide --scene vortex_corridor --pass depth --pass normal --dur 6 --ar 21:9
imaginarium blender render --preset audio_reactive --scene chladni_grid --audio library:<audio_id> --dur 8 --ar 21:9
imaginarium blender render --preset emblem_3d --source library:<rgba_png_or_svg_id> --material brushed_copper --dur 6 --ar 21:9

# Serve the studio + API (loopback by default; LAN needs an explicit bind + token)
export IMAGINARIUM_TOKEN=$(openssl rand -hex 24)
imaginarium serve --bind 127.0.0.1:8791          # → http://127.0.0.1:8791

# MCP for agents (holds keys locally)…
imaginarium mcp
# …or a thin edge proxy that forwards to a fat node (no keys on the edge)
imaginarium mcp --proxy http://192.168.0.10:8791
```

Assets land in `~/.local/share/imaginarium/library/YYYY/MM/DD/<job_id>/` and are chainable anywhere as `library:{job_id}` (or `library:{job_id}#n` for multi-image batches).

## Models

The capability matrix lives once in `imaginarium-core::models` and drives CLI, HTTP API, MCP, and UI validation. Providers initialize lazily on first use — you only need credentials for the provider(s) you call.

### xAI Grok Imagine (`XAI_API_KEY`)

| Model | Aliases | Modes &amp; highlights | Max res | ~Cost |
|---|---|---|---|---|
| `grok-imagine-image` | `image` | T2I · edit (up to 3 sources) | `2k` | ~$0.02 / image |
| `grok-imagine-image-quality` | `quality` | Retired Nov 2, 2026 (redirects to `2.0` `quality=low`) | `2k` | ~$0.05 / image |
| `grok-imagine-image-2.0` | `2.0`, `image-2.0` | T2I · edit (up to **5** sources) · `1k`/`1.5k`/`2k` · `21:9` &amp; `5:2` · `quality=low\|medium` | `2k` | ~$0.04 / image |
| `grok-imagine-video` | `video` | Legacy T2V · I2V · R2V (7 refs, 10s) · **edit** · **extend** (2–10s) | `720p` | ~$0.05–$0.07 / s |
| `grok-imagine-video-1.5` | `1.5`, `video-1.5` | Default generate · T2V · I2V · R2V · **`last_frame`** · up to **4 `keyframes`** (1/3s grid) · up to **14 `reference_images`** + **3 preset voices**, all combinable · `21:9` &amp; `5:2` | **`1080p`** (solo T2V/I2V; `720p` w/ refs/pins) | ~$0.08 / $0.14 / $0.25 per s (480/720/1080p) |
| `grok-imagine-video-1.5-lite` | `1.5-lite`, `lite` | Budget T2V · I2V · 1–15s · native audio · `21:9` &amp; `5:2` (no refs/pins/edit/extend) | `1080p` (upscaled) | **~$0.02 / $0.03 / $0.14** per s (480/720/1080p) |

### Google Gemini Interactions (`GEMINI_API_KEY` or `GOOGLE_API_KEY`)

| Model | Aliases | Modes &amp; highlights | Max res | ~Cost |
|---|---|---|---|---|
| `gemini-nano-banana-3` | `nano-banana`, `nb3`, `nb-3`, `gemini-image`, `google-image` | **Flagship default Google image** · T2I · multi-ref edit (up to **14** refs) · **true RGBA `--transparent`** · **hard binary `--mask`** · **layer `decompose`** · **editable layered `--svg`** (live `<text>`) · **direct `upscale` (2K/4K/8K)** · `thinking_level` (`minimal`/`medium`/`high`) · Google Search grounding · stateful `--continue-job` · extreme ARs (`1:4`, `4:1`, `1:8`, `8:1`) | **`8k`** | ~$0.034 (1K) / $0.067 (2K) / $0.134 (4K) / $0.269 (8K) |
| `gemini-nano-banana-2.1` | `nano-banana-2.1`, `nb-2.1` | Previous-gen Nano Banana · T2I · multi-ref edit (up to **14** sources) · `1k`/`2k`/`4k` | **`4k`** | ~$0.04 / image |
| `gemini-3.1-flash-lite-image` | `nb-lite`, `nano-banana-lite` | Fast/budget T2I · edit (up to **14** sources) | **`4k`** | ~$0.02 / image |
| `gemini-3-pro-image` | `nb-pro`, `nano-banana-pro` | Premium T2I · high-fidelity edit (up to **14** sources) | **`4k`** | ~$0.08 / image |
| `gemini-omni-1.2-flash` | `omni`, `omni-1.2`, `google-video` | Live GA successor to Veo 3.1 Preview · T2V · I2V · first+last frame (3–10s) · up to **6** refs · **edit** · **extend** · 3–15s · `360p`/`720p`/`1080p`/`4k` | **`4k`** | ~$0.05–$0.25 / s |

## Autonomous Music-Video Pipeline

Imaginarium ships a complete zero-Python music-video production workflow usable from CLI or MCP:

1. **Import audio** (`imaginarium library import` / `imaginarium_import_media`) → durable `library:{job_id}` audio bed.
2. **Analyze rhythm &amp; structure** (`imaginarium audio analyze` / `imaginarium_analyze_audio`) → decodes mono 22.05 kHz PCM via `ffmpeg` into a pure-Rust radix-2 FFT spectral-flux onset tracker, weighted autocorrelation BPM lock, 4/4 bass-weighted downbeats, checkerboard self-similarity section detector (`intro`/`build`/`verse`/`chorus`/`bridge`/`outro`), and beat-locked 1–15s `suggested_shots` with Video 1.5-ready `recommended_keyframe_timestamps_s`.
3. **Lock visual bible &amp; hybrid cast** → generate 4 master style/cast plates + multi-image composite scene plates (`grok-imagine-image-2.0` / `gemini-nano-banana-3`), fix any region pixel-perfectly with NB3 hard binary masks, or decompose scenes into RGBA parallax layers, then cast hero shots on `1.5` (with `reference_images`, `last_frame`, `keyframes`) and atmospheric/macro I2V shots on `1.5-lite`.
4. **Zero-drift shot chaining** (`imaginarium video extract-frame` / `imaginarium_extract_frame`) → extracts the exact lossless PNG final frame of shot *N* into `library:{frame_id}` as shot *N+1*'s opening `image`.
5. **Beat-locked assembly &amp; mastering** (`imaginarium_craft_video`) → up to **96** segments on a unified canvas (content-hash segment cached), optional per-segment transitions (`cut`, zero-overlap `dip_black` / `flash_white`, or allowlisted ffmpeg `xfade` dissolves/wipes in bounded 12-clip batches with uniform H.264 High/`yuv420p` output), master-clock transparent RGBA `image_overlays` (logos / 2.5D parallax drift), master-clock audio mix, and two-pass EBU R128 `-16 LUFS` `loudnorm`.

## Multi-node

```
        ┌──────────────────────────────────────┐
        │  Imaginarium NODE (fat)              │
        │  · XAI_API_KEY / GEMINI_API_KEY      │
        │  · disk library + job DB + segcache  │
        │  · axum :8791 (API + Vue studio)     │
        │  · MCP stdio                         │
        └──────────────────▲───────────────────┘
                           │  LAN + bearer token
        ┌──────────────────┼───────────┬───────────────┐
     Agents            Edge Pi      Browser        Slint app
   (Antigravity /    (HTTP / MCP  (zero install)  (HTTP client)
    Claude / Hermes)   proxy)
```

Keys stay on the fat node; edge nodes and clients only ever hold a bearer token. See [`docs/MULTI_NODE.md`](docs/MULTI_NODE.md).

## Repository layout

```
crates/
  imaginarium-core/    # MediaProvider trait, ProviderRouter, xAI + Google clients,
                       # models, audio_analysis, craft_video, library, jobs  (MIT/Apache)
  imaginarium-cli/     # the `imaginarium` binary                            (MIT/Apache)
  imaginarium-mcp/     # 17-tool MCP stdio server (+ fat-node proxy)         (MIT/Apache)
  imaginarium-server/  # axum LAN API + embedded Vue studio                  (MIT/Apache)
  imaginarium-slint/   # native winit/kms app                                (GPL-3.0)
ui-web/                # Vue 3 studio (source + committed dist/)
openapi/               # imaginarium-v1.yaml — the HTTP contract
docs/                  # architecture, agents, multi-node, licensing, ApexOS embed
.agents/skills/        # portable agent skills (`imaginarium`, `imaginarium-music-video`)
```

## Agent Skills

Three ready-to-use skills ship in [`.agents/skills/`](.agents/skills/) (standard `SKILL.md` format — auto-discovered by Antigravity CLI, Claude Code, Codex, Hermes, and ApexOS):

- **[`imaginarium`](.agents/skills/imaginarium/SKILL.md)** — general media studio runbook (multi-provider model selection, Nano Banana 3 power tools, `library:{job_id}` chaining, Video 1.5 keyframes/`last_frame`/voices, local `craft_video` assembly).
- **[`imaginarium-music-video`](.agents/skills/imaginarium-music-video/SKILL.md)** — full end-to-end autonomous music-video pipeline: optional track creation with [Sonus-RS](https://github.com/buckster123/Sonus-RS), beat/section analysis, visual bible & consistency locking, hybrid `1.5` + `1.5-lite` budgeting, contact-sheet QC, beat-locked `craft_video` mastering, and `ffprobe` stream verification.
- **[`imaginarium-short-film`](.agents/skills/imaginarium-short-film/SKILL.md)** — autonomous narrated short-film & storytelling pipeline: acting-directed VO synthesis (`gemini-tts` / `grok-tts` / `local-tts`), 2.5D parallax animation (NB3 `decompose` → `image_overlays`), surreal latent-space ("good slop") morph chains, multi-track `audio_tracks` mixing, and auto-centered `bg_box` cinema subtitles.

To make all three skills available across **all** your workspaces globally:

```bash
mkdir -p ~/.agents/skills
ln -s "$(pwd)/.agents/skills/imaginarium" ~/.agents/skills/imaginarium
ln -s "$(pwd)/.agents/skills/imaginarium-music-video" ~/.agents/skills/imaginarium-music-video
ln -s "$(pwd)/.agents/skills/imaginarium-short-film" ~/.agents/skills/imaginarium-short-film
```

<details>
<summary><strong>Full HTTP surface</strong> (see <code>openapi/imaginarium-v1.yaml</code>)</summary>

`GET /health` · `GET /v1/models` (includes live provider credential status) · `POST /v1/estimate` ·
`POST /v1/images/{generations,edits,decompose,upscale}` ·
`POST /v1/videos/{generations,edits,extensions,extract-frame}` ·
`POST /v1/audio/{analyze,speech}` ·
`GET /v1/jobs` · `GET /v1/jobs/{id}` (polls pending video) · `POST /v1/jobs/{id}/wait` ·
`GET /v1/library/{id}/content` · `GET /v1/library/{id}/thumb` · `POST /v1/library/import` ·
`POST /v1/craft/video/render` · `GET|POST /v1/tokens` · `DELETE /v1/tokens/{id}`

Auth on every `/v1/*` route (any one): `Authorization: Bearer <token>`,
`X-Imaginarium-Token: <token>`, or `?token=<token>`. Scopes: `read` · `write` · `admin`.
</details>

## Security posture

- Default bind is loopback `127.0.0.1:8791`. A non-loopback bind **refuses to start without a token**.
- Tokens are stored as hashes; the plaintext is shown once at mint. Upstream provider keys are never returned by the API and never logged.
- Media inputs from the network accept only `data:` / `http(s):` / `file_…` / `library:{job_id}` refs — bare local paths are the local CLI/MCP's privilege alone.
- Optional spend caps: `[limits] max_usd_per_job` / `max_usd_per_day` (omit or `0` = off).
- Paid-request token bucket (default **30/min**, burst **10**) per minted token, node env token, and local CLI/MCP. Set `[limits] paid_rpm = 0` to disable. HTTP 429 + `Retry-After`. Polls, audio analysis, frame extraction, and craft are free.

See [`SECURITY.md`](SECURITY.md) for the trust model, [`BACKLOG.md`](BACKLOG.md) for the live ledger, and [`docs/audit/`](docs/audit/) for audit history.

## Configuration

| What | Where |
|---|---|
| Config | `$IMAGINARIUM_CONFIG` or `~/.config/imaginarium/config.toml` |
| Data / library | `$IMAGINARIUM_HOME` or `~/.local/share/imaginarium/` |
| xAI key | `XAI_API_KEY` (or `[upstream] api_key` in config — discouraged) |
| Google Gemini key | `GEMINI_API_KEY` / `GOOGLE_API_KEY` (or `[google] api_key` in config) |
| Node / mesh token | `IMAGINARIUM_TOKEN`, or `imaginarium token create` |
| Spend caps | `[limits] max_usd_per_job` / `max_usd_per_day` (optional) |
| Paid rate limit | `[limits] paid_rpm` (default 30) / `paid_burst` (default 10); `0` = off |

## Landing changes

Feature branch off `master` → PR → merge. Don't push commits straight to `master`.

```bash
git checkout -b feat/…
# local commits at slice / milestone
git push -u origin HEAD
gh pr create
```

CI (`fmt` / `clippy` / `test` / `build`) runs on every PR. Merge when green.

## License

- Headless stack (`core`, `cli`, `mcp`, `server`, embedded web assets): **MIT OR Apache-2.0**.
- Native app (`imaginarium-slint` / `imaginarium-app`): **GPL-3.0-only**.

Shipping the headless node stays permissive; shipping the native GUI carries GPL obligations for that binary. Details in [`docs/LICENSING.md`](docs/LICENSING.md).

---

<div align="center">
<sub>xAI Imagine and Google Gemini API usage is subject to each provider's terms. Imaginarium-RS is an independent client — not affiliated with xAI or Google.<br>
🖼️ <em>The banner above was generated by Imaginarium-RS itself, via <code>grok-imagine-image-quality</code>.</em></sub>
</div>
