---
name: imaginarium-music-video
description: >-
  Use this skill when producing a full or partial music video end-to-end with
  Imaginarium-RS (and optionally Sonus-RS for track creation): composing or
  importing an audio track, running the 3-Stage Hybrid Musical Engine (DSP +
  Gemini Native-Audio Director for unbroken stanza lipsync_blocks), building a
  Visual Bible + Emotional Expression Reference Kit, generating hybrid video
  (MiniMax H3 Lip-Sync & Ref2VA, Blender 5.2 3D/V2V worlds, Grok 1.5 / 1.5-lite
  B-roll), running contact-sheet QC, and mastering the final MP4 with craft_video.
---

# Autonomous Music-Video Production (Sonus + Imaginarium-RS)

This runbook captures the proven end-to-end pipeline for turning a song idea (or an existing `.mp3`/`.wav`/`.flac`) into a **phrase- & beat-locked, lip-synced, visually coherent, EBU R128-mastered cinema music video** using **Imaginarium-RS** (and optionally **Sonus-RS** for the track).

> **Companion references (load on demand):**
> - Base studio rules & 33-model / 53-tool matrix: **`imaginarium`** skill
> - **Audio Forge Mk2** pure-Rust DAW seed composition (21 synths + SFZ, Airwindows/NAM/IR, CLAP/VST3), Studio Smile mastering, Guide-Vocal Baton &amp; Suno `audioWeight ≤ 0.85` hybrid covers: [`imaginarium/references/audio-forge.md`](../imaginarium/references/audio-forge.md)
> - **Visual Forge Mk2** `$0` GPU 1080p60 visualizers, GPU Look Evolution, `SynthAnatomy` / ISF v2.0, transparent `beauty_alpha` WebM overlays &amp; 5-pass AI Video Bridge (`edges`/`depth`/`flow`): [`imaginarium/references/visual-forge.md`](../imaginarium/references/visual-forge.md)
> - Character Lock, Two-Tier Reference Kits (`#808080` gray vs scene AR) & Minimal Slot-Packing: [`imaginarium/references/character-lock-and-refs.md`](../imaginarium/references/character-lock-and-refs.md)
> - MiniMax H3 Lip-Sync, `Ref2VA`, zero-drift sync math & Vast.ai batching: [`imaginarium/references/minimax-h3-and-self-hosted.md`](../imaginarium/references/minimax-h3-and-self-hosted.md)
> - MiniMax H3 `H3-Context-IR` deep prompting (`fully_copy` 1:1 verbatim audio reuse, Template D dance/orbit, `<d>[English] ...</d>`, lip-lock & camera grammar): [`imaginarium/references/minimax-h3-prompt-mastery.md`](../imaginarium/references/minimax-h3-prompt-mastery.md)
> - Open-weight vocal songs & scores (`MiniMax-Music3`, `ACE Music v1 Flash`, `ACE-Step 1.5/XL`, `Stable Audio 3.0` via `imaginarium_music_generate` straight into `library:{job_id}`): [`imaginarium/references/open-audio-music-and-sfx.md`](../imaginarium/references/open-audio-music-and-sfx.md)
> - Local Blender 5.2 3D & V2V rules: [`imaginarium/references/blender-3d-and-v2v.md`](../imaginarium/references/blender-3d-and-v2v.md)
> - Copy-pasteable timelines, pre-crop command, budget math & QC scripts: [references/timeline-cookbook.md](./references/timeline-cookbook.md)

---

## Pipeline Overview

