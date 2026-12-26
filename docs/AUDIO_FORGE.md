# Audio Forge Mk2 — Pure-Rust AI-Native DAW

> **Deterministic 48 kHz Rust Audio OS · 21 Native Synths + SFZ · Crash-Isolated CLAP &amp; MIT VST3 Host · Airwindows / NAM / IR / Mastering v2 · MIR Acoustic Ears · Live Multiplayer Vue 3 Viewport · Closed-Loop AI-Cover Calibration**

**Audio Forge** is Imaginarium-RS's built-in, zero-copyleft, 100% pure-Rust digital audio workstation designed from day one for **humans and AI agents to compose, sculpt, audition, and master together in real time**.

Unlike traditional DAWs with AI bolted onto the side, Audio Forge exposes every musical primitive — tempo, tracks, MIDI patterns, micro-tuning, synthesizer DNA, non-destructive sample recipes, Aux Sends, automation lanes, FX racks, checkpoints, and acoustic analysis — through a single **full-duplex command bus** shared by both the live browser viewport (`/ws/audio/{id}`) and **17 native MCP tools**.

---

## 1. Why Pure Rust + Commercial License Firewall?

All five Audio Forge crates (`audio-core`, `audio-analyze`, `audio-sample-forge`, `audio-synths`, `audio-clap`) are strictly audited via [`deny.toml`](../deny.toml) (**`500/500` workspace dependency crates MIT / Apache-2.0 / BSD / ISC / Unlicense — zero GPL/LGPL/AGPL**), so everything you compose, synthesize, or ship is 100% commercially clean.

---

## 2. Quick Start (Browser + CLI + MCP)

```bash
# Start the local studio (add --allow-lan-review-no-auth for big-speaker LAN review)
imaginarium serve --bind 127.0.0.1:8791 --allow-localhost-no-auth

# Create a project & list all 21 registered native synths
imaginarium forge new "Meridian Drift" --bpm 108 --key "D dorian"
imaginarium forge synth models

# Open the live multiplayer Vue 3 Forge Viewport in your browser:
#   http://127.0.0.1:8791/#/forge/<project_id>
```

From any MCP agent:
1. `imaginarium_forge_project(action: "create", ...)` → get `project_id`.
2. `imaginarium_forge_command(...)` → create tracks, mount synths/FX, write patterns, place clips.
3. `imaginarium_forge_audition(...)` → **sub-50 ms** single-track acoustic audition with automatic pitch/harmonicity & 7-band feedback.
4. `imaginarium_forge_render(..., analyze: true, spectrogram: true)` → deterministic 48 kHz 24-bit WAV + stems + BS.1770 LUFS/True Peak + stem clash report directly into `library:{job_id}`.
5. `imaginarium_forge_compare(...)` → quantitatively compare your pure-Rust render against any Suno / MiniMax-Music3 / ACE-Music / commercial reference and log the calibration datapoint into `calibration_log.jsonl`.

---

## 3. The 21 Pure-Rust Synthesizers (+ SFZ, CLAP &amp; MIT VST3 Plugins)

| Tier | Model IDs | Highlights |
|---|---|---|
| **Classic, Analog &amp; Wavetable (8)** | `forge37`, `juno_bbd`, `acid_diode`, `fm_6op`, `phase_warp`, `circuit_drums`, `macro24`, `wavetable_pro` | Moog-style ladder VA (30 presets), BBD stereo chorus poly, 303 diode acid, 6-op DX FM (`.syx`), PD/XY vector, analog TR drums, 24-engine macro synth, 10-octave FFT mipmapped Wavetable-Pro (8-voice unison) |
| **Physical, Acoustic &amp; Oddball (7)** | `airway_vox`, `westcoast_fold`, `resonator_modal`, `aether_cloud`, `chip_fm`, `subharmonic_swarm`, `chaos_attractor` | 3-singer Nordic chamber choir + vowel XY, Buchla wavefolder + Vactrol LPG, struck rosewood modal marimba/bells, granular cloud, chiptune FM, undertone drone, Lorenz/Rössler chaos |
| **Post-Human AI-Native (4)** | `hyper_matrix`, `partial_flock`, `eigen_mesh`, `chimera_splice` | **128-param evolutionary matrix** (`rayon` breeder via `imaginarium_forge_evolve`), **256-partial Boids flock** with 512-pt FFT Zero-EQ Anti-Collision Repulsor (`repulsor:<tid>`), **32×32 2D FDTD wave tank** with orbiting stereo Doppler pickups, **4-gene sub-acoustic DNA cross-breeder** (`imaginarium_forge_chimera`) |
| **Bridges, Samplers &amp; Plugins (2 + SFZ/CLAP/VST3)** | `live_dsp`, `soundfont`, `sfz_sampler`, `audio-clap` | Sandboxed algebraic live DSP graphs, pure-Rust `.sf2` SoundFont &amp; `.sfz` multi-layer playback, crash-isolated `.clap` &amp; MIT `.vst3` hosting (`imaginarium_forge_plugin_*`) |

### 5 Live Interactive Vue 3 Canvases
Mounted inside the browser Forge Rack (`/ws/audio/{id}`):
1. **Hyper-Matrix** 2D DNA Map
2. **Partial-Flock** 256-Partial Starfield
3. **Eigen-Mesh** 8×8 2D Ripple Tank
4. **Airway-Vox** Vowel Formant XY Pad
5. **Chimera-Splice** 4-Gene DNA Helix

---

