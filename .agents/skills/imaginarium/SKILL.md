---
name: imaginarium
description: >-
  Use this skill when generating, editing, or extending images and videos, running
  MiniMax H3 lip-sync or Ref2VA (cloud fal.ai or self-hosted vLLM-Omni), composing
  and mastering music in Audio Forge Mk2 (21 pure-Rust synths + SFZ, Airwindows/NAM/IR,
  CLAP/VST3 host, MIR ears, calibration),
  rendering 60fps audio-reactive GPU shaders, ISF v2.0, SynthAnatomy, 5-pass AI video
  guides, GPU look evolution, or OSC/Art-Net/sACN/WLED lighting in Visual Forge Mk2,
  generating open-weight music/SFX (Lyria 4, Music3, ACE Music v1 Flash, ACE-Step, Stable Audio 3),
  running 3-tier V-JEPA 2 Video QA, publishing LAN Screening Room reviews, rendering
  local Blender 5.2 3D or animated SVG motion graphics, synthesizing speech, running
  the 3-Stage Hybrid Musical Engine, running Pure-Rust Video-Forge (H3 .safetensors LoRA
  surgeon/composer, 5+17k timeline, audio envelope, 2D EDT masks, Gemini FFLF auto-prompt &
  non-cascading multi-clip chains), slicing audio, extracting frames, or assembling
  multi-clip video timelines with Imaginarium-RS (via 53 MCP tools, CLI, or HTTP API).
---

# Imaginarium-RS Media Studio

Imaginarium-RS is a local-first, 100% pure `MIT OR Apache-2.0` (12-crate) multi-provider Rust media studio, pure-Rust AI DAW &amp; real-time GPU VJ engine spanning **xAI Grok Imagine**, **Google Gemini &amp; Lyria 4** (Nano Banana 3, Omni 1.2 Flash, Gemini 3.8 TTS, Lyria 4, Gemini 4 Neon HME), **Artist-Safe Open Video** (Wan 2.2, Wan VACE 14B, Wan-Animate-2, LTX-2.5), **MiniMax H3** (`fal.ai` &amp; self-hosted `vLLM-Omni`), **Open-Weight Commercial Audio** (Music3, ACE Music v1 Flash, ACE-Step 1.5/XL, Stable Audio 3.0), **Audio Forge Mk2** (21 pure-Rust synths + SFZ, Airwindows/NAM/IR mastering, CLAP + MIT VST3 host, MIR calibration), **Visual Forge Mk2** (`wgpu 30` + `naga 30` + `vello 0.12`, ISF v2.0, `SynthAnatomy`, 5-pass AI Video Bridge, GPU Evolutionary Look Discovery, OSC/Art-Net/sACN/WLED DDP), **local Blender 5.2 3D &amp; animated SVG**, **3-tier V-JEPA 2 Video QA**, **LAN Screening Room Co-Op v2**, and zero-drift **ffmpeg `craft_video`** mastering — all anchored to `library:{job_id}`.

