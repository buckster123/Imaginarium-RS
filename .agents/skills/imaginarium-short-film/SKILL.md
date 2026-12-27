---
name: imaginarium-short-film
description: >-
  Use this skill when producing a talking/lip-synced character short, narrated
  transmission reel, 2.5D/3D Blender parallax animation, surreal latent-space /
  dream-logic ("good slop") short, or documentary/sci-fi visual essay with
  Imaginarium-RS (plus optional Sonus-RS instrumental film score): writing a
  voice-timed script, synthesizing expressive narration (Gemini 3.8 TTS, Grok TTS,
  or local Kokoro/Pocket-TTS), generating MiniMax H3 lip-sync or Ref2VA character
  performances, Blender 5.2 3D/V2V worlds, or decomposed 2.5D parallax layers, and
  mastering multi-track audio + centered cinema subtitles with craft_video.
---

# Autonomous Short-Film, Talking-Character & Surreal Storytelling Pipeline

This runbook powers **both talking/lip-synced character cinema AND narrated / surreal / 2.5D–3D short films** — from 30–90s social transmissions for X/YouTube Shorts to 2–5 minute character shorts, motion comics, and mind-melting latent-space ("good slop") cinema.

> **Companion references:**
> - Base tools, 33-model / 53-tool matrix & `VideoTimeline` v1.1: **`imaginarium`** skill
> - **Audio Forge Mk2** pure-Rust film scoring, sound design &amp; Mastering v2 (`$0`): [`imaginarium/references/audio-forge.md`](../imaginarium/references/audio-forge.md)
> - Character Lock, Two-Tier Reference Kits (`#808080` gray vs scene AR) & `character_manifest.json`: [`imaginarium/references/character-lock-and-refs.md`](../imaginarium/references/character-lock-and-refs.md)
> - MiniMax H3 Lip-Sync / `Ref2VA` / Vast.ai batching: [`imaginarium/references/minimax-h3-and-self-hosted.md`](../imaginarium/references/minimax-h3-and-self-hosted.md)
> - MiniMax H3 `H3-Context-IR` deep prompting, `fully_copy` vs `reference` audio, multi-speaker lip-lock & camera grammar: [`imaginarium/references/minimax-h3-prompt-mastery.md`](../imaginarium/references/minimax-h3-prompt-mastery.md)
> - Open-weight scores, foley & SFX (`Stable Audio 3.0 Small-SFX/Medium`, `ACE Music v1 Flash`, `ACE-Step 1.5`, `MiniMax-Music3` via `imaginarium_music_generate` / `imaginarium_sfx_generate`): [`imaginarium/references/open-audio-music-and-sfx.md`](../imaginarium/references/open-audio-music-and-sfx.md)
> - Blender 5.2 3D & V2V rules: [`imaginarium/references/blender-3d-and-v2v.md`](../imaginarium/references/blender-3d-and-v2v.md)
> - Copy-pasteable multi-track timelines, aspect presets & TTS cheat sheet: [references/short-film-cookbook.md](./references/short-film-cookbook.md)

---

## 1. Choose Your Film Technique (5 Proven Modes)