## 4. Studio Mastering FX Rack &amp; MIR Acoustic Ears (Mk1.1 + Mk1.2)

### Mastering &amp; Mixing FX (`crates/audio-synths/src/live_dsp/fx_rack.rs`)
- **`eq3` / `baxandall`** — RBJ 3-band mastering console EQ (`low_db`, `mid_db`, `high_db`)
- **`air_exciter` / `silk_air`** — 6–18 kHz psychoacoustic even-harmonic tube sheen + program-gated stereo organic room-air floor (`room_air_db`)
- **`tape_glue` / `bus_glue`** — gentle bus saturation &amp; cohesion *(tip: use `drive=0.15..0.25` on summed masters to preserve dynamic crest!)*
- **`master_bus` / `studio_master`** — all-in-one `eq3` → `air_exciter` → `tape_glue` strip
- **Channel FX:** dark cathedral `reverb` (predelay + wet HPF + 2-pole damping LPF), `sidechain_comp`, `chorus`, `delay`, `distortion`, `lowpass` / `highpass`

### Built-In MIR Acoustic Ears (`crates/audio-analyze`)
- **Loudness &amp; Dynamics:** ITU-R BS.1770-4 Integrated LUFS, LRA (LU), 4× oversampled True Peak (dBTP), Crest Factor, DC offset, clip counter.
- **Pitch &amp; Harmonicity Tuning Ear:** Parabolic-interpolated `detected_pitch_hz`, `tuning_error_cents`, bin-width-safe `harmonicity`, and Wiener `spectral_flatness` on every pitched audition.
- **Mix Coach Diagnostics:** Automatic `boxy_mid_buildup` (500–2k Hz), `dark_air_vacuum` (6–20k Hz), low-end mono correlation warnings, and stem-vs-stem frequency-masking clash detection.

---

## 5. Closed-Loop Reference Calibration &amp; Hybrid AI-Cover Playbook

`imaginarium_forge_compare` (`POST /v1/audio-forge/compare-reference`, CLI `imaginarium forge compare`) runs a full 7-band + loudness + stereo acoustic X-ray between an Audio Forge seed and any AI cover or commercial reference, outputs exact `eq3` / `air_exciter` recommendations, and logs provenance (`seed_project_id`, `target_model`, `audio_weight`, `style_prompt`, `notes`) into `~/.local/share/imaginarium/audio-forge/calibration_log.jsonl`.

### Field-Verified Proof — *"Meridian Drift v3.1"* (100% Pure Rust)
Using `imaginarium_forge_compare` against a Suno V5.5 hybrid studio cover and applying its recommended `eq3` → `air_exciter` → gentle `tape_glue (drive=0.18)` master chain closed the tonal gap in **100% pure Rust**:
- **Integrated LUFS:** `-14.25` vs `-14.11` (**`+0.14 dB`**)
- **Spectral Centroid:** `212.2 Hz` vs `215.3 Hz` (**`+3.1 Hz`**)
- **Bass (60–250 Hz):** `-14.24 dB` vs `-14.23 dB` (**`+0.01 dB`**)
- **Air (12–20 kHz):** closed from a `+12.39 dB` dark vacuum to **`+1.16 dB`**!

### Empirical Hybrid AI-Cover Findings (Suno V5.5 Controlled `audioWeight` Sweep)
Controlled 5-weight sweep (`0.10, 0.30, 0.50, 0.70, 0.85, 0.90` on identical `Meridian Drift v3.1` seed + lyrics/style):
1. **Hard API Ceiling (`≤ 0.85`):** `audioWeight = 0.90` trips Suno's catalog fingerprint wall (`"This audio matches an existing recording in our catalog"`) and auto-refunds; **`0.85`** is the maximum safe lock.
2. **Groove vs. Freedom Curve:** Even at `0.10`, Suno locks key, BPM, and bar-1 downbeat, but beats deviate freely (`Groove r = 0.20`). Above **`0.50`**, beat/groove pocket locks tightly (`0.35–0.38`), while **`0.30–0.50`** hits peak stereo width, arrangement arc, and balanced studio polish.
3. **"Guide-Vocal Baton" Rule:** AI vocal models track **whichever pitched synth currently owns the salient `350–2500 Hz` melodic foreground** in each section. To steer vocals deliberately, place a clean single-line guide voice in that band where you want singing, scoop backing pads out of `500–2k Hz`, and drop the guide line during instrumental breaks.

---

## 6. Historical Design Blueprints (`docs/archive/`)

For archived milestone wiring plans and original instrument design notes, see:
- [`docs/archive/AUDIO_FORGE_PRO_SOUND_ROADMAP.md`](archive/AUDIO_FORGE_PRO_SOUND_ROADMAP.md)
- [`docs/archive/AUDIO_FORGE_WIRING_PLAN.md`](archive/AUDIO_FORGE_WIRING_PLAN.md)
- [`docs/archive/audio-forge/AUDIO_FORGE_MASTER_INDEX.md`](archive/audio-forge/AUDIO_FORGE_MASTER_INDEX.md)
- [`docs/archive/audio-forge/AUDIO_FORGE_BLUEPRINT.md`](archive/audio-forge/AUDIO_FORGE_BLUEPRINT.md)
- [`docs/archive/audio-forge/AUDIO_FORGE_NOVEL_INSTRUMENTS_ADDENDUM.md`](archive/audio-forge/AUDIO_FORGE_NOVEL_INSTRUMENTS_ADDENDUM.md)
