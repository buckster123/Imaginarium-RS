# Agent Integration &amp; 53-Tool MCP Reference

## Antigravity CLI / Claude Code / Cursor MCP JSON

Local fat node (configure only the provider keys / self-hosted URLs you use — Audio Forge, Visual Forge Mk2, local Blender/SVG, Tier-0 Video QA, and LAN Screening Room need **zero** API keys):

```json
{
  "mcpServers": {
    "imaginarium": {
      "command": "/path/to/imaginarium",
      "args": ["mcp"],
      "env": {
        "XAI_API_KEY": "...",
        "GEMINI_API_KEY": "...",
        "FAL_KEY": "..."
      }
    }
  }
}
```

## Hermes / Thin Edge Proxy

Local node:

```yaml
mcp_servers:
  imaginarium:
    command: imaginarium
    args: [mcp]
    env:
      XAI_API_KEY: ${XAI_API_KEY}
      # optional: GEMINI_API_KEY, FAL_KEY, IMAGINARIUM_MINIMAX_OMNI_URL, etc.
    # Video polls can take minutes — raise tool timeout to 600s+
```

Edge thin client → fat node (no upstream keys on edge):

```yaml
mcp_servers:
  imaginarium:
    command: imaginarium
    args: [mcp, --proxy, "http://192.168.0.10:8791"]
    env:
      IMAGINARIUM_TOKEN: ${IMAGINARIUM_TOKEN}
```

Or env-only proxy: `IMAGINARIUM_URL=http://fat:8791 IMAGINARIUM_TOKEN=... imaginarium mcp`.

## ApexOS `plugins.toml`

```toml
[[plugin]]
id      = "imaginarium"
cmd     = "imaginarium"
args    = ["mcp"]
restart = "always"
```

---

## All 53 MCP Tools

### Discovery, Spend &amp; Jobs (5)

| Tool | Purpose |
|---|---|
| `imaginarium_models` | 33-model capability matrix (filterable by `license_tier`: `apache2`, `indie_safe`, `custom_restricted`, `commercial_api`) + live provider, Blender, SVG &amp; Video QA status |
| `imaginarium_estimate` | Rough USD estimate before spend (`kind=image\|video\|music\|sfx\|speech`, resolution-aware up to `8k`) |
| `imaginarium_job_status` | One-shot poll (advances non-terminal remote video jobs) |
| `imaginarium_job_wait` | Block until job finishes (`ping` / `tools/list` remain live) |
| `imaginarium_jobs_list` | Recent local library jobs (default 20, max 100) |

### Images (4)

| Tool | Purpose |
|---|---|
| `imaginarium_image_generate` | T2I (`nb3` flagship `1k`–`8k` w/ `transparent`, `svg`, `thinking_level`, `google_search`, `continue_job`; xAI `2.0` / `image`) |
| `imaginarium_image_edit` | Multi-reference edit (≤14 refs Google, ≤5 xAI `2.0`, ≤3 xAI `1.x`; NB3 pixel-locked hard binary `mask`, `transparent`, `svg`) |
| `imaginarium_image_decompose` | NB3 multi-layer scene decomposition → opaque background `#0` + transparent RGBA cutouts `#1..#N` (`library:{job_id}#n`) |
| `imaginarium_image_upscale` | NB3 direct super-resolution (`2k` / `4k` / `8k`), preserving RGBA transparency |

### Video, Framing &amp; 3-Tier Video QA (5)

| Tool | Purpose |
|---|---|
| `imaginarium_video_generate` | T2V / I2V / R2V / Lip-Sync / `Ref2VA` (`1.5`, `1.5-lite`, `omni`, `minimax-h3-lipsync`, `h3-max`, `h3-turbo`, self-hosted `h3-omni`) |
| `imaginarium_video_edit` | V2V prompt-guided restyle of a clip or Blender motion guide (legacy `model: "video"`, ≤8.4s input, or Google `omni`) |
| `imaginarium_video_extend` | Extend clip from last frame (`video` 2–10s or Google `omni` 3–10s) |
| `imaginarium_extract_frame` | Extract lossless PNG (`first` / `last` / `timestamp_s`) into `library:{job_id}` for zero-drift shot chaining (free) |
| `imaginarium_video_qa` | **3-Tier Video Quality &amp; Motion Gate:** `$0` local Tier-0 pure-Rust optical-flow motion matcher + freeze/jump detector; optional Tier-1 **V-JEPA 2** GPU physics surprise (`IMAGINARIUM_JEPA_URL`); optional Tier-2 Gemini Flash VLM escalation → `accept \| retry \| escalate_to_vlm` |