> **Companion workflow skills:**
> - Full **music video production** (Audio Forge / Open Music / Sonus + Visual Forge Mk2 + HME + H3 Lip-Sync + Blender V2V + Video QA + mastering): load **`imaginarium-music-video`**.
> - **Short films, talking-character reels, 2.5D parallax & surreal latent-space shorts**: load **`imaginarium-short-film`**.
>
> **Deep reference manuals (load only the one you need):**
> - Full **33-model** & **53-tool** catalog + `VideoTimeline` v1.1 schema: [references/models-and-params.md](./references/models-and-params.md)
> - **Audio Forge Mk2** pure-Rust AI DAW (21 synths + SFZ, 17 tools, Airwindows/NAM/IR/Mastering v2, CLAP+VST3 host, Guide-Vocal Baton &amp; Suno `audioWeight ≤ 0.85` curve): [references/audio-forge.md](./references/audio-forge.md)
> - **Visual Forge Mk2** pure-Rust GPU VJ, 1080p60 visualizers, ISF v2.0, `SynthAnatomy`, 5-pass AI Video Bridge, GPU Evolution &amp; OSC/DMX/WLED I/O (10 tools): [references/visual-forge.md](./references/visual-forge.md)
> - Open-weight commercial Music & SFX stack (`MiniMax-Music3`, `ACE Music v1 Flash`, `ACE-Step 1.5/XL`, `Stable Audio 3.0`): [references/open-audio-music-and-sfx.md](./references/open-audio-music-and-sfx.md)
> - Character Lock, Two-Tier Reference Kits (`#808080` gray vs scene AR) & Minimal Slot-Packing: [references/character-lock-and-refs.md](./references/character-lock-and-refs.md)
> - MiniMax H3 Lip-Sync, `Ref2VA`, zero-drift sync math & self-hosted Vast.ai batching: [references/minimax-h3-and-self-hosted.md](./references/minimax-h3-and-self-hosted.md)
> - MiniMax H3 `H3-Context-IR` deep prompting, `fully_copy` vs `reference` audio, multi-speaker lip-lock & camera grammar: [references/minimax-h3-prompt-mastery.md](./references/minimax-h3-prompt-mastery.md)
> - Local Blender 5.2 3D (`parallax_3d`, `motion_guide` w/ `subject_proxy` dance/DJ choreos, `audio_reactive`, `emblem_3d`) → `video_edit` V2V / H3 `Ref2VA`: [references/blender-3d-and-v2v.md](./references/blender-3d-and-v2v.md)

---

## 1. Preflight & Spend Hygiene (Always Do First)

1. **Inspect live providers:** Call `imaginarium_models` (or `imaginarium models`) to see which upstream providers (`xai`, `google`, `fal`, `minimax_omni`, `local-tts`, `local-blender`) are active on the node.
2. **Estimate before spending:** Call `imaginarium_estimate` (`kind: "image" | "video" | "music" | "sfx" | "speech"`, `model`, `n`, `duration`, `chars`, `resolution`) before launching paid batches so you stay inside budget and `[limits]` caps.
3. **Never chain ephemeral URLs:** Every completed generation, import, slice, or frame extraction lands in the local library with a `job_id`. Always pass **`library:{job_id}`** (or `library:{job_id}#N` for the N-th asset of a multi-image/decompose batch) into downstream tools.

---

## 2. Quick Model Selection

