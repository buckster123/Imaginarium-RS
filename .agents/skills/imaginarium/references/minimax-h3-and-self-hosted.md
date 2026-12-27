# MiniMax H3 Field Manual: Lip-Sync, Ref2VA & Self-Hosted Vast.ai Batching

This manual captures every live-verified rule from real MiniMax H3 production runs across both serverless cloud (`fal.ai`) and self-hosted zero-ComfyUI `vLLM-Omni` (`ApexRouter-RS`).

> **For complete official `H3-Context-IR` 6-section `Ref2VA` & 3-section `FL2VA`/`I2VA` prompt templates, multi-speaker / non-human lip-lock syntax, and camera grammar**, always load **[`minimax-h3-prompt-mastery.md`](./minimax-h3-prompt-mastery.md)** before writing H3 prompts!

---

## 1. Choosing Cloud (`fal.ai`) vs. Self-Hosted (`vLLM-Omni` on Vast.ai)

| Workload | Best Choice | Why |
|---|---|---|
| **Quick tests, 1–5 clips, interactive prototyping** | `fal.ai` (`h3-lipsync` / `h3-max` / `h3-turbo`) | Instant queue (~35–65s/clip), `$0.08/s` @ 768P, zero GPU spin-up wait |
| **Full music video (150–200s of H3), multi-video batch, or weekly shorts pack** | **Self-hosted `minimax-h3-omni` (`vLLM-Omni`) on Vast.ai** | ~`$1.55/hr` for a solo EU **RTX PRO 6000 Blackwell (`96 GB`)** running 8-step `FastVideo/FastH3-Omni-NVFP4-QAD` (`studio-h3-96gb`) → **`~$0.0073/sec` (~11× cheaper than `fal.ai`)** with zero per-second tax or rate limits! |

### The Offline Pre-Flight Batch Protocol (Maximum Vast.ai Efficiency)
**NEVER rent a GPU before your storyboard, plates, guides, and audio slices are 100% ready!**
1. **Compose / import audio** (Sonus V5.5 or local MP3/WAV).
2. **Run the 3-Stage Hybrid Musical Engine** (`imaginarium_analyze_audio(..., semantic: true, lyrics: ...)`) → get exact unbroken `lipsync_blocks` (`[start_s, end_s]` + `facial_expression_cue`).
3. **Generate & visually QC all NB3 Character + Emotional Expression Plates** (`neutral_intimate`, `aching_plea`, `belted_catharsis`, `whispered_fragile`).
4. **Render all local `$0` Blender 5.2 camera guides** (`motion_guide`, `engine: "workbench"`, sequentially!).
5. **Pre-slice every exact vocal window** via `imaginarium_slice_audio` into `library:{slice_id}` WAVs and save a batch manifest JSON.
6. **ONLY NOW boot the GPU rig** (`apexrouter studio up --recipe studio-h3-96gb` → tunnels `vLLM-Omni` straight to `http://127.0.0.1:8813`).
7. **Run Clip #1 Speech & Visual QC Gate BEFORE churning the batch!** Render Clip #1 first, inspect its contact sheet **AND** transcribe its output audio via Gemini Native-Audio (`imaginarium_analyze_audio` or a quick Gemini multimodal check) to verify intelligible English speech, voice lock, and framing before burning GPU time on 40+ remaining clips!
8. **Pin the GPU at ~100% utilization** running the pre-flighted batch straight through `minimax-h3-omni`, verify all outputs on contact sheets + audio QC while the rig is still warm (so any continuity re-roll takes ~80s / `$0.035`), and **tear down the Vast.ai instance immediately**!

---

## 1b. CRITICAL: `H3-Context-IR` Audio Contract (`fully_copy` vs `reference` + `<d>[English] ...</d>`)

> **ARCHITECTURE DISCOVERY (`vllm-omni/preprocessing.py`):** In open-weight MiniMax H3 (`vLLM-Omni`), **`<Audio N>` waveforms NEVER enter the `Qwen3-VL-32B` text encoder!** Qwen only sees the label `<Audio 1>: ` plus your prompt text, while the audio waveform enters `H3-AudioVAE` directly. Your prompt **IS `H3-Context-IR`** — it must explicitly tell H3 what `<Audio 1>` is (`subject_definitions:`), whether to reuse it 1:1 or clone timbre (`retention_analysis:`), and the exact words inside `<d>[English] ...</d>`!

