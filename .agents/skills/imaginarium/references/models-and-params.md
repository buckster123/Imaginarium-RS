# Imaginarium-RS Reference: Models, MCP Tools & Timeline v1.1

## 1. Full Model Catalog (33 Models · 4-Tier `LicenseTier` Firewall)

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

### Video Models (14 — Cloud + Artist-Safe `$0` Open Weights)

| Canonical ID | Aliases | Provider (`LicenseTier`) | Duration / Cadence | Resolutions / Grid | Refs / Conditioning | Pricing / Notes |
|---|---|---|---|---|---|---|
| `grok-imagine-video-1.5` | `1.5`, `video-1.5`, `i2v` | xAI (`commercial_api`) | 1–15s | `480p`, `720p`, `1080p`* | `image` + `last_frame` + 4 `keyframes` + 14 `reference_images` + 3 `reference_audios` (combinable) | `$0.08`/`$0.14`/`$0.25`/s; supports `21:9`, `5:2` |
| `grok-imagine-video-1.5-lite` | `1.5-lite`, `video-1.5-lite`, `lite` | xAI (`commercial_api`) | 1–15s | `480p`, `720p`, `1080p`* | Same combinable inputs as `1.5` | `$0.02`/`$0.03`/`$0.14`/s; ideal for B-roll |
| `grok-imagine-video` | `video` | xAI (`commercial_api`) | 1–15s | `480p`, `720p` | Legacy; **required for cloud `video_edit` (≤8.4s!) & `video_extend` (2–10s)** | `$0.05`/`$0.07`/s; cannot mix `image` + `reference_images` |
| `gemini-omni-1.2-flash` | `omni`, `omni-1.2`, `gemini-video`, `google-video` | Google (`commercial_api`) | 3–15s | `360p`, `720p`, `1080p`, `4k` | ≤6 `reference_images`; `image`+`last_frame` interpolation (3–10s) | `$0.05`–`$0.25`/s; rich native ambient foley |
| `minimax-h3-lipsync` | `h3-lipsync`, `lipsync` | `fal.ai` (`commercial_api`) | **5–900s** | `480p`, `768p`, `1080p` | 1 portrait `image` (AR `0.4–2.5`, incl. native `21:9`!) + 1 audio slice | `$0.05`/`$0.08`/`$0.16`/s; `enable_transcription: true` default; 1-frame exact sync |
| `minimax-h3-max` | `h3-max` | `fal.ai` (`commercial_api`) | 5–15s | `480p`, `768p`, `1080p`, `2k` | ≤9 `reference_images`, ≤3 `reference_videos`, ≤3 `reference_audios` (`Ref2VA`, **max 12 combined**) | `$0.05`/`$0.08`/`$0.16`/s; audio refs free; native 32 kHz stereo |
| `minimax-h3-turbo` | `h3-turbo` | `fal.ai` (`commercial_api`) | 5–15s | `480p`, `768p` | Budget `T2VA` / `I2VA` | `$0.025`/`$0.04`/s |
| `minimax-h3-omni` | `h3`, `h3-omni`, `h3-ref2va`, `h3-fl2va` | `vLLM-Omni` (`custom_restricted`) | 4–15s (`17k+5`) | `480p`, `768p`, `1080p`, `2k` (`32px`) | ≤9 images, ≤3 videos, ≤3 audios (max 12), ControlNet + `guide_files` + signed `timeline_guides` (`0, 36, -22`), dynamic `loras`, `continue_from` (`22f`), `audio_mode: "lock_source"`, `sigma_preset` | **`$0.00` marginal API spend** (`:8813`); native 32 kHz stereo |
| `wan22-ti2v-5b` | `wan22-5b`, `wan-ti2v`, `wan-5b` | `vLLM-Omni` (`apache2`) | 2–10s (`4k+1`) | `480p`, `720p` (`16px` · `1280×704`) | T2V + I2V (`image`, `last_frame`) | **`$0.00` Apache-2.0** workhorse (~21–30 GiB BF16, `flow_shift=5.0` @ 720p) |
| `wan22-t2v-a14b` | `wan22-t2v`, `wan-t2v` | `vLLM-Omni` (`apache2`) | 2–10s (`4k+1`) | `480p`, `720p` (`16px`) | T2V (`boundary_ratio=0.875`) | **`$0.00` Apache-2.0** 28B/14B MoE high-motion cinema |
| `wan22-i2v-a14b` | `wan22-i2v`, `wan-i2v` | `vLLM-Omni` (`apache2`) | 2–10s (`4k+1`) | `480p`, `720p` (`16px`) | I2V (`image`, `last_frame`, `boundary_ratio=0.875`) | **`$0.00` Apache-2.0** flagship hero I2V cinema |
| `wan-vace-14b` | `vace`, `wan-vace` | `vLLM-Omni` (`apache2`) | 2–10s (`4k+1`) | `480p`, `720p` (`16px`) | **Visual Forge 5-Pass Bridge** (`control_type`, `control_reference`, `source_reference`, `mask_reference`, `control_context_scale`) | **`$0.00` Apache-2.0** audio-reactive shader → photoreal V2V & inpaint |
| `ltx-2.5` | `ltx25`, `ltx` | `vLLM-Omni` (`indie_safe`) | 2–15s (`8k+1` or omit!) | `720p` (`32px` 1-stage `960×544`) / `1080p` (`64px` 2-stage `1920×1088`) | T2V + I2V (`image`); `CFG=1.0`, `8` / `8+3` steps | **`$0.00` Indie-Safe (<$10M/yr)** with **native 48 kHz stereo audio** |
| `wan-animate-2` | `animate2`, `wan-animate` | Sidecar `:8817` (`apache2`) | `4k+1` | `16px` | `image` (character plate) + `reference_videos[0]` (driving dance video); decoupled prompt linted in Rust | **`$0.00` Apache-2.0** full-body dance & character transfer (10-step distilled `CFG=1.0`) |

