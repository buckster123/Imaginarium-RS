---
name: imaginarium-music-video
description: >-
  Use this skill when producing a full or partial music video end-to-end with
  Imaginarium-RS (and optionally Sonus-RS for track creation): composing or
  importing an audio track, running beat/section analysis, designing a coherent
  visual bible and beat-locked storyboard, generating hybrid-budget video clips,
  running contact-sheet QC, and mastering the final MP4 with craft_video.
---

# Autonomous Music-Video Production (Sonus + Imaginarium-RS)

This runbook captures the proven end-to-end pipeline for turning a song idea (or an existing `.mp3`/`.wav`/`.flac`) into a beat-locked, visually coherent, EBU R128-mastered cinema music video using **Imaginarium-RS** (and optionally **Sonus-RS** for the track).

> For general Imaginarium model parameters, aliases, and tool schemas, see the companion **`imaginarium`** skill. For copy-pasteable JSON timelines, budget math, and QC commands, see [references/timeline-cookbook.md](./references/timeline-cookbook.md).

---

## Pipeline Overview

```
Stage 0: Track (Sonus MCP compose OR import existing MP3/WAV)
   └─ Stage 1: Beat & Section Analysis (imaginarium_analyze_audio — free)
        └─ Stage 2: Visual Bible & Beat-Locked Storyboard (hero plates + image_edit)
             └─ Stage 3: Hybrid Video Generation (1.5 hero + 1.5-lite B-roll, parallel)
                  └─ Stage 4: Visual Contact-Sheet QC (catch artifacts & I2V head pops)
                       └─ Stage 5: Craft Assembly & Mastering (imaginarium_craft_video — free)
                            └─ Stage 6: Stream QC (ffprobe) & Final Delivery
```

---

## Stage 0 — Track Creation (Optional: Sonus-RS) or Track Intake

### Path A: Compose the Track First with `sonus` MCP
If the user wants an original song created before the video:
1. **Check credits first (free spend gate):** call `check_credits`.
2. **Draft structured lyrics:** call `generate_lyrics` or author lyrics directly with explicit section tags (`[Intro]`, `[Verse 1]`, `[Pre-Chorus]`, `[Chorus]`, `[Bridge]`, `[Outro]`). Clear structural tags make Stage 2 story-sync dramatically tighter.
3. **Generate the song:** call `generate_song` with style/genre tags, lyrics, title, and model → returns `task_id` (generates 2 variants).
4. **Wait for completion:** call `check_status_until_done({ task_id })` (resumable backoff; if it times out, resume with the same `task_id`).
5. **Download & preserve prompt context:** call `download_track` → saves to `SUNO_DOWNLOAD_DIR` (e.g., `~/Music/sonus/`). Keep the exact lyrics and style prompt handy — every lyric image feeds directly into the storyboard.
   - *Note:* In Sonus-RS v1, the live compose loop is `check_credits`, `generate_lyrics`, `generate_song`, `check_status`, `check_status_until_done`, `download_track`, and `extend_track`. Do not depend on unimplemented post-v1 tools (such as `separate_stems`).

### Path B: Import Existing Audio into Imaginarium
Whether the track came from Sonus or the user's disk:
1. Call `imaginarium_import_media({ path: "/abs/path/to/track.mp3", note: "master track" })` → save `audio_job_id`.
2. If the user also provided lyrics or a Suno prompt `.txt`, read it now so the visual narrative honors every emotional beat.

---

## Stage 1 — 3-Stage Hybrid Musical Engine (DSP + Gemini Native-Audio Director)

Always run `imaginarium_analyze_audio` before planning a single shot.
- For **pure non-lipsync videos**, offline Stage-1 DSP (`semantic: false`, `$0`) gives BPM, downbeats, RMS energy, and 50 ms stereo Center/Side `vocal_pauses`.
- For **lip-sync / singing / narrative storytelling videos (RECOMMENDED)**, enable **`semantic: true`** (`~$0.02–$0.05` on your existing Google API key; default **`gemini-4-neon`**, or **`gemini-3.8-flash`** for faster/cheaper runs) and pass your reference **`lyrics`**:

