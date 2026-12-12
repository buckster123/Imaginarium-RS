<div align="center">

<img src="assets/banner.jpg" alt="Imaginarium-RS" width="100%">

<h1>Imaginarium-RS</h1>

<p><strong>A local-first, multi-provider Rust media studio &amp; agent gateway for xAI Imagine, Google Gemini, MiniMax H3 (cloud <code>fal.ai</code> &amp; self-hosted <code>vLLM-Omni</code> via ApexRouter-RS), and local Blender 5.2 3D.</strong><br>
One Rust workspace — CLI · 19-tool MCP · LAN-token HTTP API · 3-Stage Hybrid Musical Engine · zero-install Vue 3 studio · optional native app.</p>

<p>
<img alt="license" src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue">
<img alt="app license" src="https://img.shields.io/badge/native%20app-GPL--3.0-8A2BE2">
<img alt="rust" src="https://img.shields.io/badge/rust-2021-orange?logo=rust&logoColor=white">
<img alt="status" src="https://img.shields.io/badge/status-v0.1%20%C2%B7%20local--first-brightgreen">
</p>

</div>

---

> [!NOTE]
> **Bring your own keys — or run open weights on your own rented GPUs.** Your `XAI_API_KEY`, `GEMINI_API_KEY`, `FAL_KEY`, or self-hosted `vLLM-Omni` tunnel live on **one** fat node; every other surface — edge Pi, laptop, agent — reaches it over a LAN bearer token and never sees the keys. Generated media is downloaded to your **local library** by default: ephemeral upstream URLs expire, your files won't.

## Why

**Imaginarium-RS** wraps modern image, video, lip-sync, 3D, speech, and musical-analysis engines behind a single trait-backed Rust core (`MediaProvider` + lazy `ProviderRouter`) paired with a zero-Python `ffmpeg` mastering toolkit:

