# Imaginarium Audio Forge — Phase 0 In-Repo Wiring Plan (Authoritative)

> **Status:** Phase 0 Complete — Reconciled Against Live `Imaginarium-RS` (`master @ a7260df`) & Live `crates.io` / GitHub Audit  
> **Date:** 2026-12-14  
> **Specs Reconciled:** All 6 documents in [`docs/audio-forge/`](audio-forge/) + root [`deny.toml`](../deny.toml)  
> **Rule:** Wherever an earlier web-chat spec differs from live `Imaginarium-RS` conventions or crate names, **this document wins**.

---

## 1. Live Cargo Workspace & Toolchain Audit

### Current `Imaginarium-RS` Workspace (`master @ a7260df`)
- **Workspace crates:**
  - `crates/imaginarium-core` (MIT/Apache-2.0 — providers, `craft_video`, `blender`, `svg_render`, `audio_analysis`, `audio_semantic`, `audio_gen`, `speech`, `video_qa`, `reviews`, `library`, `jobs`, `tokens`)
  - `crates/imaginarium-cli` (MIT/Apache-2.0 — `imaginarium` binary)
  - `crates/imaginarium-mcp` (MIT/Apache-2.0 — custom zero-dep JSON-RPC stdio + HTTP proxy MCP server; **24 tools** live today)
  - `crates/imaginarium-server` (MIT/Apache-2.0 — Axum `0.8` API + embedded `ui-web/dist` via `rust-embed` + SSE Screening Room)
  - `crates/imaginarium-slint` (**GPL desktop UI** — explicitly excluded from `default-members`!)
- **Toolchain & MSRV:**
  - Local compiler: `rustc 1.97.0`
  - Workspace `Cargo.toml` currently declares `rust-version = "1.75"`, `edition = "2021"`.
  - **Action in Phase 1:** Bump workspace `rust-version` to `"1.85"` so modern DSP crates (`fundsp 0.23`, `rubato 5.1`, `symphonia 0.6`, `firewheel 0.15`) resolve cleanly with zero MSRV warnings.
- **License Firewall (`deny.toml`):**
  - Added root [`deny.toml`](../deny.toml) enforcing the Mk1 Audio + Mk2 Visual commercial license firewall.
  - **Critical Repo Reconciliation:** `deny.toml` explicitly sets `[graph] exclude = ["imaginarium-slint"]` so the optional GPL Slint desktop app never trips the MIT/Apache-2.0 headless workspace check (`cargo deny check` / `cargo deny check --exclude imaginarium-slint`).

### Target Workspace Additions (Mk1 Audio Forge)
Add focused, pure-Rust crates incrementally per phase (all MIT/Apache-2.0, added to both `members` and `default-members`):
```text
crates/
├── audio-core/          # Phase 1: AudioProject, AudioCommand bus, Checkpoints/Undo, LockMode,
│                        #          DuplexEvent inbox, UniversalSynth + InstrumentManifest + ProbeSpec,
│                        #          LiveTelemetryFrame + LookaheadCue (Mk1->Mk2 hook), deterministic
│                        #          48 kHz offline graph runner, polyphonic WAV/FLAC sampler, mixer, midly
├── audio-analyze/       # Phase 2: ebur128-stream LUFS/True Peak, realfft 7-band spectrum, clash
│                        #          detector, stereo correlation, onset counter, spectrogram PNG,
│                        #          sub-50ms audio_audition_patch runner
├── audio-sample-forge/  # Phase 3: Symphonia/hound ingest, non-destructive SampleOp recipe chain,
│                        #          STFT spectral-flux slicer, signalsmith-stretch, pitch-core f0/hum-to-MIDI,
│                        #          seamless loop finder, bounce-to-sample
├── audio-synths/        # Phase 4+: primitives/ (4x OS, PolyBLEP/BLAMP, ZDF Ladder, ADAA, DAHDSR, LFO),
│                        #           live_dsp/ (fundsp + stripped headless lapis + mi-plaits-dsp-rs + rustysynth),
│                        #           classic/ (Forge-37, Circuit-Drums, Acid-Diode, FM-6Op, Phase-Warp, Juno-BBD),
│                        #           oddball/ (Phase 8), novel/ (Phase 7 & 9: Hyper-Matrix, Partial-Flock, Eigen-Mesh, Chimera-Splice)
└── audio-clap/          # Phase 5: clack-host scanner, param JSON schema extractor, state blob, offline wrapper
```