```json
imaginarium_analyze_audio({
  "source": "library:<audio_job_id>",
  "semantic": true,
  "model": "gemini-4-neon",
  "lyrics": "<full lyrics.txt text>",
  "style_context": "dark Nordic noir — prefer dip_black on dark transitions, flash_white on bright drops",
  "lipsync_max_shot_s": 24.0
})
```

Inspect:
- `duration_s`, `bpm`, `downbeats_s`, and `vocal_pauses` (Stage-1 50ms stereo Center/Side breath/silence valleys).
- `semantic.musical_profile` (`key`, `vocal_timbre`, `overall_arc`), `semantic.sections`, `semantic.emotional_peaks`, and per-phrase `vocal_delivery` + `facial_expression_cue`.
- **`lipsync_blocks`** (Stage-3 fused unbroken stanza blocks snapped to verified DSP breath/section pauses — **never splits mid-sentence!**). Feed each `has_vocals: true` block's exact `[start_s, end_s]` directly into `imaginarium_slice_audio` → `minimax-h3-lipsync` (using its `facial_expression_cue` in the prompt!), and treat `has_vocals: false` blocks as narrative B-roll / V2V visualizers.

**Pacing rule of thumb (3–4 min song):**
- Lip-sync performance video: let complete verses/stanzas breathe (**10–24s unbroken `lipsync_blocks`**) and cut ONLY at verified breath/section pauses; interleave with `5–10s` B-roll / `Ref2VA` / Blender V2V worlds.
- Non-lipsync atmospheric / cinematic: **22–30 shots** (`6–10s` avg).
- Hard engine ceiling: **96 segments** per timeline (including title/credit cards).

---

## Stage 2 — Director's Treatment, Visual Bible & Storyboard

**Golden rule: Lock visual identity BEFORE spending a single video credit.** Never generate 25 unrelated T2V clips — faces, wardrobe, and color grading will drift uncontrollably.

1. **Pick one cinema aspect ratio and stick to it** across every plate and video call:
   - `21:9` (`1456×624` @ 720p on xAI 1.5) — widescreen anamorphic cinema look (best for moody/sci-fi/narrative videos).
   - `16:9` (`1280×720`) — standard YouTube/social widescreen.
   - `9:16` — vertical Shorts/Reels/TikTok.
2. **Generate 3–6 Hero Anchor Plates** with `gemini-nano-banana-3` (`nb3`, up to 14 refs, `1k`–`4k`) or `grok-imagine-image-2.0` (`2.0`, `resolution: "1.5k"`):
   - **Protagonist / Hero Character Sheet** (consistent face, hair, silhouette, wardrobe, signature light).
   - **2–4 Key Environments / Worlds** (same color temperature, film grain, lens language).
   - *NB3 superpowers:* Use `imaginarium_image_edit(..., mask: ...)` for pixel-locked prop/wardrobe touch-ups without disturbing the face; use `background: "transparent"` or `output_format: "svg"` for crisp artist emblems/title marks; use `imaginarium_image_upscale` (`4k`/`8k`) for release cover art!
3. **Build an Emotional Expression Reference Kit (Anti-"Botox Face" Rule for Lip-Sync!):**
   - Never feed a single calm/neutral still portrait into `minimax-h3-lipsync` for an entire high-emotion song — the model preserves the calm brows/forehead of the starting plate while opening the mouth, making intense belted climaxes look stiff.
   - Instead, once your character look is locked, derive **3–4 emotional expression plates** via `imaginarium_image_edit` (`nb3`, passing `images: ["library:<hero_plate_id>"]` + environment plate) matching the song's vocal registers:
     1. **`neutral_intimate`** — calm, locked gaze, slight breath (Verse)
     2. **`aching_plea`** — furrowed inner brows, glistening eyes, slightly lifted chin (Pre-Chorus / Bridge swell)
     3. **`belted_catharsis`** — engaged brow/neck tension, raw open-throated passion or eyes half-shut mid-belt (Chorus / Final Climax)
     4. **`whispered_fragile`** — shadowed ultra-close gaze, parted lips, softened shoulders (Whisper Bridge / Outro)
   - Match each `lipsync_blocks` entry's `vocal_delivery` and `facial_expression_cue` to the corresponding expression plate!
   - Visually inspect your anchor & expression plates on a contact sheet before moving to video!
