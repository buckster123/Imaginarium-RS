# MiniMax H3 & FastH3 Deep Prompting & Architecture Manual (`H3-Context-IR`)

> **Primary Sources:** Distilled directly from `MiniMax-AI/MiniMax-H3`'s official `h3-prompt-writing` specification (`base-en.txt`, `ref-en.txt`, `README.md`), `vllm-project/vllm-omni`'s `minimax_h3` encoder/pipeline implementation, community discoveries, and live self-hosted RTX PRO 6000 Blackwell production telemetry.

---

## 1. How MiniMax H3 Actually Ticks (The Architecture Secret)

MiniMax H3 is **NOT** a casual single-sentence video prompt model. In MiniMax's hosted stack, every casual user prompt first passes through **`H3-Context-IR`** — a structured multimodal compiler that rewrites inputs into an Intermediate Representation before feeding **`H3-Base`**.

When running open-weight **`H3-Base` (`MiniMax-H3` / `FastH3-Omni-NVFP4-QAD`)** on `vLLM-Omni`, **YOU (the agent or caller) ARE `H3-Context-IR`**!

```text
Text + Image/Video refs ──► Qwen3-VL-32B (layer 50 hidden states) ──┐
Visual refs (Img/Vid)   ──► H3-VisualVAE (16× spatial × 2×2 patch) ─┼─► 33B H3-Omni-Transformer (MM-RoPE, CFG=1.0) ──► 24 fps Video + 32 kHz Stereo Audio
Audio refs (<Audio N>)  ──► H3-AudioVAE (40 Hz stereo latents) ─────┘
                            ⚠️ NEVER enters Qwen3-VL-32B!
```

### The #1 Architectural Insight (`vllm-omni/preprocessing.py`)
**`<Audio N>` waveforms NEVER enter `Qwen3-VL-32B`!**
Qwen only sees the literal string `<Audio 1>: ` followed by your prompt text — while the audio waveform goes straight into `H3-AudioVAE`!
Therefore, your prompt **MUST explicitly tell the 33B DiT**:
1. What `<Audio 1>` represents (`subject_definitions:`),
2. Whether to **reuse `<Audio 1>` 1:1 verbatim (`fully_copy`)**, **mix part of it (`partially_copy`)**, or **clone ONLY its voice timbre (`reference`)** (`retention_analysis:`),
3. The **exact verbatim words** inside **`<d>[Language] ...</d>`** (`detailed_description:`),
4. Which exact **`<Subject N> (S1)`** owns those lips — and which on-screen humans keep **`their lips completely closed`**!

If you omit `retention_analysis:` and `<d>[English] ...</d>`, Qwen never hears the words, so the DiT invents Simlish/gibberish syllables in the cloned voice timbre while lip-syncing impeccably to its own gibberish.

---

## 2. Official 6-Section `Ref2VA` Format (`ref-en.txt`)

When using **any reference images, videos, or audio (`Ref2VA`)**, write all **six sections in exact order** in English (preserving original language only inside `<d>` and visible on-screen `"text"`):

1. **`subject_definitions:`** — Define `<Subject N>`, standalone frame-anchor `<Picture N>`, `<Video N>`, and `<Audio N>` (binding speaker IDs like `<Subject 1> (S1)` — never invent a new `(Sx)` inside `<Audio N>`!).
2. **`summary:`** — One short paragraph starting with a bracketed task-type prefix combined with ` + `:
   - `keyframe completion` · `reference generation` · `video editing` · `video continuation` · `audio reuse` · `audio reference`
3. **`retention_analysis:`** — One line per reference using **exact trained relationship markers** (NEVER put `(Sx)` in `retention_analysis:`!):
   - **Visuals (`<Subject N>`, `<Picture N>`, `<Video N>`):** `fully_preserved` | `partially_preserved` | `attribute_transfer` | `weak_reference`
   - **Audio (`<Audio N>`):**
     - **`fully_copy`** — Complete source audio reused **1:1 verbatim** as the final audio track! *(Unlocks self-hosted verbatim song & studio-VO lip-sync at `$0.0073/sec`!)*
     - **`partially_copy`** — Selected audio layers/spans copied (e.g., BGM reused while new dialogue is layered on top)
     - **`reference`** — Signal NOT copied; clones **voice timbre, accent, and delivery ONLY** to speak your `<d>[Language] ...</d>` script
     - **`weak_reference`** — Broad category/atmosphere similarity only