| Goal | Recommended Model (alias) | Provider | Why |
|---|---|---|---|
| **Flagship stills, character/expression kits, RGBA PNGs, masks, layers, SVG, 8K** | `gemini-nano-banana-3` (`nb3`) | Google | Up to 14 refs, `1k`–`8k`, native RGBA transparency, hard binary masks, `decompose`, layered SVG, `continue_job`, Search grounding |
| **Best xAI stills / style plates** | `grok-imagine-image-2.0` (`2.0`) | xAI | `quality=low\|medium`, `1k`/`1.5k`/`2k`, up to 5 edit refs, cinema AR |
| **Hero cinema video, morphs, keyframes, `21:9`** | `grok-imagine-video-1.5` (`1.5`, default) | xAI | Freely combines `image`, `last_frame`, ≤4 `keyframes`, ≤14 `reference_images`, ≤3 `reference_audios`, `21:9` & `5:2` |
| **Budget B-roll / establishing shots** | `grok-imagine-video-1.5-lite` (`1.5-lite`) | xAI | ~40–60% cheaper (`$0.02` 480p / `$0.03` 720p per s); pair with `1.5` hero shots |
| **Singing-to-camera & talking-character lip-sync** | `minimax-h3-lipsync` (`h3-lipsync`) | `fal.ai` | Portrait `image` + 1 audio slice (`5s–15m`), accepts native `21:9` (`1536×672`), frame-exact sync (`$0.08/s` 768P) |
| **Apache-2.0 open video &amp; Visual Forge 5-pass bridge (`$0` API)** | `wan22-ti2v-5b`, `wan22-t2v-a14b`, `wan22-i2v-a14b`, `wan-vace-14b` (`vace`), `wan-animate-2` (`animate2`) | Self-hosted (`:8813` / `:8817`) | Pure Apache 2.0 (`--license-tier apache2`): `wan-vace-14b` consumes Visual Forge `edges`/`depth`/`beauty_alpha` via `control_type`+`control_reference` (auto 60→24fps nearest-neighbor!); `wan-animate-2` does 10-step full-body dance transfer (`references/open-video-models.md`) |
| **Indie-safe native 48 kHz A/V open video (`$0` API, <$10M/yr)** | `ltx-2.5` (`ltx25`, `ltx`) | Self-hosted (`:8813` `vLLM-Omni`) | `--license-tier indie-safe`: native 48 kHz stereo A/V, `8k+1` frames (or omit `duration` for dynamic `duration_head`), 32px 1-stage (`960×544`) / 64px 2-stage (`1920×1088`), `CFG=1.0` |
| **Multi-ref audio-video & Blender camera transfer (`Ref2VA`)** | `minimax-h3-max` (`h3-max`) / `minimax-h3-omni` (`h3-omni`) | `fal.ai` / Self-hosted Vast.ai | ≤9 images, ≤3 ref videos (e.g. Blender camera orbits!), ≤3 audio clips, native 32 kHz stereo (`$0.08/s` cloud or `$0` API on self-hosted `vLLM-Omni`, supports ControlNet Union via `control_type`/`control_reference`) |
| **V2V restyle of Blender guides or clips / clip extension** | `grok-imagine-video` (`video`) | xAI | Legacy model required for `imaginarium_video_edit` (≤8.4s input!) & `imaginarium_video_extend` (2–10s) |
| **Google native audio-visual / 4K video** | `gemini-omni-1.2-flash` (`omni`) | Google | 3–15s, up to `4k`, native ambient foley, `image` + `last_frame` interpolation (3–10s) |
| **Free local 3D worlds, camera guides, audio visualizers, 3D logos** | `imaginarium_craft_blender` | Local (`$0`) | Headless Blender 5.2 LTS (`parallax_3d`, `motion_guide`, `audio_reactive`, `emblem_3d`) |
| **Free local animated SVG motion graphics, HUDs, stamps, kinetic lyrics** | `imaginarium_craft_svg` | Local (`$0`) | Offline headless Chromium CDP (`custom` / NB3 `--svg` + `lower_third`, `rubber_stamp`, `terminal_type`, `kinetic_lyrics`; `transparent: true` → VP9 alpha `.webm` for `craft_video` `image_overlays`!) |
| **Expressive narration / voiceover** | `gemini-3.8-flash-tts` (`gemini-tts`), `grok-tts`, `local-tts` | Google / xAI / Local | Acting-directed `style` (Google), inline `[whisper]`/`[pause]` (xAI), or `$0` offline Kokoro/Pocket-TTS |
| **Cloud music co-production &amp; stem edits (48 kHz up to 5m)** | `lyria-4` (`lyria`, `google-music`) | Google (`GEMINI_API_KEY`) | `imaginarium_music_generate`: flat `$0.10`/track on `/v1beta/interactions`; emits audio + markdown `song_plan.txt` (BPM/structure/lyrics); supports `reference_audio` conditioning (Audio Forge seeds!) and stateful `continue_job` stem/section edits |
| **Open-weight vocal songs & instrumental scores (`$0` API)** | `minimax-music-3` (`music3`), `ace-music-v1-flash` (`ace-flash`), `acestep-1.5-xl` (`acestep-xl`), `stable-audio-3-medium` (`sa3-medium`) | Self-hosted (`:8814`–`:8816`, `:23765`) | `imaginarium_music_generate`: 3-tier Structured Captions (`Music3` <$20M/yr), 48 kHz `ACE Music v1 Flash` (10 min on 8–24 GB GPU), MIT `ACE-Step 1.5/XL`, licensed-data `SA3` scores; `n=1..8` parallel seed sweeps straight into `library:{job_id}`! |
| **Open-weight SFX, foley, risers & beds (`$0` API)** | `stable-audio-3-small-sfx` (`sa3-sfx`), `stable-audio-3-medium` | Local CPU / GPU (`:8816`) | `imaginarium_sfx_generate`: 433M CPU-capable `small-sfx` (~2 GB RAM, 5s in ~0.7s) & 1.4B `medium` trained on licensed Freesound/AudioSparx data |
| **Pure-Rust AI DAW (compose, 21 synths + SFZ, Airwindows/NAM/IR, CLAP/VST3, calibration)** | `imaginarium_forge_*` (17 tools) | Local Rust (`$0`) | Deterministic 48 kHz DAW, sub-50ms pitch/harmonicity audition, `wavetable_pro`/`sfz_sampler`/`partial_flock`/`eigen_mesh`/`chimera_splice`/`hyper_matrix`, crash-isolated CLAP+VST3 host, live Vue `/ws/audio/{id}`, `imaginarium_forge_compare` → `calibration_log.jsonl` |
| **Pure-Rust GPU VJ, 1080p60 visualizers, 5-pass AI guides &amp; room lights** | `imaginarium_visual_*` (10 tools) | Local `wgpu 30` (`$0`) | Faster-than-realtime 1080p60 MP4 + simultaneous 5-pass (`beauty_alpha` WebM, `edges`, `depth`, `flow`), GPU Look Evolution (~104 ms / 80 genomes), WGSL + ISF v2.0 + 4 `SynthAnatomy` + `vello` overlays, dual WebGPU/WebGL2 browser stage (`/#/vj/:id`, `/#/vj/stage/:id`), OSC/Art-Net/sACN/WLED DDP |
| **Pure-Rust Video-Forge (H3 LoRA surgeon, 5+17k timeline, EDT masks &amp; multi-clip chains)** | `imaginarium_video_forge` | Local Rust (`$0`) + optional Gemini/Video | `.safetensors` LoRA 208-target surgery &amp; rank-concatenated compose (`loras/`), `5+17k`/`40 Hz` planner, `(1,4,4,4,4)` audio envelope, `O(W*H)` 2D EDT masks, SQLite-cached Gemini `FFLF` auto-prompt, `[S_i] ⇄ [B_k]` 4-strategy seam bridging &amp; non-cascading Screening Room rerolls |
| **3-Tier Video Quality &amp; Motion Gate (`accept\|retry\|escalate_to_vlm`)** | `imaginarium_video_qa` | Local (`$0`) + optional GPU/VLM | Tier-0 pure-Rust optical-flow motion-guide matcher + freeze/jump detector; optional Tier-1 Vast.ai **V-JEPA 2** physics sidecar (`IMAGINARIUM_JEPA_URL`); optional Tier-2 Gemini Flash VLM judge |
| **LAN Human Screening Room (audio/video/still A/B sign-off)** | `imaginarium_review_create` / `imaginarium_review_wait` | Local LAN (`$0`) | Zero-auth local screening UI (`http://<host>:8792/#/screening/<id>`) w/ synced A/B compare so the user can audition on big speakers and send structured votes/notes back |
| **Deep musical/lyrical & lip-sync cut analysis** | `imaginarium_analyze_audio` (`semantic: true`) | Local DSP + `gemini-4-neon` | 3-Stage Hybrid Musical Engine: BPM + stereo vocal-pause VAD + unbroken stanza `lipsync_blocks` + facial acting cues |