*\*On xAI `1.5` and `1.5-lite`, `1080p` is solo T2V/I2V only. Any call using `reference_images`, `reference_audios`/`voice_id`, `last_frame`, or `keyframes` must use `720p` or `480p`.*

### Speech / TTS Models (4)

| Canonical ID | Aliases | Provider | Cost | Notes |
|---|---|---|---|---|
| `gemini-3.8-flash-tts` | `gemini-tts`, `google-tts`, `tts` | Google | ~$0.018 / 1k chars | 30 voices (`Aoede`, `Despina`, `Kore`, `Leda`, `Charon`, …) + structured `style` acting direction + `<short pause>`/`<breath>` tags |
| `gemini-3.8-flash-lite-tts` | `gemini-tts-lite`, `tts-lite` | Google | ~$0.010 / 1k chars | Fast/budget acting-directed TTS |
| `grok-tts` | `xai-tts`, `grok-voice` | xAI | $0.015 / 1k chars | Voices `eve`, `ara`, `rex`, `sal`, `leo` + custom voice IDs + `[pause]`/`[whisper]`/`[sigh]` tags (`language` required) |
| `local-tts` | `local`, `kokoro`, `pocket-tts` | Local | **$0.00** | `IMAGINARIUM_LOCAL_TTS_URL` (ApexOS Kokoro `:8770/synth` or OpenAI `/v1/audio/speech` Pocket-TTS) |

### Music & SFX Models (8 — Google Lyria 4 + Self-Hosted `$0` Open Weights)

