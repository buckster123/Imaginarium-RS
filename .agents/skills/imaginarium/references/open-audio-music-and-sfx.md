# Open-Weight Commercial Audio Stack: MiniMax-Music3, ACE-Step 1.5/XL & Stable Audio 3.0

> **Zero ComfyUI, $0 marginal API spend:** All three backends expose headless HTTP endpoints behind loopback ports (`:8814`–`:8816`, local CPU/GPU or `ApexRouter-RS` Vast.ai SSH tunnel) and save multi-take WAVs straight into `library:{job_id}#0..#N` ready for `imaginarium_analyze_audio` → `minimax-h3-omni` (`<Audio 1>: fully_copy`) → `craft_video`.

---

## 1. Quick Model Picker & Licensing

| Tool & Model (aliases) | Default Port & Env | Commercial License | Best Fit | Footprint |
|---|---|---|---|---|
| `imaginarium_music_generate`<br>**`minimax-music-3`** (`music3`) | `:8814`<br>`IMAGINARIUM_MINIMAX_MUSIC_URL` | MiniMax Community License (**free < $20M/yr**, attribution) | Full vocal & instrumental songs up to 5–6 min (`32 kHz` stereo WAV) | ~23–29 GB VRAM (BF16 8B LM + FP32 DiT/Flow-VAE via `SGLang-Omni`) |
| `imaginarium_music_generate`<br>**`acestep-1.5-xl`** / **`acestep-1.5`** (`acestep-xl`, `acestep`) | `:8815`<br>`IMAGINARIUM_ACESTEP_URL` | **MIT License** (100% permissive) | Up to 10 min songs (50+ languages), covers, repainting, continuation, LoRAs | ~7.7 GB GGUF Q8 (`acestep.cpp` 48 kHz CPU/CUDA/Vulkan) or ~12–20 GB XL BF16 |
| `imaginarium_music_generate` / `imaginarium_sfx_generate`<br>**`stable-audio-3-medium`** (`sa3-medium`) | `:8816`<br>`IMAGINARIUM_STABLE_AUDIO_URL` | Stability Community License (**free < $1M/yr**, licensed Freesound/AudioSparx data) | Film scores, isolated stems/duets & rich SFX up to 380s (`44.1 kHz` stereo) | ~5.1–6.5 GB VRAM (`0.6s` for 5s / `1.3s` for 380s; **requires `flash-attn`!**) |
| `imaginarium_sfx_generate`<br>**`stable-audio-3-small-sfx`** (`sa3-sfx`, `sfx`) | `:8816`<br>`IMAGINARIUM_STABLE_AUDIO_URL` | Stability Community License (**free < $1M/yr**) | Instant local CPU SFX, risers, impacts, foley & ambient beds (up to 120s) | **~1.7–2.4 GB RAM on CPU** (`~0.7s` for 5s SFX, zero GPU needed!) |

---

## 2. MiniMax-Music3 Prompting Rules (`music-caption-rewriter` Official Contract)

MiniMax-Music3 takes two complementary inputs (`style` → `instructions`, `lyrics` → `input`) over `SGLang-Omni`:

1. **Always use the 3-Tier Structured Caption in `style` (~250–450 words):**
   ```markdown
   ### Global Metadata
   Dark Nordic indie synth-pop ballad at a slow, deliberate tempo (around 88 BPM), moving from hushed melancholic restraint to an expansive, cathartic climax. Intimate late-night studio mix with wide reverb tails and warm analog saturation.

   ### Vocal Details
   Solo female lead vocalist with a haunting, breathy contralto timbre. Verses are delivered close-mic and whispered; choruses open into sustained, emotive vibrato with subtle double-tracked harmonies and restrained plate reverb.

   ### Arrangement
   Intro: Sparse felt piano chords over faint tape hiss and distant sub-bass swell.
   Verse 1: Piano carries a minimal ostinato while soft analog pads breathe underneath.
   Pre-Chorus: Muted tom pulse and muted bass enter, lifting tension into the hook.
   Chorus: Wide stereo synth strings, crisp snare with cavernous tail, and resonant bassline bloom under the vocal.
   Bridge: Drums drop to heartbeat sub-bass and shimmering arpeggios before swelling into the final chorus.
   Outro: Strips back to solitary felt piano decaying into silence.
   ```
   - **NEVER quote, paraphrase, or copy lyric lines into `style` (`instructions`)!**
   - **Never fabricate hyper-specific BPM/key unless intentional**; keep exact caption byte-identical when sweeping `seed` (whitespace changes the KV seed).
2. **Put EVERY `[Section]` Tag on Its Own Line in `lyrics`!**
   - **RIGHT:** `[Verse]\nMorning light filtering through the pine`
   - **WRONG:** `[Verse] Morning light...` (`sglang-omni` normalization silently drops text after a tag on the same line!)
