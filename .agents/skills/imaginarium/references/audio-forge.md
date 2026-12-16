# Audio Forge Mk2 (Pro-Sound) — Pure-Rust AI-Native DAW &amp; Hybrid Calibration Manual

> **$0 API spend, 100% pure Rust, commercially clean (zero copyleft — MIT/Apache-2.0/ISC/BSD/Unlicense).** Compose with 21+ native synths (`wavetable_pro`, `sfz_sampler`, `forge37`, `juno_bbd`, `acid_diode`, `westcoast_fold`, etc.), ADAA + oversampled DSP, pure-Rust MIT Airwindows FX, `nam-rs` neural hardware captures, zero-latency `fft-convolver` IR spaces, parallel Aux Send/Return buses, multi-bar automation lanes, groove templates, Mastering Chain v2 (`dynamic_eq3` + 4× BS.1770-4 `-1.0 dBTP` brickwall limiter), and crash-isolated `CLAP` + MIT `VST3` plugins!

---

## 1. Core Composition Loop (17 MCP Tools)

1. **Create &amp; inspect project:** `imaginarium_forge_project({ action: "create", name, bpm, key_hint })` → `project_id`.
2. **Discover synths, SFZ &amp; external plugins:** `imaginarium_forge_synth({ action: "list_models" })` or `{ action: "manifest", model_id }`; for external `.clap` / `.vst3` plugins use the 4 crash-isolated compact tools:
   - `imaginarium_forge_plugin_scan({ format: "all"|"clap"|"vst3", dirs? })`
   - `imaginarium_forge_plugin_inspect({ plugin_path, plugin_id, search: "cutoff|filter|reverb", offset: 0, limit: 40 })`
   - `imaginarium_forge_plugin_load({ project_id, track_id, plugin_path, plugin_id, state_b64?, params? })`
   - `imaginarium_forge_plugin_set({ project_id, track_id, params, state_b64? })`
3. **Mutate via full-duplex bus:** `imaginarium_forge_command({ project_id, commands: [...] })` — supports `create_track`, `upsert_pattern`, `place_clip`, `set_mixer`, `upsert_bus`, **`set_track_sends`** (pre/post-fader Aux Sends), **`upsert_automation_lane`** (multi-bar `linear|exp|scurve|step` w/ 5ms de-zippering across synth/FX/mixer/send/master), **`set_groove`** (`swing_pct`, `micro_jitter_ms`, `velocity_humanize`, `push_pull_ms`), `upsert_track_fx`, **`upsert_master_fx`**, and human `HardLock`/`SoftGuard` locks.
4. **Always audition pitched patches BEFORE full render:** `imaginarium_forge_audition({ project_id, track_id, phrase: { kind: "single_note", note: 62 } })` (~20–50 ms!). Check:
   - **`tuning_error_cents`:** keep within `±15¢` on pitched leads/chords! (Immediately catches untuned modal/mesh modes before they pollute a track.)
   - **`harmonicity` &amp; `spectral_flatness`:** verify clean pitched tone vs noisy fizz.
5. **Checkpoint before risky experiments:** `imaginarium_forge_checkpoint({ action: "create", project_id, label })`.
6. **Render + MIR Audit:** `imaginarium_forge_render({ project_id, start_beat, end_beat, analyze: true, spectrogram: true })` → lands in `library:{job_id}` with BS.1770 LUFS/LRA/True Peak, 7-band FFT, stem frequency-masking clash detector, and `boxy_mid_buildup` / `dark_air_vacuum` coaches.
7. **Calibrate against any reference / AI cover:** `imaginarium_forge_compare({ seed_source, reference_source, seed_project_id, target_model, audio_weight, style_prompt, notes })` → computes exact 7-band + LUFS + LRA + stereo width deltas, outputs exact `eq3`/`air_exciter` DSP recommendations, and logs every run permanently into `~/.local/share/imaginarium/audio-forge/calibration_log.jsonl`.

---

## 2. Quick Pro-Sound Synth &amp; Sampler Picker

