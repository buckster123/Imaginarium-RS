---
name: imaginarium
description: >-
  Use this skill when generating, editing, or extending images and videos, chaining
  visual assets, extracting frames, analyzing audio, or assembling multi-clip video
  timelines with Imaginarium-RS (via MCP tools, CLI, or HTTP API) across xAI Grok
  Imagine and Google Gemini (Nano Banana / Omni 1.2 Flash).
---

# Imaginarium-RS Media Studio

Imaginarium-RS is a multi-provider Rust media studio (xAI Grok Imagine + Google Gemini Interactions) with a local SQLite/disk media library (`library:{job_id}`), free pure-Rust audio beat analysis, lossless frame extraction, and an ffmpeg timeline craft engine.

> For full end-to-end **music video production**, also load **`imaginarium-music-video`**. For **narrated short films, 2.5D parallax animation, and surreal latent-space ("good slop") shorts**, load **`imaginarium-short-film`**.

---

## 1. Preflight & Spend Hygiene (Always Do First)

1. **Inspect live providers & models:** Call `imaginarium_models` (or `imaginarium models`) to see which upstream keys (`XAI_API_KEY`, `GEMINI_API_KEY`) are active on the node. Providers initialize lazily on first use.
2. **Estimate before spending:** Call `imaginarium_estimate` (`kind: "image" | "video"`, `model`, `n` or `duration`, `resolution`) before launching paid batches so you stay inside budget and `[limits]` caps.
3. **Never chain ephemeral URLs:** Every completed generation, import, or frame extraction is saved in the local library and returns a `job_id`. Always pass **`library:{job_id}`** (or `library:{job_id}#N` for the N-th asset of a multi-image batch) into subsequent edits, I2V, keyframes, references, and craft timelines.

---

## 2. Quick Model Selection

| Goal | Recommended Model (alias) | Provider | Why |
|---|---|---|---|
| **Flagship multi-ref stills, transparent PNGs, hard masks, layers, SVG, 8K upscale** | `gemini-nano-banana-3` (`nb3` / `nano-banana`) | Google | Up to 14 refs, `1k`–`8k`, native RGBA transparency, hard binary masks, layer decomposition, editable layered SVG, stateful `continue_job`, `thinking_level`, Search grounding |
| **Previous-gen / specialized Google stills** | `gemini-nano-banana-2.1` (`nb-2.1`), `gemini-3-pro-image` (`nb-pro`), `gemini-3.1-flash-lite-image` (`nb-lite`) | Google | Exact pinned slugs (`nb-lite` for fast high-volume drafts, `nb-pro` for Gemini 3 Pro) |
| **Best xAI stills / style plates / 5-ref edits** | `grok-imagine-image-2.0` (`2.0`) | xAI | Supports `quality=low|medium`, `1k`/`1.5k`/`2k`, up to 5 edit refs, cinema AR |
| **Fast cheap xAI stills** | `grok-imagine-image` (`image`) | xAI | Default xAI lightweight stills (`1k`/`2k`, up to 3 edit refs) |
| **Hero video, continuity, keyframes, voices, cinema AR** | `grok-imagine-video-1.5` (`1.5`, default) | xAI | Freely combines `image`, `last_frame`, up to 4 `keyframes`, up to 14 `reference_images`, up to 3 `reference_audios`, `21:9` & `5:2` |
| **Budget video (B-roll, establishing, atmospheric shots)** | `grok-imagine-video-1.5-lite` (`1.5-lite` / `lite`) | xAI | ~40–60% cheaper (`$0.02` 480p / `$0.03` 720p per s); ideal paired with `1.5` hero shots |
| **Google native audio-visual / 4K video / interpolation** | `gemini-omni-1.2-flash` (`omni`) | Google | 3–15s, `360p`/`720p`/`1080p`/`4k`, up to 6 `reference_images`, `image` + `last_frame` interpolation (3–10s) |
| **Edit or extend an existing clip** | `grok-imagine-video` (`video`) | xAI | `imaginarium_video_edit` / `imaginarium_video_extend` (2–10s extension segment) |
| **Acting-directed narration / voiceover (Google)** | `gemini-3.8-flash-tts` (`gemini-tts` / `tts`) | Google | 30 voices (`Aoede`, `Kore`, `Leda`, `Charon`, …) + natural-language `style` acting direction (~$0.018/1k chars) |
| **Expressive voice / custom clones (xAI)** | `grok-tts` (`xai-tts`) | xAI | Voices `eve`, `ara`, `rex`, `sal`, `leo` + custom voice IDs + `[pause]`/`[whisper]`/`[sigh]` ($0.015/1k chars) |
| **Offline free local TTS / CPU voice cloning** | `local-tts` (`kokoro` / `pocket-tts`) | Local | `$0.00` via `IMAGINARIUM_LOCAL_TTS_URL` (ApexOS Kokoro `:8770/synth` or OpenAI `/v1/audio/speech` Pocket-TTS) |

