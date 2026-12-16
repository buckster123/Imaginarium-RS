# Audio Forge Mk1.2 — Pure-Rust AI-Native DAW &amp; Hybrid Calibration Manual

> **$0 API spend, 100% pure Rust, commercially clean (`233/233` SPDX MIT/Apache/BSD/Unlicense).** Compose, sound-design, audition in `<50 ms`, master with Studio Smile FX, collaborate live with humans over `/ws/audio/{id}` (`/#/forge/{project_id}`), and calibrate against AI audio models (`Suno`, `MiniMax-Music3`, `ACE Music v1 Flash`).

---

## 1. Core Composition Loop (13 MCP Tools)

1. **Create &amp; inspect project:** `imaginarium_forge_project({ action: "create", name, bpm, key_hint })` → `project_id`.
2. **Discover synths &amp; manifests:** `imaginarium_forge_synth({ action: "list_models" })` or `{ action: "manifest", model_id }` (20 native synths + `imaginarium_forge_clap` for local `.clap` plugins).
3. **Mutate via full-duplex bus:** `imaginarium_forge_command({ project_id, commands: [...] })` — create tracks, mount synths/FX, write MIDI patterns, place clips, set mixer/pan/sends, or honor human `HardLock`/`SoftGuard` locks (check human nudges via `imaginarium_forge_events`).
4. **Always audition pitched patches BEFORE full render:** `imaginarium_forge_audition({ project_id, track_id, phrase: { kind: "single_note", note: 62 } })` (~20–50 ms!). Check:
   - **`tuning_error_cents`:** keep within `±15¢` on pitched leads/chords! (Immediately catches untuned modal/mesh modes before they pollute a track.)
   - **`harmonicity` &amp; `spectral_flatness`:** verify clean pitched tone vs noisy fizz.
5. **Checkpoint before risky experiments:** `imaginarium_forge_checkpoint({ action: "create", project_id, label })`.
6. **Render + MIR Audit:** `imaginarium_forge_render({ project_id, start_beat, end_beat, analyze: true, spectrogram: true })` → lands in `library:{job_id}` with BS.1770 LUFS/LRA/True Peak, 7-band FFT, stem frequency-masking clash detector, and `boxy_mid_buildup` / `dark_air_vacuum` coaches.
7. **Calibrate against any reference / AI cover:** `imaginarium_forge_compare({ seed_source, reference_source, seed_project_id, target_model, audio_weight, style_prompt, notes })` → computes exact 7-band + LUFS + LRA + stereo width deltas, outputs exact `eq3`/`air_exciter` DSP recommendations, and logs every run permanently into `~/.local/share/imaginarium/audio-forge/calibration_log.jsonl`.

---

## 2. Quick 20-Synth Picker

| Musical Role | Best Synths (`model_id`) | Pro Tips |
|---|---|---|
| **Warm analog sub / bass** | `forge37`, `acid_diode`, `juno_bbd`, `westcoast_fold` | Keep sub-bass mono (`LowCorr > +0.95`); roll off harsh tops with `lowpass` |
| **Drums &amp; percussion** | `circuit_drums`, Sample Forge `auto_slice` (`SlicedKit`) | Sidechain bass/pads off kick via `sidechain_comp` |
| **Plucks, bells &amp; organic leads** | `resonator_modal` (rosewood marimba), `fm_6op`, `phase_warp`, `chimera_splice` | Audition pitch with `imaginarium_forge_audition` (`tuning_error_cents`) |
| **Nordic choir / vocal pads** | `airway_vox` (3-singer chamber choir), `aether_cloud` | Pair with dark cathedral `reverb` (predelay + wet HPF/LPF damping) |
| **Anti-collision evolving pads** | `partial_flock` (256-partial Boids + `repulsor:<lead_tid>`) | Sidechain `repulsor:<lead_tid>` carves automatic Zero-EQ space around leads! |
| **Post-human / novel timbres** | `hyper_matrix` (`imaginarium_forge_evolve` w/ `polish_lp_hz`), `eigen_mesh` (32×32 2D wave tank), `chimera_splice` (`imaginarium_forge_chimera` 4-gene DNA), `chaos_attractor`, `subharmonic_swarm` | Dial `eigen_mesh` `tension_nl <= 0.08` + gentle LP for smooth acoustic resonance |
| **Custom DSP / SF2 / CLAP** | `live_dsp` (`eval_dsp`), `soundfont`, `audio-clap` | Hot-eval algebraic DSP scripts with `audition: true` |