> **Reconciliation vs Master Index (`audio-bridge`):** Do **NOT** create a duplicate `rmcp` MCP binary or second HTTP server. Fold the thin bridge directly into our existing `imaginarium-core` (project persistence/library bridge), `imaginarium-mcp` (tools + dispatch + local/remote backend), `imaginarium-server` (Axum routes + `/ws/audio`), and `imaginarium-cli` (`imaginarium forge ...`). One binary, one `TokenGate`, one `--proxy` path!

---

## 2. Verified Crate & GitHub Matrix (Live Audit 2026-12-14)

Every external crate referenced across the Audio Forge specs was verified live against `crates.io` and GitHub:

| Planned Role | Spec Name | Verified Crate / Source | Version | License | Phase | Audit Notes |
|---|---|---|---|---|---|---|
| WAV read/write | `hound` | `hound` (crates.io) | `3.5.1` | `Apache-2.0` | P1 | Zero-MPL deterministic 48 kHz stereo WAV/f32 I/O |
| Universal decode | `Symphonia` | `symphonia` (crates.io) | `0.6.1` | `MPL-2.0` | P1/P3 | Scoped exception in `deny.toml`; OR `hound`+`claxon` (`0.4.3`)+`lewton` (`0.10.2`) for zero-MPL |
| Sample rate conv | `rubato` | `rubato` (crates.io) | `5.1.1` | `MIT OR Apache-2.0` | P1 | Clean resampling of 44.1/96 kHz assets → 48 kHz |
| MIDI I/O | `midly` | `midly` (crates.io) | `0.5.3` | `Unlicense` | P1 | `.mid` import/export |
| LUFS / True Peak | `ebur128-stream` | `ebur128-stream` (crates.io) | `0.2.0` | `MIT OR Apache-2.0` | P2 | Pure Rust, zero-alloc BS.1770-4 + 4× True Peak |
| FFT / STFT | `realfft` + `rustfft` | `realfft` / `rustfft` | `3.5.1` / `6.4.1` | `MIT` / `MIT OR Apache-2.0` | P2 | 7-band mix HUD, clash detector, STFT transient slicer |
| Spectrogram PNG | `png` | `png` (crates.io) | `0.18.1` | `MIT OR Apache-2.0` | P2 | Compact vision-LLM spectrogram image export |
| Time/pitch warp | `signalsmith-stretch-rs` *(404!)* | **`signalsmith-stretch`** (crates.io) | `0.1.3` | `MIT` | P3 | **Name corrected!** Repo is `colinmarc/signalsmith-stretch-rs`, crate is `signalsmith-stretch` |
| Pitch / Hum-to-MIDI | `pitch-core` | `pitch-core` (crates.io) | `0.1.1` | `MIT OR Apache-2.0` | P3 | Keep `default-features = false` — **NEVER enable `pesto`** (LGPL weights!) |
| Algebraic DSP & FX | `fundsp` | `fundsp` (crates.io) | `0.23.0` | `MIT OR Apache-2.0` | P4 | Filters, reverbs, waveshapers, composable FX |
| Live DSP script eval | `lapis` *(0.0.0 placeholder!)* | **Vendor headless eval** from `tomara-x/lapis` | GitHub | `Apache-2.0` | P4 | **Gotcha caught!** `lapis` on crates.io is `0.0.0`; strip GUI from `tomara-x/lapis` |
| 24-engine macro synth | `mi-plaits-dsp-rs` *(not on crates.io)* | `git = "https://github.com/sourcebox/mi-plaits-dsp-rs"` | pinned rev | `MIT` | P4 | Verified active Nov 2026; allowed in `deny.toml` `allow-git` |
| SoundFont `.sf2` | `rustysynth` | `rustysynth` (crates.io) | `1.3.8` | `MIT` | P4 | Pure-Rust `.sf2` playback |
| CLAP plugin host | `clack-host` | `clack-host` + `clack-extensions` | `0.2.0` | `MIT OR Apache-2.0` | P5 | Offline block host + JSON param schema discovery |
| Live audio I/O | `cpal` | `cpal` (crates.io) | `0.18.2` | `Apache-2.0` | P6 | Optional desktop preview & local hardware mic (feature-gated!) |
| Parallel evolution | `rayon` | `rayon` (crates.io) | `1.12.0` | `MIT OR Apache-2.0` | P7 | Powers `audio_evolve_instrument` (`Hyper-Matrix`) |
| Vocal / WDF oddballs | `chimera-vocal-synth` / `libmksim` *(404!)* | **Verify/clean-room in Phase 8** | TBD | MIT/Apache-2.0 | P8 | Not on crates.io; do not block Phases 1–7! |
| MCP server | `rmcp` | **SKIP — reuse `imaginarium-mcp`** | internal | `MIT OR Apache-2.0` | P1 | Existing zero-dep JSON-RPC server already handles stdio + proxy + Antigravity handshake |