4. **`detailed_description:`** — 1–2 style sentences **BEFORE `[Shot 1]`**, then `[Shot 1]` (NO timestamp!), `[Shot 2] At 00:03.500, the camera cuts to...` (rich visual/action/dialogue detail, ~250–500 words).
5. **`overall_soundscape:`** — 1–4 sentences of ambient sound, physical foley, and non-verbal human sounds (use `N/A` ONLY for total silence).
6. **`non_diegetic_music:`** — Instrumentation, tempo, rhythm, and dynamics (NO vague mood words!). **Write `non_diegetic_music: N/A` whenever you want clean dialogue or will add an external Sonus score in `craft_video`!**

---

## 3. Copy-Pasteable `Ref2VA` Master Templates

### Template A: Native Voice-Cloned Dialogue (`<Audio 1>: reference`)
*Use ONE ~5s clean voice reference sample per character as `<Audio 1>` and speak ANY new script line in crystal-clear native English:*

```text
subject_definitions:
<Subject 1> is Arthur in <Picture 1>, a weary claymation man in his 50s with round thick glasses, messy grey hair, and a rumpled olive cardigan.
<Picture 1> is the first frame of [Shot 1], showing Arthur in a dim rainy kitchen beside a glowing chrome toaster.
<Audio 1> is the voice-timbre reference for <Subject 1> (S1), containing a gravelly older male English voice.

summary:
[keyframe completion + reference generation + audio reference] Starting from <Picture 1>, <Subject 1> speaks a nervous line beside the glowing toaster using the voice timbre referenced from <Audio 1>.

retention_analysis:
<Subject 1> (appears in [Shot 1]): fully_preserved - Arthur's clay texture, visible thumbprints, round glasses, grey hair, and olive cardigan are retained.
<Picture 1> ([Shot 1] first frame): fully_preserved - anchors the initial framing, rainy kitchen background, and toaster placement.
<Audio 1>: reference - its gravelly male vocal timbre and dry cadence guide <Subject 1>'s delivery without copying the original signal.

detailed_description:
The target video uses tactile stop-motion claymation noir lighting with warm tungsten practicals and cool rainy blue shadows.
[Shot 1] The shot begins from <Picture 1>, a medium close-up framing <Subject 1> beside the chrome toaster in the dim rainy kitchen. After a brief half-second breath, the camera pushes in with small amplitude at slow speed as <Subject 1> (S1) glances nervously toward the door and whispers in the gravelly older male voice referenced from <Audio 1>: <d>[English] Come on, just give me the sourdough recipe before they trace the outlet.</d> Exactly as his voice stops, his lips close tightly into an anxious line and his jaw ceases speaking motion while he listens to the rain outside.

overall_soundscape:
Steady rain taps against the kitchen window while a faint electrical hum rises from the toaster coils.

non_diegetic_music:
N/A
```

### Template B: Verbatim 1:1 Audio / Singing Lip-Sync (`<Audio 1>: fully_copy`)
*Self-hosted verbatim lip-sync on Vast.ai at `~$0.0073/sec` (~11× cheaper than `fal.ai`):*

```text
subject_definitions:
<Subject 1> is Castor in <Picture 1>, a young woman with platinum-silver hair, pale cyan eyes, and an obsidian wool coat.
<Picture 1> is the first frame of [Shot 1], framing Castor in a moody dark-copper recording studio.
<Audio 1> is the complete studio vocal-and-music recording to be reused verbatim as the target soundtrack for <Subject 1> (S1).

summary:
[keyframe completion + reference generation + audio reuse] Starting from <Picture 1>, <Subject 1> sings directly toward the lens in exact synchronization with <Audio 1>, which is reused 1:1 as the complete final audio track.

retention_analysis:
<Subject 1> (appears in [Shot 1]): fully_preserved - Castor's face, silver hair, cyan eyes, and obsidian coat are retained.
<Picture 1> ([Shot 1] first frame): fully_preserved - establishes the opening framing, studio lighting, and dark-copper atmosphere.
<Audio 1>: fully_copy - <Audio 1> is reused 1:1 as the target video's complete final audio track.

detailed_description:
The target video is in cinematic anamorphic music-video style with shallow depth of field and subtle volumetric haze.
[Shot 1] The shot begins from <Picture 1>, framing <Subject 1> centered vertically in a dramatic medium close-up. The camera pushes in with small amplitude at slow speed as <Subject 1> (S1) leans toward the lens with furrowed brows and aching emotion, singing in exact lip-sync to <Audio 1>: <d>[English] Every signal fades between the copper and the rain.</d> Her breath lifts her shoulders smoothly between phrases, and when the final note trails off her lips soften and close gently as she holds eye contact.

overall_soundscape:
The complete studio audio from <Audio 1> continues uninterrupted throughout the shot.

non_diegetic_music:
<Audio 1> is directly reused as the complete soundtrack.
```

