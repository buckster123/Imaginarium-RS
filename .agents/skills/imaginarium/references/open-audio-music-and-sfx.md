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

## 2. MiniMax-Music3 Prompting Rules (Native 13-Subkey Training Schema + `prompt.py` Contract)

MiniMax-Music3 takes two complementary inputs (`style` → `instructions`, `lyrics` → `input`) over `SGLang-Omni`. Primary-source inspection of `MiniMax-AI/MiniMax-Music3`'s 1,000 official `music-caption-rewriter` templates + live big-speaker A/B testing proved that matching the **exact native 13-subkey training schema** + **`--dit_dav.factory.dit_steps 45`** jumps output from rough draft straight to **finished mastering-grade ("Suno 4.5+ at home") vocal singles**!

1. **Always use the Exact Native 13-Subkey Structured Caption in `style` (~300–450 words):**
   ```text
   Global Metadata
   Basic Attributes: bpm is 86. key is D, and scale is minor. Orchestral Pop / Cinematic Electronic Ballad.
   Global Emotional Progression: The song opens in hushed stillness, gathers gravity through the build up, erupts into a towering cathartic chorus, suspends in a vulnerable bridge, and fades into solemn peace.
   Application Scenarios & Imagery: Ideal for a solitary figure on a dark Nordic cliff watching aurora light break over the sea, or a flagship artist single built for chills.
   Sonics & Production Profile: Wide cathedral-scale soundstage with mastering-grade clarity, warm analog low-end, pronounced mid-high vocal presence, and dramatic dynamic contrast between dry intimate verses and huge chorus peaks.
   Vocal Details
   Vocal Gender & Timbre: Singer A (Female). Commanding yet vulnerable solo mezzo-soprano with haunting Nordic clarity in quiet passages and raw, resonant fire at full voice.
   Vocal Style: Delicate close-mic storytelling with crisp English diction in verses, transforming into sustained soaring emotional belting with organic vibrato in choruses.
   Harmony/Backing Vocals: Self-layered vocal harmonies and octave doubles bloom behind the lead in choruses, creating a choral halo without obscuring the words.
   Vocal FX: Intimate dry close-mic presence in verses transitioning into silky long-tail hall reverb and subtle stereo delay tails on chorus phrase endings.
   Arrangement
   Instrument Lifecycle Description (Primary/Secondary Layering):
   Primary: Resonant felt grand piano anchors the harmony from intro to outro, playing sparse arpeggios in verses and bold block chords in choruses, underpinned by warm sustained analog sub-bass.
   Secondary: Solo cello enters in Verse 1 and expands into a full orchestral string section in choruses; shimmering ambient synth pads widen the stereo field during peaks.
   Groove & Foundation Progression: Percussively silent intro; deep floor toms build through the pre-chorus; spacious cavernous cinematic drums explode in choruses before dropping to a heartbeat pulse in the bridge.
   Embellishments, Textures & Spatial FX: Reverse string swells and analog filter sweeps bridge section transitions; the outro strips back to solitary piano and whispered vocal echo decaying into silence.
   ```
   - **Exact native phrasing matters:** Use `Basic Attributes: bpm is <BPM>. key is <KEY>, and scale is <major|minor>. <Genre> / <Subgenre>.` and `Singer A (Female).` / `Singer A (Male).`! (`sglang-omni`'s `clean_caption` strips markdown `#`/`**`/`*` and collapses blank lines.)
   - **NEVER quote, paraphrase, or copy lyric lines into `style` (`instructions`)!**
   - Keep caption byte-identical when sweeping `seed` (whitespace shifts the KV seed).
2. **Exact Lyric Normalizer Rules (`sglang_omni/.../prompt.py`):**
   - **Put EVERY `[Section]` tag on its own line!**
     - **RIGHT:** `[Verse]\nCold silver morning on the glass`
     - **RIGHT (stacked control tags):** `[Chorus] [Emotional]\nMeet me on the glass meridian` (`normalize_lyrics` splits consecutive leading tags into `[chorus]\n[emotional]`).
     - **WRONG:** `[Verse] Cold silver morning...` (`strip_text_after_leading_tags` silently drops lyric text after a tag on the same line!).
   - **Use structural breathing room:** `[Intro]`, `[Verse]`, `[Build Up]`, `[Pre-Chorus]`, `[Chorus]`, `[Interlude]`, `[Bridge]`, `[Solo]`, `[Outro]` (all auto-lowercased; `[start]` is prepended automatically). No Suno-style emoji/kaomoji hacks — clean 6–10 syllable English lines yield the crispiest vocal realism!
3. **Duration, Multi-Take Sweeps & Acoustic Solver (`dit_steps=45`):**
   - `duration_s` maps to `max_new_tokens` at **25 frames/sec** (`250 = 10s` fast probe, `4500 = 3m00s`, `5000 = 3m20s`, `9000 = 6m00s` max).
   - **Big-Speaker Production Role (Verified):** Flagship vocal singles (`MiniMax-Music3`), electronic/trance/x-step/instrumentals (`ACE-Step 1.5 XL`), film scores & SFX (`Stable Audio 3.0 Medium` w/ Flash Attention 2).
4. **SGLang-Omni Install & Dual-GPU vs Single-GPU Launch (Live Verified on A100):**
   - Must install `python3.12-dev` (for `cdifflib` / `nemo-text-processing`), `uv pip install --prerelease=allow -e .`, and `uv pip uninstall -y flashinfer-cubin` (leftover `flashinfer-cubin` crashes `flashinfer-python==0.6.17`).
   - **Recommended Dual-GPU Split (`2× A100 40GB`, `$1.33/hr`, `CUDA_VISIBLE_DEVICES=0,1`):**
     ```bash
     CUDA_VISIBLE_DEVICES=0,1 sgl-omni serve \
       --model-path /data/models/MiniMax-Music3 \
       --model-name MiniMaxAI/MiniMax-Music3 \
       --host 127.0.0.1 --port 8814 \
       --dit_dav.factory.dit_steps 45
     ```
     Places AR on GPU 0 (`~22.7 GB`, `65–71 tok/s`) and FP32 DiT+DAV on GPU 1 (`~13.9 GB`) with **50% higher DiT acoustic refinement (`dit_steps=45`) at zero latency penalty**: **2 × 200s tracks in `7m03s–7m11s` (`3m32s/song ≈ $0.078/song`)**!
   - **Single-GPU Colocated (`1× A100 80GB` / `RTX PRO 6000 96GB`):** Pass `--minimax_music3_ar.engine.mem_fraction_static 0.35` (`~41.7 GB` total), run `n=2` for 1:1 AR↔DiT lockstep (`~4m26s/song ≈ $0.09/song`).
   - Use `scripts/vast_audio_studio.sh {install|start|status|stop}` to bootstrap all three isolated `uv` virtualenvs (`:8814`–`:8816`) automatically.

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