---

## 3. Exact Integration Seams in `Imaginarium-RS`

### 3.1 Storage & Zero-Copy Ref-Audio Bridge (`Library` + `JobStore`)
- **Project Persistence:** Store Audio Forge projects under `{data_home}/audio-forge/projects/{project_id}/` containing:
  - `project.json` (canonical `AudioProject` state)
  - `checkpoints/{checkpoint_id}.json` (atomic rollback snapshots)
  - `samples/` (raw immutable Sample Forge uploads/mic takes)
  - `events.jsonl` (append-only `DuplexEvent` + command audit log)
- **Zero-Copy Media Library Integration (Huge Win!):**
  - Every `audio_render_range`, `audio_audition_patch`, or stem export encodes deterministic 48 kHz WAV bytes via `hound` and imports directly via **`Library::import_bytes(&store, &wav_bytes, filename, note, None, None)`**!
  - That returns a standard **`library:{job_id}`** (`JobResult`) that plugs **immediately with zero glue** into:
    1. **`imaginarium_review_create`** — one-click big-speaker audition in the **LAN Screening Room** (including our brand-new A/B compare & live SSE chime!)
    2. **`imaginarium_video_generate`** (`reference_audios` for `FastH3-Omni` / `MiniMax-H3` Ref2VA & Lip-Sync!)
    3. **`imaginarium_craft_video`** (`music` bed & `audio_tracks` stems!)
    4. **`imaginarium_analyze_audio`** (3-Stage Hybrid Musical Engine!)
    5. **`imaginarium_music_generate`** (ref-audio conditioning for open audio models!)
  - Sample Forge `sample_ingest` equally accepts any existing `library:{job_id}` audio/video asset (e.g., chopping a Suno, MiniMax-Music3, ACE Music Flash, or Stable Audio 3 take right inside Audio Forge!).

### 3.2 MCP, CLI & HTTP/WebSocket Seams
1. **MCP (`crates/imaginarium-mcp`):**
   - Add Audio Forge tools cleanly alongside the existing 24 tools in `tools.rs`, `dispatch.rs`, and `backend.rs` (`LocalBackend` runs `audio-core` directly against `{data_home}/audio-forge/`; `RemoteBackend` proxies to `/v1/audio-forge/...`).
   - Keep tool names crisp and discoverable (`imaginarium_forge_*` or `audio_*` — canonical prefix **`imaginarium_forge_*`** for full consistency with `imaginarium_craft_*`, `imaginarium_video_*`, `imaginarium_review_*`, documenting short aliases in skills!):
     - Phase 1: `imaginarium_forge_project` (create/get/list), `imaginarium_forge_command` (single or batch `Vec<AudioCommand>` — keeps MCP schema super compact while exposing 100% of the command bus!), `imaginarium_forge_checkpoint` (create/rollback/list), `imaginarium_forge_render` (render range + optional stems → `library:{job_id}`), `imaginarium_forge_events` (drain unread `DuplexEvent` inbox!).
     - Phase 2+: `imaginarium_forge_analyze`, `imaginarium_forge_audition`, `imaginarium_forge_sample_*`, `imaginarium_forge_evolve`.
   - *Why `imaginarium_forge_command` + focused helpers beats 40 separate MCP tools:* Prevents tool-list token bloat on smaller local ApexOS models (Qwen 27B) while preserving 100% full-duplex parity with CLI, HTTP, and Vue!
