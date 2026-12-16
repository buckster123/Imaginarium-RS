# Open-Weight Commercial Audio Stack: MiniMax-Music3, ACE Music v1 Flash, ACE-Step 1.5/XL & Stable Audio 3.0

> **Zero ComfyUI, $0 marginal API spend:** All four backends expose headless HTTP endpoints behind loopback ports (`:8814`–`:8816` & `:23765`, local CPU/GPU or `ApexRouter-RS` Vast.ai SSH tunnel) and save multi-take WAVs straight into `library:{job_id}#0..#N` ready for `imaginarium_analyze_audio` → `minimax-h3-omni` (`<Audio 1>: fully_copy`) → `craft_video`.

---

## 1. Quick Model Picker & Licensing

| Tool & Model (aliases) | Default Port & Env | Commercial License | Best Fit | Footprint |
|---|---|---|---|---|
| `imaginarium_music_generate`<br>**`minimax-music-3`** (`music3`) | `:8814`<br>`IMAGINARIUM_MINIMAX_MUSIC_URL` | MiniMax Community License (**free < $20M/yr**, attribution) | Flagship raw/haunting vocal singles up to 5–6 min (`32 kHz` stereo WAV) | ~23–29 GB VRAM (BF16 8B LM + FP32 DiT/Flow-VAE via `SGLang-Omni`) |
| `imaginarium_music_generate`<br>**`ace-music-v1-flash`** (`ace-flash`, `acemusic`) | `:23765`<br>`IMAGINARIUM_ACE_MUSIC_FLASH_URL` | [ACE Music](https://acemusic.ai) v1 Flash Community License (**free < $500k/yr**, UI/docs link; outputs 100% yours) | **48 kHz lossless WAV/FLAC up to 10 min**, electronic/DJ sets, fast `$0.006/song` ideation, ABC score planning, 30 languages | **~16–22 GB BF16 on 24 GB RTX 4090 (`~48s/song`)**; scales down to 8 GB VRAM / Apple Silicon MLX / Vulkan / CPU |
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

## 2b. ACE Music v1 Flash Prompting & Instrumental Arc Rules (`https://acemusic.ai`, `:23765`)

Built on a **looped `Qwen3.5-2B` transformer + DiT + `εar-VAE2` 48 kHz stereo decoder** (loudness-matched to `-16 LUFS`). Live-verified on a single Swedish Vast.ai **RTX 4090 (`$0.427/hr`, BF16)**: `45–49s` for 150s instrumentals (`~$0.0055/song`) and `54.7s` for 185s vocal songs (`~$0.0065/song` — **~4× faster and ~12× cheaper than MiniMax-Music3**)!

1. **CRITICAL — Dynamic Instrumental Structure via `[Section - Arrangement Note]` Tags:**
   - **NEVER pass empty `lyrics: ""`** when you want an evolving electronic / DJ / cinematic instrumental (empty lyrics loop one monotonic groove!).
   - Instead, pass `instrumental: true` **AND** structured empty-line section tags in `lyrics` (`Imaginarium-RS` preserves all `[...]` bracket lines while stripping any accidental sung words!):
     ```text
     [Intro - Rain Vinyl Static, Distant Sub-Bass Swell]

     [Groove A - Swung 2-Step Rimshots, Warm Sub-Bass]

     [Breakdown - Detuned Rhodes, Spectral Chopped Voices Only]

     [Drop 2 - Polyrhythmic Glitch Snares, Distorted Acid 303]

     [Outro - Beat Drops Out, Cavern Reverb Tail]
     ```
2. **Concrete Listener-First `style` Descriptions (~300–450 chars):**
   - Describe what a listener hears (genre blend, instruments, vocal timbre, energy progression, mix texture). **Do NOT use artist names, Suno emoji/kaomoji hacks, or stage directions outside `[...]` brackets.**
3. **Explicit Overrides & Experimental Knobs:**
   - Set `bpm`, `key_scale` (`"F minor"`, `"B♭ major"`), `time_signature` (`"4/4"` → numerator `4`), `duration_s` (up to `600s` = 10 min!), and `thinking: true` (`abc: true`, writes editable ABC notation score before audio).
   - For weirder, genre-bending experimental electronic novelty, set `ace_music_flash.default_music_temperature = 1.12` (range `1.05–1.22`; default `1.0`).
   - For covers/remixes or mid-song fixes on the remote host: `acemusic retake <id> --at 45` keeps the first 45s and re-rolls the drop; `SheetSage2` transcribes reference audio to `score.abc` for style-transfer covers (`--score`).
4. **Vast.ai Bootstrap Gotcha (`scripts/vast_ace_music_flash.sh`):**
   - Bare `nvidia/cuda:12.8.1-runtime-ubuntu24.04` images lack `gcc`/`g++`, which breaks Triton kernel compilation inside vLLM! Always install `gcc g++` before `acemusic service start` (already baked into `scripts/vast_ace_music_flash.sh`).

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

---

## 5. Google Lyria 4 (`lyria-4`) Field-Tested Playbook & Audio Forge Upscaler

Flat **`$0.10`/request** (paid Gemini API `/v1beta/interactions`, `24–32s` wall time, `48 kHz` stereo MP3 mastered right to **`-14.25 LUFS`**, up to `5 min`, emits audio + structured Markdown `song_plan.txt` alongside `00.mp3`). Google claims no ownership and allows commercial/SaaS use on paid tiers (non-exclusive; carries imperceptible SynthID + C2PA — never strip, and never submit raw AI audio to YouTube Content ID).

1. **Killer Superpower — Pure-Rust Audio Forge → Lyria 4 Instrumental Upscaler (`--ref` + `--instrumental`):**
   - Feeding a pure-Rust Audio Forge Mk1.2 track into Lyria 4 transforms it into an ultra-clean, club-ready analog studio master while preserving exact groove and tempo (live-verified: *Berlin Bunker 303* → *Acid Cavern* `135.1s` `138 BPM`, and *Meridian Drift v3.2* → *Glass Meridian* locked **exact `107.8 BPM`** automatically with zero `--bpm` hint!).
   - **CRITICAL `--ref` Slice Rule (Anti-`recitation` & Payload Safety):** Always transcode and slice Audio Forge WAVs to a **15–25s 192 kbps MP3** (`~500 KB`) of the peak groove window! Feeding a 45s repetitive club loop tripped Google `HTTP 400 ("code": "recitation")` false positives, whereas a 22s peak slice inside Google's ~30s style window sailed straight through and appeared cleanly as `Ref1:` in `song_plan.txt`.
2. **Pinpoint Timestamp Steering (`[0:00 - 0:25] ... Intensity: X/10`):**
   - Lyria 4 maps explicit timestamp blocks in `style` 1:1 into its internal bar-locked planner (`## A [0:00]`, `## B [0:25]`, `## C [1:05]`, `## D [1:30]`, `## E [2:00]`) and hits `duration_s` within ~0.2s (`135.144s` on a `135s` target).
   - For pure instrumentals, combine **`--instrumental`** with the word **`"Instrumental"`** early in `style` so Lyria sets `is_instrumental: true` with zero vocal bleed.
3. **Custom Lyrics & Vocal Placement:**
   - **NEVER omit lyrics** on a vocal request unless you want improvised/random auto-lyrics!
   - Put all vocal delivery/style directions (*breathy soprano, close-mic'd, harmonies*) in `style` **above** `Lyrics:`, never inside the lyrics block. Use clean `[Verse]`, `[Pre-Chorus]`, `[Chorus]`, `[Bridge]`, `[Outro]` tags.
   - **Multi-Model Routing Honesty:** Lyria 4's instrumental mastering, groove transfer, and timestamp discipline are S-tier, while its default female pop vocal tone tends to feel safer/more mainstream than **`minimax-music-3`** (characterful flagship vocals) or **Suno** (wild OOD sound design). Pair **Audio Forge → Lyria 4 (`--instrumental`) → Visual Forge Mk2** for `$0.10` club/DJ tracks + 60 fps GPU videos, and reach for `minimax-music-3` / Suno when distinctive lead vocals are the centerpiece.
4. **Stateful Co-Producer Edits (`--continue-job` / `previous_interaction_id`):**
   - Pass `--continue-job library:{prior_job_id}` and keep `style` focused **strictly on the delta** (swap lyrics, strip vocals, widen a synth break, replace a stem, extend an outro, or translate lyrics while preserving voice & melody).
   - Live-verified on *Crystalline Shadows* (`120.408s` parent → **`120.408s`** child to the millisecond!): Lyria 4 performs timestamp-locked surgical inpainting (`[0:14-0:28]`, `[0:28-0:43]`, etc.) instead of regenerating from scratch.
5. **Guardrails & Mastering Note:**
   - Never name real commercial artists in prompts (triggers safety blocks; describe physical instruments/production instead).
   - Lyria 4 MP3s occasionally have `+0.15..+0.35 dBTP` inter-sample peak lift at `-14.25 LUFS` — apply a gentle `-1 dBTP` limiter (`alimiter=limit=-1dB`) when muxing into video masters.
