# Imaginarium-RS Reference: Models, MCP Tools & Timeline v1.1

## 1. Full Model Catalog (19 Models)

### Image Models (7)

| Canonical ID | Aliases | Provider | Edit Refs | Resolutions | Notes |
|---|---|---|---|---|---|
| `gemini-nano-banana-3` | `nano-banana`, `nano-banana-3`, `nb3`, `nb-3`, `gemini-image`, `google-image` | Google | 1–14 | `1k`, `2k`, `4k`, `8k` | **Flagship Google image**: RGBA `transparent`, hard binary `mask`, `decompose`, layered `svg`, direct `upscale` (2K–8K), `thinking_level`, `google_search`, `continue_job`, AR `1:4`/`4:1`/`1:8`/`8:1`. Pricing: `$0.0336` 1K, `$0.0672` 2K, `$0.1344` 4K, `$0.3402` 8K. |
| `gemini-nano-banana-2.1` | `nano-banana-2.1`, `nb-2.1` | Google | 1–14 | `1k`, `2k`, `4k` | Previous-gen multi-ref stills |
| `gemini-3.1-flash-lite-image` | `nb-lite`, `nano-banana-lite`, `gemini-image-lite` | Google | 1–14 | `1k`, `2k`, `4k` | Fastest / lowest-cost Google image tier |
| `gemini-3-pro-image` | `nb-pro`, `nano-banana-pro`, `gemini-pro-image` | Google | 1–14 | `1k`, `2k`, `4k` | Gemini 3 Pro image tier |
| `grok-imagine-image-2.0` | `2.0`, `image-2.0`, `image-2`, `imagine-2` | xAI | 1–5 | `1k`, `1.5k`, `2k` | Supports `quality: "low" \| "medium"` (400 on other models) |
| `grok-imagine-image` | `image` | xAI | 1–3 | `1k`, `2k` | Default xAI image model |
| `grok-imagine-image-quality` | `quality`, `image-quality` | xAI | 1–3 | `1k`, `2k` | Legacy retired alias; upstream redirects to Image 2.0 `quality=low` |

### Video Models (8)

| Canonical ID | Aliases | Provider | Duration | Resolutions | Refs / Anchors | Pricing / Notes |
|---|---|---|---|---|---|---|
| `grok-imagine-video-1.5` | `1.5`, `video-1.5`, `i2v` | xAI | 1–15s | `480p`, `720p`, `1080p`* | `image` + `last_frame` + 4 `keyframes` + 14 `reference_images` + 3 `reference_audios` (combinable) | `$0.08`/`$0.14`/`$0.25`/s; supports `21:9`, `5:2` |
| `grok-imagine-video-1.5-lite` | `1.5-lite`, `video-1.5-lite`, `lite` | xAI | 1–15s | `480p`, `720p`, `1080p`* | Same combinable inputs as `1.5` | `$0.02`/`$0.03`/`$0.14`/s; ideal for B-roll |
| `grok-imagine-video` | `video` | xAI | 1–15s | `480p`, `720p` | Legacy; **required for `video_edit` (≤8.4s input!) & `video_extend` (2–10s)** | `$0.05`/`$0.07`/s; cannot mix `image` + `reference_images` |
| `gemini-omni-1.2-flash` | `omni`, `omni-1.2`, `gemini-video`, `google-video` | Google | 3–15s | `360p`, `720p`, `1080p`, `4k` | ≤6 `reference_images`; `image`+`last_frame` interpolation (3–10s) | `$0.05`–`$0.25`/s; rich native ambient foley |
| `minimax-h3-lipsync` | `h3-lipsync`, `lipsync` | `fal.ai` | **5–900s** | `480p`, `768p`, `1080p` | 1 portrait `image` (AR `0.4–2.5`, incl. native `21:9`!) + 1 audio slice | `$0.05`/`$0.08`/`$0.16`/s; `enable_transcription: true` default; 1-frame exact sync |
| `minimax-h3-max` | `h3-max` | `fal.ai` | 5–15s | `480p`, `768p`, `1080p`, `2k` | ≤9 `reference_images`, ≤3 `reference_videos`, ≤3 `reference_audios` (`Ref2VA`) | `$0.05`/`$0.08`/`$0.16`/s; audio refs free; native 32 kHz stereo |
| `minimax-h3-turbo` | `h3-turbo` | `fal.ai` | 5–15s | `480p`, `768p` | Budget `T2VA` / `I2VA` | `$0.025`/`$0.04`/s |
| `minimax-h3-omni` | `h3`, `h3-omni`, `h3-ref2va`, `h3-fl2va` | Self-hosted (`vLLM-Omni`) | 4–15s | `480p`, `768p`, `1080p`, `2k` | ≤9 images, ≤3 videos, ≤3 audios; auto-selects `t2va`/`fl2va`/`ref2va` | **`$0.00` marginal API spend** (`http://127.0.0.1:8813` via `ApexRouter-RS` Vast.ai tunnel) |