2. **CLI (`crates/imaginarium-cli/src/main.rs`):**
   - Add `Commands::Forge(ForgeCmd)`:
     - `imaginarium forge new <name> [--bpm 128] [--key "F# minor"] [--seed 42] [--json]`
     - `imaginarium forge state <project_id> [--json]`
     - `imaginarium forge cmd <project_id> <cmd_json_or_file> [--json]`
     - `imaginarium forge render <project_id> [--bars 1..5] [--stems] [--export out.wav] [--json]`
     - `imaginarium forge midi-import / midi-export ...`
3. **HTTP & WebSockets (`crates/imaginarium-server`):**
   - Enable `axum = { version = "0.8", features = ["ws"] }` in workspace `Cargo.toml`.
   - Routes under `/v1/audio-forge/*`:
     - `GET /v1/audio-forge/projects` (`Read`)
     - `POST /v1/audio-forge/projects` (`Write`)
     - `GET /v1/audio-forge/projects/{id}` (`Read`)
     - `POST /v1/audio-forge/projects/{id}/commands` (`Write` — dispatches `AudioCommand`, broadcasts `StateDelta` + `DuplexEvent`)
     - `POST /v1/audio-forge/projects/{id}/render` (`Write` — renders WAV/stems into `library:{job_id}`)
     - `GET /v1/audio-forge/projects/{id}/events` (`Read` — unread `DuplexEvent` inbox)
     - `GET /ws/audio/{id}` (`Write` via `?token=` query auth, matching `/v1/reviews/events` pattern — live bidirectional `AudioCommand` + `StateDelta` + `AgentActivity` + `LiveTelemetryFrame`!).