| Canonical ID | Aliases | Provider / Port | Duration | Notes |
|---|---|---|---|---|
| `lyria-4` | `lyria`, `lyria4`, `google-music`, `gemini-music` | Google (`GEMINI_API_KEY`, `/v1beta/interactions`) | 45–300s | **48 kHz stereo studio co-production (`$0.10`/request)**: emits audio + structured `song_plan.txt` (BPM/structure/lyrics), supports `reference_audio` conditioning (Audio Forge seeds!) &amp; stateful `continue_job` (`previous_interaction_id`) stem/section edits; SynthID watermarked |
| `minimax-music-3` | `music3`, `music-3`, `h3-music` | Self-hosted `sgl-omni` (`:8814`) | 10–300s | Flagship open vocal + instrumental songs; 3-tier Structured Captions; commercial <$20M/yr |
| `ace-music-v1-flash` | `ace-flash`, `acemusic`, `ace-music` | Self-hosted (`:23765`) | 10–600s | 48 kHz full songs & instrumentals up to 10 min on 8–24 GB VRAM (`[Section - Arrangement]` tags); requires `ACE Music` (`https://acemusic.ai`) attribution |
| `acestep-1.5-xl` | `acestep-xl`, `ace-xl` | Self-hosted (`:8815`) | 10–300s | MIT-licensed 4B DiT vocal/instrumental music (FastAPI or `acestep.cpp`) |
| `acestep-1.5` | `acestep`, `ace-turbo` | Self-hosted (`:8815`) | 10–300s | MIT-licensed ultra-fast turbo vocal/instrumental music (runs on CPU/laptops via `acestep.cpp`) |
| `stable-audio-3-medium` | `sa3-medium`, `sa3`, `stable-audio` | Self-hosted (`:8816`) | 1–47s | 1.4B licensed-data instrumental scores, ambient beds, & rich SFX (`music_generate` + `sfx_generate`) |
| `stable-audio-3-small-music` | `sa3-small-music`, `sa3-music` | Self-hosted (`:8816`) | 1–11s | Compact CPU-capable instrumental stems & loops |
| `stable-audio-3-small-sfx` | `sa3-sfx`, `sfx` | Self-hosted (`:8816`) | 1–11s | 433M CPU-capable foley, risers & UI/cinema SFX (~2 GB RAM, 5s in ~0.7s) |

### Audio Semantic Analysis Models (`imaginarium_analyze_audio` with `semantic: true`)
Uses your existing `[google] api_key` (`GEMINI_API_KEY`):
- **`gemini-4-neon`** *(default flagship, ~$0.08–$0.15 / 5-min song)* — best musical turnaround detection, emotional peaks, and facial/acting cues.
- **`gemini-3.8-flash`** *(fast/budget, ~$0.02 / 5-min song)* — solid section/phrase timestamps.
- Also supported: `gemini-4-argon`, `gemini-4-carbon`, `gemini-4-hydrogen`, `gemini-3.1-pro-preview`, `gemini-2.5-flash`, `gemini-2.5-pro`.

---

## 2. All 53 MCP Tools at a Glance