3. **Duration & Multi-Take Sweeps (`n: 4..=8`):**
   - `duration_s` maps to `max_new_tokens` at **25 frames/sec** (`250 = 10s` fast style probe, `4500 = 3m00s`, `6000 = 4m00s`, `9000 = 6m00s` max).
   - Always test style with `duration_s: 15` first, then run **`n: 4..=6`** parallel takes (`seed + i` fan-out into SGLang-Omni's continuous batcher — CFG uses 2 KV rows per concurrent request!).
4. **SGLang-Omni Install & Single-GPU Launch Note (Live Verified on A100 80GB):**
   - Must install `python3.12-dev` (for `cdifflib` / `nemo-text-processing`), `uv pip install --prerelease=allow -e .`, and `uv pip uninstall -y flashinfer-cubin` (leftover `flashinfer-cubin` crashes `flashinfer-python==0.6.17`).
   - `CUDA_VISIBLE_DEVICES=0 sgl-omni serve --model-path MiniMaxAI/MiniMax-Music3 --port 8814 --minimax_music3_ar.engine.mem_fraction_static 0.35` colocates both stages on 1 GPU (**~27.8 GB AR + ~13.9 GB FP32 DiT/DAV = ~41.7 GB**) leaving room for co-resident `ACE-Step 1.5 XL` (~28.8 GB) and `SA3 Medium` (~10 GB). On a single GPU, **`n=2`** hits an exact 1:1 AR↔DiT lockstep (**~4m26s per 3-min song = ~$0.09/song** on `$1.27/hr` A100); for **`n=4..8`** parallel sweeps, split across 2 GPUs (`CUDA_VISIBLE_DEVICES=0,1`) so acoustic DiT never queues behind AR.
   - Use `scripts/vast_audio_studio.sh {install|start|status|stop}` to bootstrap all three isolated `uv` virtualenvs (`:8814`–`:8816`) on any 80–96 GB CUDA host.

---

## 3. ACE-Step 1.5 / 1.5 XL Songwriting & Dual-Backend Rules

`Imaginarium-RS` auto-detects **`acestep.cpp` (`./ace-server`)** via `GET /props` vs. Python **`acestep/api_server.py`** (`/release_task` + `/query_result`):

- **Caption vs. Metadata:** Put genre, emotion, instruments, timbre, era, production style, and vocal character in `style` — **do NOT put BPM/key inside `style`** when setting explicit `bpm` / `key_scale` / `time_signature` parameters!
- **Lyrics & Instrumental:** Pass **complete** lyrics (6–10 syllables/line; `UPPERCASE` = belted intensity; `(parentheses)` = backing vocals; concise tags like `[Chorus - anthemic]`). For pure instrumentals, set `instrumental: true` (sends `[Instrumental]` on `acestep.cpp` and `[inst]` on Python API).
- **Duration Rule of Thumb:** 2 verses + 2 choruses + bridge → `180–240s` (when in doubt, pad longer so vocals never rush).
- **Local `acestep.cpp` Advantage:** Runs in **~5.3 GB GGUF Q8** (`1.7B LM + turbo DiT + BF16 VAE`, verified at **22s per 30s 48 kHz vocal song = 1.36× faster than real time** on AMD Radeon 840M Vulkan) or **~7.7 GB** (`4B LM`) on CPU/CUDA/Vulkan/Metal with zero Python and native PEFT/safetensors LoRAs! (`ace-server` uses async `GET /job?id=...&result=1` polling and `output_format: "wav16"`.)
- **Cloud GPU `ACE-Step 1.5 XL` (`acestep-api`, Live Verified on A100 80GB):** `acestep-v15-xl-turbo` (4B DiT) + `acestep-5Hz-lm-4B` (`ACESTEP_LM_BACKEND=pt`, `ACESTEP_NO_INIT=false`) takes **~27.5–28.8 GB VRAM** and generates **2 × 165s 48 kHz stereo vocal songs in `1m42s` (`51s/song` ≈ `$0.018/song` on `$1.27/hr` A100)**!
- **Cloud GPU `Stable Audio 3.0 Medium` (Live Verified on A100 80GB w/ `flash-attn==2.8.3`):** `~10 GB VRAM` (`medium` + `small-sfx` preloaded), generates **2 × 60s 44.1 kHz stereo film scores in `3.29s` (`36×` faster than real time!)** and **2 × 10s SFX in `0.70s` GPU / `1.25s` wall time**!

---

## 4. Stable Audio 3.0 Score, Stem & SFX Rules

Trained on **licensed Freesound + AudioSparx** data (strong copyright safety for YouTube/monetization):

- **Magic AudioSparx Metadata Prefixes:**
  - **SFX / Foley / Risers:** `TrackType: SFX, <core source> + <action & decay> + <mic/room character>` (e.g. `TrackType: SFX, heavy steel vault door slamming shut with low sub boom, close ribbon mic in dead concrete chamber, fast tail decay`).
  - **Film Scores / Beds:** `TrackType: Music, VocalType: Instrumental, Genre: ..., Instruments: ..., 90 BPM, ...`
  - **Solo Stems / Duets:** `TrackType: Instrument, Format: Duo, ...`
- **Sampling Gotchas:**
  - Post-trained checkpoints (`small-sfx`, `small-music`, `medium`) default to **`steps: 8`**, **`cfg_scale: 1.0`** (`cfg_scale` and `negative_prompt` only apply to `-base` checkpoints).
  - **`medium` REQUIRES `flash-attn` (Flash Attention 2):** Without `flash-attn`, `medium` outputs static glitch noise! Always verify `from flash_attn import flash_attn_func` on CUDA hosts.
- **Audio-to-Audio & Inpainting:** Pass `init_audio: "library:{job_id}"` + `init_noise_level` (`0.4` timbre transfer, `0.6` style transfer) OR `inpaint_start_s` / `inpaint_end_s` to regenerate a section or extend past the original end!