Full capability matrix, aliases, resolution ceilings, and pricing: [references/models-and-params.md](./references/models-and-params.md).

---

## 3. Core Workflows

### A. Text-to-Image → Iterative Edit → Image-to-Video
1. Generate anchor plate:
   `imaginarium_image_generate({ prompt, model: "2.0", aspect_ratio: "21:9", resolution: "1.5k" })` → `plate_id`.
2. Derive consistent scene variations without drifting character/palette:
   `imaginarium_image_edit({ prompt: "Same character in ...", images: ["library:<plate_id>"], model: "2.0", aspect_ratio: "21:9" })` → `shot_plate_id`.
3. Animate from the plate:
   `imaginarium_video_generate({ prompt, model: "1.5", image: "library:<shot_plate_id>", reference_images: ["library:<plate_id>"], duration: 8, aspect_ratio: "21:9", resolution: "720p", no_wait: true })`.

### B. Zero-Drift Multi-Shot Chaining (`extract_frame` + `image` / `last_frame` / `keyframes`)
To continue cleanly from shot N into shot N+1:
1. `imaginarium_extract_frame({ video: "library:<shot_N_id>", position: "last" })` → `last_png_id` (lossless PNG, free).
2. Pass `image: "library:<last_png_id>"` into shot N+1, AND keep your original hero plates in `reference_images: ["library:<hero_plate_id>"]` so character identity never drifts across generations.
3. To land on an exact target composition (or make a seamless loop), pass `last_frame: "library:<target_id>"` (passing the same image for `image` and `last_frame` creates a loop).
4. For multi-beat choreography inside one clip (Video 1.5 only), pass up to 4 `keyframes: [{ image: "library:<id>", timestamp_s: 3.0 }, ...]` strictly inside `(0, duration)` and at least `1/3` second apart.

### C. Parallel Video Batching (Crucial for Speed)
- **Asymmetry watch-out:**
  - `imaginarium_video_generate` / `video_edit` / `video_extend` default to **`no_wait: false`** (blocking). Set **`no_wait: true`** when submitting multiple shots so they run concurrently upstream!
  - `imaginarium_craft_video` defaults to **`wait: false`** (returns `pending` immediately). Pass `wait: true` to block, or poll `imaginarium_job_status`.
- After submitting a batch with `no_wait: true`, poll with `imaginarium_job_status({ job_id })` or block on each with `imaginarium_job_wait({ job_id })`. Never fire more than ~4–6 concurrent video jobs at once to respect rate limits (`429` + `Retry-After`).

### D. Importing Local Files (Audio, Plates, Clips)
Use `imaginarium_import_media({ path: "/abs/path/to/file.mp3", note: "master track" })` (max 40 MB; supports MP3, WAV, FLAC, OGG, M4A, OPUS, PNG, JPEG, WebP, MP4). Returns a `job_id` usable everywhere via `library:{job_id}` (or bare `job_id` in `VideoTimeline` fields).