| Tool | Spend | Default Blocking? | Primary Use |
|---|---|---|---|
| `imaginarium_models` | Free | Sync | List 33 models (filterable by `license_tier`), capabilities, active provider keys, Blender, SVG &amp; Video QA status |
| `imaginarium_estimate` | Free | Sync | Estimate USD cost before generating (`image \| video \| music \| sfx \| speech`, resolution-aware up to `8k`) |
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
| `imaginarium_music_generate` | `$0.10` (`lyria-4`) / Free (`$0` API) | Sync | Google `lyria-4` (`$0.10`/track, Song Plan, `reference_audio`, `continue_job`) + open-weight songs (`minimax-music-3`, `ace-music-v1-flash`, `acestep-1.5/xl`, `stable-audio-3-medium`), `n=1..8` sweeps |
| `imaginarium_sfx_generate` | Free (`$0` API) | Sync | Open-weight foley, risers & beds (`stable-audio-3-small-sfx` CPU-capable or `stable-audio-3-medium`) |
| `imaginarium_analyze_audio` | Free / ~$0.02–$0.15 | Sync | Stage-1 DSP (BPM, downbeats, stereo `vocal_pauses`) + optional `semantic: true` Stage-2/3 (`lipsync_blocks`, `facial_expression_cue`, `emotional_peaks`) |
| `imaginarium_slice_audio` | Free | Sync | Sample-accurate `ffmpeg` trim `[start_s, start_s + duration_s]` → `library:{job_id}` WAV/MP3 |
| `imaginarium_extract_frame` | Free | Sync | Extract `first`/`last`/`timestamp_s` lossless PNG into library |
| `imaginarium_video_qa` | Free (Tier 0/1) | Sync | 3-Tier Video Quality &amp; Motion Gate (Tier-0 pure-Rust optical flow + freeze/jump, optional Tier-1 V-JEPA 2 physics sidecar, optional Tier-2 Gemini Flash VLM) |
| `imaginarium_craft_video` | Free | **Async** (`wait: false`) | Assemble `VideoTimeline` v1.1 (`auto_pad_xfade`, ≤32 `audio_tracks`, ≤32 RGBA `image_overlays`, musical-event FX, `default_transition`, EBU R128 `loudnorm`) |
| `imaginarium_job_status` | Free | Sync (polls once) | Check job status & advance non-terminal remote video jobs |
| `imaginarium_job_wait` | Free | Blocks until done | Wait for an async video job to finish |
| `imaginarium_jobs_list` | Free | Sync | Recent library jobs (default 20, max 100) |
| `imaginarium_review_create` | Free (`$0`) | Sync | Publish media candidates (audio, video, images, scripts, synced A/B) to LAN Screening Room (`/#/screening/{id}`) |
| `imaginarium_review_wait` | Free (`$0`) | Blocks until user submits | Wait for user votes, star ratings, winner picks, and notes from the LAN Screening Room |
| `imaginarium_forge_project` | Free (`$0`) | Sync | Create, get, or list Audio Forge Mk2 projects |
| `imaginarium_forge_command` | Free (`$0`) | Sync | Dispatch ordered `AudioCommand` mutations (tempo, tracks, patterns, clips, params, mixer, sends, automation, groove, FX, `LockMode`) |
| `imaginarium_forge_checkpoint` | Free (`$0`) | Sync | Create, list, or rollback atomic Audio Forge checkpoints |
| `imaginarium_forge_render` | Free (`$0`) | Sync | Deterministic 48 kHz 24-bit WAV render (+ stems, MIR report, spectrogram) → `library:{job_id}` |
| `imaginarium_forge_analyze` | Free (`$0`) | Sync | Pure-Rust MIR perception (BS.1770 LUFS/TP, 7-band FFT, pitch/harmonicity, stem clash, spectrogram) |
| `imaginarium_forge_audition` | Free (`$0`) | Sync (`<50ms`) | Single-track patch audition w/ temporary `param_overrides`, `tuning_error_cents`, optional library WAV |
| `imaginarium_forge_sample` | Free (`$0`) | Sync | Sample Forge &amp; Mic lab (`ingest`, `inspect`, `recipe`, `auto_slice`, `pitch_to_midi`, `bounce`) |
| `imaginarium_forge_synth` | Free (`$0`) | Sync | List 21 synths + SFZ, inspect `InstrumentManifest`, list/morph presets, hot-eval `live_dsp` scripts |
| `imaginarium_forge_clap` | Free (`$0`) | Sync | Scan confined `.clap` bundles and inspect parameter schemas via pure-Rust `clack-host` |
| `imaginarium_forge_plugin_scan` | Free (`$0`) | Sync | Unified crash-isolated CLAP + MIT VST3 scanner across confined OS plugin directories |
| `imaginarium_forge_plugin_inspect` | Free (`$0`) | Sync | Paginated &amp; search-filtered CLAP/VST3 parameter introspection via crash-isolated worker |
| `imaginarium_forge_plugin_load` | Free (`$0`) | Sync | Mount a confined external CLAP or VST3 plugin onto an Audio Forge track |
| `imaginarium_forge_plugin_set` | Free (`$0`) | Sync | Update parameters or opaque `state_b64` on a mounted CLAP/VST3 plugin track |
| `imaginarium_forge_evolve` | Free (`$0`) | Sync | Parallel `rayon` evolutionary sound discovery breeding `hyper_matrix` genomes against acoustic targets |
| `imaginarium_forge_chimera` | Free (`$0`) | Sync | 4-gene sub-acoustic DNA cross-breeding (`transient`+`pitch`+`body`+`overtones`) → `chimera_splice` |
| `imaginarium_forge_compare` | Free (`$0`) | Sync | Mk1.2 seed-vs-reference 7-band/LUFS/LRA/width X-ray + auto mastering recs → `calibration_log.jsonl` |
| `imaginarium_forge_events` | Free (`$0`) | Sync | Read/drain full-duplex `DuplexEvents` (human Vue viewport nudges, lock changes, checkpoints) |
| `imaginarium_visual_project` | Free (`$0`) | Sync | Create, inspect, or list Visual Forge Mk2 GPU projects (bind audio track or Audio Forge project) |
| `imaginarium_visual_command` | Free (`$0`) | Sync | Dispatch ordered `VisualCommand` mutations (layers, presets, WGSL, params, bindings, `SynthAnatomy`, `vello`, locks) |
| `imaginarium_visual_checkpoint` | Free (`$0`) | Sync | Create, list, or rollback atomic Visual Forge checkpoints |
| `imaginarium_visual_eval_wgsl` | Free (`$0`) | Sync | Compile &amp; validate custom WGSL via `naga 30` with exact user line numbers (self-healing shader loop) |
| `imaginarium_visual_capture` | Free (`$0`) | Sync | Render single GPU frame PNG + `VisionTelemetry` (`mean_luma`, `dominant_hex`, `edge_density`, flash safety) |
| `imaginarium_visual_render` | Free (`$0`) | Sync | Faster-than-realtime headless GPU MP4 render + 5-pass AI Video Bridge (`beauty_alpha`, `edges`, `depth`, `flow`) |
| `imaginarium_visual_events` | Free (`$0`) | Sync | Read/drain full-duplex `VisualDuplexEvent` stream (human VJ Deck slider/toggle gestures, lock changes) |
| `imaginarium_visual_isf` | Free (`$0`) | Sync | List built-in MIT ISF v2.0 presets, transpile custom `.fs` ISF shaders to WGSL via `naga 30`, or apply |
| `imaginarium_visual_evolve` | Free (`$0`) | Sync | GPU Evolutionary Look Discovery (80+ genomes in ~104 ms against `VisionTelemetry` targets) + optional apply |
| `imaginarium_visual_io` | Free (`$0`) | Sync | Pro VJ &amp; Room Lighting I/O (`status`, `midi_devices`, `send_osc`, `send_dmx` Art-Net/sACN/WLED DDP, `sync_project_lights`) |
| `imaginarium_video_forge` | Free (`$0`) / Paid* | Sync | Pure-Rust Video-Forge: H3 `.safetensors` LoRA surgeon/composer (`lora_*`), `5+17k` timeline &amp; sigmas (`timeline_plan`), `(1,4,4,4,4)` audio envelope (`audio_envelope`), `O(W*H)` 2D EDT mask profiler (`mask_profile`), cached Gemini `FFLF` auto-prompt (`autoprompt`), and `[S_i] ⇄ [B_k]` multi-clip chain projects w/ 4 bridge strategies &amp; non-cascading Screening Room rerolls (`project_*`, `checkpoint_*`) |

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
- **Max segments:** `96` per timeline · **Max `audio_tracks`:** `32` · **Max `image_overlays`:** `32`.
- **`auto_pad_xfade: true` (recommended for pixel-manipulation cuts!):** Set `"auto_pad_xfade": true` at the top level of `VideoTimeline` and write exact net master-clock slot ends in every clip's `out_s` — the planner automatically probes each clip's true duration, tail-pads `out_s` by `+next_xfade.dur_s` (clamped safely to `probed_duration - 0.04s`), and gracefully shrinks `xfade` duration if a source clip has tighter slack. Zero manual drift math!
- **Native Musical-Event Post-FX (`clip.fx`):** Attach `"fx": { "preset": "chromatic_breath" | "rave_prism" | "custom", "min_gap_s": 2.4, "max_peaks": 4 }` to any segment — `craft_video` runs a pure-Rust spectral-flux onset peak picker on the corresponding `music` slice (or clip audio) and triggers calm `rgbashift` + subtle `eq` contrast/saturation lifts strictly on real musical transients (never mechanical every-beat metronomes), fully cached in `craft-segcache`.
- **`style.default_transition`:** Automatically applies to every segment `i > 0` whose own `transition` is omitted. Individual clips can still override with `"zoomin"`, `"pixelize"`, `"radial"`, `"diagtr"`, `"hblur"`, `"smoothleft"`, `"circleopen"`, `"circleclose"`, or `"cut"`.
- **Zero-overlap transitions (exact beat & lip-sync durations preserved):** `"cut"`, `"dip_black"` (symmetric tail+head fade to black), `"flash_white"` (symmetric flash across the cut).
- **Overlapping pixel-manipulation `xfade` transitions (use with `"auto_pad_xfade": true`!):** `"fade"`, `"fadeblack"`, `"fadewhite"`, `"dissolve"`, `"wipeleft"`, `"wiperight"`, `"wipeup"`, `"wipedown"`, `"slideleft"`, `"slideright"`, `"smoothleft"`, `"smoothright"`, `"circleopen"`, `"circleclose"`, `"radial"`, `"pixelize"`, `"zoomin"`, `"hblur"`, `"diagtl"`, `"diagtr"`, `"diagbl"`, `"diagbr"`.
- **Uniform encoding guarantee:** Every segment normalizes to H.264 `High` / `yuv420p` (`setsar=1`) with content-hash caching (`craft-segcache`).
- **CLI & API shortcuts:** `imaginarium craft video <timeline.json> [--export out.mp4]`, `imaginarium craft svg <spec.json> [--export out.webm]`, and `imaginarium jobs wait <id>...` (terminal job statuses are `"done"` and `"failed"`, output paths live at `assets[0].local_path`).