```
Stage 0: Track (Sonus MCP / Audio Forge / Open Music OR import existing MP3/WAV)
   ├─ Fast-Track ($0 GPU Visualizer / X Drop): Visual Forge Mk2 (`imaginarium_visual_project` → `evolve` → `render` 1080p60 + `craft_video`)
   └─ Full Cinema Pipeline: Stage 1 HME (`imaginarium_analyze_audio --semantic --lyrics`)
        └─ Stage 2: Visual Bible + Emotional Expression Reference Kit (NB3 plates, matching AR)
             └─ Stage 3: Hybrid Video Render (H3 Lip-Sync/Ref2VA + Visual Forge 5-Pass/Overlays + sequential Blender V2V + Grok B-roll)
                  └─ Stage 4: Visual Contact-Sheet QC & Edge-to-Edge Pre-Crop (catch drift/bars)
                       └─ Stage 5: Zero-Drift Craft Assembly (craft_video + style.default_transition)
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
Whether the track came from Sonus, Open-Weight Audio (`minimax-music-3` / `ace-music-v1-flash`), or the user's disk:
1. Call `imaginarium_import_media({ path: "/abs/path/to/track.mp3", note: "master track" })` → save `audio_job_id`.
2. If the user also provided lyrics or a Suno prompt `.txt`, read it now so the visual narrative honors every emotional beat.

### Path C: Compose Pure-Rust Seed in Audio Forge Mk2 (Standalone OR Hybrid AI Cover)
For 100% original compositions or hybrid AI vocal covers:
1. Compose &amp; audition in **Audio Forge Mk2** (`imaginarium_forge_*`) and master with the split Studio Smile / Mastering v2 chain (`dynamic_eq3` → `eq3` → `air_exciter` → gentle `tape_glue drive=0.18` → `tp_limiter`).
2. If sending to an AI vocal cover model (`sonus::upload_cover` or open-weight cover), use the **"Guide-Vocal Baton"** rule (single-line melodic guide synth in `350–2000 Hz` where vocals should sing; scooped backing pads) and keep Suno V5.5 `audioWeight ≤ 0.85` (`0.30–0.50` balanced / `0.70–0.85` tight beat lock; `0.90` hits the catalog wall!). Always log covers with `imaginarium_forge_compare` (see [`audio-forge.md`](../imaginarium/references/audio-forge.md)).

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
  "lipsync_max_shot_s": 14.0
})
```

> **CRITICAL `lipsync_max_shot_s` Branching Rule:**
> - Set **`"lipsync_max_shot_s": 14.0`** whenever targeting **self-hosted `minimax-h3-omni` (`vLLM-Omni`)** or **cloud `minimax-h3-max` `Ref2VA`** (both enforce a hard **`15.0s`** audio/clip ceiling — leaving `24.0` produces un-renderable blocks!).
> - Set **`"lipsync_max_shot_s": 24.0`** **ONLY** when targeting cloud `fal.ai` `minimax-h3-lipsync` (supports `5–900s`).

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
2. **Build a Two-Tier Hero Reference Kit (Zero Drift — see [`character-lock-and-refs.md`](../imaginarium/references/character-lock-and-refs.md)):**
   - **Tier 1 — Neutral `#808080` Studio-Gray Identity Kit** (for `Ref2VA` dance, full-body moves, orbits, and multi-ref shots): lock ONE `hero_face` in `nb3` (`2k`), then derive `hero_fullbody` (relaxed A-pose, arms 15° clear of torso, full shoes visible) and `hero_rear34` (135° rear turnaround for spins/orbits/OTS) via `imaginarium_image_edit` referencing `library:<hero_face_id>`. Save IDs and your short `wardrobe_phrase` in `character_manifest.json`.
   - **2–4 Key Environments / Worlds** (`env_plate` at exact target AR, same color temperature, film grain, lens language).
   - **Tier 2 — Scene-Matched Target-AR Expression Plates (Anti-"Botox Face" Rule for `h3-lipsync` / I2V):**
     - Never feed a single calm/neutral still portrait into `minimax-h3-lipsync` for an entire high-emotion song — the model preserves the calm brows/forehead of the starting plate while opening the mouth, making intense belted climaxes look stiff.
     - Derive **3–4 emotional expression plates** via `imaginarium_image_edit` (`nb3`, passing `images: ["library:<hero_face_id>", "library:<env_plate_id>"]` at target video AR, discarding the gray backdrop!) matching the song's vocal registers:
       1. **`neutral_intimate`** — calm, locked gaze, slight breath (Verse)
       2. **`aching_plea`** — furrowed inner brows, glistening eyes, slightly lifted chin (Pre-Chorus / Bridge swell)
       3. **`belted_catharsis`** — engaged brow/neck tension, raw open-throated passion or eyes half-shut mid-belt (Chorus / Final Climax)
       4. **`whispered_fragile`** — shadowed ultra-close gaze, parted lips, softened shoulders (Whisper Bridge / Outro)
     - Match each `lipsync_blocks` entry's `vocal_delivery` and `facial_expression_cue` to the corresponding expression plate!
     - *NB3 superpowers:* Use `imaginarium_image_edit(..., mask: ...)` for pixel-locked prop/wardrobe touch-ups without disturbing the face; use `background: "transparent"` or `output_format: "svg"` for crisp artist emblems/title marks; use `imaginarium_image_upscale` (`4k`/`8k`) for release cover art!
     - Visually inspect your anchor & expression plates on a contact sheet before moving to video!