---

## 3. Core Patterns & Hard-Won Invariants

### A. Parallel Batching Asymmetry (Don't Hang or Throttle)
- `imaginarium_video_generate` / `video_edit` / `video_extend` default to **`no_wait: false`** (blocking). Always pass **`no_wait: true`** when launching a wave of 4–6 concurrent cloud shots, then collect with `imaginarium_job_status` / `imaginarium_job_wait`.
- `imaginarium_craft_video` and `imaginarium_craft_blender` default to **`wait: false`**.
- **NEVER run multiple local Blender renders in parallel!** Running 5+ headless Blender processes simultaneously starves local CPU/GPU and hits the 240s timeout. Run `imaginarium_craft_blender` **sequentially (`wait: true`, one at a time)** and use `engine: "workbench"` for `motion_guide` clips (~35–45s each).

### B. Aspect-Ratio & Cropping Invariant (Zero Pillarbox Bars)
- **Match source plate aspect ratio to target video AR!** Passing a `1:1` square still into Grok `1.5` I2V with `aspect_ratio: "21:9"` can cause Grok to inherit `1:1` and emit black side bars. Always generate/edit `21:9` plates for `21:9` videos!
- **`craft_video` pads rather than crops** (`force_original_aspect_ratio=decrease,pad=...`). If mixing `minimax-h3-lipsync` (`1536×672`, AR `2.286`) or `minimax-h3-max` `Ref2VA` (`1344×768`, AR `1.75`) onto a `1456×624` (`21:9`, AR `2.333`) canvas, pre-crop the H3 clips edge-to-edge (`scale=1456:624:force_original_aspect_ratio=increase:flags=lanczos,crop=1456:624`) and re-import via `imaginarium library import` first!