*\*On xAI `1.5` and `1.5-lite`, `1080p` is solo T2V/I2V only. Any call using `reference_images`, `reference_audios`/`voice_id`, `last_frame`, or `keyframes` must use `720p` or `480p`.*

### Speech / TTS Models (4)

| Canonical ID | Aliases | Provider | Cost | Notes |
|---|---|---|---|---|
| `gemini-3.8-flash-tts` | `gemini-tts`, `google-tts`, `tts` | Google | ~$0.018 / 1k chars | 30 voices (`Aoede`, `Despina`, `Kore`, `Leda`, `Charon`, …) + structured `style` acting direction + `<short pause>`/`<breath>` tags |
| `gemini-3.8-flash-lite-tts` | `gemini-tts-lite`, `tts-lite` | Google | ~$0.010 / 1k chars | Fast/budget acting-directed TTS |
| `grok-tts` | `xai-tts`, `grok-voice` | xAI | $0.015 / 1k chars | Voices `eve`, `ara`, `rex`, `sal`, `leo` + custom voice IDs + `[pause]`/`[whisper]`/`[sigh]` tags (`language` required) |
| `local-tts` | `local`, `kokoro`, `pocket-tts` | Local | **$0.00** | `IMAGINARIUM_LOCAL_TTS_URL` (ApexOS Kokoro `:8770/synth` or OpenAI `/v1/audio/speech` Pocket-TTS) |

### Audio Semantic Analysis Models (`imaginarium_analyze_audio` with `semantic: true`)
Uses your existing `[google] api_key` (`GEMINI_API_KEY`):
- **`gemini-4-neon`** *(default flagship, ~$0.08–$0.15 / 5-min song)* — best musical turnaround detection, emotional peaks, and facial/acting cues.
- **`gemini-3.8-flash`** *(fast/budget, ~$0.02 / 5-min song)* — solid section/phrase timestamps.
- Also supported: `gemini-4-argon`, `gemini-4-carbon`, `gemini-4-hydrogen`, `gemini-3.1-pro-preview`, `gemini-2.5-flash`, `gemini-2.5-pro`.

---

## 2. All 20 MCP Tools at a Glance

| Tool | Spend | Default Blocking? | Primary Use |
|---|---|---|---|
| `imaginarium_models` | Free | Sync | List 19 models, capabilities, active provider keys, Blender &amp; SVG status |
| `imaginarium_estimate` | Free | Sync | Estimate USD cost before generating (resolution-aware up to `8k`) |
| `imaginarium_image_generate` | Paid | Sync | T2I (NB3 `transparent`, `svg`, `thinking_level`, `google_search`, `continue_job`) |
| `imaginarium_image_edit` | Paid | Sync | 1–14 ref edit / NB3 pixel-locked hard binary `mask` fill |
| `imaginarium_image_decompose` | Paid | Sync | NB3 multi-layer scene decomposition (`#0` BG + `#1..#N` RGBA cutouts) |
| `imaginarium_image_upscale` | Paid | Sync | NB3 direct `2k` / `4k` / `8k` super-resolution (preserves alpha) |
| `imaginarium_video_generate` | Paid / Free* | **Blocks** (`no_wait: false`) | T2V, I2V, R2V, `last_frame`, `keyframes`, voices, MiniMax H3 Lip-Sync & `Ref2VA` |
| `imaginarium_video_edit` | Paid | **Blocks** (`no_wait: false`) | V2V prompt-guided restyle of an existing clip / Blender guide (legacy `model: "video"`, ≤8.4s) |
| `imaginarium_video_extend` | Paid | **Blocks** (`no_wait: false`) | Extend from last frame by `2..=10`s |
| `imaginarium_craft_blender` | Free (`$0`) | **Async** (`wait: false`) | Headless Blender 5.2 3D (`parallax_3d`, `motion_guide`, `audio_reactive`, `emblem_3d`) — run sequentially! |
| `imaginarium_craft_svg` | Free (`$0`) | Sync | Offline headless Chromium animated SVG → MP4 or VP9 `yuva420p` transparent alpha WebM (`custom`/NB3 `--svg`, `lower_third`, `rubber_stamp`, `terminal_type`, `kinetic_lyrics`) |
| `imaginarium_import_media` | Free | Sync | Import local file (≤40 MB) or base64 into library |
| `imaginarium_speech_generate` | Paid / Free | Sync | Synthesize VO into `library:{job_id}` (Google 3.8 TTS, Grok TTS, Local TTS) |
| `imaginarium_analyze_audio` | Free / ~$0.02–$0.15 | Sync | Stage-1 DSP (BPM, downbeats, stereo `vocal_pauses`) + optional `semantic: true` Stage-2/3 (`lipsync_blocks`, `facial_expression_cue`, `emotional_peaks`) |
| `imaginarium_slice_audio` | Free | Sync | Sample-accurate `ffmpeg` trim `[start_s, start_s + duration_s]` → `library:{job_id}` WAV/MP3 |
| `imaginarium_extract_frame` | Free | Sync | Extract `first`/`last`/`timestamp_s` lossless PNG into library |
| `imaginarium_craft_video` | Free | **Async** (`wait: false`) | Assemble `VideoTimeline` v1.1 + `audio_tracks` + RGBA `image_overlays` + `default_transition` + EBU R128 `loudnorm` |
| `imaginarium_job_status` | Free | Sync (polls once) | Check job status & advance non-terminal remote video jobs |
| `imaginarium_job_wait` | Free | Blocks until done | Wait for an async video job to finish |
| `imaginarium_jobs_list` | Free | Sync | Recent library jobs (default 20, max 100) |