3. **Write a Phrase- & Beat-Locked Storyboard & Estimate Cost:**
   - Map every `lipsync_blocks` stanza (or `suggested_shots` for non-lipsync) to exact `start_s → end_s` windows.
   - Set **`style.default_transition`** in `craft_video` (e.g. `{ kind: "dip_black", dur_s: 0.22 }` for dark/nocturnal music videos — zero-overlap symmetric fade, **0.000ms lip-sync drift**!) and override bright/climax drops with `transition: { kind: "flash_white", dur_s: 0.25 }` (or `{ kind: "cut" }` for deliberate snap-cuts).
   - Assign each shot a model tier (`minimax-h3-lipsync` / `minimax-h3-max` `Ref2VA` / `1.5` hero / `1.5-lite` B-roll / Blender V2V) and confirm the treatment + total USD estimate with the user before launching paid video batches.

---

## Stage 3 — Hybrid Video Generation (H3 Lip-Sync + Blender V2V + Grok B-Roll)

### The Proven Hybrid Stack
- **Singing-to-Camera Hero Takes (`minimax-h3-lipsync` @ `768p`, `$0.08/s` `fal.ai` — or `~$0.0073/s` self-hosted Vast.ai `minimax-h3-omni` using 6-section `H3-Context-IR` with `<Audio 1>: fully_copy` + verbatim `<d>[English] lyrics</d>`):**
  - **CRITICAL `5 + 17k` Audio-Window Lock (Self-Hosted `vLLM-Omni`):** `vLLM-Omni` snaps integer `--duration` (`req_dur_s`) up to `frames = 5 + ceil((req_dur_s * 24 - 5) / 17) * 17`. Always slice `<Audio 1>` to **`frames / 24.0` seconds** (`<= 14.95s`, NOT just `slot_dur_s`!) from `slot_start_s` on the master song, then set `in_s: 0.0, out_s: slot_dur_s` in `craft_video` — eliminates mid-clip breath-pause stretching (`50 Hz` sync jumps from `r_h2 = 0.42` → `0.985–0.993`!).
  - Pass an **open-mouth / open-beak Emotional Expression Plate** + direct lens eye contact (`21:9` works natively → `1536×672` @ 24fps; `16:9` → `1344×768` @ 24fps!) + the block's `facial_expression_cue` in the prompt. Reserve `<Video 1>` Blender `motion_guide` for wide/full-body choreography shots rather than close-up vocal shots.
- **Pure-Rust `Video-Forge` Multi-Clip Chains & Hyperreal "Slopcore" / Latent-Morph Sequences (`imaginarium_video_forge`):**
  - Chain impossible multi-anchor architectural/material transformations (`endpoint_fl2va` hard-morphs, `continue_from_chain` `22f` VRAM latent carry, `timeline_guide_clips`, `latent_mask_seam` with `sigma_preset: "i2v_surreal_7"` / `"t2v_max_surreal_6"`) on Base `MiniMax-H3 --task-type fl2va --enable-cpu-offload` (`12` steps). Layer `Visual Forge Mk2` `beauty_alpha.webm` GPU shaders, transparent VP9 `craft_svg` HUDs, and spectral-flux `ClipFxSpec` (`rave_prism`, `chromatic_breath`) in `craft_video`.
  - Wrap full episodes as `Video-Forge` projects (`assembled_master_job_id` + `project_publish_review`) so timestamped Screening Room notes feed directly into `project_reroll` for non-cascading warm rerolls while GPUs remain hot!