| Mode | Best For | Visual Engine | Audio Architecture | Typical Budget (60s) |
|---|---|---|---|---|
| **A. Narrated Transmission / Lore Short** | Voiceover monologues, poetic reels, sci-fi logs | NB3 anchor plates + Video `1.5` hero / `1.5-lite` atmospheric shots (`9:16`, `1:1`, `16:9`, `21:9`) | Acting-directed VO (`gemini-tts` / `grok-tts` / `local-tts`) + ducked Sonus `instrumental: true` score + `bg_box` subtitles | ~$2.50–$4.50 |
| **B. Talking / Lip-Synced Character Short** | Direct-to-camera monologues, music-artist lore drops, dialogue scenes | NB3 **Emotional Expression Plate Kit** + `minimax-h3-lipsync` / `minimax-h3-max` `Ref2VA` (+ optional Blender camera guide!) or self-hosted `minimax-h3-omni` (`FastH3-NVFP4` with 6-section `H3-Context-IR` + `<d>[English] ...</d>`) | Synthesized VO (`gemini-tts` / `grok-tts` / `local-tts`) fed into H3 Lip-Sync (or ~5s voice timbre ref + `<Audio 1>: reference` / `fully_copy` + `<d>[English] ...</d>` on self-hosted `Ref2VA`) + ducked score (`-16 dB`) + subtitles | ~$3.50–$5.50 (`fal.ai`) or **~$0.45–$0.90** (Vast.ai `FastH3`) |
| **C. 2.5D / 3D Parallax Animation** | Graphic novels, illustrated lore, zero-artifact stylized animation | NB3 plates → `imaginarium_image_decompose` (`#0` BG + RGBA cutouts `#1..#N`) → `imaginarium_craft_blender(preset: "parallax_3d")` or `craft_video` `image_overlays` | Multi-track VO + ambient score + subtle SFX stingers | **~$0.60–$1.50** |
| **D. Surreal Latent-Space ("Good Slop") + Blender V2V** | Viral hyperreal / psychedelic / non-Euclidean cinema | Blender 5.2 `motion_guide` / `audio_reactive` (≤8.4s, `$0`) → `imaginarium_video_edit(model: "video")` + Video `1.5` `image→last_frame` impossible morphs | Hypnotic VO or `omni` soundscape + weirdness-dialed Sonus score | ~$3.00–$5.50 |
| **E. Ambient Foley Mini-Doc / Essay** | World-building, architectural/cosmic essays, grounded realism | NB3 `google_search: true` grounded plates + `gemini-omni-1.2-flash` (`omni`) clips with **live native foley** | VO cues (`0 dB`) + `omni` clip foley (`-10` to `-14 dB`) + score (`-18 dB`) | ~$4.00–$8.00 |

---

## 2. Pipeline Overview (7 Stages)

```
Stage 0: Concept, Mode & Aspect Ratio (9:16 Shorts · 1:1 square · 16:9 YT · 21:9 cinema)
   └─ Stage 1: Script & Beat Sheet (broken into 5–12s spoken cues with natural pauses)
        └─ Stage 2: Voiceover Synthesis (imaginarium_speech_generate — lock exact audio durations FIRST!)
             └─ Stage 3: Film Score / Ambience (Audio Forge Mk2 pure-Rust score, Lyria 4, Stable Audio 3.0, or Sonus instrumental)
                  └─ Stage 4: Visual Production (NB3 plates + Expression Kit + H3 Lip-Sync / Ref2VA / Video 1.5 / Blender / SVG overlays)
                       └─ Stage 5: 3-Tier Video QA (imaginarium_video_qa) + Contact-Sheet + Speech QC + LAN Screening Room (imaginarium_review_create)
                            └─ Stage 6: Multi-Track Assembly & Subtitles (craft_video + animated WebM SVG overlays + style.default_transition)
                                 └─ Stage 7: ffprobe Stream QC & Export
```

---

## 3. Golden Rule: Synthesize & Measure Voiceover BEFORE Rendering Video!

1. **Break the script into discrete spoken lines (1–3 sentences, `>= 5.0s` each if feeding `minimax-h3-lipsync`!)** with `0.4–1.0s` visual breathing room before and after.
2. **Synthesize every VO cue first** with `imaginarium_speech_generate`:
   - **Google `gemini-3.8-flash-tts` (`gemini-tts`, ~$0.018/1k chars — best natural acting!):**
     Pass `voice` (e.g. `Despina`, `Aoede`, `Kore`, `Leda`, `Charon`) AND concise **`style`** (sent in structured `speechMetadata.style` — never spoken aloud!). Use **angle-bracket tags** inside `text`: `<short pause>`, `<long pause>`, `<breath>`, `<sigh>`, `<chuckles>`, `<gasp>`.
   - **xAI `grok-tts` ($0.015/1k chars — inline stage tags & custom voice clones):**
     Pass `voice` (`eve`, `ara`, `rex`, `sal`, `leo` or custom voice ID), **`language: "en"`**, and **square-bracket tags** inside `text`: `[pause]`, `[whisper]`, `[sigh]`, `[laugh]`.
   - **Free Local TTS (`local-tts`, `$0.00`):**
     Uses `IMAGINARIUM_LOCAL_TTS_URL` (ApexOS Kokoro-82M at `http://127.0.0.1:8770/synth`, or OpenAI-compatible Kyutai Pocket-TTS `/v1/audio/speech` for CPU voice cloning).