---

## 3. Studio Smile Mastering Rules (Field-Verified on *Meridian Drift v3.1*)

Pure-Rust synths naturally cluster energy in `500–2k Hz` (boxy mids) and starve `6–20 kHz` (dark air vacuum). Apply this exact split master-bus chain instead of cranking a single heavy compressor:

1. **`eq3` (Baxandall Console EQ):** Slight low weight (`+1.0` to `+2.0 dB`), scoop boxy mids (`-2.5` to `-4.5 dB` around 500–2k Hz), lift silky highs (`+2.0` to `+3.5 dB`).
2. **`air_exciter` (`silk_air`):** `amount = 0.30..0.45`, `room_air_db = -48..-44` (adds psychoacoustic 6–18 kHz tube sheen + gated organic room air without harshness).
3. **Gentle `tape_glue` (`drive = 0.15..0.22`):** Prefer split `eq3` → `air_exciter` → gentle `tape_glue` over default heavy `master_bus` drive (`drive=2.0` squashes summed bus crest down to `~7 dB`!). Target `-14.0 LUFS`, `0 clips`, `Crest 10–14 dB`, `LowCorr > +0.95`.
4. **Dynamic Arc (`LRA`):** Carve 1–2 beat drum/sub tension breaths before major section lifts to hit studio-grade `8–10 LU` loudness range.

---

## 4. Hybrid AI-Cover Playbook (Audio Forge Seed → Suno / Music3 / ACE-Music)

Field-verified via a controlled 5-weight sweep (`0.10, 0.30, 0.50, 0.70, 0.85, 0.90` on Suno V5.5 `upload_cover`):

1. **"Guide-Vocal Baton" Composition Rule:** AI vocal cover models do NOT stay glued to one instrument — they hand the vocal melody baton to **whichever pitched synth currently owns the salient `350–2500 Hz` melodic foreground** in each section!
   - Write a clean, single-line melodic guide synth in `350–2000 Hz` wherever you want vocals sung.
   - Scoop backing pads/chords out of `500–2k Hz` so the guide line owns the foreground.
   - Drop the guide voice out of `500–2k Hz` for instrumental breaks/solos.
2. **Suno V5.5 `audioWeight` Calibration Curve (Use `sonus::upload_cover`):**
   - **HARD CEILING `≤ 0.85`:** `audioWeight = 0.90` triggers Suno's catalog fingerprint wall (`"This audio matches an existing recording in our catalog"`) and fails/auto-refunds!
   - **`0.10–0.25`:** Locks key, BPM, and bar-1 downbeat, but beats deviate freely (`Groove r ~0.20`).
   - **`0.30–0.50` (Musical Sweet Spot):** Peak stereo width (`0.30`), peak macro arrangement arc (`0.30`), cleanest mid scoop &amp; balanced studio polish (`0.50`).
   - **`0.70–0.85` (Beat/Groove Lock Regime):** Tightest rhythmic pocket lock (+38% onset-flux correlation) and widest dynamic arc (`LRA ~8.6 LU`), ideal when exact groove preservation matters most.
3. **Log Every Cover Run:** Always run `imaginarium_forge_compare` after receiving a cover (note: convert MP3 covers to WAV first if calling directly on long MP3s) so every model &amp; weight datapoint compounds in `calibration_log.jsonl`.
4. **Google Lyria 4 (`lyria-4`) `$0.10` Instrumental Upscaler &amp; Club Master:** For instant studio-grade instrumental upscaling of any Audio Forge track (without spinning up a GPU), slice a **20–25s 192 kbps MP3** of the track's peak groove (`ffmpeg -ss <drop> -t 22 -b:a 192k`) and pass it to `imaginarium audio music --model lyria-4 --instrumental --ref <slice.mp3>` with `[0:00 - 0:25] ... Intensity: X/10` timestamp cues. Keeping the slice `≤25s` avoids Google `HTTP 400 recitation` false positives on repetitive club loops while locking BPM &amp; groove cleanly (`Ref1:` in `song_plan.txt`). Full Lyria 4 playbook: [open-audio-music-and-sfx.md](./open-audio-music-and-sfx.md).