- **Moving-Camera & Dance Showpieces (`minimax-h3-max` / `minimax-h3-omni` `Ref2VA`):**
  - Use **Template D** ([`minimax-h3-prompt-mastery.md`](../imaginarium/references/minimax-h3-prompt-mastery.md)): pair Tier 1 gray plates (`hero_face`, `hero_fullbody`, plus `hero_rear34` ONLY for orbits/spins) + `env_plate` + a local Blender 5.2 `shaded`/`clay` `motion_guide` (`<Video 1>: attribute_transfer`, half-res `768×336` on solo `96 GB` Blackwell for `13–14s` clips!) + sliced vocal `<Audio 1>: fully_copy`. Omit Section 6 text camera moves so prose never fights `<Video 1>`!
  - Instruct *"keep her centered vertically in frame"* (and enable `safe_zone_21_9` on Blender guides) for clean `1344×768 → 1456×624` (`21:9`) center-cropping.
- **Photorealistic 3D & Beat-Synced Worlds (Local Blender 5.2 `$0` → `imaginarium_video_edit` V2V `$0.42/8s`):**
  - Render local Blender `motion_guide` (`<= 8.4s`, `workbench`) and `audio_reactive` (`<= 8.4s`, `eevee`) **sequentially (one at a time!)**, then restyle via legacy **`imaginarium_video_edit(model: "video")`** so there is zero raw-CG mismatch next to photorealistic footage. Reuse a `$0` `emblem_3d` brushed-metal logo for the closing 6–8s!
- **Narrative B-Roll (`grok-imagine-video-1.5` `$0.14/s` 720p & `1.5-lite` `$0.03/s` 720p):**
  - Use `1.5` for story-critical hands/morphs/character B-roll (always feeding plates matching target AR — never pass `1:1` square plates into `21:9` I2V!) and `1.5-lite` for rain, frost, establishing landscapes, and quiet breath cutaways.
- **100% Local + Artist-Safe Apache-2.0 / Indie-Safe Closed-Loop Pipeline (`$0` Cloud API Spend):**
  1. **Compose & Master Audio:** Build the track in pure-Rust **Audio Forge Mk2** (or import/cover via Lyria 4 / ACE-Step) → run `imaginarium_analyze_audio` for beat grid & section boundaries.
  2. **Export 5-Pass Audio-Reactive GPU Guides:** Render `Visual Forge Mk2` with `extra_passes: ["beauty_alpha", "edges", "depth"]` (local headless `wgpu`, ~2× real-time!).
  3. **Multi-Model Single-Rig Open Video Batch:** Pre-stage models once on one big-disk Vast.ai node (`./scripts/vast_open_video.sh prefetch wan-vace-14b wan22-i2v-a14b ltx25-1stage`) and hot-swap via `switch`:
     - **Audio-Reactive Photoreal Restyle (`wan-vace-14b`, Apache-2.0):** Pass Visual Forge `edges` or `depth` via `control_type` + `control_reference` (Rust `visual_bridge` auto-resamples `60→24 fps` nearest-neighbor and converts `beauty_alpha.webm` masks automatically!).
     - **Full-Body Dance Transfer (`wan-animate-2`, Apache-2.0 `:8817`):** Pair character plate + Blender `dance_guide` with strict decoupled `Character appearance description: ... / Background description: ...` prompt.
     - **Hero B-Roll & Native 48 kHz A/V Cutaways:** `wan22-i2v-a14b` / `wan22-ti2v-5b` (Apache-2.0) or `ltx-2.5` (Indie-Safe <$10M/yr, omit `duration` for `duration_head`).
  4. **Final Composite & Screening:** Layer Visual Forge `beauty_alpha.webm` HUD/particles over the AI clips in `imaginarium_craft_video` (`loudnorm`) → publish to **Screening Room Co-Op v2** for timestamped `mm:ss` feedback + `🎨 Save Shader` Rolodex bookmarking!