---

## 3. `VideoTimeline` v1.1 Schema (`imaginarium_craft_video`)

```json
{
  "version": 1,
  "width": 1456,
  "height": 624,
  "fps": 24,
  "video_fade_in_s": 1.2,
  "video_fade_out_s": 2.2,
  "audio_fade_in_s": 0.25,
  "audio_fade_out_s": 1.6,
  "style": {
    "caption_fontsize": 32,
    "caption_color": "#ECE8DE",
    "card_bg": "#06070a",
    "letterbox_frac": 0.0,
    "letterbox_reveal_s": 0.0,
    "loudnorm": true,
    "default_transition": { "kind": "dip_black", "dur_s": 0.22 }
  },
  "music": {
    "job_id": "<audio_job_id>",
    "in_s": 0.0,
    "start_s": 0.0,
    "gain_db": 0.0,
    "fade_in_s": 0.2,
    "fade_out_s": 1.6
  },
  "audio_tracks": [
    { "job_id": "library:<vo_cue_id>", "start_s": 1.2, "gain_db": 0.0, "fade_in_s": 0.04, "fade_out_s": 0.08 }
  ],
  "overlays": [
    { "text": "CENTERED SUBTITLE", "start_s": 1.2, "end_s": 5.0, "x": -1, "y": -52, "bg_box": true }
  ],
  "image_overlays": [
    {
      "job_id": "library:<transparent_or_decompose_id>#2",
      "start_s": 0.5,
      "end_s": 8.0,
      "x": 40,
      "y": 40,
      "x_end": 120,
      "width": 256,
      "opacity": 0.9,
      "fade_in_s": 0.5,
      "fade_out_s": 0.5
    }
  ],
  "clips": [
    {
      "kind": "clip",
      "job_id": "<intro_broll_id>",
      "in_s": 0.083,
      "out_s": 8.875,
      "gain_db": -96.0
    },
    {
      "kind": "clip",
      "job_id": "<lipsync_clip_id>",
      "in_s": 0.0,
      "out_s": 10.1667,
      "gain_db": -96.0,
      "transition": { "kind": "flash_white", "dur_s": 0.25 }
    },
    {
      "kind": "clip",
      "job_id": "<snap_cut_clip_id>",
      "in_s": 0.083,
      "out_s": 6.083,
      "gain_db": -96.0,
      "transition": { "kind": "cut" }
    }
  ],
  "note": "Master cut v1"
}
```

### Limits & Transition Rules
- **Max segments:** `96` per timeline · **Max `audio_tracks`:** `32` · **Max `image_overlays`:** `16`.
- **`style.default_transition`:** Automatically applies to every segment `i > 0` whose own `transition` is omitted. Setting `{ kind: "dip_black", dur_s: 0.22 }` gives dark cinema videos silky micro-dips with **zero lip-sync drift**; individual clips can still override with `"flash_white"` on drops or `"cut"` for sharp hard cuts.
- **Zero-overlap transitions (exact beat & lip-sync durations preserved):** `"cut"`, `"dip_black"` (symmetric tail+head fade to black), `"flash_white"` (symmetric flash across the cut).
- **Overlapping `xfade` transitions (shortens total runtime by `dur_s` per xfade — NEVER use directly into a lip-sync clip without offsetting!):** `"fade"`, `"fadeblack"`, `"fadewhite"`, `"dissolve"`, `"wipeleft"`, `"wiperight"`, `"wipeup"`, `"wipedown"`, `"slideleft"`, `"slideright"`, `"smoothleft"`, `"smoothright"`, `"circleopen"`, `"circleclose"`, `"radial"`, `"pixelize"`, `"zoomin"`, `"hblur"`, `"diagtl"`, `"diagtr"`, `"diagbl"`, `"diagbr"`.
- **Uniform encoding guarantee:** Every segment normalizes to H.264 `High` / `yuv420p` (`setsar=1`) with content-hash caching (`craft-segcache`).