### C. Provider-Specific Wire Guardrails (Zero 400/422 Errors)
1. **xAI resolution ceiling:** `1080p` is **solo T2V / I2V only**. As soon as you attach `reference_images`, `reference_audios`/`voice_id`, `last_frame`, or `keyframes`, cap `resolution` at **`720p`**.
2. **xAI `video_edit` (V2V) rules:** Always use legacy **`model: "video"`** (not `1.5`), and keep input guide clips **`<= 8.4s`** (hard upstream 8.7s ceiling).
3. **xAI `video_extend` duration:** strictly `2..=10` seconds (not clamped).
4. **Nano Banana 3 hard binary mask:** Base image **MUST be opaque RGB** (`rgb24`; transparent RGBA returns HTTP 400). Mask **MUST be lossless PNG** at identical pixel dimensions (`white >127 = edit`, `black <=127 = preserve`).
5. **Nano Banana 3 SVG (`output_format: "svg"`):** Single-turn only; do not combine with `continue_job`, `google_search`, or `background: "transparent"`.
6. **Nano Banana 3 `decompose`:** Returns `#0` (clean inpainted opaque background) + `#1..#N` (hair-accurate RGBA cutouts). Billed per returned layer.
7. **Gemini 3.8 TTS vs xAI Grok TTS tags:**
   - **Gemini 3.8 TTS:** Put acting direction in `style` (sent via structured `speechMetadata.style` — never read aloud!). Put inline vocal events in `text` using **angle brackets**: `<short pause>`, `<long pause>`, `<breath>`, `<sigh>`, `<chuckles>`, `<gasp>`.
   - **xAI Grok TTS:** Always pass `language` (e.g. `"en"`). Put inline events in `text` using **square brackets**: `[pause]`, `[whisper]`, `[sigh]`, `[laugh]`.
