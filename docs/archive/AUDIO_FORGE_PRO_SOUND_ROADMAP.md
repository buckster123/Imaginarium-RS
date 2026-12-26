# Audio Forge Pro-Sound Roadmap: From Coded Synths to Studio-Grade Pure-Rust AI-DAW

> **Status:** ✅ **ALL 5 MILESTONES SHIPPED ON `master`** (PRs #81–#85, 2026-12-16) — **189/189 tests green**, zero clippy warnings, 100% zero-copyleft workspace!
> **Target Crates:** `audio-core` (lean traits/engine/types/provenance), `audio-synths` (DSP primitives, synths, `fx/` rack), `audio-sample-forge` (SFZ + WSOLA slicer upgrades), `audio-clap` (unified `CLAP` + MIT `VST3` + crash-isolated subprocess worker), `audio-analyze`, MCP tools (`imaginarium_forge_*`), and `.agents/skills/imaginarium/`.
> **Non-Negotiable Constraint:** Maintain a **100% zero-copyleft (`MIT` / `Apache-2.0`) Rust workspace** (`deny.toml`). Any third-party commercial or copyleft plugins (`.clap` / `.vst3`), neural captures (`.nam`), impulse responses (`.wav`), or sample libraries (`.sfz`) live strictly outside the binary behind the runtime **User Asset Firewall**.

---

## 1. Verified Dependency Manifest (All Confirmed Live on `crates.io`)

| Layer | Crate / Source | Verified Version | License | Notes |
|---|---|---|---|---|
| **Neural Hardware Color (`.nam`)** | `nam-rs` | `0.5.1` (MSRV 1.77) | **MIT** | Pure Rust, zero FFI, RT-safe; WaveNet, LSTM, NAM A2 Slimmable, Linear IRs |
| **Zero-Latency IR Convolution** | `fft-convolver` | `0.4.0` (MSRV 1.87) | **MIT** | `FFTConvolver` (short IRs < 16k) & `TwoStageFFTConvolver` (long halls/plates) |
| **Analog Bus / Tape / Space DSP** | Pure-Rust `airwindows` ports (`audio-synths/src/fx/airwindows.rs`) | Direct ports (MIT `NOTICE`) | **MIT** | `aw_console8`, `aw_totape`, `aw_density`, `aw_purest_drive`, `aw_galactic` |
| **CLAP Plugin Host** | `clack-host` + `clack-extensions` *(ALREADY in `audio-clap`!)* | `0.2.0` (MSRV 1.85) | **MIT OR Apache-2.0** | Extend existing 1,039-LOC `audio-clap` host with crash-safe subprocess worker |
| **VST3 Plugin Host** | `vst3` (`coupler-rs/vst3-rs`) + MIT VST 3.8.0+ | `0.3.0` | **MIT OR Apache-2.0** | Direct Rust COM bindings against Steinberg's MIT-licensed VST 3.8.0+ spec |
| **Multi-Layer SFZ Sampler** | In-house pure-Rust parser in `audio-sample-forge` | Native | **MIT/Apache-2.0** | Preloads WAV/FLAC into `Arc<SamplePool>` off audio thread |

### User Asset Firewall & Manifest Provenance
- Built-in factory content remains 100% procedural Rust DSP + strictly CC0 micro-assets.
- Every `AudioProject` / checkpoint records `asset_provenance: Vec<AssetProvenanceEntry>` (`kind`, `path`, `license_hint`) so artists can audit whether a track is `100% Built-in Pure-Rust` or references external user packs/plugins.

---

## 2. Codebase Reality Baseline (Already Built on `master`)

To avoid duplicating existing Mk1.2 work, each milestone builds directly on what is already shipped:
- **Already shipped in `audio-synths/src/primitives/`:** `Oversampler4x` (96 dB HIIR elliptic half-band, wired into `forge37` & `acid_diode`), `ZdfLadder`, `WdfDiodeClipper` & `WdfOpticalVactrol` (`westcoast_fold`).
- **Already shipped in `audio-core/src/engine.rs` & `audio-synths/src/live_dsp/fx_rack.rs`:** Two-pass topological sidechain rendering (`sidechain_comp`), `Pattern.automation`, `eq3`, `air_exciter`, `tape_glue`, `master_bus`.
- **Already shipped in `audio-sample-forge/src/slicer.rs`:** STFT spectral-flux `auto_slice_sample` + `SlicePad`.
- **Already shipped in `audio-clap/`:** `clack-host 0.2` scanner, parameter introspection, state save/restore, and deterministic block hosting.

---

## 3. Milestone 1 — Anti-Plastic DSP Foundation (`audio-synths`)

1. **`Oversampler2x` + ADAA (`audio-synths/src/primitives/adaa.rs`):**
   - Add 1st/2nd-order Antiderivative Antialiasing (`adaa1_tanh`, `adaa1_softclip`, `adaa1_diode`, `adaa1_fold`) + `Oversampler2x` alongside existing `Oversampler4x`.
   - Wire into `westcoast_fold`, `juno_bbd`, `tape_glue`, `fm_6op`, `phase_warp` with `quality: "draft" | "studio"` (`1x` live preview vs `2x`/`4x` studio bounce).
2. **TPT ZDF 2-Pole SVF & `analog_drift` (`0.0..1.0`):**
   - Upgrade `juno_bbd` / `macro24` resonant filters to TPT ZDF 2-pole SVF.
   - Add deterministic seeded `analog_drift` per-voice Ornstein-Uhlenbeck pitch variance (`±2..6¢`), cutoff/decay tolerance (`±1.5%`), and 2–8 voice equal-power stereo unison detune spread.
3. **Pure-Rust MIT `Airwindows` FX (`audio-synths/src/fx/airwindows.rs`, preserve MIT `NOTICE`):**
   - `aw_console8` (channel + bus nonlinear summing glue)
   - `aw_totape` (magnetic head bump, flux saturation, subtle flutter)
   - `aw_density` & `aw_purest_drive` (zero-aliasing harmonic weight)
   - `aw_galactic` (lush ambient space for techno breakdowns, choir, sci-fi beds)
- **Gate:** FFT sweep test proving `>= 25 dB` Nyquist foldback aliasing reduction on nonlinear synths @ 2×/4× + ADAA; zero audio-thread heap allocations.

---

## 4. Milestone 2 — Studio Mix Engine & Arrangement Polish (`audio-core` + `audio-synths` + MCP)

1. **Upgrade `sidechain_comp`:** Add `sidechain_hp_hz` detector high-pass filter so sub-rumble doesn't falsely trigger pumping.
2. **Aux Send / Return Buses (`Track.sends: Vec<AuxSend>`):** Pre/post-fader sends per track feeding shared stereo Return buses (`Return A: Short Room`, `Return B: Galactic/Hall`, `Return C: Tempo-Synced Ping-Pong Dub Delay`, `Return D: Parallel Drum Crush`).
3. **Song/Track-Level Automation Lanes:** Extend existing `Pattern.automation` with song-timeline `AutomationLane`s spanning multiple clips/bars, targeting both instrument & FX parameters, with `linear | exp | scurve | step` curves and 5 ms de-zippering.
4. **Groove Templates, Micro-Timing & Velocity Humanization:** Track/pattern `GrooveConfig` (`swing_pct` 50–70%, deterministic seeded `micro_jitter_ms`, `velocity_humanize`, `push_pull_ms`).
5. **Mastering Chain v2 (`audio-synths/src/fx/`):**
   - **Lookahead True-Peak Brickwall Limiter** (3–5 ms lookahead, 4× oversampled ITU-R BS.1770-4 true-peak ceiling `-1.0 dBTP`).
   - **3-Band Multiband / Dynamic EQ** node to tame resonant 200–400 Hz mud or 3–5 kHz harshness automatically when `audio-analyze` flags stem clashes.
- **Gate:** Closed-loop `imaginarium_forge_compare` before/after benchmark confirming `-1.0 dBTP` compliance, improved LRA/width, and zero stem clashes.

---

## 5. Milestone 3 — Neural Hardware & Real Acoustic Space (`nam-rs` + `fft-convolver`)

1. **`nam-rs` (`0.5.1`, MIT) Neural Capture FX (`audio-synths/src/fx/nam_node.rs`, `fx_kind: "nam_capture"`):**
   - Dual-mono stereo wrapper (`Model` is `Send + Sync`, built off audio thread).
   - Mandatory sample-rate guard (`model.expected_sample_rate()` → automatic polyphase resampler if mismatched).
   - Automatic 15 Hz DC blocker + input/output dBu & loudness calibration + `includes_cab()` MCP metadata + NAM A2 `slim_ratio` quality knob.
2. **`fft-convolver` (`0.4.0`, MIT) IR Convolution FX (`audio-synths/src/fx/convolver_node.rs`, `fx_kind: "ir_convolver"`):**
   - Auto-selects `FFTConvolver` (`< 16,384` samples) vs `TwoStageFFTConvolver` (`>= 16,384` samples, zero latency).
   - Sculpting controls: `pre_delay_ms`, `hp_hz` / `lp_hz` (Abbey Road trick), `decay_trim_ms`, `stereo_width`, `wet_dry`.
- **Gate:** Zero audio-thread allocations, 0-sample impulse alignment test, automatic 48 kHz ↔ 44.1 kHz resampling verification.

---

## 6. Milestone 4 — Genre-Unlocking Pure-Rust Instruments (`audio-synths` + `audio-sample-forge`)

1. **`sfz_sampler` (`audio-sample-forge`):** Pure-Rust SFZ v1/v2 parser (`<global>`, `<group>`, `<region>`, `sample`, `lokey`/`hikey`/`pitch_keycenter`, `lovel`/`hivel`, `seq_length`/`seq_position` round-robins, `lorand`/`hirand`, `ampeg_*`, `loop_mode`, `trigger=release`, `cutoff`/`resonance`, `group`/`off_by` choke). Background WAV/FLAC preload into `Arc<SamplePool>` + cubic Hermite interpolation on audio thread.
2. **`wavetable_pro` (`audio-synths`):** Loads 2048-sample `.wav` wavetables (Serum/Vital CC0 compatible) + procedural built-in tables, precomputed FFT bandlimited octave mipmaps, dual wavetable osc + sub + noise, spectral warp (`PWM`, `Bend`, `HardSync`, `FM_B->A`, `Fold`), up to 8-voice stereo unison, 3× MSEGs + 2× LFOs + mod matrix.
3. **`transient_slicer` upgrade (`audio-sample-forge/src/slicer.rs`):** Extend existing `auto_slice_sample` / `SlicePad` with BPM-synced WSOLA/granular time-stretch, per-slice filter/envelope, and one-call Audio Forge stem self-resampling.

---

## 7. Milestone 5 — Unified Sandboxed `CLAP` + MIT `VST3` Host & MCP Discovery

Evolve `crates/audio-clap` into a unified `ExternalPluginInstance` host (keeping `imaginarium_forge_clap` as a backwards-compatible alias):
- **CLAP Backend:** Existing `clack-host 0.2` + `clack-extensions 0.2`.
- **VST3 Backend:** `vst3 = "0.3.0"` (MIT/Apache-2.0) COM wrappers (`IComponent`, `IAudioProcessor`, `IEditController`, single & split-component, `IParameterChanges`).
- **Crash-Isolated Scanner / Worker Subprocess:** Sandboxed helper process so a segfaulting third-party `.vst3`/`.clap` never crashes the DAW, Vue UI, or MCP server.
- **Compact 27B-Friendly MCP Tools:** `imaginarium_forge_plugin_scan`, `imaginarium_forge_plugin_load`, `imaginarium_forge_plugin_inspect` (paginated + `search: "cutoff|filter|reverb"`), and `imaginarium_forge_plugin_set` + checkpoint `state_blob_b64` persistence + `asset_provenance` tracking.