| Endpoint / Mode | `retention_analysis:` Role for `<Audio 1>` | How to Get Crystal-Clear Exact Speech |
|---|---|---|
| **`fal.ai` `minimax-h3-lipsync`** | Automatic verbatim audio-driven lip-sync | Pass the exact spoken/sung WAV directly; H3 animates lips to match every phoneme verbatim (`±1 frame`). |
| **Self-hosted `vLLM-Omni` `Ref2VA` — Voice-Clone Dialogue** | **`<Audio 1>: reference`** *(voice timbre & delivery clone ONLY)* | Pass ONE ~5s character voice sample as `<Audio 1>`, write the official **6-section `H3-Context-IR`** prompt (`subject_definitions`, `summary`, `retention_analysis`, `detailed_description`, `overall_soundscape`, `non_diegetic_music: N/A`), bind `<Subject 1> (S1)`, and wrap exact words in **`<d>[English] ...</d>`** (no extra quotes)! |
| **Self-hosted `vLLM-Omni` `Ref2VA` — Verbatim Song/VO Reuse** | **`<Audio 1>: fully_copy`** *(1:1 verbatim audio reuse!)* | Declare `[keyframe completion + reference generation + audio reuse]` in `summary:`, `<Audio 1>: fully_copy` in `retention_analysis:`, and exact verbatim lyrics/lines inside `<d>[English] ...</d>`! Unlocks self-hosted verbatim lip-sync at **`~$0.0073/sec`**! |