---

## 3-Tier Video Quality & Motion Gate (`imaginarium_video_qa` / `imaginarium video qa`)

Run automated QC between Step 4 (video generation) and Step 5 (`craft_video`):
- **Tier 0 (Pure Rust + FFmpeg, Local, ~250–350 ms, `$0.00`):**
  - Coarse `16×9` block-matching optical flow comparing candidate vs optional `reference_video` (e.g., Blender `motion_guide`) — 100% texture/lighting invariant (`camera_flow_cosine`, `spatial_motion_corr`, combined `motion_similarity`).
  - Temporal stability & cadence detector (`stability_score`, `static_freeze`, `luma_flash_corruption`, MAD `temporal_jump` → `glitch_timestamps_s`).
- **Tier 1 (Optional V-JEPA 2 PyTorch GPU Sidecar on Vast.ai `:8817`, ~50 ms, `$0.00` extra):**
  - Launch `scripts/vjepa2_sidecar.py` (`facebook/vjepa2-vitl-fpc64-256`, MIT, `~1.2 GB` VRAM) alongside `FastH3-Omni` on a rented GPU rig and set `IMAGINARIUM_JEPA_URL=http://127.0.0.1:8817` (or `[video_qa] jepa_url`).
  - Adds Predictor `physics_score`, `surprise_raw`, temporal-SSM `delta_motion_similarity`, and `physics_spike` timestamps; degrades gracefully when absent.
- **Tier 2 (Optional `--escalate-vlm` via existing `google.rs`, `~$0.002/clip`):**
  - Extracts a `2×2` 4-frame JPEG contact strip locally and calls Gemini Flash ONLY on borderline/failed clips (or when `always_run_vlm: true`) to catch semantic/prop bugs (e.g., boots hallucinated on a DJ desk).
- **Known Boundaries:** Tier 0 and Tier 1 are visual-only (they check camera/motion alignment, freezes, flashes, and physical coherence — not phoneme-level lip-sync or speech intelligibility). Always combine with `minimax-h3-lipsync` / Screening Room for vocal verification.