### E. Local Timeline Assembly (`imaginarium_craft_video` — Free)
Assemble up to **96 segments** (`clip`, `still` with Ken Burns `zoom_from`/`zoom_to`, `card` title/credit slates) with optional `music` bed, `captions` (segment-local seconds), `overlays` (master-clock text), **`image_overlays`** (up to 16 master-clock transparent RGBA PNGs with optional 2.5D parallax `x_end`/`y_end`, scaling, opacity, and alpha fades — accepts `library:{job_id}#n` for `decompose` layers!), per-segment incoming `transition`, and `style` (`letterbox_frac`, `letterbox_reveal_s`, `loudnorm: true`).
- Unchanged segments are content-hash cached (`craft-segcache`) — tweaking one caption or one cut only re-encodes that segment.
- **Mute generated clip audio when using a music bed:** set `gain_db: -96` on video `clip` segments (or keep clip SFX subtle at e.g. `-18` to `-24` dB) so raw model ambiance does not clash with your soundtrack.
- **Trim I2V head glitches cleanly:** if an I2V clip has a 1–2 frame jump at `t = 0`, set `in_s: 0.083` (2 frames at 24fps) instead of re-generating the whole shot.
- Full `VideoTimeline` v1 schema and transition list: [references/models-and-params.md](./references/models-and-params.md).

### F. Nano Banana 3 Power Tools (`gemini-nano-banana-3` / `nb3`)
1. **True Transparent RGBA PNGs:** `imaginarium_image_generate({ prompt, model: "nb3", background: "transparent", resolution: "1k" })` → returns genuine `rgba` PNG (ideal for game sprites, logos, HUD icons, or `craft_video` `image_overlays`).
2. **Stateful Multi-Turn Editing (`continue_job`):** Pass `continue_job: "<prior_google_job_id>"` to `imaginarium_image_generate` or `imaginarium_image_edit` to iterate in the same upstream Gemini interaction context without re-sending all references.
3. **Pixel-Locked Hard Binary Mask Fill:** `imaginarium_image_edit({ prompt, images: ["library:<opaque_base_id>"], mask: "library:<mask_id>", model: "nb3" })`.
   - **Strict contract:** Base image **MUST be opaque RGB** (an RGBA transparent base returns HTTP 400); mask **MUST be lossless PNG** at the exact same pixel dimensions where **white (`>127`) = edit** and **black (`<=127`) = preserve**.
4. **Editable Layered SVG (`output_format: "svg"`):** `imaginarium_image_generate({ prompt, model: "nb3", output_format: "svg" })` → saves **both** `00.svg` (named `<g id="layer-*">` groups + live editable `<text>` nodes) and `01.png` preview. Single-turn only; do not combine with `google_search` or `transparent`.
5. **Multi-Layer Scene Decomposition (`imaginarium_image_decompose`):** Splits any raster image into 3–6 layers saved as `library:{job_id}#0` (clean inpainted opaque background) + `#1..#N` (transparent RGBA cutouts for mist, embers, foreground subjects). Feed `#1..#N` directly into `craft_video` `image_overlays` with `x_end`/`y_end` for instant 2.5D parallax scenes!
6. **Direct Super-Resolution (`imaginarium_image_upscale`):** Upscales any image to `2k`, `4k`, or `8k` (`resolution: "4k"`) while cleanly preserving RGBA alpha channels.