### Local Craft &amp; Media Import (4 — `$0`)

| Tool | Purpose |
|---|---|
| `imaginarium_craft_video` | Local `ffmpeg` mastering up to 96 cached segments, `auto_pad_xfade`, `default_transition` (`dip_black`/`flash_white` zero-overlap), ≤32 `audio_tracks`, ≤32 RGBA `image_overlays`, musical-event FX, centered `bg_box` subtitles, EBU R128 `loudnorm` |
| `imaginarium_craft_blender` | Local headless Blender 4.2+/5.2 LTS 3D renderer (`parallax_3d`, `motion_guide` w/ articulated `subject_proxy` dance/DJ choreos, `audio_reactive`, `emblem_3d`) — **run sequentially!** |
| `imaginarium_craft_svg` | Offline headless Chromium animated SVG → MP4 or VP9 `yuva420p` transparent alpha WebM (`custom` / NB3 `--svg`, `lower_third`, `rubber_stamp`, `terminal_type`, `kinetic_lyrics`) |
| `imaginarium_import_media` | Import local MP3/WAV/PNG/JPEG/WebP/MP4 (or base64, ≤40 MB) into `library:{job_id}` |

### Speech, Open-Weight Music/SFX &amp; Hybrid Musical Engine (5)

| Tool | Purpose |
|---|---|
| `imaginarium_speech_generate` | Synthesize narration/VO (`gemini-tts` acting-directed, `grok-tts`, or `$0` `local-tts` Kokoro/Pocket-TTS) |
| `imaginarium_music_generate` | Full-length vocal/instrumental songs via Google **`lyria-4`** (`$0.10`/track, 48 kHz up to 5m, Song Plan, `reference_audio` seed, `continue_job` stem edits) OR `$0`-API self-hosted open-weight models (`minimax-music-3`, `ace-music-v1-flash`, `acestep-1.5-xl`/`1.5`, `stable-audio-3-medium`), `n=1..8` sweeps |
| `imaginarium_sfx_generate` | Open-weight `$0`-API foley, risers &amp; beds (`stable-audio-3-small-sfx` CPU-capable or `stable-audio-3-medium`) |
| `imaginarium_analyze_audio` | **3-Stage Hybrid Musical Engine:** Stage-1 offline pure-Rust DSP (BPM, downbeats, 50 ms stereo `vocal_pauses`, free) + optional `semantic: true` Stage-2/3 (`gemini-4-neon`) emitting unbroken stanza `lipsync_blocks`, emotional peaks &amp; facial acting cues |
| `imaginarium_slice_audio` | Sample-accurate `ffmpeg` trim `[start_s, start_s + duration_s]` → `library:{job_id}` WAV/MP3 (free) |

### Local LAN Screening Room (2 — `$0`)

| Tool | Purpose |
|---|---|
| `imaginarium_review_create` | Publish a local LAN Screening Room batch (audio, video, images, storyboards, synced A/B compare) to `/#/screening/{id}` |
| `imaginarium_review_wait` | Block until the human submits votes, winners, and notes from the Screening Room |

### Audio Forge Mk2 Pure-Rust DAW (17 — `$0`)

