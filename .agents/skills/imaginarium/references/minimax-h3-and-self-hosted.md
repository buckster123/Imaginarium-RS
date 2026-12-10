# MiniMax H3 Field Manual: Lip-Sync, Ref2VA & Self-Hosted Vast.ai Batching

This manual captures every live-verified rule from real MiniMax H3 production runs across both serverless cloud (`fal.ai`) and self-hosted zero-ComfyUI `vLLM-Omni` (`ApexRouter-RS`).

---

## 1. Choosing Cloud (`fal.ai`) vs. Self-Hosted (`vLLM-Omni` on Vast.ai)

| Workload | Best Choice | Why |
|---|---|---|
| **Quick tests, 1–5 clips, interactive prototyping** | `fal.ai` (`h3-lipsync` / `h3-max` / `h3-turbo`) | Instant queue (~35–65s/clip), `$0.08/s` @ 768P, zero GPU spin-up wait |
| **Full music video (150–200s of H3), multi-video batch, or weekly shorts pack** | **Self-hosted `minimax-h3-omni` (`vLLM-Omni`) on Vast.ai** | ~`$1.10–$1.80/hr` for `2× 48 GB 4090D` or `1× 80/96 GB` (`studio-h3-96gb` / `studio-h3-80gb`) — `$20` buys **12–18 hours of ~100% pinned GPU churn** vs ~250s on `fal.ai`, with zero per-second tax or rate limits! |

### The Offline Pre-Flight Batch Protocol (Maximum Vast.ai Efficiency)
**NEVER rent a GPU before your storyboard, plates, guides, and audio slices are 100% ready!**
1. **Compose / import audio** (Sonus V5.5 or local MP3/WAV).
2. **Run the 3-Stage Hybrid Musical Engine** (`imaginarium_analyze_audio(..., semantic: true, lyrics: ...)`) → get exact unbroken `lipsync_blocks` (`[start_s, end_s]` + `facial_expression_cue`).
3. **Generate & visually QC all NB3 Character + Emotional Expression Plates** (`neutral_intimate`, `aching_plea`, `belted_catharsis`, `whispered_fragile`).
4. **Render all local `$0` Blender 5.2 camera guides** (`motion_guide`, `engine: "workbench"`, sequentially!).
5. **Pre-slice every exact vocal window** via `imaginarium_slice_audio` into `library:{slice_id}` WAVs and save a batch manifest JSON.
6. **ONLY NOW boot the GPU rig** (`apexrouter studio up --recipe studio-h3-96gb` → tunnels `vLLM-Omni` straight to `http://127.0.0.1:8813`).
7. **Pin the GPU at ~100% utilization** running the pre-flighted batch straight through `minimax-h3-omni` (e.g. Single #6 + 5–7 daily X shorts in one session), verify outputs on a contact sheet, and **tear down the Vast.ai instance immediately**!

---

## 2. `minimax-h3-lipsync` Rules (Dead-On Singing & Dialogue)

1. **Aspect Ratio:** Accepts portraits from `0.4` to `2.5` AR — **`21:9` (`2.333`) NB3 plates work natively!** At `res: "768p"`, a `21:9` plate outputs **`1536×672` @ `24 fps`** (32 kHz stereo AAC).
2. **Duration Precision:** Minimum audio length is **`5.0s`** (max `900s` = 15 min). Output video length matches your sliced audio length to **±1 frame (`41 ms`)**!
3. **Pre-Crop for Edge-to-Edge `21:9` Mastering (`1456×624`):** Because `craft_video` pads rather than crops, `1536×672` (AR `2.286`) gets tiny 14px side borders on a `1456×624` (`2.333`) canvas unless pre-cropped first:
   ```bash
   ffmpeg -v error -y -i "$SRC" \
     -vf "scale=1456:624:force_original_aspect_ratio=increase:flags=lanczos,crop=1456:624,fps=24,format=yuv420p" \
     -c:v libx264 -preset veryfast -crf 14 -c:a copy "$DST"
   imaginarium library import "$DST" --json
   ```
4. **Anti-"Botox Face" Rule:** Never pass a single calm/neutral still for an entire high-emotion song. Match each `lipsync_blocks` entry's `vocal_delivery` and `facial_expression_cue` to a matching **NB3 Emotional Expression Plate** (`neutral_intimate` / `aching_plea` / `belted_catharsis` / `whispered_fragile`) and include the cue directly in the `minimax-h3-lipsync` prompt.
5. **Enable Transcription:** Keep `enable_transcription: true` (default) — it handles full-mix songs cleanly without needing separate stem extraction (always mute the clip with `gain_db: -96.0` in `craft_video` so the pristine stereo master track plays underneath).

---

## 3. `minimax-h3-max` / `minimax-h3-omni` `Ref2VA` Rules (Blender Camera Transfer!)

Combine up to **9 images + 3 videos + 3 audio clips** in one generation!
- **Prompt Tags (1-based):** `<Picture 1>`, `<Picture 2>`, `<Video 1>`, `<Audio 1>`, `<Subject 1>`, and `<d> "spoken line" </d>` (shorthand `<IMAGE_1>` / `@Image1` is auto-normalized).
- **Killer Showpiece Pattern (Blender Orbit / Corridor + Locked Character + Vocal Slice):**
  - `--ref library:<character_plate>` (`<Picture 1>`)
  - `--ref library:<environment_plate>` (`<Picture 2>`)
  - `--ref-video library:<blender_motion_guide>` (`<Video 1>`, rendered `16:9` @ `10.2s` `workbench`)
  - `--ref-audio library:<audio_slice>` (`<Audio 1>`)
  - Prompt: *"Follow the sweeping 180-degree orbital camera trajectory of `<Video 1>` around the woman from `<Picture 1>` inside `<Picture 2>`, keeping her face centered vertically in frame as she sings passionately in sync with `<Audio 1>`..."*
- **`fal.ai` Aspect Ratio & Framing:** `fal.ai` `reference-to-video` outputs `16:9` (`1344×768` at `768P`). Always instruct *"keep her face centered vertically in frame"* so center-cropping `1344×768 → 1456×624` (`21:9`) keeps eyes and mouth dead-center with zero clipping!
- **False-Positive Content Filter Guard:** On `fal.ai`, warm pink/flesh-toned abstract Blender `falling_shards` geometry can occasionally trigger a false-positive safety flag. Prefer neutral obsidian/slate-copper architectural guides (`cathedral_orbit`, `vortex_corridor`, `monolith_rise`) and clean cinema phrasing.

---

## 4. Zero-Drift Lip-Sync Timeline Math (Guaranteed ≤ 1 Frame Error)

When assembling lip-sync clips on a master song timeline in `craft_video`:
1. **ALWAYS set `in_s: 0.0`** on every lip-sync & `Ref2VA` clip (NEVER trim `0.083s` off the head of a sync clip!).
2. **Use ZERO-OVERLAP transitions into sync clips:** `"cut"`, `"dip_black"` (`0.20–0.30s`), or `"flash_white"` (`0.22–0.30s`) — or set `style.default_transition: { kind: "dip_black", dur_s: 0.22 }`. Never put an overlapping `xfade` (`dissolve`/`fade`) directly into a lip-sync clip unless you explicitly add `+dur_s` to the preceding B-roll clip.
3. **Snap every slot duration to exact `24 fps` frame multiples** (`round(target_end * 24) - cum_frames`) and assert `abs(act_start - slice_start_s) < 0.040s` in a small Python timeline verifier before calling `imaginarium_craft_video`!
4. **Mute every video clip (`gain_db: -96.0`)** and attach the master audio track in `timeline.music` with `style.loudnorm: true`.