### G. MiniMax H3 (`Ref2VA`, Native 32 kHz Audio & Lip-Sync — Zero ComfyUI)
- **Self-Hosted Open Weights (`minimax-h3-omni`, aliases `h3`, `h3-omni`, `h3-ref2va`, `h3-fl2va`):** Streams binary `multipart/form-data` `input_references` to `vLLM-Omni` (`POST /v1/videos`, default `http://127.0.0.1:8813` via `apexrouter studio up --recipe studio-h3-96gb` or `IMAGINARIUM_MINIMAX_OMNI_URL`). Auto-selects `t2va`, `fl2va`, or `ref2va`. Supports up to **9 images, 3 reference videos, and 3 reference audio clips** (`4–15s`, `480p`/`768p`/`1080p`/`2k`, `$0` marginal API spend).
- **Serverless Cloud (`fal.ai`, requires `FAL_KEY`):**
  - `minimax-h3-lipsync` (`h3-lipsync`): portrait `image` + 1 audio clip (`reference_audios: ["library:<clip_id>"]`) from **5s up to 15 minutes**! Ideal for singing chorus close-ups or narrated monologues.
  - `minimax-h3-max` (`h3-max`): full `T2VA`, `I2VA`, and `Ref2VA` (`≤9` images, `≤3` videos, `≤3` audio clips; `$0.05/$0.08/$0.16/s` at `480p`/`768p`/`1080p–2k`; audio inputs free).
  - `minimax-h3-turbo` (`h3-turbo`): budget `T2VA`/`I2VA` (`$0.025/$0.04/s` at `480p`/`768p`).
- **1-Call Audio Slicer (`imaginarium_slice_audio` / `imaginarium audio slice`):** Extracts an exact `[start_s, start_s + duration_s]` stereo WAV/MP3 slice from any imported song or video directly into `library:{job_id}` so you can feed exact vocal chorus stems into `minimax-h3-lipsync` or `Ref2VA`.
- **Prompt Tag Syntax:** Official MiniMax H3 uses 1-based `<Picture 1>`, `<Video 1>`, `<Audio 1>`, `<Subject 1>`, and `<d> "dialogue" </d>` (shorthand `<IMAGE_1>`/`@Image1`, `<VIDEO_1>`, `<AUDIO_1>` are auto-normalized and index-validated before dispatch). Pure audio-only `Ref2VA` without any image or video reference is rejected.

---

## 4. Non-Obvious Invariants & Gotchas

- **Nano Banana 3 hard mask requires opaque base:** If your base image has an alpha channel (`rgba`), flatten it to opaque RGB (e.g., JPEG or `rgb24` PNG) before passing `mask`, or Google returns HTTP 400.
- **Nano Banana 3 SVG constraints:** `output_format: "svg"` is single-turn (cannot combine with `continue_job`, `google_search`, or `background: "transparent"`).
- **xAI resolution ceiling:** `1080p` is **solo T2V / I2V only**. As soon as you add `reference_images`, `reference_audios` / `voice_id`, `last_frame`, or `keyframes`, cap `resolution` at **`720p`** (otherwise validation returns `400`).
- **xAI `video_extend` duration:** strictly `2–10` seconds (not clamped; values outside `2..=10` return `400`).
- **Voice tagging (Video 1.5):** pass preset voice IDs (`eve`, `ara`, `leo`, `rex`, …) in `reference_audios` (max 3) or shorthand `voice_id`, and reference them in the prompt with `<AUDIO_0>`, `<AUDIO_1>`, `<AUDIO_2>`.
- **Network/HTTP mode refuses bare filesystem paths:** over HTTP (`imaginarium serve`) or MCP proxy (`IMAGINARIUM_URL`), always import local files first via `imaginarium_import_media` / `POST /v1/library/import` and pass `library:{job_id}`.
- **Stdio MCP scripting gotcha:** if driving `imaginarium mcp` directly from a script, keep stdin open until the JSON-RPC response matching your request `id` arrives — closing stdin early exits the server before async tools finish.
- **CLI parity:** every MCP workflow also works from the shell (`imaginarium models`, `estimate`, `image gen|edit|decompose|upscale`, `video gen|edit|extend|extract-frame`, `audio analyze`, `library import`, `jobs ls|get|wait`).

---

## 5. Verification Checklist

Before declaring a media task done:
1. Confirm every referenced `job_id` reached `status: "done"` with `ok: true` and a non-null local file path / `content_url`.
2. For crafted videos, verify with `ffprobe` (or visual frame inspection) that duration matches expectations, audio + video streams are both present, and playback is uniform H.264 `High` / `yuv420p`.
3. Report exact output file paths, library `job_id`s, and approximate spend to the user.