| Musical Role | Best Synths (`model_id` / `SoundSource`) | Pro Tips |
|---|---|---|
| **Warm analog sub / bass** | `forge37`, `acid_diode`, `juno_bbd`, `westcoast_fold` | Dial `analog_drift = 0.2..0.4` + `quality = "studio"` (2×/4× + ADAA); keep sub mono (`LowCorr > +0.95`) |
| **Modern wavetable / EDM / DnB** | **`wavetable_pro`** (`analog_basic`, `acid_morph`, `cyber_glass`, `neuro_reese`, `vocal_formant`, `metallic_bell`, or any 2048-sample Serum/Vital `.wav`) | 10-octave FFT bandlimited mipmaps, `warp_mode` (PWM/Bend/HardSync/FM/Fold), up to 8-voice stereo unison |
| **Acoustic / multi-layer instruments** | **`sfz_sampler`** (`SoundSource::SfzInstrument { sfz_path }`) | Velocity layers, round-robins (`seq_length`/`seq_position`), `trigger=release`, `group`/`off_by` choke, cubic Hermite interpolation |
| **Drums, breaks &amp; WSOLA slicing** | `circuit_drums`, Sample Forge `slice_and_bpm_sync` / `resample_and_slice_tracks` (`SlicedKit`) | Per-slice `cutoff_hz` + `attack_s`/`decay_s`; sidechain bass/pads off kick via `sidechain_comp` with `sidechain_hp_hz = 100..140` |
| **Plucks, bells &amp; organic leads** | `resonator_modal` (rosewood marimba), `fm_6op`, `phase_warp`, `chimera_splice` | Audition pitch with `imaginarium_forge_audition` (`tuning_error_cents`) |
| **Nordic choir / vocal pads** | `airway_vox` (3-singer chamber choir), `aether_cloud` | Pair with `aw_galactic` Return bus or `ir_convolver` (`builtin:plate` or external `.wav` IR) |
| **Anti-collision evolving pads** | `partial_flock` (256-partial Boids + `repulsor:<lead_tid>`) | Sidechain `repulsor:<lead_tid>` carves automatic Zero-EQ space around leads! |
| **Post-human / novel timbres** | `hyper_matrix` (`imaginarium_forge_evolve` w/ `polish_lp_hz`), `eigen_mesh` (32×32 2D wave tank), `chimera_splice`, `chaos_attractor`, `subharmonic_swarm` | Dial `eigen_mesh` `tension_nl <= 0.08` + gentle LP for smooth acoustic resonance |
| **Custom DSP / SF2 / CLAP / VST3** | `live_dsp` (`eval_dsp`), `soundfont`, `imaginarium_forge_plugin_*` (`.clap` &amp; MIT `.vst3`) | All external assets are automatically tracked in `AudioProject::collect_asset_provenance()` (User Asset Firewall) |

---

## 3. Pro-Sound FX Rack &amp; Mastering Chain v2

| FX Kind (`FxSlot.kind`) | Role &amp; Key Params |
|---|---|
| **Airwindows MIT (`aw_*`)** | `aw_console8_ch` / `aw_console8_bus` (analog summing), `aw_totape` (`drive`, `flutter`), `aw_density`, `aw_purest_drive`, `aw_galactic` (`replace`, `brightness`, `detune`, `bigness`, `mix`) |
| **Neural Hardware (`nam_capture`)** | `asset_path: "/path/to/amp.nam"` — dual-mono `nam-rs 0.5.1`, auto 48k↔44.1k sinc guard, 15 Hz DC blocker, `input_db`, `output_db`, `slim_ratio` (NAM A2), `includes_cab()` metadata |
| **Zero-Latency IR (`ir_convolver`)** | `asset_path: "builtin:studio_room" \| "builtin:plate" \| "builtin:cab_4x12" \| "/path/to/ir.wav"` — auto `FFTConvolver` (<16k) / `TwoStageFFTConvolver` (≥16k), `pre_delay_ms`, Abbey Road `hp_hz`/`lp_hz`, `decay_trim_ms`, `stereo_width`, `wet_dry` |
| **Mastering v2 (`master_fx`)** | Chain via `upsert_master_fx`: **`dynamic_eq3`** (3-band Cytomic SVF dynamic bell: 280 Hz mud / 3.4 kHz harshness / 8.5 kHz air) → **`eq3`** + **`air_exciter`** → **`aw_totape`** (or `tape_glue`) → **`tp_limiter`** (4× ITU-R BS.1770-4 lookahead brickwall, `ceiling_dbtp = -1.0`, `drive_db`, `lookahead_ms = 4.0`) |
| **Aux Return Buses &amp; Dub Delay** | Create shared stereo Return `Bus`es (`aw_galactic`, tempo-synced `delay` with `bpm`, `sync_beats = 0.75`, `hp_hz = 220`, `lp_hz = 4200`) and feed tracks via `set_track_sends` (`pre_fader`, `gain_db`). |

Pure-Rust mastering targets: `-14.0 LUFS` streaming (or `-9..-11 LUFS` club), `<= -1.0 dBTP` true peak, `0 clips`, `Crest 10–14 dB`, `LowCorr > +0.95`, `LRA 7–10 LU`.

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