- **What happens if you omit `retention_analysis:` and `<d>[English] ...</d>` in self-hosted `Ref2VA`?** Qwen never hears the words, so H3 clones the voice timbre and **improvises Simlish / garbled pseudo-English vocalizations** while lip-syncing impeccably to its own gibberish (`speech-envelope correlation = 0.03–0.07`).
- **Multi-Character & Non-Human Speaker Lip-Lock (Fixing "Wrong Lips"):**
  - Prefer a **solo close-up plate** whenever a non-human prop/AI (e.g., glowing orb) or single speaker talks.
  - Only assign `(S1)`, `(S2)` to **actual speaking entities** — silent characters in frame NEVER get an `(Sx)` ID!
  - In any 2-shot/group frame or voiceover, use H3's official trained lip-lock phrase: **`while [character]'s lips remain completely closed`**, and explicitly close lips at the end of every line (**`"Exactly as his voice stops, his lips close and his jaw ceases speaking motion."`**).
- **Guardrails built into `Imaginarium-RS` (`minimax_omni.rs` + `models.rs`):**
  - `lint_h3_prompt` emits actionable warnings for missing `<d>[Language] ...</d>`, missing `retention_analysis:`, missing `non_diegetic_music:`, and missing `I2VA`/`FL2VA` alignment headers.
  - Pure-Rust RIFF/WAV duration guard (with `ffmpeg` fallback) enforces vLLM-Omni's strict **`[2.0, 15.0]`s** audio window: fails fast on `> 15.05s` and **auto-pads `< 2.0s` clips with trailing silence to `2.5s`**.
  - Auto-tunes `num_inference_steps` from `40 → 8` for `FastH3` checkpoints and aligns all canvas dimensions to H3's exact **32-pixel DiT grid** (`16:9` → `1344×768`, `21:9` → `1536×672`, `4:3` → `1024×768`).
- See **[`minimax-h3-prompt-mastery.md`](./minimax-h3-prompt-mastery.md)** for full copy-pasteable 6-section `Ref2VA` & 3-section `FL2VA` templates, `<scenetrans>`/`<cutoff>` tokens, and the 12-motion Camera Grammar table.

---

## 1c. Verified Solo RTX PRO 6000 Blackwell (`96 GB`) Field Recipe (`FastH3-Omni-NVFP4-QAD`)

Battle-tested across a 54-clip (`458.9s`) 3-short anthology on a single EU RTX PRO 6000 WS Blackwell (`$1.55/hr`, `vllm/vllm-omni:v0.34.0-x86_64`, `torch 2.14.0+cu130`, `CUDA 13.0`, `fastvideo-kernel==0.3.5`):

| Checkpoint | Weights on Disk | Idle / Peak VRAM (98 GB) | Speed @ `1344×768` (16:9) | Speed @ `1024×768` (4:3) | Cost / Video-Sec (`$1.55/hr`) | Visual Notes |
|---|---|---|---|---|---|---|
| **Native 40-step BF16** (`MiniMaxAI/MiniMax-H3`, `Ref2VA/*`) | ~110 GB | `75.8 GB` (needs `--enable-cpu-offload`) | ~`210× RT` (`18.6 min` / 5.3s) | ~`150× RT` | `~$0.090/s` | Tightest micro-texture & stepped stop-motion cadence, ~13× slower |
| **8-step Blackwell NVFP4** (`FastVideo/FastH3-Omni-NVFP4-QAD`, exclude dup `transformer/*`) | **65 GB** (~2.5 min pull on EU 5 Gbps) | **`58.0 GB` idle / `93.5 GB` peak @ `14.4s` (ZERO CPU offload, 40 GB free!)** | **`~17× RT`** (`~80s` / 5s clip, `$0.035`) | **`~12× RT`** (`~58s` / 5s clip, `$0.025`) | **`~$0.0073/s` (~11× cheaper than `fal.ai`)** | Crisp identity lock, natural motion, zero OOM up to `14.4s` (`107k` tokens) |

### Multi-Card Scaling Break-Even Math
Because `FastH3-Omni-NVFP4-QAD` is only `65 GB` (~2–3 min pull on EU 5 Gbps LAN) and fits 100% GPU-resident on ONE `96 GB` card:
- **1× RTX PRO 6000 (`$1.55/hr`):** Best for 10–30 clips (~30–90 min wall-clock, `~$0.80–$2.30`).
- **2× RTX PRO 6000 (`~$3.10/hr`, 2 independent workers sharing 1 disk pull):** Linear `2×` speedup → a 55-clip 3-short anthology finishes in **~65 min** for the **exact same `~$3.60` compute cost** (pays off at `>= 25` clips!).
- **4× RTX PRO 6000 (`~$6.20/hr`, 4 independent workers):** Finishes a 55-clip anthology in **~35 min** for `~$3.80–$4.20` (pays off at `>= 45` clips!).

### Batch Script Resilience Rules & Solo `96 GB` Blackwell Launch Flags
- **Mandatory `FastH3-Omni-NVFP4-QAD` flags:** Always launch with **`--trust-remote-code --diffusion-attention-backend FASTVIDEO_VSA`** and set **`PYTORCH_CUDA_ALLOC_CONF=expandable_segments:True`** (add `--no-diffusion-flashinfer-autotune` if FlashInfer AutoTuner stalls long runs).
- **Submit with `--no-wait` + resilient polling:** Check `status in ("done", "succeeded", "completed")` so long Blackwell AutoTuner passes never trip client HTTP timeouts.
- **Fail fast on HTTP `4xx` (`curl rc=22`):** Never retry `400 Bad Request` in a tunnel-reconnect loop (only retry transport errors like `rc=7`, `rc=52`, `rc=56`, `rc=28`).
- **Kill only the server PID file (`/run/studio/h3-omni.pid`):** Never run `pkill -f "vllm serve"` over SSH (it matches your own SSH command string and exits `255`).
- **Pre-validate every reference audio clip** to `[2.0, 15.0]s` (and clip duration to `4–15s`) before renting the GPU, and **slice `<Audio 1>` to the exact `5 + 17k` `vLLM-Omni` window duration** (`frames = 5 + ceil((req_dur_s * 24 - 5) / 17) * 17` → `frames / 24.0` s; see table in Section 1d below!) so `FastH3` never stretches internal breath pauses (`r_all / r_h2 = 0.96–0.993` vs `0.42` when mismatched)!
- **Run 1-second 50 Hz `H1/H2` audio-envelope cross-correlation QC BEFORE tearing down Vast.ai** (`r >= 0.90` gate) so any pause-stretch or closed-mouth foley-override clip gets re-rolled in ~3 min while the GPU is still warm.

---

## 1d. Dual-`96 GB` Blackwell Split-Lane Anthology Architecture & `5 + 17k` Audio-Window Lock

Battle-tested across the 59-shot (`9m 48.8s`) `16:9` *LOSS = NaN: THE LATENT TRILOGY* run on a `2× RTX PRO 6000 Blackwell WS (2× 95.06 GiB)` Vast.ai rig (`vLLM-Omni 0.34.0`):

### 1. Exact `5 + 17k` `vLLM-Omni` Audio-Slice Lookup Table (Eliminates Mid-Clip Breath-Pause Drift!)
`vLLM-Omni` rounds integer `duration` (`req_dur_s`) UP to `frames = 5 + ceil((req_dur_s * 24 - 5) / 17) * 17`. If your `<Audio 1>` WAV is shorter than `frames / 24.0` (e.g., slicing `12.33s` for a `13s` request that generates `328f = 13.667s`), H3 stretches internal vocal pauses and `H2` lip-sync drifts by `0.4–0.9s` (`r_h2 ~ 0.42`). **Always slice `<Audio 1>` from the master track at `[slot_start_s, slot_start_s + exact_window_s]`** (`<= 14.95s`), then trim `in_s: 0.0, out_s: slot_dur_s` in `craft_video`:

| Requested `--duration` | Snapped `5 + 17k` Frames | Exact `<Audio 1>` Slice Duration (`frames / 24.0`) |
|---|---|---|
| `4s` | `107f` (`k=6`) | **`4.4583s`** |
| `5s` | `124f` (`k=7`) | **`5.1667s`** |
| `6s` | `141f` (`k=8`) | **`5.8750s`** |
| `7s` | `175f` (`k=10`) | **`7.2917s`** |
| `8s` | `192f` (`k=11`) | **`8.0000s`** |
| `9s` | `226f` (`k=13`) | **`9.4167s`** |
| `10s` | `243f` (`k=14`) | **`10.1250s`** |
| `11s` | `277f` (`k=16`) | **`11.5417s`** |
| `12s` | `294f` (`k=17`) | **`12.2500s`** |
| `13s` | `328f` (`k=19`) | **`13.6667s`** |
| `14s` | `345f` (`k=20`) | **`14.3750s`** |

### 2. Dual-Blackwell Split-Lane Topology & Hot-Swap Work-Stealing
- **`FastH3-Omni-NVFP4-QAD` is `--task-type ref2va` ONLY:** Even though the HF repo contains a `transformer/` folder alongside `transformer_ref/`, `vLLM-Omni 0.34.0` aborts startup on `--task-type fl2va` with `RuntimeError: FastH3 Omni requires --task-type ref2va`.
- **Base `MiniMaxAI/MiniMax-H3 --task-type fl2va` needs `--enable-cpu-offload` on `96 GB` Blackwell:** Unquantized BF16 `MiniMax-H3` (`FL2VA` DiT + 50-layer Qwen3-VL + VAEs) allocates `95.08 GiB` at startup — missing a `95.06 GiB` RTX PRO 6000 WS by `48 MiB` without `--enable-cpu-offload`! Use `default_steps = 12` (`--vae-parallel-mode tile --vae-use-tiling`) for ~5–8 min/clip `FL2VA` and `Video-Forge` chains.
- **Optimal Dual-GPU Orchestration (`:8813` + `:8823`):**
  1. Boot **GPU 0 (`:8000 → :8813`)** on 8-step `FastH3-Omni-NVFP4-QAD --task-type ref2va` (processes `Ref2VA` forward `Ep 1 → Ep 3`) and **GPU 1 (`:8001 → :8823`)** on 12-step Base `MiniMax-H3 --task-type fl2va --enable-cpu-offload` (processes `Video-Forge` chains + `FL2VA` morphs).
  2. As soon as either lane finishes early, hot-swap **only** that GPU's PID (`/run/studio/h3_gpu1.pid`) to double-team the remaining queue **backwards (`Ep 3 → Ep 1`)** using atomic `"IN_FLIGHT"` slot markers in `render_progress.json` so both workers meet cleanly in the middle with zero duplicate renders!
  3. During Screening Room review, park GPU 0 on warm `FL2VA` and GPU 1 on warm `FastH3 Ref2VA` so any timestamped vocal or morph reroll lands in 3–6 minutes; verify **both `instance_id` AND `label`** before calling `DELETE /api/v0/instances/<id>/` so sibling Vast instances on the same account are never touched.
- **Open-Mouth Anchor & `<Video 1>` Close-Up Discipline:** Always attach an **open-mouth / open-beak vocal expression plate** + direct lens eye contact on short high-energy vocal shots (closed-mouth plates + downward-gaze cues next to loud FX plates can cause H3 to synthesize environment foley instead of copying `<Audio 1>`, dropping `r` to `0.10–0.39`). Reserve `<Video 1>` Blender `motion_guide` (`~2×` slower, can soften `H2` sync on subtle vocals) for wide/full-body choreography shots; keep medium-close singing shots pure image+audio `Ref2VA`.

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

## 3. `minimax-h3-max` / `minimax-h3-omni` `Ref2VA` Rules (Decoupled Multi-Plate + Blender Motion Transfer)

Combine up to **9 images + 3 videos + 3 audio clips** — subject to **`vLLM-Omni`'s hard 12-file combined ceiling** (`images + videos + audios <= 12`, enforced preflight by `Imaginarium-RS`)!
- **Prompt Tags (1-based):** `<Picture 1>`, `<Picture 2>`, `<Video 1>`, `<Audio 1>`, `<Subject 1>`, speaker IDs `(S1)`/`(S2)`, and `<d>[English] spoken line.</d>` (shorthand `<IMAGE_1>` / `@Image1` is auto-normalized).
- **Decoupled Multi-Plate Showpiece Pattern (Blender Orbit / Choreography + Locked Multi-Angle Identity + Verbatim Vocal):**
  - `--ref library:<hero_face_gray>` (`<Picture 1>` — neutral `#808080` face plate)
  - `--ref library:<hero_fullbody_gray>` (`<Picture 2>` — relaxed A-pose full-body plate)
  - `--ref library:<hero_rear34_gray>` (`<Picture 3>` — **only** when camera orbits >90° or character spins/walks away!)
  - `--ref library:<env_plate>` (`<Picture 4>` — scene-lit environment at target AR)
  - `--ref-video library:<blender_motion_guide>` (`<Video 1>`, rendered `shaded`/`clay` via `workbench`)
  - `--ref-audio library:<audio_slice>` (`<Audio 1>`, `[2.0, 15.0]s`)
  - Write full 6-section **`H3-Context-IR` Template D** ([`minimax-h3-prompt-mastery.md`](./minimax-h3-prompt-mastery.md)): `[reference generation + audio reuse]` (NOT `keyframe completion` when identity plates are on studio gray!), `<Video 1>: attribute_transfer` (transfers camera trajectory + mannequin choreography while discarding Blender clay shading), `<Audio 1>: fully_copy` + verbatim `<d>[English] lyrics</d>`, and **omit written Section 6 camera moves** so text does not fight `<Video 1>`!
- **Blackwell `96 GB` VRAM Discipline (Zero OOMs on `12–14.4s` Clips):**
  - Solo `96 GB` Blackwell peaks at **`93.5 GB / 98 GB`** on `14.4s` clips. Keep long shots (`>= 12s`) to the **minimal effective kit (`2–4` image refs)** (see [`character-lock-and-refs.md`](./character-lock-and-refs.md)).
  - **Downscale Blender `ref_video` to half-resolution (`768×336` for `21:9` or `672×384` for `16:9`)** before passing into `13–14s` `1536×672` `FastH3` jobs — cuts VisualVAE conditioning tokens by `4×` and saves `~3–5 GiB` VRAM with identical camera/motion transfer!
  - **Scale-match & light-match `<Video 1>`:** Match Blender `workbench` key-light azimuth and focal length (`35mm`/`50mm`) to `env_plate`, and use `subject_proxy` framed inside the `21:9` safe zone (~middle 78% vertical band of `16:9`) so heads and feet survive `1344×768 → 1456×624` center-cropping!
- **`fal.ai` Aspect Ratio & Safety Guards:**
  - `fal.ai` `reference-to-video` outputs `16:9` (`1344×768` at `768P`). Always instruct *"keep her centered vertically in frame"* so center-cropping to `1456×624` (`21:9`) keeps eyes and mouth dead-center.
  - Warm pink/flesh-toned abstract Blender `falling_shards` geometry can occasionally trigger a false-positive `fal.ai` safety flag. Prefer neutral obsidian/slate-copper `shaded`/`clay` guides (`cathedral_orbit`, `vortex_corridor`, `monolith_rise`) and clean cinema phrasing.

---

## 4. Zero-Drift Lip-Sync Timeline Math (Guaranteed ≤ 1 Frame Error)

When assembling lip-sync clips on a master song timeline in `craft_video`:
1. **ALWAYS set `in_s: 0.0`** on every lip-sync & `Ref2VA` clip (NEVER trim `0.083s` off the head of a sync clip!).
2. **Use ZERO-OVERLAP transitions into sync clips:** `"cut"`, `"dip_black"` (`0.20–0.30s`), or `"flash_white"` (`0.22–0.30s`) — or set `style.default_transition: { kind: "dip_black", dur_s: 0.22 }`. Never put an overlapping `xfade` (`dissolve`/`fade`) directly into a lip-sync clip unless you explicitly add `+dur_s` to the preceding B-roll clip.
3. **Snap every slot duration to exact `24 fps` frame multiples** (`round(target_end * 24) - cum_frames`) and assert `abs(act_start - slice_start_s) < 0.040s` in a small Python timeline verifier before calling `imaginarium_craft_video`!
4. **Mute every video clip (`gain_db: -96.0`)** and attach the master audio track in `timeline.music` with `style.loudnorm: true`.

---

## 5. Pure-Rust `Video-Forge` & `vLLM-Omni 0.34+` Superpowers (`imaginarium_video_forge`)

- **H3 `.safetensors` LoRA Surgeon & Composer (`{IMAGINARIUM_HOME}/loras/`):** Inspect all `208` canonical MiniMax H3 targets (`blocks.0..=49` + `token_refiner.blocks.0..=1` × `{attn.qkv_proj, attn.out_proj, mlp.fc1, mlp.fc2}`), export block-pruned LoRAs (`late_mlp_refiner`, `motion_peak_34_37`, `mid_style_12_32`, `attn_only`, `mlp_only`) in pure Rust (`BF16`/`F16`/`F32` RTNE), and compose multiple LoRAs via alpha-normalized rank concatenation (`lora_compose`). **Field truths:** (1) Community 768p H3 LoRAs (`Anim2D`, `Bismuth`, `Claymation`) are `attn`-only (`blocks.0..=49` `attn.{qkv_proj,out_proj}`, rank 12, zero `mlp`/refiner tensors — always run `lora_inspect` first and use `motion_peak_34_37`, `mid_style_12_32`, `attn_only`, or explicit `selection` ranges rather than `late_mlp_refiner`); (2) `vLLM-Omni 0.34.0` (`minimax_h3/npu/lora.py:52`) currently whitelists only `_NATIVE_FILENAME = "minimax_h3_t2va_flashgen_4step_v1.0_768p_bf16.safetensors"` on HTTP `-F lora=...` (rejecting arbitrary filenames with HTTP 500 unless offline-merged or adapted).
- **`vLLM-Omni 0.34+` Continuation, Guides, `task="t2va"` Seam Routing & Audio Lock:** Pass `guide_files` + signed `timeline_guides` (`frame_index: -22` pins 22 frames before clip end with nested `{image|video|audio: {upload_index}}`), `continue_from: "library:<prior_job_id>"` (`22f` VRAM latent tail carry), `audio_mode: "lock_source"` (locks uploaded soundtrack at clean timestep `1.0`), and `sigma_preset` (`t2v_max_surreal_6`, `t2v_balanced_7`, `t2v_safest_8`, `i2v_surreal_7`, `i2v_safe_surreal_8`). Note that `vLLM-Omni 0.34.0` requires `extra_params.task = "t2va"` (auto-selected by `MinimaxOmniClient::select_task`) whenever `seam_edit` or video-only `timeline_guides` runs on the `--task-type fl2va` partition with zero image conditions.
- **Multi-Clip `[S_i] ⇄ [B_k]` Chain & Non-Cascading Selective Rerolls:** Create persistent projects (`action: "project_create"`) with 4 seam-bridging strategies (`endpoint_fl2va`, `continue_from_chain`, `timeline_guide_clips`, `latent_mask_seam`), run SQLite-cached Gemini `FFLF` auto-prompting (`project_autoprompt`), publish to LAN Screening Room (`project_publish_review`), and ingest `TimelineNote` timestamps (`project_reroll`) — rerolling `source:i` marks adjacent bridges `DirtyRepair` (`editable_tail=0, editable_head=0`) so repairs **never cascade** into clean neighbor clips!
