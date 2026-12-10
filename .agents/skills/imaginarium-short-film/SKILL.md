---
name: imaginarium-short-film
description: >-
  Use this skill when producing a narrated short film, social transmission reel,
  2.5D parallax animation, surreal latent-space / dream-logic ("good slop") short,
  or documentary/sci-fi visual essay with Imaginarium-RS (plus optional Sonus-RS
  instrumental film score): writing a voice-timed script, synthesizing expressive
  narration (Google Gemini 3.8 TTS, xAI Grok TTS, or Local Kokoro/Pocket-TTS),
  generating coherent visual shots or decomposed 2.5D parallax layers, and
  mastering multi-track audio + centered cinema subtitles with craft_video.
---

# Autonomous Short-Film & Narrated Storytelling Pipeline (Imaginarium-RS)

This runbook powers **any non-lipsync cinema format** — from intimate 30–90s character transmissions for X/YouTube Shorts to 2–5 minute animated essays, 2.5D motion comics, and mind-melting surreal latent-space ("good slop") shorts — with clean extension slots for future open/local lip-sync and talking-actor providers behind `MediaProvider`.

> For model parameters, aliases, and base tool schemas, see the companion **`imaginarium`** skill. For copy-pasteable multi-track `VideoTimeline` v1 JSONs, aspect-ratio presets, and voice-to-shot pacing math, see [references/short-film-cookbook.md](./references/short-film-cookbook.md).

---

## 1. Choose Your Film Technique (4 Proven Modes)

| Mode | Best For | Visual Engine | Audio Architecture | Typical Budget (60s) |
|---|---|---|---|---|
| **A. Narrated Transmission / Lore Short** | Character monologues (e.g. CASTOR X shorts), poetic reels, sci-fi logs | NB3 anchor plates + Video `1.5` hero / `1.5-lite` atmospheric shots (`9:16`, `1:1`, `16:9`, or `21:9`) | Acting-directed VO (`gemini-tts` / `grok-tts`) + ducked Sonus `instrumental: true` score + centered `bg_box` subtitles | ~$2.50–$4.50 |
| **B. 2.5D Parallax / Motion-Comic Animation** | Graphic novels, illustrated lore, zero-artifact stylized animation | NB3 plates → `imaginarium_image_decompose` (BG `#0` + RGBA cutouts `#1..#N`) → `craft_video` `still` + `image_overlays` with `x_end`/`y_end` drift! | Multi-track VO + ambient score + subtle SFX stingers | **~$0.60–$1.50** |
| **C. Surreal Latent-Space / Dream-Logic ("Good Slop")** | Viral hyperreal/uncanny/psychedelic cinema that only AI can make | Video `1.5` `image→last_frame` impossible morph chains + up to 4 `keyframes` mid-shot dream-warps + `extract_frame(last)` chaining | Hypnotic VO or eerie `omni` native soundscape + weirdness-dialed Sonus score | ~$3.50–$6.00 |
| **D. Ambient Foley Mini-Doc / Essay** | World-building, architectural/cosmic essays, grounded realism | NB3 `google_search: true` grounded plates + `gemini-omni-1.2-flash` (`omni`) clips with **live native foley** | VO cues at `0 dB` + `omni` clip foley kept live at `-10` to `-14 dB` + score at `-18 dB` | ~$4.00–$8.00 |

---

## 2. Pipeline Overview (7 Stages)

```
Stage 0: Concept, Format & Aspect Ratio (9:16 X/Shorts · 1:1 square · 16:9 YT · 21:9 cinema)
   └─ Stage 1: Script & Beat Sheet (broken into 4–10s spoken cues with breathing pauses)
        └─ Stage 2: Voiceover Synthesis (imaginarium_speech_generate — lock exact audio durations FIRST!)
             └─ Stage 3: Film Score / Ambience (optional Sonus instrumental:true or local bed)
                  └─ Stage 4: Visual Production (NB3 plates/masks/decompose + Video 1.5 / 1.5-lite / omni)
                       └─ Stage 5: Visual Contact-Sheet QC (catch artifacts & I2V head pops)
                            └─ Stage 6: Multi-Track Assembly & Subtitles (craft_video audio_tracks + bg_box)
                                 └─ Stage 7: ffprobe Stream QC & Export
```

---

## 3. Golden Rule: Synthesize & Measure Voiceover BEFORE Rendering Video!