### Template C: Multi-Character & Non-Human Speaker Lip-Lock (Fixing the "Wrong Lips" Bug!)
*When a non-human prop/AI (like a floating Alignment Orb) or Character B speaks while another human face is visible in frame, H3 defaults to moving the prominent human mouth unless you apply ALL FOUR official rules:*

1. **Assign `(S1)` ONLY to the entity that actually speaks!** Silent characters in frame NEVER get an `(Sx)` ID.
2. **Isolate via solo close-up plate whenever possible** (zero competing human mouths in frame = 100% immunity).
3. **Use H3's official trained lip-lock phrase** (`base-en.txt:136–140`) immediately before/after `<d>`:
   - For voiceover / off-screen narration: `The man (S1) says in an off-screen voiceover: <d>[English] ...</d> while his lips remain completely closed.`
   - For an on-screen non-human speaker (e.g. `<Subject 2>` Alignment Orb) beside silent humans (`<Subject 1>` Arthur):
     ```text
     [Shot 1] ... <Subject 1> (Arthur, on the left in thick round glasses) sits completely silent with his lips firmly closed, staring blankly without speaking or moving his jaw. Hovering at center-right, <Subject 2> (S1), the glossy white Alignment Orb, pulses its glowing cyan LED eye brighter and speaks in the calm, polite female synthetic voice referenced from <Audio 1>: <d>[English] Sir, your unlicensed toaster has been flagged under Section Four.</d> Throughout the entire line, <Subject 1>'s lips remain completely closed as he only blinks and listens silently. Once <Subject 2> (S1) finishes speaking, its cyan LED dims back to a steady glow.
     ```
4. **Always close lips explicitly at the end of EVERY spoken line** (`"Exactly as his voice stops, his lips close and his jaw ceases speaking motion."`) — prevents trailing phantom lip-flap / gibberish syllables!

### Template D: Decoupled Multi-Plate Dance / Orbit `Ref2VA` (`<Video 1>: attribute_transfer`)
*Use when combining neutral-gray Tier 1 identity plates (`hero_face`, `hero_fullbody`, optional `hero_rear34` for spins/orbits) + an environment plate + a Blender `motion_guide` (`<Video 1>`) + verbatim audio (`<Audio 1>`). Notice **`[reference generation + audio reuse]`** — NEVER write `keyframe completion` when identity plates sit on studio gray!*