4. **Write a Phrase- & Beat-Locked Storyboard & Estimate Cost:**
   - Map every `lipsync_blocks` stanza (or `suggested_shots` for non-lipsync) to exact `start_s → end_s` windows.
   - Set **`style.default_transition`** in `craft_video` (e.g. `{ kind: "dip_black", dur_s: 0.22 }` for dark/nocturnal music videos — zero-overlap symmetric fade, **0.000ms lip-sync drift**!) and override bright/climax drops with `transition: { kind: "flash_white", dur_s: 0.25 }` (or `{ kind: "cut" }` for deliberate snap-cuts).
   - Assign each shot a model tier (`minimax-h3-lipsync` / `minimax-h3-max` `Ref2VA` / `1.5` hero / `1.5-lite` B-roll / Blender V2V) and confirm the treatment + total USD estimate with the user before launching paid video batches.

---

## Stage 3 — Budgeted Hybrid Video Generation

### The Proven Hybrid Recipe (Saves ~40–60% with Near-Identical Quality)
- **`grok-imagine-video-1.5` (`1.5`, `720p`, ~$0.05/s):** Hero shots — protagonist close-ups, chorus climaxes, complex character/hand motion, multi-keyframe choreography, and shots carrying heavy reference locks.
- **`grok-imagine-video-1.5-lite` (`1.5-lite`, `720p`, ~$0.03/s):** Establishing wides, environments, atmospheric slow camera pushes, abstract macro textures, quiet intro/bridge/outro plates.
- *Benchmark:* A full 3m 26s `21:9` anamorphic music video (27 shots, ~40% `1.5` / ~60% `1.5-lite` @ `720p`, plus ~10 Image 2.0 plates) lands around **$15–$18 total**.
- *Alternative provider:* If `GEMINI_API_KEY` is configured and you want native audio-visual or `4k` shots, `gemini-omni-1.2-flash` (`omni`) supports 3–15s, up to 6 `reference_images`, and `image` + `last_frame` interpolation (3–10s).

### Generation Execution Rules
1. **Pad every clip duration by +1 to +2 seconds** beyond its timeline slot (e.g. a `7.2s` slot → request `duration: 8` or `9`, integer `1..=15`). You need this slack for I2V head trims (`in_s: 0.083`) and any overlapping `xfade` transitions.
2. **Respect xAI's 720p cap with references:** Any call passing `reference_images`, `last_frame`, `keyframes`, or `reference_audios` must use `resolution: "720p"` (or `"480p"`).
3. **Continuous multi-shot chains (zero drift):**
   - Extract the previous clip's closing frame: `imaginarium_extract_frame({ video: "library:<prev_id>", position: "last" })`.
   - Pass that PNG as `image` on the next shot **AND** keep your original hero plate(s) in `reference_images` so quality and face identity never degrade down the chain.
4. **Batch in parallel waves of 4–6 shots:**
   - Pass **`no_wait: true`** on each `imaginarium_video_generate` call in a wave.
   - Wait for the wave via `imaginarium_job_wait` or `imaginarium_job_status` before launching the next wave (respects paid RPM limits cleanly).
5. **Write clean cinematic prompts:** 1–3 concrete sentences specifying **(a)** camera move (`slow anamorphic dolly-in`, `locked wide`, `subtle handheld push`), **(b)** subject action & physics, and **(c)** lighting/atmosphere. Avoid asking for multiple conflicting camera moves in one shot.

---

