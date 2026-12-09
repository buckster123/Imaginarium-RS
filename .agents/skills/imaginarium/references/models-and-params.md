# Imaginarium-RS Reference: Models, Parameters & Timeline v1

## 1. Full Model Catalog (15 Models)

### Image Models

| Canonical ID | Aliases | Provider | Edit Refs | Resolutions | Notes |
|---|---|---|---|---|---|
| `gemini-nano-banana-3` | `nano-banana`, `nano-banana-3`, `nb3`, `nb-3`, `gemini-image`, `google-image` | Google | 1–14 | `1k`, `2k`, `4k`, `8k` | **Flagship Google image**: RGBA `transparent`, hard binary `mask`, `decompose`, layered `svg`, direct `upscale` (2K–8K), `thinking_level`, `google_search`, `continue_job`, AR `1:4`/`4:1`/`1:8`/`8:1` |
| `gemini-nano-banana-2.1` | `nano-banana-2.1`, `nb-2.1` | Google | 1–14 | `1k`, `2k`, `4k` | Previous-gen multi-ref stills |
| `gemini-3.1-flash-lite-image` | `nb-lite`, `nano-banana-lite`, `gemini-image-lite` | Google | 1–14 | `1k`, `2k`, `4k` | Fastest / lowest-cost Google image tier |
| `gemini-3-pro-image` | `nb-pro`, `nano-banana-pro`, `gemini-pro-image` | Google | 1–14 | `1k`, `2k`, `4k` | Gemini 3 Pro image tier |
| `grok-imagine-image-2.0` | `2.0`, `image-2.0`, `image-2`, `imagine-2` | xAI | 1–5 | `1k`, `1.5k`, `2k` | Supports `quality: "low" \| "medium"` (400 on other models) |
| `grok-imagine-image` | `image` | xAI | 1–3 | `1k`, `2k` | Default xAI image model |
| `grok-imagine-image-quality` | `quality`, `image-quality` | xAI | 1–3 | `1k`, `2k` | Legacy retired alias; upstream redirects to Image 2.0 `quality=low` |

### Video Models

| Canonical ID | Aliases | Provider | Duration | Resolutions | Refs / Anchors | Cinema AR |
|---|---|---|---|---|---|---|
| `grok-imagine-video-1.5` | `1.5`, `video-1.5`, `i2v` | xAI | 1–15s | `480p`, `720p`, `1080p`* | `image` + `last_frame` + 4 `keyframes` + 14 `reference_images` + 3 `reference_audios` (all combinable) | `21:9`, `5:2` |
| `grok-imagine-video-1.5-lite` | `1.5-lite`, `video-1.5-lite`, `lite` | xAI | 1–15s | `480p`, `720p`, `1080p`* | Budget sibling (~`$0.02` 480p / `$0.03` 720p / `$0.14` 1080p per s); same combinable inputs | `21:9`, `5:2` |
| `grok-imagine-video` | `video` | xAI | 1–15s | `480p`, `720p` | Legacy; default for `video_edit` & `video_extend` (2–10s). Cannot mix `image` + `reference_images`. | Standard |
| `gemini-omni-1.2-flash` | `omni`, `omni-1.2`, `gemini-video`, `google-video` | Google | 3–15s | `360p`, `720p`, `1080p`, `4k` | Up to 6 `reference_images`; `image` + `last_frame` interpolation (3–10s); native audio-visual | Standard |

*\*On xAI `1.5` and `1.5-lite`, `1080p` is solo T2V/I2V only. Any call using `reference_images`, `reference_audios`/`voice_id`, `last_frame`, or `keyframes` must use `720p` or `480p`.*

### Speech / TTS Models

| Canonical ID | Aliases | Provider | Cost | Notes |
|---|---|---|---|---|
| `gemini-3.8-flash-tts` | `gemini-tts`, `google-tts`, `tts` | Google | ~$0.018 / 1k chars | 30 prebuilt voices (`Aoede`, `Kore`, `Leda`, `Despina`, `Charon`, …) + natural-language `style` acting direction |
| `gemini-3.8-flash-lite-tts` | `gemini-tts-lite`, `tts-lite` | Google | ~$0.010 / 1k chars | Fast/budget acting-directed TTS |
| `grok-tts` | `xai-tts`, `grok-voice` | xAI | $0.015 / 1k chars | Voices `eve`, `ara`, `rex`, `sal`, `leo` + custom voice IDs + inline `[pause]`/`[whisper]`/`[sigh]` tags |
| `local-tts` | `local`, `kokoro`, `pocket-tts` | Local | **$0.00** | Calls `IMAGINARIUM_LOCAL_TTS_URL` (ApexOS Kokoro `/synth` or OpenAI `/v1/audio/speech` Pocket-TTS) |

---

## 2. All 17 MCP Tools at a Glance