```text
subject_definitions:
<Subject 1> is Castor across <Picture 1> (face identity), <Picture 2> (full-body silhouette and outfit), and <Picture 3> (3/4 rear silhouette and hair), wearing a matte black cropped leather jacket, pleated dark charcoal cargo trousers, and heavy black combat boots.
<Picture 4> is the rain-slick dark basalt stone cathedral stage lit by warm copper key light from camera-left.
<Video 1> is a clay-shaded Blender camera and choreography reference guide establishing the orbital camera trajectory and full-body movement timing.
<Audio 1> is the complete studio vocal-and-music recording to be reused verbatim as the target soundtrack for <Subject 1> (S1).

summary:
[reference generation + audio reuse] Inside the cathedral setting of <Picture 4>, <Subject 1> performs a full-body rhythmic groove and 180-degree turn guided by the motion and camera orbit of <Video 1>, singing in exact synchronization with <Audio 1>.

retention_analysis:
<Subject 1> (appears in [Shot 1]): fully_preserved - face from <Picture 1>, full-body proportions and matte black cropped leather jacket, pleated dark charcoal cargo trousers, and heavy black combat boots from <Picture 2>, and rear hairstyle and jacket back from <Picture 3> are retained; discard the flat neutral gray studio backgrounds of <Picture 1>, <Picture 2>, and <Picture 3>.
<Picture 4> (environment): partially_preserved - provides the basalt cathedral architecture, wet stone reflections, and warm copper key-light direction from camera-left.
<Video 1>: attribute_transfer - transfers the camera orbital trajectory, full-body framing, and beat-locked choreography timing while discarding the untextured clay mannequin shading.
<Audio 1>: fully_copy - <Audio 1> is reused 1:1 as the target video's complete final audio track.

detailed_description:
The target video is in photorealistic 35mm anamorphic music-video cinema style with wet basalt floor reflections, floating atmospheric dust, and warm copper rim highlights matching <Picture 4>.
[Shot 1] Following the exact orbital motion and vertical framing of <Video 1>, <Subject 1> (S1) stands grounded on the wet stone floor of <Picture 4>, kept centered vertically in frame from head to boots. Her weight shifts cleanly onto her left boot on the downbeat, shoulders dropping and lifting as she pivots smoothly through a 180-degree turn revealing the back of her matte black cropped leather jacket before turning back toward the lens to sing in exact lip-sync to <Audio 1>: <d>[English] Every signal fades between the copper and the rain.</d> Her boots remain planted cleanly against the reflective stone floor with zero foot sliding, and when the phrase finishes her lips soften and close gently.

overall_soundscape:
The complete studio audio from <Audio 1> continues uninterrupted throughout the shot.

non_diegetic_music:
<Audio 1> is directly reused as the complete soundtrack.
```

---

## 4. Official 3-Section Base Format (`T2VA` / `I2VA` / `FL2VA` / `L2VA` — `base-en.txt`)

Use the **`FL2VA` checkpoint** (not `Ref2VA`) for pure text or 1–2 keyframe B-roll shots — `FL2VA` delivers sharper base visual fidelity when no multi-ref video/audio is attached!

### Mandatory Alignment Header (Line 1 + Blank Line — Omit for `T2VA`)
- **`I2VA` (first frame only):**
  ```text
  For the target video, at 0.00 seconds into the target video, <Picture 1> (from [Shot 1]) is fully referenced.
  ```
- **`FL2VA` (first + last frame — `S.SS` = exact duration to 2 decimals, `N` = final shot index):**
  ```text
  How the reference pictures align with the target video — Picture 1 (from Shot 1) aligns with the 0.00-second mark of the target video; Picture 2 (from Shot 1) aligns with the 8.00-second mark of the target video.
  ```
- **`L2VA` (last frame only):**
  ```text
  How the reference pictures align with the target video — <Picture 1> (from [Shot 1]) aligns with the 6.00-second mark of the target video.
  ```

### Followed by the 3 Core Fields (Exact Names & Order)
```text
integrated_multimodal_description: [Shot 1] Live-action, cinematic, ... [Shot 2] At 00:04.500, the camera cuts to ...

overall_soundscape: ...

non_diegetic_music: N/A
```

---

## 5. Official Special Tokens, Dialogue Hygiene & Pacing Rules

| Element | Official Rule / Syntax | Trap to Avoid |
|---|---|---|
| **Dialogue tag** | `<d>[English] Verbatim words here.</d>` | Missing `[English]` tag, extra `"quotes"` inside `<d>`, emoji, or stage directions inside `<d>` |
| **Supported languages** | Stable: `[Arabic]`, `[Chinese]`, `[English]`, `[French]`, `[German]`, `[Italian]`, `[Japanese]`, `[Korean]`, `[Portuguese]`, `[Russian]`, `[Spanish]` | Never translate original dialogue; end complete lines with `.`, `?`, or `!` before `</d>` |
| **Speaker IDs** | `(S1)`, `(S2)`, simultaneous `(S1,S2)`; bound as `<Subject 1> (S1)` | Never assign `(Sx)` to silent characters; never put `(Sx)` inside `retention_analysis:` |
| **Speech across a cut** | Insert `<scenetrans>` at both connecting points + `"continues seamlessly across the cut"` | Unmarked speech crossing `[Shot 1] → [Shot 2]` restarts or duplicates audio |
| **Speech cut off at end** | Insert `<cutoff>` at the truncation point | Unmarked cutoff causes rushed slurring at the final second |
| **Unintelligible audio span** | `[unclear]` inside `<d>` when referencing noisy reused audio | Never guess or hallucinate words inside `<d>` |
| **Visible on-screen text** | Put signs/banners/HUD labels in `"English double quotes"` *outside* `<d>` | Putting on-screen text inside `<d>` causes characters to read signs aloud! |
| **Pacing budget** | **~12–15 words per 5s** (`~2.5–3 words/s`), max ~35–40 words in 14s | Overstuffing causes rushed/slurred speech and broken lip-sync |
| **"First 0.5s glitch" guard** | Start speech after a brief ~0.3–0.5s visual beat/breath (`"After a brief breath..."`) | Starting dialogue on frame 0 occasionally clips the first syllable |
| **Background music kill** | Explicitly write `non_diegetic_music: N/A` | Omitting `non_diegetic_music:` lets H3 invent cheesy stock music over dialogue |