| Tool | Purpose |
|---|---|
| `imaginarium_forge_project` | Create, inspect, or list deterministic 48 kHz Audio Forge projects |
| `imaginarium_forge_command` | Dispatch ordered `AudioCommand` mutations (tempo, tracks, patterns, clips, params, mixer, sends, automation, groove, FX, `LockMode`) on the full-duplex bus |
| `imaginarium_forge_checkpoint` | Create, list, or rollback atomic project checkpoints |
| `imaginarium_forge_render` | Deterministic 48 kHz 24-bit WAV render (+ optional per-track stems, full MIR report, spectrogram PNG) → `library:{job_id}` |
| `imaginarium_forge_analyze` | Pure-Rust MIR perception (BS.1770 LUFS/LRA/True Peak, 7-band FFT, pitch/harmonicity, stem clash detector, spectrogram) on any project or `library:{job_id}` |
| `imaginarium_forge_audition` | Sub-50 ms single-track patch audition with temporary `param_overrides`, pitch/tuning error cents, and optional library WAV export |
| `imaginarium_forge_sample` | Sample Forge &amp; Mic lab: ingest, inspect, non-destructive `SampleOp` recipes, STFT auto-slice + BPM warp, hum-to-MIDI (`pitch-core`), bounce |
| `imaginarium_forge_synth` | List all 21 synths + SFZ, inspect `InstrumentManifest`, list/morph presets, or hot-eval sandboxed `live_dsp` algebraic scripts |
| `imaginarium_forge_clap` | Scan confined `.clap` bundles and inspect parameter schemas via pure-Rust `clack-host` |
| `imaginarium_forge_plugin_scan` | Unified crash-isolated CLAP + MIT VST3 scanner across confined OS plugin directories |
| `imaginarium_forge_plugin_inspect` | Paginated &amp; search-filtered CLAP/VST3 parameter introspection via crash-isolated worker |
| `imaginarium_forge_plugin_load` | Mount a confined external CLAP or VST3 plugin onto an Audio Forge track |
| `imaginarium_forge_plugin_set` | Update parameters or opaque `state_b64` on a mounted CLAP/VST3 plugin track |
| `imaginarium_forge_evolve` | Parallel `rayon` evolutionary sound discovery breeding novel `hyper_matrix` genomes against target acoustic profiles |
| `imaginarium_forge_chimera` | 4-gene sub-acoustic DNA cross-breeding (`transient` + `pitch` + `body` + `overtones`) → playable `chimera_splice` instrument |
| `imaginarium_forge_compare` | Mk1.2 seed-vs-reference acoustic X-ray (7-band + LUFS + LRA + width deltas, auto `eq3`/`air_exciter` recs) + persistent `calibration_log.jsonl` |
| `imaginarium_forge_events` | Read/drain full-duplex `DuplexEvents` (human knob nudges in the Vue viewport, lock changes, checkpoints) |

### Visual Forge Mk2 Pure-Rust GPU VJ, 5-Pass Bridge &amp; Pro I/O (10 — `$0`)

| Tool | Purpose |
|---|---|
| `imaginarium_visual_project` | Create, inspect, or list Visual Forge GPU projects bound to any `library:{job_id}` audio track or Audio Forge project |
| `imaginarium_visual_command` | Dispatch ordered `VisualCommand` mutations (layers, presets, WGSL source, params, signal bindings, `SynthAnatomy`, `vello` overlays, locks) on the full-duplex bus |
| `imaginarium_visual_checkpoint` | Create, list, or rollback atomic visual project checkpoints |
| `imaginarium_visual_eval_wgsl` | Compile &amp; validate custom WGSL against `naga 30` with exact user line numbers for self-healing shader authoring |
| `imaginarium_visual_capture` | Render a single GPU frame PNG + `VisionTelemetry` (luminance, dominant RGB/hex, saturation, edge density, flash safety) |
| `imaginarium_visual_render` | Faster-than-realtime headless GPU MP4 render + simultaneous 5-pass AI Video Bridge (`beauty_alpha` WebM, `edges`, `depth`, `flow`) → `library:{job_id}` |
| `imaginarium_visual_events` | Read/drain full-duplex `VisualDuplexEvent` stream (human VJ Deck slider/toggle gestures, lock changes, checkpoints) |
| `imaginarium_visual_isf` | List built-in MIT ISF v2.0 presets, transpile custom ISF `.fs` shaders to WGSL via pure-Rust `naga 30`, or apply to a layer |
| `imaginarium_visual_evolve` | GPU Evolutionary Look Discovery — evaluate 80+ visual genomes in ~104 ms against `VisionTelemetry` targets &amp; optionally apply the winner |
| `imaginarium_visual_io` | Pro VJ &amp; Room Lighting I/O: `status`, `midi_devices`, `send_osc`, `send_dmx` (`artnet`/`sacn`/`wled_ddp`), and live GPU → Room Lights `sync_project_lights` |