Unlike music videos (where shots lock to a song's BPM), narrated short films lock to **spoken cadence**:
1. **Break the script into discrete spoken lines (1–2 sentences each)** so each line lands cleanly inside a shot with `0.4–1.0s` of visual breathing room before and after.
2. **Synthesize every VO cue first** with `imaginarium_speech_generate`:
   - **Best expressive acting (`gemini-3.8-flash-tts` / `gemini-tts`, ~$0.015/min):**
     Pass `voice` (e.g. `Aoede`, `Kore`, `Leda`, `Vindemiatrix`, `Charon`) AND **`style`** (sent in structured `speechMetadata.style` — keep concise, e.g. `"whispered, intimate midnight radio"`, never read aloud!). For point-in-time vocal events inside `text`, use **angle-bracket tags**: `<short pause>`, `<long pause>`, `<breath>`, `<sigh>`, `<chuckles>`, `<gasp>`.
   - **Expressive inline tags / custom voice clones (`grok-tts`, $0.015/1k chars):**
     Pass `voice` (`eve`, `ara`, `rex`, `sal`, `leo`, or a custom voice ID) and embed `[pause]`, `[whisper]`, `[sigh]`, `[laugh]` directly in `text`.
   - **Free offline / CPU voice cloning (`local-tts`, $0.00):**
     Calls `IMAGINARIUM_LOCAL_TTS_URL` (defaults to ApexOS `apex-tts` Kokoro-82M at `http://127.0.0.1:8770/synth`, or point it at a local OpenAI-compatible `/v1/audio/speech` server like **Kyutai Pocket-TTS 100M** for zero-shot CPU voice cloning!).
3. **Measure exact duration of every VO take** from the returned job `meta.json` (`duration_s`) or `ffprobe`.
4. **Size each visual shot to `vo_duration_s + 1.2s` to `+2.0s`** (plus +1s generation slack for `in_s: 0.083` head trims and `xfade` overlaps). Never guess shot lengths before hearing the real spoken duration!

---

## 4. Visual Production Recipes

### Visual Consistency, Character Identity & Expression Reference Kits
- Always generate **2–4 Visual Bible plates** with `gemini-nano-banana-3` (`nb3`) before rendering video.
- **Anti-"Botox Face" Rule (for talking/lip-sync characters):** Once a character's identity is locked, generate **3–4 emotional expression plates** (`calm_reflective`, `intense_urgent`, `vulnerable_whisper`, `warm_smile` or `raw_plea`) via `imaginarium_image_edit` (`nb3`) and match each dialogue line's emotional register to the right starting plate before passing it to `minimax-h3-lipsync` or `minimax-h3-max` `Ref2VA`.
- Fix any distracting detail on a plate pixel-perfectly using **`imaginarium_image_edit(..., mask: ...)`** (remember: opaque RGB base + lossless binary PNG mask with white = edit, black = preserve).
- Carry your hero plate(s) in `reference_images` on `1.5` shots (capped at `720p` whenever refs/pins are present).
- For dark/moody films, set `style.default_transition: { kind: "dip_black", dur_s: 0.22 }` in `craft_video` for silky zero-overlap transitions (keeping lip-sync clock exact; use `flash_white` for bright cuts).

### Surreal Latent-Space / "Good Slop" Morph Chains
- Lean into **impossible physical transitions**: generate Start Plate A and End Plate B in completely different realms that share one geometric echo (e.g., an eye iris → a glowing vinyl record → a black-hole accretion disk).
- Render `imaginarium_video_generate({ model: "1.5", image: "library:<plate_A>", last_frame: "library:<plate_B>", duration: 8, resolution: "720p", prompt: "Seamless hypnotic dream-morph..." })`.
- Chain continuously via `imaginarium_extract_frame({ video: "library:<shot_1>", position: "last" })` → `image` of Shot 2!

### 2.5D Parallax Animation (Ultra-Low Cost, Zero Video Drift)
- Decompose any NB3 plate via `imaginarium_image_decompose({ image: "library:<plate_id>" })` → produces `#0` (clean inpainted BG) and `#1..#N` (transparent RGBA cutouts).
- Put `#0` as a `still` segment with slow Ken Burns zoom (`zoom_from: 1.0, zoom_to: 1.08`), then overlay `#1..#N` in `image_overlays` with staggered `x`/`x_end` and `y`/`y_end` parallax drift (`+20px` midground, `+55px` foreground, optional `fade_in_s`/`fade_out_s`)!

---

## 5. Multi-Track Audio Mixing & Cinema Subtitles (`imaginarium_craft_video`)

Use `VideoTimeline` v1 with **both** `music` (score bed) and **`audio_tracks`** (up to 32 master-clock VO/SFX cues):
- **Recommended gain hierarchy (before `style.loudnorm: true`):**
  - **Narrator VO (`audio_tracks`):** `gain_db: 0.0` (hero clarity)
  - **Score bed (`music`):** `gain_db: -14.0` to `-18.0` (sits warmly underneath without fighting speech!)
  - **Ambient clip foley (`omni`/`1.5` clips):** `gain_db: -10.0` to `-16.0` (or `-96.0` to silence clips completely)
  - **SFX stingers (`audio_tracks`):** `gain_db: -6.0` to `-10.0`
- **Auto-Centered Cinema Subtitles (`overlays` or segment `captions`):**
  - Set **`x: -1`** (auto-centered horizontally: `(w-text_w)/2`), **`y: -56`** (56px above bottom edge, adjust to `-140` on `9:16` vertical X/Shorts to stay clear of mobile UI!), **`bg_box: true`** (translucent dark pill behind text), and `fontsize: 34` (or `42` on `1080p`/`9:16`).
- Always enable **`style: { loudnorm: true }`** for broadcast-ready `-16 LUFS` loudness!

---

## 6. Future Expansion Slot (Open/Local Lip-Sync & Full Movie Mode)

This pipeline is intentionally decoupled from any single video/speech backend:
- When a local/private GPU or cloud open-model provider (e.g. `ComfyUI`, `Wan 2.x`, `LTX`, `LivePortrait` / `MuseTalk` / `OmniHuman`, `fal.ai`) is added behind `MediaProvider`, lip-synced dialogue clips simply plug into the exact same `clips[]` + `audio_tracks[]` + `craft_video` mastering stage without rewriting scripts or workflows!