3. **Measure exact duration of every VO take** from `meta.json` (`duration_s`) or `ffprobe`:
   - For **non-lipsync narrated shots:** size shot to `vo_duration_s + 1.2s..2.0s` (+1s slack for `in_s: 0.083`).
   - For **talking-character `minimax-h3-lipsync` (`fal.ai`) shots:** pad short VO takes (< 5.0s) with `0.4s` silence head/tail via `ffmpeg` so audio is `>= 5.2s`, pass directly to `minimax-h3-lipsync`, and place in `craft_video` with **`in_s: 0.0`** and zero-overlap transitions (`dip_black` / `flash_white` / `cut`)!
   - For **self-hosted `minimax-h3-omni` (`vLLM-Omni` `Ref2VA`) dialogue shots:** Qwen3-VL NEVER hears `<Audio 1>` waveforms — write the official **6-section `H3-Context-IR` prompt** (see [`minimax-h3-prompt-mastery.md`](../imaginarium/references/minimax-h3-prompt-mastery.md)) with `retention_analysis:` declaring `<Audio 1>: reference` (voice timbre clone) OR `<Audio 1>: fully_copy` (1:1 verbatim reuse), exact words in **`<d>[English] ...</d>`**, `non_diegetic_music: N/A`, and explicit **`while [silent character]'s lips remain completely closed`** whenever multiple faces or a non-human speaker share a frame!
   - **Character Manifest (`character_manifest.json` — see [`character-lock-and-refs.md`](../imaginarium/references/character-lock-and-refs.md)):** Lock every speaking character's `voice_id`, `gender`, `wardrobe_phrase`, Tier 1 `#808080` neutral-gray plates (`hero_face`, `hero_fullbody`, and **`hero_rear34`** for OTS dialogue reverse-shots & walk-aways!), and Tier 2 scene-matched solo `expression_plates_scene_ar` in Stage 2. Audit that every clip's speaking `character` matches the prominent face on its plate before rendering (prevents wrong-speaker lips & gender swaps!).
   - **Mandatory Clip #1 Audio + Visual QC Gate:** Before launching a multi-clip batch on Vast.ai, render Clip #1 first, inspect its frames **AND** check its output audio track with Gemini Native-Audio (`imaginarium_analyze_audio` or multimodal transcription) to confirm crystal-clear English intelligibility, correct speaker lips, voice gender lock, and plate continuity while the rig is warm.

---

## 4. Visual Consistency, Expression Kits & Surreal Recipes

### Anti-"Botox Face" Expression Kit & Action-Beat Start-End Pairs
- Follow the **Two-Tier Reference Kit** ([`character-lock-and-refs.md`](../imaginarium/references/character-lock-and-refs.md)): lock ONE `hero_face` on flat `#808080` gray in Nano Banana 3 (`nb3`), derive `hero_fullbody` + `hero_rear34` (OTS/walk-aways) for `Ref2VA`, and generate **3–4 scene-matched emotional expression plates** (`calm_reflective`, `intense_urgent`, `vulnerable_whisper`, `warm_smile` / `raw_plea`) at the exact target aspect ratio for `minimax-h3-lipsync` / I2V.
- **Big Action Beats (`pose_start` + `pose_end`):** For decisive physical blocking (standing up, turning toward a doorway, grabbing a prop, landing a stunt), derive both `pose_start` and `pose_end` via `imaginarium_image_edit` from `hero_fullbody` + `env_plate`, then pass `image: "library:<pose_start>"` + `last_frame: "library:<pose_end>"` into `grok-1.5` (`720p`), `omni-1.2-flash`, or `h3-fl2va` to lock exact start and landing postures!
- Match each spoken cue's emotion to the right starting plate before calling `minimax-h3-lipsync` or `Ref2VA` so brows, eyes, and posture match the voice!
- Fix any distracting detail pixel-perfectly via `imaginarium_image_edit(..., mask: ...)` (opaque RGB base + lossless binary PNG mask).