| Tool | Spend | Default Blocking? | Primary Use |
|---|---|---|---|
| `imaginarium_models` | Free | Sync | List 15 models, capabilities, active provider keys |
| `imaginarium_estimate` | Free | Sync | Estimate USD cost before generating (resolution-aware up to `8k`) |
| `imaginarium_image_generate` | Paid | Sync | Text-to-image (NB3 `transparent`, `svg`, `thinking_level`, `google_search`, `continue_job`) |
| `imaginarium_image_edit` | Paid | Sync | 1–14 ref edit / NB3 pixel-locked hard binary `mask` fill |
| `imaginarium_image_decompose` | Paid | Sync | NB3 multi-layer scene decomposition (`#0` BG + `#1..#N` RGBA cutouts) |
| `imaginarium_image_upscale` | Paid | Sync | NB3 direct `2k` / `4k` / `8k` super-resolution (preserves alpha) |
| `imaginarium_video_generate` | Paid | **Blocks** (`no_wait: false`) | T2V, I2V, R2V, `last_frame`, `keyframes`, voices |
| `imaginarium_video_edit` | Paid | **Blocks** (`no_wait: false`) | Prompt-guided edit of an existing video |
| `imaginarium_video_extend` | Paid | **Blocks** (`no_wait: false`) | Extend from last frame by `2..=10`s |
| `imaginarium_import_media` | Free | Sync | Import local file (≤40 MB) or base64 into library |
| `imaginarium_speech_generate` | Paid / Free | Sync | Synthesize narration/voiceover into `library:{job_id}` (Google 3.8 TTS, xAI Grok TTS, Local TTS) |
| `imaginarium_analyze_audio` | Free | Sync | BPM, downbeats, energy sections, beat-locked `suggested_shots` |
| `imaginarium_extract_frame` | Free | Sync | Extract `first`/`last`/`timestamp_s` PNG into library |
| `imaginarium_craft_video` | Free | **Async** (`wait: false`) | Assemble `VideoTimeline` v1 + RGBA `image_overlays` via local ffmpeg |
| `imaginarium_job_status` | Free | Sync (polls once) | Check job status & advance non-terminal remote video jobs |
| `imaginarium_job_wait` | Free | Blocks until done | Wait for an async video job to finish |
| `imaginarium_jobs_list` | Free | Sync | Recent library jobs (default 20, max 100) |

---

## 3. `VideoTimeline` v1 Schema (`imaginarium_craft_video`)

```json
{
  "version": 1,
  "width": 1456,
  "height": 624,
  "fps": 24,
  "video_fade_in_s": 1.0,
  "video_fade_out_s": 2.0,
  "audio_fade_in_s": 0.0,
  "audio_fade_out_s": 2.5,
  "style": {
    "caption_fontsize": 32,
    "caption_color": "#f5e6d3",
    "card_bg": "#08090c",
    "letterbox_frac": 0.0,
    "letterbox_reveal_s": 0.0,
    "loudnorm": true
  },
  "music": {
    "job_id": "<audio_job_id>",
    "in_s": 0.0,
    "start_s": 0.0,
    "gain_db": 0.0,
    "fade_in_s": 0.0,
    "fade_out_s": 2.5
  },
  "overlays": [
    { "text": "MASTER OVERLAY", "start_s": 2.0, "end_s": 6.0, "x": 60, "y": 540 }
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
      "kind": "card",
      "dur_s": 2.5,
      "card_color": "#08090c",
      "captions": [
        { "text": "TITLE", "start_s": 0.4, "end_s": 2.2, "x": 120, "y": 280, "fontsize": 56 }
      ]
    },
    {
      "kind": "clip",
      "job_id": "<video_job_id>",
      "in_s": 0.083,
      "out_s": 8.083,
      "speed": 1.0,
      "gain_db": -96.0,
      "transition": { "kind": "dip_black", "dur_s": 0.4 }
    },
    {
      "kind": "still",
      "job_id": "<image_job_id>",
      "dur_s": 4.0,
      "zoom_from": 1.0,
      "zoom_to": 1.12,
      "transition": { "kind": "dissolve", "dur_s": 0.5 }
    }
  ],
  "note": "Master cut v1"
}
```

### Limits & Rules
- **Max segments:** `96` per timeline.
- **Canvas defaults:** `width`, `height`, `fps` default to the first clip's (even-floored; fps fallback `24`).
- **Segment `in_s` / `out_s`:** `out_s: 0` (or omitted) uses full remaining duration; `speed` is `0.5..=2.0`.
- **Uniform encoding guarantee:** Every segment is explicitly encoded to H.264 `High` / `yuv420p` (`setsar=1`) before stream-copy concat or bounded-batch `xfade`, avoiding player profile-reset glitches.

### Supported Incoming `transition.kind` Values (on segment index `i > 0`)
- **Zero-overlap (exact beat-aligned durations preserved):**
  - `"cut"` (default)
  - `"dip_black"` (fade out to black at end of `i-1`, fade in from black at start of `i`)
  - `"flash_white"` (high-impact white flash across the cut — great for chorus drops)
- **Overlapping ffmpeg `xfade` (note: shortens total runtime by `dur_s` per xfade!):**
  - `"fade"`, `"fadeblack"`, `"fadewhite"`, `"dissolve"`
  - `"wipeleft"`, `"wiperight"`, `"wipeup"`, `"wipedown"`
  - `"slideleft"`, `"slideright"`, `"smoothleft"`, `"smoothright"`
  - `"circleopen"`, `"circleclose"`, `"radial"`, `"pixelize"`, `"zoomin"`, `"hblur"`
  - `"diagtl"`, `"diagtr"`, `"diagbl"`, `"diagbr"`