### 3.3 Vue Frontend Seam (`ui-web/`)
- `ui-web/` is a zero-Pinia, zero-Vue-Router Vue 3.5 + Vite SPA (`766 ms` build!) embedded via `rust-embed` into `imaginarium-server`.
- **Mount point (Phase 6):**
  - Add one new top-level tab in `ui-web/src/App.vue`: `{ id: 'forge', icon: '🎛', label: 'Audio Forge' }`.
  - Create `ui-web/src/components/ForgeShell.vue` (mirroring `CraftShell.vue`'s clean sub-tab layout) hosting the 4 sub-views:
    1. `ForgeTracker.vue` (Hybrid Tracker / Arrangement + `LockMode` pin toggles)
    2. `ForgeRack.vue` (Auto-generated `InstrumentManifest` knob/slider/macro rack + live DSP script pane)
    3. `ForgeSampleLab.vue` (HTML5 Canvas waveform, trim/slice handles, Mic Record → WAV upload)
    4. `ForgeMixHud.vue` (7-band meter bridge from `LiveTelemetryFrame`, LUFS/True Peak, clash diagnostics, checkpoint A/B switcher, **Send to Screening Room / Video Pipeline** button)
  - Shared state lives in a tiny zero-dep composable `ui-web/src/forgeState.js` wrapping `/ws/audio/{id}` + `api.js`.

---

## 4. Reserved Mk1 → Mk2 Telemetry Contract (Included in Phase 1 `audio-core`)

Per `SUPPORT_FILES-INDEX-PATCH.md`, `crates/audio-core/src/telemetry.rs` defines these lightweight, read-only structs in **Phase 1** so Vue Mix HUD consumes them in Mk1 and Mk2 (`docs/audio-forge/VISUAL_FORGE_TRAILING_PLAN.md`) plugs in with zero refactoring:

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveTelemetryFrame {
    pub project_id: String,
    pub beat_pos: f64,
    pub bpm: f64,
    pub master_peak_db: [f32; 2],
    pub master_bands_7: [f32; 7],
    pub track_envelopes: BTreeMap<String, f32>,
    pub synth_probes: BTreeMap<String, Vec<f32>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lookahead: Option<LookaheadCue>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LookaheadCue {
    pub beats_to_next_section: f64,
    pub next_section_energy_delta: f32,
    pub upcoming_onsets_ms: Vec<f32>,
}
```

---

## 5. Phase 1 Atomic Implementation Plan (`feat/audio-forge-phase1`)

Execute as clean, verifiable slices inside **Phase 1** — each passing `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace`:

1. **Slice 1A — `crates/audio-core` Schema, Command Bus & Persistence:**
   - Bump workspace `rust-version = "1.85"`, add `hound`, `midly`, `rubato` to workspace deps, create `crates/audio-core`.
   - Implement `AudioProject`, `TempoPoint`, `Pattern`, `NoteEvent`, `NoteExpression`, `AutomationPoint`, `Track`, `Bus`, `SoundSource` (starting with `Sampler`, `SlicedKit`, `BuiltInSynth` placeholder), `AudioCommand`, `LockMode` (`Unlocked` / `SoftGuard` / `HardLock`), `DuplexEvent`, `Checkpoint` (create/rollback/diff), and deterministic seeded RNG `event_seed(project_seed, bar, track_id, event_idx)`.
   - Implement canonical `UniversalSynth` trait + `InstrumentManifest` + `ControlValue` + `ProbeSpec` + reserved `LiveTelemetryFrame` & `LookaheadCue`.
   - Unit tests: LockMode enforcement (`HardLock` rejects agent writes with `DuplexEvent::LockRejected`; `SoftGuard` emits warning), checkpoint round-trip & rollback, deterministic seed reproducibility.
2. **Slice 1B — Deterministic 48 kHz Offline Renderer, Polyphonic Sampler & MIDI I/O:**
   - Pure-Rust 48 kHz stereo `f32` block renderer (`BLOCK_SIZE = 256`, zero allocation inside `process_block()`).
   - Polyphonic WAV sampler (48 kHz native + `rubato` auto-resampling for 44.1/96 kHz WAVs, cubic pitch interpolation, ADSR envelope, `OneShot` & `SustainedLoop`, `SlicedKit` choke groups), track gain/pan/mute/solo, bus summing, soft-clip safety limiter (zero `NaN`/`Inf`).
   - `midly` `.mid` import → `Pattern` and `Pattern` → `.mid` export.
   - Unit tests: Bit-identical double render (`sha256(render1) == sha256(render2)`), zero `NaN`/`Inf`, exact beat/duration alignment, `.mid` round-trip.
3. **Slice 1C — `Imaginarium-RS` Wiring (Library Export + MCP + CLI + HTTP):**
   - Wire `audio-core` into `imaginarium-core` (exporting rendered WAV + stems directly via `Library::import_bytes` → `library:{job_id}`), `imaginarium-mcp` (`imaginarium_forge_project`, `imaginarium_forge_command`, `imaginarium_forge_checkpoint`, `imaginarium_forge_render`, `imaginarium_forge_events`), `imaginarium-cli` (`imaginarium forge new|state|cmd|render|midi-import|midi-export`), and `imaginarium-server` (`/v1/audio-forge/*`).
   - **Phase 1 Exit Gate E2E Test:** Agent creates a 4-bar multi-track sample beat via MCP/CLI, commits a checkpoint, modifies a pattern, rolls back and compares, renders bit-identical WAV + stems directly into `library:{job_id}`, and optionally posts it straight into the LAN Screening Room!