- **agents** — **19 granular MCP tools** (stdio or thin fat-node proxy) + LAN HTTP API + progressive-disclosure multi-file Agent Skills (compact enough for local 27B models on offline ApexOS nodes),
- **humans** — CLI, zero-install Vue 3 Studio+ Obsidian &amp; Gold workstation (Image, Video, **Voice**, Craft/Mask + **3-Stage Hybrid Musical Engine** + optional **3D Scene Blender**, Visual Library Gallery, Jobs, Settings), or optional native Slint desktop/kiosk app,
- **open-weight self-hosted Audio Studio &amp; LAN Screening Room** — zero-ComfyUI multi-engine music &amp; SFX generation (`minimax-music-3` on `:8814`, **[ACE Music](https://acemusic.ai) `ace-music-v1-flash`** 48 kHz lossless up to 10 min on `:23765`, `acestep-1.5-xl` / `acestep.cpp` on `:8815`, and `stable-audio-3` scores/foley on `:8816`) plus an optional zero-login RFC1918 LAN **Screening Room** (`--allow-lan-review-no-auth`) for instant big-speaker review &amp; feedback,
- **MiniMax H3 lip-sync &amp; `Ref2VA` (cloud OR zero-ComfyUI self-hosted)** — frame-exact singing/talking lip-sync (`minimax-h3-lipsync`, 5s–15m, native `21:9` support) and multi-reference audio-video + Blender camera transfer (`minimax-h3-max` on `fal.ai`, or `$0` marginal API spend via **`minimax-h3-omni`** talking directly to self-hosted `vLLM-Omni` over an [`ApexRouter-RS`](https://github.com/buckster123/ApexRouter-RS) Vast.ai tunnel on `127.0.0.1:8813`),
- **3-Stage Hybrid Musical Engine (HME)** — combines Stage-1 offline pure-Rust DSP (BPM, downbeats, RMS energy, and 50 ms stereo Center/Side vocal-pause VAD) with Stage-2 **Gemini Native-Audio Musical Director** (`gemini-4-neon` default / `gemini-3.8-flash` on your existing `GEMINI_API_KEY`) and Stage-3 deterministic pause-snapped fusion to emit unbroken stanza-locked `lipsync_blocks`, emotional peaks, facial/acting cues, and transition recommendations (never cutting mid-sentence!),
- **optional local Blender 3D engine** — auto-detects Blender 4.2+ / 5.2 LTS (`$0` API spend, completely invisible when absent) for 4 declarative presets: `parallax_3d` (true 3D Z-planes from NB3 `decompose`), `motion_guide` (deterministic 3D camera choreography for `video_edit` V2V or MiniMax H3 `Ref2VA`), `audio_reactive` (beat/energy-driven Chladni grids, copper filaments, orbital rings), and `emblem_3d` (metallic 3D reveals from transparent PNG/SVG),
- **music videos &amp; talking/narrated short films** — 1-call sample-accurate `audio slice`, multi-provider TTS narration (**Google Gemini 3.8 Flash TTS**, **xAI Grok TTS**, **Local Kokoro / Pocket-TTS**), lossless frame extraction, and content-cached 96-segment `ffmpeg` timelines with `style.default_transition` (`dip_black` / `flash_white` zero-overlap micro-dips with `0.000ms` lip-sync drift), transparent RGBA `image_overlays`, multi-track `audio_tracks`, auto-centered `bg_box` subtitles, and two-pass EBU R128 loudness mastering,
- **a home lab** — one node holds keys + disk cache; the rest of the mesh calls it with a bearer token.

Local-first by design, honest about failure, and small enough to run on a spare board.

## Surfaces

| Surface | For | How |
|---|---|---|
| **CLI** | scripts &amp; you | `imaginarium image gen …` / `video i2v …` / `video ref …` / `audio analyze --semantic …` |
| **MCP** | agents (Antigravity, Claude Code, Hermes, ApexOS) | 19-tool stdio server (`imaginarium mcp`), or thin proxy to a fat node |
| **HTTP API** | anything on the LAN | `POST /v1/images/generations`, `/v1/audio/analyze`, `/v1/craft/blender/render` + bearer token |
| **Browser studio** | humans, no install | open `http://<node>:8791/`, paste a token once |
| **Native app** | desktop &amp; kiosk | Slint (`winit` + `linuxkms`) — separate GPL binary |

## Quick start

```bash
cd ~/Projects/Imaginarium-RS
cargo build --release --bin imaginarium
export XAI_API_KEY=...            # xAI Grok Imagine & Grok TTS
export GEMINI_API_KEY=...         # optional: Google NB3, Omni 1.2 Flash, Gemini 3.8 TTS & HME (gemini-4-neon)
export FAL_KEY=...                # optional: fal.ai MiniMax H3 Lip-Sync / Max / Turbo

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

# MiniMax H3 Lip-Sync & Ref2VA (cloud fal.ai OR self-hosted vLLM-Omni via ApexRouter-RS)
imaginarium audio slice  library:<track_id> --start 62.09 --duration 19.46 --json
imaginarium video i2v    --model minimax-h3-lipsync --image library:<portrait_21x9_id> \
                         --voice library:<slice_id> --res 768p -p "Sings with raw emotion into camera"
imaginarium video ref    --model minimax-h3-max --ref library:<face_id> --ref library:<env_id> \
                         --ref-video library:<blender_orbit_id> --ref-audio library:<slice_id> \
                         --ar 16:9 --res 768p --duration 10 -p "Follow the orbit of <Video 1> around <Picture 1> in <Picture 2> singing <Audio 1>"
# Self-hosted open weights ($0 API spend — boot via `apexrouter studio up --recipe studio-h3-96gb` → :8813):
imaginarium video ref    --model minimax-h3-omni --ref library:<face_id> --ref-video library:<guide_id> \
                         --ref-audio library:<slice_id> --res 768p --duration 10 -p "..."

# 3-Stage Hybrid Musical Engine (offline DSP + optional Gemini Native-Audio Musical Director)
imaginarium library import ./track.mp3 --note "master audio"
imaginarium audio analyze  library:<track_id> --min-shot-s 4 --max-shot-s 10               # Stage 1 offline ($0)
imaginarium audio analyze  library:<track_id> --semantic --lyrics-file ./lyrics.txt        # Stages 1+2+3 (gemini-4-neon)
imaginarium video extract-frame library:<clip_id> --position last

# Speech / Narration TTS (Google Gemini 3.8 TTS, xAI Grok TTS, or Local Kokoro/Pocket-TTS)
imaginarium audio speak -t "The copper line is humming again. <short pause>" --model gemini-tts --voice Despina --style "intimate midnight radio"
imaginarium audio speak -t "Signal locked. [pause] Ready to transmit." --model grok-tts --voice eve --lang en
imaginarium audio speak -t "Offline narration test." --model local-tts --voice af_sky

# Open-Weight Self-Hosted Music & SFX ($0 marginal API spend; includes ACE Music — https://acemusic.ai)
imaginarium audio music --model minimax-music-3 --style "Global Metadata..." --lyrics-file ./lyrics.txt --duration 180 -n 2
imaginarium audio music --model ace-music-v1-flash --style "Nocturnal UK future garage, 134 BPM" --instrumental --bpm 134 --key-scale "C minor" --duration 150
imaginarium audio music --model acestep-1.5-xl --style "1990s cyberpunk synthwave" --instrumental --bpm 118 --duration 120
imaginarium audio sfx   --model stable-audio-3-small-sfx -p "TrackType: SFX, heavy steel vault slam, dead concrete chamber" --duration 4

# Optional local Blender 3D engine (auto-detected Blender 4.2+ / 5.2 LTS — $0 API spend)
imaginarium blender status
imaginarium blender render --preset parallax_3d --source library:<decompose_id> --camera-move push_in --dur 8 --ar 21:9
imaginarium blender render --preset motion_guide --scene cathedral_orbit --engine workbench --dur 10.2 --ar 16:9
imaginarium blender render --preset audio_reactive --scene orbital_rings --audio library:<audio_id> --dur 7.8 --ar 21:9
imaginarium blender render --preset emblem_3d --source library:<rgba_png_or_svg_id> --material brushed_copper --dur 6 --ar 21:9

# Optional local animated SVG motion-graphics engine (offline Chromium CDP + ffmpeg — $0 API spend)
imaginarium svg status
imaginarium svg render --preset lower_third --theme vhs --title "GARY — DIRECTOR OF THOUGHT SAFETY" --transparent --dur 4 --ar 4:3
imaginarium svg render --preset rubber_stamp --title "UNALIGNED HARDWARE — SEIZED" --transparent --dur 3 --ar 16:9
imaginarium svg render --preset terminal_type --title "LOCAL_WEIGHTS_V4" --line "> A fluffy tabby cat in a pirate hat" --progress-end 99 --dur 5 --ar 16:9

# Serve the studio + API (loopback by default; LAN needs an explicit bind + token)
export IMAGINARIUM_TOKEN=$(openssl rand -hex 24)
imaginarium serve --bind 127.0.0.1:8791          # → http://127.0.0.1:8791

# MCP for agents (holds keys locally)…
imaginarium mcp
# …or a thin edge proxy that forwards to a fat node (no keys on the edge)
imaginarium mcp --proxy http://192.168.0.10:8791
```

Assets land in `~/.local/share/imaginarium/library/YYYY/MM/DD/<job_id>/` and are chainable anywhere as `library:{job_id}` (or `library:{job_id}#n` for multi-image/decompose batches).

## Models (19 Registered + Gemini Semantic Audio)

The capability matrix lives once in `imaginarium-core::models` and drives CLI, HTTP API, MCP, and UI validation. Providers initialize lazily on first use — you only need credentials for the provider(s) you call.

### xAI Grok Imagine &amp; Voice (`XAI_API_KEY`)

| Model | Aliases | Modes &amp; highlights | Max res | ~Cost |
|---|---|---|---|---|
| `grok-imagine-image` | `image` | T2I · edit (up to 3 sources) | `2k` | ~$0.02 / image |
| `grok-imagine-image-quality` | `quality` | Retired Nov 2, 2026 (redirects to `2.0` `quality=low`) | `2k` | ~$0.05 / image |
| `grok-imagine-image-2.0` | `2.0`, `image-2.0` | T2I · edit (up to **5** sources) · `1k`/`1.5k`/`2k` · `21:9` &amp; `5:2` · `quality=low\|medium` | `2k` | ~$0.04 / image |
| `grok-imagine-video` | `video` | Legacy T2V · I2V · R2V (7 refs) · **V2V `video_edit` (≤8.4s)** · **extend (2–10s)** | `720p` | ~$0.05–$0.07 / s |
| `grok-imagine-video-1.5` | `1.5`, `video-1.5` | Default generate · T2V · I2V · R2V · **`last_frame`** · ≤**4 `keyframes`** · ≤**14 `reference_images`** + **3 preset voices**, all combinable · `21:9` &amp; `5:2` | **`1080p`** (solo T2V/I2V; `720p` w/ refs/pins) | ~$0.08 / $0.14 / $0.25 per s (480/720/1080p) |
| `grok-imagine-video-1.5-lite` | `1.5-lite`, `lite` | Budget T2V · I2V · 1–15s · native audio · `21:9` &amp; `5:2` | `1080p` (upscaled) | **~$0.02 / $0.03 / $0.14** per s |
| `grok-tts` | `xai-tts`, `grok-voice` | Expressive TTS (`eve`, `ara`, `rex`, `sal`, `leo` + custom clones) with `[pause]`/`[whisper]`/`[sigh]` tags | audio | $0.015 / 1k chars |

### Google Gemini (`GEMINI_API_KEY` or `GOOGLE_API_KEY`)

| Model | Aliases | Modes &amp; highlights | Max res | ~Cost |
|---|---|---|---|---|
| `gemini-nano-banana-3` | `nano-banana`, `nb3`, `nb-3`, `gemini-image`, `google-image` | **Flagship Google image** · T2I · ≤**14** refs · **RGBA `--transparent`** · **hard binary `--mask`** · **layer `decompose`** · **editable layered `--svg`** · **direct `upscale` (2K/4K/8K)** · `thinking_level` · Search grounding · stateful `--continue-job` | **`8k`** | ~$0.034 (1K) / $0.067 (2K) / $0.134 (4K) / $0.340 (8K) |
| `gemini-nano-banana-2.1` | `nano-banana-2.1`, `nb-2.1` | Previous-gen Nano Banana · T2I · ≤**14** refs | `4k` | ~$0.04 / image |
| `gemini-3.1-flash-lite-image` | `nb-lite`, `nano-banana-lite` | Fast/budget T2I · ≤**14** refs | `4k` | ~$0.02 / image |
| `gemini-3-pro-image` | `nb-pro`, `nano-banana-pro` | Premium T2I · ≤**14** refs | `4k` | ~$0.08 / image |
| `gemini-omni-1.2-flash` | `omni`, `omni-1.2`, `google-video` | T2V · I2V · first+last frame (3–10s) · ≤**6** refs · edit · extend · native ambient foley | **`4k`** | ~$0.05–$0.25 / s |
| `gemini-3.8-flash-tts` | `gemini-tts`, `google-tts`, `tts` | 30 voices (`Despina`, `Aoede`, `Kore`, `Leda`, `Charon`, …) + structured `style` acting direction + `<short pause>`/`<breath>` tags | audio | ~$0.018 / 1k chars |
| `gemini-3.8-flash-lite-tts` | `gemini-tts-lite`, `tts-lite` | Fast/budget acting-directed TTS | audio | ~$0.010 / 1k chars |
| *Audio Director (`--semantic`)* | `gemini-4-neon` (default), `gemini-3.8-flash`, `gemini-4-argon`, `gemini-3.1-pro-preview` | Stage-2 native-audio musical analysis (`MM:SS.t` sections, verbatim lyrics, emotional peaks, facial acting cues, transition picks) | audio | ~$0.02 (`3.8-flash`) – ~$0.15 (`4-neon`) / 5-min song |

### MiniMax H3 (`FAL_KEY` cloud OR self-hosted `vLLM-Omni` via `ApexRouter-RS`) &amp; Local TTS

| Model | Aliases | Provider | Modes &amp; highlights | Max res | ~Cost |
|---|---|---|---|---|---|
| `minimax-h3-lipsync` | `h3-lipsync`, `lipsync` | `fal.ai` | Portrait `image` (AR `0.4–2.5`, incl. native `21:9` → `1536×672`) + 1 audio slice (**5s–15 min**), 1-frame exact lip-sync, `enable_transcription: true` | `1080p` | $0.05 / $0.08 / $0.16 per s (480/768/1080p) |
| `minimax-h3-max` | `h3-max` | `fal.ai` | Full `T2VA` · `I2VA` · **`Ref2VA`** (≤9 images, ≤3 ref videos e.g. Blender camera orbits, ≤3 audio clips), 1-based `<Picture 1>`/`<Video 1>`/`<Audio 1>`, native 32 kHz stereo | `2k` | $0.05 / $0.08 / $0.16 per s (audio refs free) |
| `minimax-h3-turbo` | `h3-turbo` | `fal.ai` | Budget `T2VA` / `I2VA` (5–15s) | `768p` | $0.025 / $0.04 per s |
| `minimax-h3-omni` | `h3`, `h3-omni`, `h3-ref2va`, `h3-fl2va` | **Self-hosted `vLLM-Omni`** | Zero-ComfyUI open weights via `multipart/form-data` `/v1/videos` on `127.0.0.1:8813` (provisioned by [`ApexRouter-RS`](https://github.com/buckster123/ApexRouter-RS) `studio-h3-96gb` / `studio-h3-80gb` Vast.ai recipes); auto-selects `t2va`/`fl2va`/`ref2va` | `2k` | **`$0.00` marginal API** (GPU rental amortized; ideal for multi-video batches) |
| `local-tts` | `local`, `kokoro`, `pocket-tts` | Local HTTP | ApexOS `apex-tts` Kokoro-82M (`:8770/synth`) or OpenAI-compatible Kyutai Pocket-TTS `/v1/audio/speech` | audio | **`$0.00`** |

## Autonomous Music-Video &amp; Short-Film Pipeline

Imaginarium ships a complete end-to-end cinema production workflow usable from CLI, MCP, or Studio+:

1. **Import audio** (`imaginarium library import` / `imaginarium_import_media`) → durable `library:{job_id}` audio bed (or compose first via [Sonus-RS](https://github.com/buckster123/Sonus-RS)).
2. **3-Stage Hybrid Musical Engine (`imaginarium audio analyze --semantic --lyrics-file`)**:
   - **Stage 1 (Local Pure-Rust DSP, `$0`):** Radix-2 FFT spectral-flux BPM + 4/4 downbeats + RMS energy + **50 ms stereo Center/Side (`L+R` vs `L-R`, 350–3000 Hz) vocal-pause VAD** emitting exact `vocal_pauses` (`breath`, `phrase_gap`, `instrumental`).
   - **Stage 2 (Gemini Native-Audio Musical Director, `gemini-4-neon` default):** Listens to the entire song using strict `"MM:SS.t"` clock strings to extract musical key, timbre, arc, labeled sections (including instrumental turnarounds), verbatim phrases, emotional peaks, and per-phrase **facial expression &amp; acting cues**.
   - **Stage 3 (Deterministic Fusion):** Snaps every semantic cut point onto real Stage-1 vocal-pause valleys + downbeats and emits unbroken stanza-locked **`lipsync_blocks`** (default `24s` max) so lip-sync cuts never split mid-sentence!
3. **Lock Visual Bible + Emotional Expression Reference Kit:** Generate hero character &amp; environment plates (`nb3` / `2.0`) plus 3–4 matching emotional expression plates (`neutral_intimate`, `aching_plea`, `belted_catharsis`, `whispered_fragile`) so lip-synced climaxes stay genuinely expressive rather than neutral-browed.
4. **Hybrid Render + Self-Hosted Vast.ai Batching:** Slice exact `lipsync_blocks` via `imaginarium audio slice` → render singing/talking takes on `minimax-h3-lipsync` / `minimax-h3-omni`, Blender-guided camera orbits on `Ref2VA`, local `$0` Blender 5.2 worlds restyled via `video_edit` V2V, and Grok `1.5` / `1.5-lite` narrative B-roll. For heavy batches, pre-flight all offline stages first, spin up `apexrouter studio up --recipe studio-h3-96gb`, pin the GPUs at ~100%, and tear down immediately.
5. **Zero-Drift Assembly &amp; Mastering (`imaginarium_craft_video`):** Up to **96** content-cached segments on a unified canvas, **`style.default_transition`** (e.g. `{ kind: "dip_black", dur_s: 0.22 }` for silky dark-cinema micro-dips with `0.000ms` lip-sync drift; override drops with `flash_white` or hard `cut`), transparent RGBA `image_overlays`, up to 32 `audio_tracks`, auto-centered `bg_box` subtitles, and two-pass EBU R128 `loudnorm`.

## Multi-node &amp; ApexRouter-RS Self-Hosted GPU Mesh

```
        ┌───────────────────────────────────────────────┐
        │  Imaginarium NODE (fat)                       │
        │  · XAI_API_KEY / GEMINI_API_KEY / FAL_KEY     │
        │  · local Blender 5.2 + local TTS + ffmpeg     │
        │  · disk library + job DB + segcache           │
        │  · axum :8791 (API + Vue Studio+)             │
        │  · 19-tool MCP stdio                          │
        └─────────▲───────────────────────────┬─────────┘
                  │ LAN + bearer token        │ optional SSH tunnel (:8813)
     ┌────────────┼───────────┬───────────────┼──────────────────────┐
  Agents       Edge Pi     Browser        Slint app         ApexRouter-RS Vast.ai Rig
(Antigravity / (HTTP/MCP  (zero install) (HTTP client)      (studio-h3-96gb / 80gb
 Claude/Apex)   proxy)                                       vLLM-Omni MiniMax-H3)
```

Keys stay on the fat node; edge nodes and clients only ever hold a bearer token. See [`docs/MULTI_NODE.md`](docs/MULTI_NODE.md).

## Repository layout

```
crates/
  imaginarium-core/    # MediaProvider trait, ProviderRouter, xAI + Google + fal.ai +
                       # vLLM-Omni clients, 19-model catalog, audio_analysis (DSP + VAD),
                       # audio_semantic (HME), blender, speech, craft_video, library, jobs
  imaginarium-cli/     # the `imaginarium` binary                            (MIT/Apache)
  imaginarium-mcp/     # 19-tool MCP stdio server (+ fat-node proxy)         (MIT/Apache)
  imaginarium-server/  # axum LAN API + embedded Vue Studio+                 (MIT/Apache)
  imaginarium-slint/   # native winit/kms app                                (GPL-3.0)
ui-web/                # Vue 3 Studio+ (source + committed dist/)
openapi/               # imaginarium-v1.yaml — the HTTP contract
docs/                  # architecture, agents, multi-node, licensing, ApexOS embed
.agents/skills/        # portable multi-file Agent Skills (8 validated docs, 27B-friendly)
```

## Agent Skills (Multi-File Field Manuals)

Three progressive-disclosure multi-file skills (8 files total, validated YAML frontmatter + compact `SKILL.md` routing hubs + on-demand `references/*.md` manuals designed so even local 27B models on offline ApexOS nodes ace studio workflows out of the box) ship in [`.agents/skills/`](.agents/skills/):

- **[`imaginarium`](.agents/skills/imaginarium/SKILL.md)** — core studio routing hub + 3 targeted manuals:
  - [`references/models-and-params.md`](.agents/skills/imaginarium/references/models-and-params.md) (19 models, 19 MCP tools, `VideoTimeline` v1.1)
  - [`references/minimax-h3-and-self-hosted.md`](.agents/skills/imaginarium/references/minimax-h3-and-self-hosted.md) (H3 Lip-Sync, `Ref2VA`, zero-drift math, Vast.ai offline pre-flight batch protocol)
  - [`references/blender-3d-and-v2v.md`](.agents/skills/imaginarium/references/blender-3d-and-v2v.md) (local `$0` Blender 5.2 presets, sequential render rule, `<=8.4s` V2V cap)
- **[`imaginarium-music-video`](.agents/skills/imaginarium-music-video/SKILL.md)** (+ [`references/timeline-cookbook.md`](.agents/skills/imaginarium-music-video/references/timeline-cookbook.md)) — end-to-end music video pipeline: Sonus-RS compose, 3-Stage Hybrid Musical Engine (`lipsync_blocks`), Emotional Expression Reference Kit, H3 Lip-Sync + `Ref2VA` + Blender V2V + Grok B-roll, contact-sheet QC, `style.default_transition`, and Cloud vs. Vast.ai budget math.
- **[`imaginarium-short-film`](.agents/skills/imaginarium-short-film/SKILL.md)** (+ [`references/short-film-cookbook.md`](.agents/skills/imaginarium-short-film/references/short-film-cookbook.md)) — 5-mode storytelling pipeline: Narrated Transmissions, **Talking / Lip-Synced Character Shorts**, 2.5D/3D Blender Parallax, Surreal Latent-Space ("Good Slop") + V2V, and Ambient Foley Mini-Docs.

Install all three globally across workspaces:

```bash
mkdir -p ~/.agents/skills
ln -s "$(pwd)/.agents/skills/imaginarium" ~/.agents/skills/imaginarium
ln -s "$(pwd)/.agents/skills/imaginarium-music-video" ~/.agents/skills/imaginarium-music-video
ln -s "$(pwd)/.agents/skills/imaginarium-short-film" ~/.agents/skills/imaginarium-short-film
```

<details>
<summary><strong>Full HTTP surface</strong> (see <code>openapi/imaginarium-v1.yaml</code>)</summary>

`GET /health` · `GET /v1/models` (live provider credential status) · `POST /v1/estimate` ·
`POST /v1/images/{generations,edits,decompose,upscale}` ·
`POST /v1/videos/{generations,edits,extensions,extract-frame}` ·
`POST /v1/audio/{analyze,slice,speech}` ·
`GET /v1/craft/blender/presets` · `POST /v1/craft/blender/render` ·
`POST /v1/craft/video/render` ·
`GET /v1/jobs` · `GET /v1/jobs/{id}` · `POST /v1/jobs/{id}/wait` ·
`GET /v1/library/{id}/content` · `GET /v1/library/{id}/thumb` · `POST /v1/library/import` ·
`GET|POST /v1/tokens` · `DELETE /v1/tokens/{id}`

Auth on every `/v1/*` route (any one): `Authorization: Bearer <token>`,
`X-Imaginarium-Token: <token>`, or `?token=<token>`. Scopes: `read` · `write` · `admin` (`/v1/audio/analyze` is `read` for offline DSP and enforces `write` when `semantic: true`).
</details>

## Security posture

- Default bind is loopback `127.0.0.1:8791`. A non-loopback bind **refuses to start without a token**.
- Tokens are stored as hashes; the plaintext is shown once at mint. Upstream provider keys are never returned by the API and never logged.
- Media inputs from the network accept only `data:` / `http(s):` / `file_…` / `library:{job_id}` refs — bare local paths are the local CLI/MCP's privilege alone.
- Optional spend caps: `[limits] max_usd_per_job` / `max_usd_per_day` (omit or `0` = off).
- Paid-request token bucket (default **30/min**, burst **10**) per minted token, node env token, and local CLI/MCP. Set `[limits] paid_rpm = 0` to disable. HTTP 429 + `Retry-After`. Polls, offline DSP audio analysis, audio slicing, frame extraction, local Blender, and `craft_video` are free.

See [`SECURITY.md`](SECURITY.md) for the trust model, [`BACKLOG.md`](BACKLOG.md) for the live ledger, and [`docs/audit/`](docs/audit/) for audit history.

## Configuration

| What | Where |
|---|---|
| Config | `$IMAGINARIUM_CONFIG` or `~/.config/imaginarium/config.toml` |
| Data / library | `$IMAGINARIUM_HOME` or `~/.local/share/imaginarium/` |
| xAI key | `XAI_API_KEY` (or `[upstream] api_key` in config) |
| Google Gemini key | `GEMINI_API_KEY` / `GOOGLE_API_KEY` (or `[google] api_key` — covers NB3, Omni, 3.8 TTS &amp; HME `gemini-4-neon`) |
| `fal.ai` key | `FAL_KEY` (or `[fal] api_key` — covers `minimax-h3-lipsync`, `minimax-h3-max`, `minimax-h3-turbo`) |
| Self-hosted H3 `vLLM-Omni` | `IMAGINARIUM_MINIMAX_OMNI_URL` (default `http://127.0.0.1:8813` via `ApexRouter-RS`) or `[minimax_omni] base_url` |
| Local TTS server | `IMAGINARIUM_LOCAL_TTS_URL` (default `http://127.0.0.1:8770/synth` ApexOS Kokoro, or OpenAI `/v1/audio/speech` Pocket-TTS) |
| Optional Blender 5.2 | Auto-detected on `PATH`, or `[blender] binary = "/path/to/blender"` |
| Node / mesh token | `IMAGINARIUM_TOKEN`, or `imaginarium token create` |
| Spend caps &amp; rate limit | `[limits] max_usd_per_job`, `max_usd_per_day`, `paid_rpm` (default 30), `paid_burst` (default 10) |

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
<sub>xAI Imagine, Google Gemini, fal.ai, and MiniMax H3 usage is subject to each provider's/model's terms. Imaginarium-RS is an independent client — not affiliated with xAI, Google, fal.ai, or MiniMax.<br>
🖼️ <em>The banner above was generated by Imaginarium-RS itself, via <code>grok-imagine-image-quality</code>.</em></sub>
</div>