### 2.5D & True 3D Parallax Animation (Ultra-Low Cost, Zero Drift)
- Run `imaginarium_image_decompose({ image: "library:<plate_id>" })` → `#0` (clean inpainted BG) + `#1..#N` (transparent RGBA cutouts).
- Either pass directly into **`imaginarium_craft_blender(preset: "parallax_3d", source_job_id: "library:<decomp_id>", camera_move: "push_in", particles: "dust")`** (`$0` true 3D camera + DoF + 3D particles!) OR composite in `craft_video` (`still` `#0` + `image_overlays` `#1..#N` with `x_end`/`y_end` drift).

### Surreal Latent-Space / Slopcore / `Video-Forge` & Blender V2V Chains
- Render a local `$0` Blender `motion_guide` (`<= 8.4s`, `engine: "workbench"`, sequentially!) and restyle it pixel-for-pixel via `imaginarium_video_edit(model: "video", ...)`, chain impossible Grok `1.5` `image→last_frame` morphs via `imaginarium_extract_frame(position: "last")`, OR drive multi-clip self-hosted H3 `Video-Forge` (`imaginarium_video_forge`) `endpoint_fl2va` / `continue_from_chain` (`22f` VRAM latent carry, `sigma_preset: "i2v_surreal_7"` / `"t2v_max_surreal_6"`) hyper-morph sequences layered with `Visual Forge Mk2` `beauty_alpha.webm` shaders and transparent VP9 `craft_svg` overlays!
- When reusing pre-recorded dialogue/vocals via `<Audio 1>: fully_copy` on self-hosted `vLLM-Omni`, always slice `<Audio 1>` to the exact `5 + 17k` window (`(5 + ceil((req_dur * 24 - 5) / 17) * 17) / 24.0` s) and trim `out_s = slot_dur_s` (`in_s = 0.0`) in `craft_video` so internal pauses never stretch.
- Finish with a `$0` Blender `emblem_3d` brushed-metal logo outro (`source_job_id: "library:<nb3_transparent_logo>"`).

---

## 5. Multi-Track Audio Mixing, Transitions & Subtitles (`imaginarium_craft_video`)

- **Gain hierarchy (before `style.loudnorm: true`):**
  - **Narrator / Talking VO (`audio_tracks`):** `gain_db: 0.0` (mute raw H3 lip-sync clip audio at `-96.0` if placing clean studio VO in `audio_tracks`, OR keep H3's synced 32 kHz audio at `0.0 dB` if no extra master VO track!)
  - **Score bed (`music`):** `gain_db: -14.0` to `-18.0`
  - **Ambient `omni` clip foley:** `gain_db: -10.0` to `-16.0` (all other clips `-96.0`)
  - **SFX stingers (`audio_tracks`):** `gain_db: -6.0` to `-10.0`
- **Smooth Transitions:** Set **`style.default_transition: { kind: "dip_black", dur_s: 0.22 }`** for dark/nocturnal films (zero-overlap, preserves lip-sync alignment!) or `"flash_white"` on bright transitions.
- **Auto-Centered Cinema Subtitles (`overlays` or segment `captions`):** Set `x: -1` (centered), `y: -52` (`-180` on `9:16` Shorts to clear mobile UI), `bg_box: true`, `fontsize: 32–40`.