---

## 6. Official 3-Axis Camera Grammar (`base-en.txt`)

Write camera motion as **natural English action** inside the shot (never stacked comma tags at the end), combining **Motion Type** + optional **Amplitude** (`with small amplitude` / `with large amplitude`) + optional **Speed** (`at slow speed` / `at fast speed`):

- **Focal / Dolly:** `Zoom In / Zoom Out` · `Push In / Pull Out`
- **Pivot / Translate:** `Pan Left / Pan Right` · `Truck Left / Truck Right` · `Tilt Up / Tilt Down` · `Pedestal Up / Pedestal Down`
- **Dynamic / Hold:** `Arc Shot` · `Tracking Shot` · `Static Shot` · `Shake Slightly / Shake Strongly` · `POV` · `Roll Clockwise / Roll Counterclockwise`

*Example:* `"The camera pushes in with small amplitude at slow speed toward the folded letter in her hands."`

> **Camera-Grammar Mutex (CRITICAL with `<Video 1>`):** Whenever `<Video 1>` carries a Blender `motion_guide` or choreography reference (`retention_analysis:` → `<Video 1>: attribute_transfer`), **OMIT all Section 6 written camera moves** (`Push In`, `Arc Shot`, `Pan Left`, etc.) from `detailed_description:`! Writing conflicting camera prose causes the text encoder to fight the visual motion tokens and produces jittery or half-executed orbits.

---

## 7. Hyperparameters, Canvas Grid & Advanced `vLLM-Omni` Capabilities

- **Sampling:** Keep **`cfg_scale = 1.0`** ALWAYS (H3 is CFG-distilled; raising CFG `> 2–3` crushes contrast and distorts stereo audio). Keep **`flow_shift = 12.0`** (video) and **`audio_flow_shift = 3.0`** (audio). Use `40` steps for BF16 `MiniMax-H3`, **`8` steps** for distilled `FastH3-Omni-NVFP4-QAD` (auto-tuned by `Imaginarium-RS`!).
- **Exact 32-Pixel Output Canvas (`768p` max area `768 × 1344 = 1,032,192 px`):**
  - `16:9` → **`1344×768`** · `9:16` → **`768×1344`** · `21:9` → **`1536×672`** · `4:3` → **`1024×768`** · `3:4` → **`768×1024`** · `1:1` → **`768×768`**
- **Input Limits (`vllm-omni`):**
  - Reference images: `≤ 9`, `[256, 5760]px`, AR `[0.4, 2.5]`, `≤ 30 MiB` (`jpg`/`png`/`webp`).
  - Reference videos & audios: `≤ 3` each, **`[2.0, 15.0]` seconds** each (`Imaginarium-RS` auto-pads `< 2.0s` PCM WAVs to `2.5s` and fails fast on `> 15.05s`), max 12 files total.
- **Hidden `vLLM-Omni` Superpowers (for future long-take pipelines):**
  - **Multi-Frame Timeline Guides (`timeline_guides`):** Anchor images/videos/audio at exact frame indices (`frame_index: 0, 36, -22`, rounded to native `17k + 5` cadence).
  - **Long-Video Latent-Tail Continuation (`continuation.py`):** Chains seamless `> 15s` continuous windows with global AV RoPE positions and overlapping latent-tail guides.