### Pure-Rust Video-Forge (1 — `$0` local LoRA/DSP/Chain + optional Gemini/Video renders)

| Tool | Purpose |
|---|---|
| `imaginarium_video_forge` | Pure-Rust MiniMax H3 `.safetensors` LoRA inspection, selective 52-block/refiner surgery &amp; rank-concatenated multi-LoRA composition (`lora_list`, `lora_inspect`, `lora_export`, `lora_compose`), `5+17k` &amp; `40 Hz` continuation/loop timeline &amp; sigma planner (`timeline_plan`), 5-mode audio-reactive `(1,4,4,4,4)` envelope &amp; PNG chart (`audio_envelope`), `O(W*H)` 2D EDT spatial mask profiler &amp; 3-panel preview (`mask_profile`), 2-stage SQLite-cached Gemini `FFLF`/`Img2Vid` auto-prompt batching (`autoprompt`), and alternating `[S_i] ⇄ [B_k]` multi-clip chain projects with 4 seam-bridging strategies, non-cascading selective rerolls + Screening Room `TimelineNote` timestamp ingestion, master cut assembly, 1-click Screening Room publishing, and atomic checkpoints |

---

## Battle-Tested Agent Tips

- **Audio Forge Studio Smile Mastering:** Prefer a split master chain (`eq3` → `air_exciter` → gentle `tape_glue` @ `drive=0.18`) over heavy `master_bus` drive so dynamic crest stays wide and bass/air sit in modern mastering pockets.
- **Audio Forge → AI Vocal Covers ("Guide-Vocal Baton" &amp; `audioWeight`):** Place a clean single-line melodic guide synth in `350–2000 Hz` wherever you want the AI singer to sing, scoop backing pads out of `500–2k Hz`, and drop the guide line during instrumental breaks. On Suno V5.5 `upload_cover`, **never exceed `audioWeight = 0.85`** (`0.90` hits Suno's catalog fingerprint wall); use `0.30–0.50` for musical/vocal balance or `0.70–0.85` for maximum beat/groove lock.
- **Visual Forge Mk2 Shaders &amp; 5-Pass Bridge:** Validate custom WGSL with `imaginarium_visual_eval_wgsl` first (using `u.time_beat_bpm_gain`, `u.res_lookahead`, `u.bands_0_3`, `u.bands_4_6_peak`, `param(i)`, `u_probe(i)` — never multiply `atan2` by non-integers!). Run `imaginarium_visual_evolve` (~104 ms) to lock a punchy look before full-length rendering, and pass `extra_passes: ["beauty_alpha", "edges", "depth", "flow"]` to get transparent WebM overlays &amp; V2V control guides in one GPU sweep.
- **Parallel vs. Sequential Discipline:** Launch cloud video waves with `no_wait: true` (4–6 concurrent); run local `imaginarium_craft_blender` strictly **one at a time (`wait: true`)**.
- **Video QA Before Mastering:** Run `imaginarium_video_qa` (at `$0` Tier-0 optical flow, plus Tier-1 V-JEPA 2 when GPU is warm) before tearing down Vast.ai or calling `craft_video`, so freezes/jumps/drifted orbits are caught while re-rolling is cheap.
- **Token Hygiene:** Always pass `library:{job_id}` (or `library:{job_id}#n`) instead of base64 blobs, and always pass real JSON numbers/booleans for numeric/bool tool arguments.

## Plug-and-Play Multi-File Agent Skills

Three progressive-disclosure multi-file skills (compact enough for local 27B models on offline ApexOS nodes) live in [`.agents/skills/`](../.agents/skills/):

- **[`imaginarium`](../.agents/skills/imaginarium/SKILL.md)** (+ 8 targeted manuals in `references/`: `models-and-params.md`, `audio-forge.md`, `visual-forge.md`, `open-audio-music-and-sfx.md`, `character-lock-and-refs.md`, `minimax-h3-and-self-hosted.md`, `minimax-h3-prompt-mastery.md`, `blender-3d-and-v2v.md`)
- **[`imaginarium-music-video`](../.agents/skills/imaginarium-music-video/SKILL.md)** (+ `references/timeline-cookbook.md`)
- **[`imaginarium-short-film`](../.agents/skills/imaginarium-short-film/SKILL.md)** (+ `references/short-film-cookbook.md`)