- **Self-Hosted Vast.ai Batch Economics:** When producing a full singing video (150s+ H3) or batching a week of releases, pre-flight Stages 0–2 + all Blender/Visual Forge guides + all WAV slices offline FIRST, then boot one big-disk Vast.ai node (`scripts/vast_open_video.sh prefetch ...` / `studio-h3-96gb`) and pin the GPUs at ~100% until the batch finishes (see [`open-video-models.md`](../imaginarium/references/open-video-models.md) & [`minimax-h3-and-self-hosted.md`](../imaginarium/references/minimax-h3-and-self-hosted.md)).

### Generation Execution Rules
1. **Pad non-lipsync clip durations by +1s** beyond their timeline slot for `in_s: 0.083` head trims; **NEVER pad or trim `in_s` on lip-sync / `Ref2VA` clips** (`in_s: 0.0`, exact `[start_s, end_s]` slice!).
2. **Respect xAI's 720p cap with references:** Any `1.5` / `1.5-lite` call passing `reference_images`, `last_frame`, `keyframes`, or `reference_audios` must use `resolution: "720p"` (or `"480p"`).
3. **Run cloud waves in parallel (`no_wait: true`, 4–5 concurrent), run local Blender strictly sequentially (`wait: true`, 1 at a time)!**
4. **Write clean cinematic prompts (model-aware):**
   - For **Grok `1.5` / `1.5-lite`, `omni`, `fal.ai` `h3-lipsync`, and `video_edit`:** 1–3 concrete sentences specifying **(a)** camera move, **(b)** observable physical/facial action (copying HME's `facial_expression_cue`), and **(c)** lighting/atmosphere.
   - **EXCEPTION — Self-hosted `minimax-h3-omni` (`vLLM-Omni` `Ref2VA`):** NEVER use 1–3 casual sentences! Always write the full **6-section `H3-Context-IR`** format (Templates A–D in [`minimax-h3-prompt-mastery.md`](../imaginarium/references/minimax-h3-prompt-mastery.md)) with explicit `retention_analysis:` (`<Audio 1>: fully_copy`, `<Video 1>: attribute_transfer`), studio-gray exclusion, `wardrobe_phrase`, and verbatim `<d>[English] ...</d>`.

---

## Stage 4 — Visual Contact-Sheet QC & Edge-to-Edge Pre-Crop (Before Assembly)

Before rendering the final cut, visually AND acoustically inspect EVERY generated clip (ideally **before** tearing down Vast.ai!):
1. **Run `imaginarium_video_qa`** on every generated clip (especially `motion_guide` / `Ref2VA` takes) — `$0` local Tier-0 pure-Rust optical-flow catches motion drift, freezes, and jump cuts instantly (plus Tier-1 **V-JEPA 2** physics surprise when `IMAGINARIUM_JEPA_URL` is warm on Vast.ai!).
2. Build a **contact sheet JPG** (first / mid / last frame of every shot with shot labels overlaid) using the script in [references/timeline-cookbook.md](./references/timeline-cookbook.md), then inspect it directly — checking **face lock, rear hair (on orbits/spins), wardrobe/footwear consistency, limb/hand anatomy, and edge-to-edge framing**. For human sign-off on big speakers/monitors, publish candidates to the **LAN Screening Room** via `imaginarium_review_create` (`/#/screening/{id}`).
3. **Run the 1-second 50 Hz `H1/H2` Audio-Envelope Cross-Correlation QC Gate** (cookbook Section 5b) on every self-hosted `FastH3` singing clip to catch internal breath-pause stretching (where half 1 is at `0.00s` lag but half 2 lags by `+0.5–1.0s` when `req_dur > slice_dur + 0.5s`) — re-roll while Vast.ai is warm or splice cleanly at the breath gap!
4. Triage defects cleanly:
   - **Severe artifact / face, rear-hair, wardrobe, or limb drift / wrong aspect ratio (pillarboxed `1:1` plate in `21:9`):** re-roll only that shot using the matching native-AR or Tier 1 kit plate (`hero_rear34` for rear drift).
   - **Mixed aspect ratios (`1536×672` H3 lipsync or `1344×768` H3 `Ref2VA` on a `1456×624` `21:9` canvas):** pre-crop edge-to-edge to `1456×624` (`scale=1456:624:force_original_aspect_ratio=increase,crop=1456:624`) and re-import so `craft_video` never adds black side borders!
   - **1–2 frame I2V head pop on non-lipsync B-roll:** set `in_s: 0.083` (never on lip-sync clips!).

---

## Stage 5 — Zero-Drift Craft Assembly & Mastering (Free)

Assemble the full cut with `imaginarium_craft_video` (`VideoTimeline` v1.1):

### 1. Zero-Drift Lip-Sync & Beat-Lock Math (Critical!)
- **Zero-overlap transitions (`cut`, `dip_black`, `flash_white`):** preserve exact master-clock alignment (`0.000ms` drift!). Always snap every clip's `(out_s - in_s)` to exact `24 fps` frame multiples and verify with a small Python check that every lip-sync clip starts within `±0.03s` (< 1 frame) of its exact sliced vocal timestamp!
- **Zero-Drift Tail-Padded `xfade` Transitions (`hblur`, `fade`, `fadewhite`, `fadeblack`, `smoothleft`/`smoothright`):** When you want optical blur-morphs or cross-dissolves into a lip-sync shot **without shifting its `start_s`**, extend the **preceding** clip's `out_s` by `+dur_s` (using tail slack or `tpad=stop_mode=clone` when a clip hits its natural end) so the `xfade` overlap lands entirely on the preceding clip's tail!
- **Avoid FFmpeg's `dissolve` for clean cinema:** FFmpeg's `dissolve` xfade uses a grainy dithered pixel-noise mask; prefer **`hblur`** (silky anamorphic lens-blur morph!), **`fade`** (true smooth alpha cross-dissolve), **`fadewhite`**, **`smoothleft`/`smoothright`**, or zero-overlap **`dip_black`/`flash_white`**!

### 2. Smooth Transition Defaults (`style.default_transition`)
- For dark/moody/nocturnal music videos, set **`style.default_transition: { kind: "dip_black", dur_s: 0.22 }`** — smooth symmetric head/tail breath-dips between every cut with **zero lip-sync drift**!
- Override explosive bright/climax drops with `transition: { kind: "flash_white", dur_s: 0.25 }` (or `{ kind: "cut" }` for deliberate sharp rhythmic cuts).

### 3. Audio Mix & Mastering Defaults
- Set **`gain_db: -96.0`** on every video `clip` segment so raw generated clip noise never bleeds into the song.
- Attach the master track under `music: { job_id: "<audio_job_id>", in_s: 0.0, start_s: 0.0, gain_db: 0.0, fade_in_s: 0.2, fade_out_s: 1.6 }`.
- Enable **`style: { loudnorm: true }`** for two-pass EBU R128 broadcast loudness normalization.
- Submit with `imaginarium_craft_video({ timeline, wait: true })`. Unchanged segments hit `craft-segcache`, so iterative transition/title polish re-renders in ~30 seconds!

---

## Stage 6 — Final Stream QC & Delivery

Always run a final `ffprobe` verification before handing off the video (exact command in [references/timeline-cookbook.md](./references/timeline-cookbook.md)):
1. **Duration lock:** Confirm `video_duration` matches `audio_duration` within ±0.5s (no cut-off ending or long silent black tail).
2. **Uniform H.264 profile:** Confirm `codec_name=h264`, `profile=High`, `pix_fmt=yuv420p` (prevents VLC / browser surface-reset glitches across concatenated segments).
3. **Audio present:** Confirm AAC stereo stream is present and audible.
4. **Deliver cleanly:** Copy the library output MP4 to the user's requested destination with a clean filename (e.g., `~/Music/sonus/<Song Title> (Music Video).mp4`) and report the output path, library `job_id`, duration, shot count, and total estimated spend.