## Stage 4 — Visual Contact-Sheet QC (Before Assembly)

Before rendering the final cut, visually inspect every generated clip:
1. Build a **contact sheet PNG** (first / mid / last frame of every shot with shot numbers overlaid) using the `ffmpeg` one-liner in [references/timeline-cookbook.md](./references/timeline-cookbook.md), then inspect the image directly.
2. Triage defects cheaply:
   - **Severe artifact / face drift / wrong framing:** re-roll only that shot.
   - **1–2 frame I2V start pop or freeze at `t = 0`:** do NOT re-generate! Simply set **`in_s: 0.083`** (2 frames @ 24fps) or `0.125` (3 frames) in the craft timeline.
   - **Slightly too fast or slow:** adjust `speed` (`0.85–1.15`) in the timeline.

---

## Stage 5 — Beat-Locked Craft Assembly & Mastering (Free)

Assemble the full cut with `imaginarium_craft_video` (`VideoTimeline` v1):

### 1. Beat-Lock Timing Math (Critical!)
- **Zero-overlap transitions** (`cut`, `dip_black`, `flash_white`): total duration equals `sum(segment_dur)`. Cut points stay locked to the exact millisecond.
- **Overlapping `xfade` transitions** (`dissolve`, `fade`, `wipeleft`, `smoothleft`, …): each `xfade` of `dur_s = d` **shortens** the master timeline by `d` seconds! Compensate by extending the preceding segment's `(out_s - in_s)` by `+d` seconds so every downstream beat stays locked to the music!

### 2. Transition Choreography Cheat Sheet
- `cut` — crisp beat-locked rhythm inside verses and energetic choruses.
- `flash_white` (`dur_s: 0.25–0.35`) — explosive chorus drops, cymbal crashes, or narrative flashpoints.
- `dip_black` (`dur_s: 0.4–0.6`) — breathing room between musical acts (intro → verse, climax → outro).
- `dissolve` / `fade` (`dur_s: 0.5–0.8`) — dreamy bridges, flashbacks, and slow emotional swells.

### 3. Audio Mix & Mastering Defaults
- Set **`gain_db: -96.0`** on every video `clip` segment so raw generated clip noise never bleeds into the song.
- Attach the master track under `music: { job_id: "<audio_job_id>", in_s: 0.0, start_s: 0.0, gain_db: 0.0, fade_out_s: 2.5 }`.
- Enable **`style: { loudnorm: true }`** for two-pass EBU R128 broadcast loudness normalization.
- Optional polish: short opening title `card` or closing credit `card` (or clean `video_fade_in_s: 1.0`, `video_fade_out_s: 2.5`), plus master-clock transparent RGBA **`image_overlays`** (e.g. an artist watermark from `nb3 --transparent`, or floating mist/ember/foreground cutouts from `imaginarium_image_decompose` with `x_end`/`y_end` 2.5D parallax drift!).
- Submit with `imaginarium_craft_video({ timeline, wait: false })`, then poll `imaginarium_job_status` until `status: "done"`. Unchanged segments hit the content-hash cache (`craft-segcache`), so iterative polish renders in seconds!

---

## Stage 6 — Final Stream QC & Delivery

Always run a final `ffprobe` verification before handing off the video (exact command in [references/timeline-cookbook.md](./references/timeline-cookbook.md)):
1. **Duration lock:** Confirm `video_duration` matches `audio_duration` within ±0.5s (no cut-off ending or long silent black tail).
2. **Uniform H.264 profile:** Confirm `codec_name=h264`, `profile=High`, `pix_fmt=yuv420p` (prevents VLC / browser surface-reset glitches across concatenated segments).
3. **Audio present:** Confirm AAC stereo stream is present and audible.
4. **Deliver cleanly:** Copy the library output MP4 to the user's requested destination with a clean filename (e.g., `~/Music/sonus/<Song Title> (Music Video).mp4`) and report the output path, library `job_id`, duration, shot count, and total estimated spend.