8. **MiniMax H3 prompt tags & `vLLM-Omni` `5 + 17k` slice lock:** Uses 1-based `<Picture 1>`, `<Video 1>`, `<Audio 1>`, `<Subject 1>` (shorthand `<IMAGE_1>`/`@Image1` auto-normalizes). Never pass pure audio-only `Ref2VA` with zero image/video refs. On self-hosted `vLLM-Omni`, integer `--duration` snaps up to `frames = 5 + ceil((dur * 24 - 5) / 17) * 17` — always slice `<Audio 1>` to `frames / 24.0` s (`<= 14.95s`) and trim `out_s = slot_dur_s` (`in_s = 0.0`) in `craft_video` to prevent mid-clip breath-pause stretching (`r >= 0.96`). Note `FastH3-Omni-NVFP4-QAD` is `--task-type ref2va` only; run `FL2VA` / `Video-Forge` chains on Base `MiniMax-H3 --task-type fl2va --enable-cpu-offload` (`12` steps).
9. **Network/HTTP mode refuses bare local paths:** Over HTTP (`imaginarium serve`) or MCP proxy (`IMAGINARIUM_URL`), always import local files first via `imaginarium_import_media` and pass `library:{job_id}`.
10. **Google Lyria 4 (`lyria-4`) rules (`$0.10`/track):** Put vocal style/delivery **above** `Lyrics:`, never inside the lyrics block. For `reference_audio` (Audio Forge → Lyria 4 upscaling), slice to a **~15–25s 192 kbps MP3** of the peak groove (avoids inline payload bloat AND `HTTP 400 recitation` false positives on long repetitive loops!). Use `[0:00 - 0:25] Intro: ... Intensity: 3/10` timestamps for exact bar-locked drops, `--instrumental` + `"Instrumental"` early for clean vocal-free club masters, and `--continue-job` (`previous_interaction_id`) with **delta-only** prompts for surgical lyric/stem inpainting. Full playbook: [references/open-audio-music-and-sfx.md](./references/open-audio-music-and-sfx.md).

### D. Timeline Assembly & Smoothness (`imaginarium_craft_video` — Free)
- **Mute raw model audio under a soundtrack:** Set `gain_db: -96` on video `clip` segments (or `-14` to `-20` dB to retain subtle `omni` foley).
- **Smooth dark-cinema transitions with ZERO lip-sync drift:** Set `style.default_transition: { kind: "dip_black", dur_s: 0.22 }` (symmetric head/tail fade, `0.000ms` overlap!) and override explosive bright drops with `transition: { kind: "flash_white", dur_s: 0.25 }` or deliberate hard cuts with `{ kind: "cut" }`.
- **Trim I2V head glitches ONLY on non-lipsync clips:** Set `in_s: 0.083` (2 frames @ 24fps) on Grok I2V B-roll clips; **ALWAYS keep `in_s: 0.0` on `minimax-h3-lipsync` / `Ref2VA` clips** so mouth sync never shifts!

### E. Character Reference Kit & Minimal Slot-Packing
- **Separate Tier 1 (`#808080` gray) from Tier 2 (scene target-AR):** Lock ONE `hero_face` in `nb3` on flat 50% studio gray, then derive `hero_fullbody` (relaxed A-pose, arms 15° clear of torso, full shoes visible) and `hero_rear34` (135° turnaround) via `imaginarium_image_edit` — **never** generate new angles from fresh T2I, and **never** use a gray plate as `first frame` (`keyframe completion`).
- **Minimal Effective Packing:** Attach ONLY the plates a shot's geometry needs (2–4 image refs typical on `h3-omni`; hard **12-ref total cap** across images + videos + audios; **zero `--ref`** on Grok `1.5` scenic B-roll to unlock `1080p`; max 3 plates on `omni-1.2-flash`).
- **Prompt-Side Lock Hygiene:** Explicitly discard studio-gray backdrops in `retention_analysis:`, drop fixed facial prose once `hero_face` is attached, repeat your short `wardrobe_phrase` to lock garments, and omit text camera moves when Blender `<Video 1>` (`attribute_transfer`) drives camera/motion. Full kit prompts & `character_manifest.json`: [references/character-lock-and-refs.md](./references/character-lock-and-refs.md).

---

## 4. Verification Checklist (Mandatory Before Delivery)

1. Confirm every `job_id` reached `status: "done"` with `ok: true` and a valid local asset path.
2. Visually inspect a multi-frame contact sheet of generated plates and video clips before mastering.
3. Run `ffprobe` on the final mastered MP4 to confirm uniform H.264 `High` / `yuv420p`, exact target dimensions & `24/1` fps, stereo AAC audio, and duration matching the master track (`±0.3s`).
4. Report final clickable file paths, `job_id`, specs, and approximate spend by provider.
