---
description: "Project operating charter for Imaginarium-RS — 12-crate pure MIT/Apache-2.0 architecture, dual workstation data roots, locked D1-D14 invariants, verification gate, exo-brain protocol, and self-evolutionary hygiene."
---

# GEMINI.md — Imaginarium-RS Agent & Developer Guide

> **Agent Identity:** `FORGE` (⚒ — Systems & Forge Core) / `CASTOR` (🎬 — Music & Cinema Production)
> **Repository:** `buckster123/Imaginarium-RS` · **Trunk Branch:** `master`
> **Core Mission:** 100% commercial-safe (`MIT OR Apache-2.0`) pure-Rust multi-provider media studio (33 models), pure-Rust 48 kHz AI DAW (**Audio Forge Mk2**: 21 synths + SFZ, Airwindows/NAM/IR mastering, CLAP/VST3 host, MIR ears), real-time/headless 60 fps GPU VJ & 5-pass AI video bridge (**Visual Forge Mk2**: `wgpu 30` + `naga 30` + `vello 0.12`, ISF v2.0, OSC/Art-Net/sACN/WLED), pure-Rust **Video-Forge** (MiniMax H3 `.safetensors` LoRA surgeon/composer, `5+17k` / `40 Hz` timeline & audio envelope, `O(W*H)` 2D EDT masks, Gemini auto-prompt, `[S_i] ⇄ [B_k]` multi-clip chain & non-cascading Screening Room rerolls), local Blender 5.2 3D & animated SVG craft, 3-tier V-JEPA 2 Video QA, zero-drift `ffmpeg` `craft_video`, and LAN Screening Room across **53 MCP tools**, 117 HTTP/SSE/WS ops, CLI, and embedded Vue 3 Studio+.

Machine-wide rules (`~/.gemini/GEMINI.md`) and modular domain rules (`~/.gemini/config/rules/*.md`) are active in Antigravity (`agy`).

**Read [`docs/CHARTER.md`](docs/CHARTER.md) (`D1`–`D14`) and grep [`docs/gotchas.md`](docs/gotchas.md) for your subsystem before modifying any code.** Amend `docs/CHARTER.md` (dated) whenever a locked decision changes, and append failure-earned **"don't do X"** invariants to `docs/gotchas.md` in the same PR.

Siblings: `../ApexOS-RS` (`agentd` MCP proxy plugin + `:8791` service + native Slint Imagine app) · `../Sonus-RS` (Suno V5.5/V6 track & cover engine) · `../ApexRouter-RS` (`:8888` model router & Vast.ai rig supervisor) · `../CerebroCortex-RS` (67-tool cognitive memory vault) · `../Prefrontal-RS` (`:7320` project garden index).

---

## 1. Architecture & Workstation Topology (12 Pure `MIT OR Apache-2.0` Crates)

```text
crates/
  audio-core/         # Deterministic 48 kHz DAW engine, full-duplex AudioCommand bus, LockMode, sampler, tuning, store
  audio-analyze/      # BS.1770 LUFS/LRA/True Peak, 7-band FFT, pitch/harmonicity, stem clash, spectrogram, 60 Hz telemetry
  audio-sample-forge/ # Sample lab: non-destructive ops, STFT auto-slicer, WSOLA BPM warp, seamless loop, pitch->MIDI, SFZ
  audio-synths/       # 21 native synths (VA, FM, Wavetable-Pro, Plaits, FDTD/Boids/Chaos/Chimera/HyperMatrix, live_dsp) + FX/NAM/IR
  audio-clap/         # Pure-Rust CLAP (`clack-host`) + clean-room MIT VST3 (`vst3 0.3`) host & worker probe
  visual-core/        # Visual DAG, SignalBinding, ITU-R BT.1702 PhotosensitivityGovernor, DuplexCommandBus, store
  visual-engine/      # Headless wgpu 30 + naga 30 + vello 0.12 renderer, ISF v2.0 transpiler, 5-pass video bridge, GPU evolution
  visual-io/          # Pro VJ & room lighting I/O: OSC, Art-Net 4, sACN E1.31, WLED DDP, opt-in ALSA MIDI (`--features midi`)
  imaginarium-core/   # MediaProvider router (xAI, Google, fal.ai, vLLM-Omni, Open Audio, TTS), Video-Forge (H3 LoRA/timeline/envelope/EDT/chain), SQLite jobs/tokens/reviews, craft_video, Blender, SVG, Video QA, HME
  imaginarium-mcp/    # `imaginarium-mcp` — 53-tool NDJSON MCP-over-stdio server (Local + HTTP `--proxy` backends)
  imaginarium-server/ # Axum 0.8 REST/SSE/WS daemon (:8791/:8792, 117 ops) + rust-embed `ui-web/dist` Studio+ & Screening Room
  imaginarium-cli/    # `imaginarium` — clap CLI (`serve`, `mcp`, `image`, `video`, `audio`, `forge`, `visual`, `video-forge`, `craft`, `jobs`, `library`)
ui-web/               # Vue 3 + Vite zero-CDN Studio+, Audio Forge DAW, Visual Forge WebGPU/WebGL2 VJ Deck & LAN Screening Room
openapi/              # `imaginarium-v1.yaml` HTTP API contract
scripts/              # `backup-imaginarium.sh`, `install-local.sh`, Vast.ai bootstrap & V-JEPA 2 / SA3 / Wan-Animate-2 sidecars
.agents/skills/       # Portable progressive-disclosure skills (`imaginarium`, `imaginarium-music-video`, `imaginarium-short-film`)
```

### Two Active Workstation Data Roots (`D11`)
1. **AGY MCP & LAN Dev Screening Room (`0.0.0.0:8792`):** `IMAGINARIUM_HOME=~/.local/share/imaginarium` (`~/.gemini/config/mcp_config.json` executes `target/release/imaginarium mcp`).
2. **Systemd Node Service (`127.0.0.1:8791`, `imaginarium.service`):** `IMAGINARIUM_HOME=/var/lib/imaginarium` (executes `/usr/local/bin/imaginarium serve --bind 127.0.0.1:8791` with `/etc/imaginarium/env`).

---

## 2. Locked Decisions Summary (`docs/CHARTER.md` `D1`–`D14`)

- **Local-First `library:{job_id}` & WAL SQLite Truth (`D1`):** Every asset persists under `YYYY/MM/DD/<ulid>/` + WAL SQLite `imaginarium.db` (`0600`). Never chain ephemeral upstream URLs; always pass `library:{job_id}[#n]`.
- **100% Pure `MIT OR Apache-2.0` Commercial Firewall (`D2`, `D3`):** All 12 workspace crates and `ui-web/` are strictly `MIT OR Apache-2.0` (`deny.toml` enforced in CI; zero GPL/LGPL/AGPL/MPL crates; native Slint UI lives in `../ApexOS-RS`). Models carry explicit 4-tier `LicenseTier` metadata (`apache2`, `indie-safe`, `custom-restricted`, `commercial-api`).
- **Sacred 53-Tool MCP Stdio Contract (`D4`):** Hand-rolled NDJSON JSON-RPC 2.0 (`"2024-11-05"`), `stdout` strictly reserved for JSON-RPC frames (`tracing` -> `stderr`, every spawned `ffmpeg` MUST pass `-nostdin` + `Stdio::null()`), `initialize` + `ping` inside main loop (`server/discover` safe), 1:1 `LocalBackend` & `ProxyBackend` parity.
- **Loopback, LAN & Remote Path Confinement (`D5`, `D6`):** Non-loopback binds fail closed without auth; `--allow-lan-review-no-auth` opens strictly RFC1918 view/decide routes for `/v1/reviews*`; HTTP/WS routes enforce `Host` + `Origin` CSWSH guards, reject bare host filesystem paths (`G1`), and confine H3 `.safetensors` LoRAs strictly to `{IMAGINARIUM_HOME}/loras/`.
- **Keyless `$0` Local Mode & Spend Honesty (`D7`, `D12`):** `imaginarium serve` boots cleanly without cloud keys (`503` on unconfigured cloud routes). Paid poll timeouts stay recoverable (`Running` + `error_type="timeout"`), never fake-failed or fake-succeeded.
- **Full-Duplex Forges, GPU Lock & Safety (`D8`–`D10`):** Audio (`/ws/audio/{id}`) and Visual (`/ws/visual/{id}`) share `LockMode` (`HardLock`/`SoftGuard`); lock `wgpu 30` + `naga 30` + `vello 0.12`; enforce post-compositor ITU-R BT.1702 (`< 3 flashes/s`); serialize headless `blender`; confine external `.clap`/`.vst3` plugins.

---

## 3. House Playbook, Git (`master`) & Merge Authority (`D14`)

1. **Ask Prefrontal first** (`prefrontal` `search` / `colony_status`) before writing utilities that may exist in `~/Projects/`.
2. **Trunk-based PR slices (`master`).** Never commit directly to `master` or stack PRs. Cut one fresh branch (`feat/…`, `fix/…`, `chore/…`, `docs/…`) off `origin/master`, run `./scripts/backup-imaginarium.sh` before DB/daemon migrations, open via `gh pr create`, verify local gates + GitHub Actions CI green, and merge via `gh pr merge --merge --delete-branch` per `D14`. Never commit `notes/*` or secrets.
3. **Spend is gated.** Paid cloud calls and Vast.ai rentals never auto-fire from `cargo test` or unapproved flows. Run `imaginarium_estimate` first and verify Vast.ai teardown (`ACTIVE_INSTANCES: 0`, `$0.00/hr`).

---

## 4. Verification & Binary Sync Gate (Mandatory Before Every PR)

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo clippy -p imaginarium-cli --features midi --all-targets --locked -- -D warnings
cargo test --workspace --locked
cd ui-web && npm run build && git diff --exit-code dist/
./scripts/install-local.sh --check
```

---

## 5. Exo-Brain (`cerebro-cortex`) & On-Demand Docs Map

Boot sessions with `cognitive_bootstrap(query="Imaginarium-RS status ...", agent_id="FORGE", mode="standard")` (`"CASTOR"` for music/cinema runs), capture durable insights via `remember`/`store_procedure`, and checkpoint milestones via `session_save(priority="HIGH", session_type="technical", ...)`.

- **Governance & Audit:** [`docs/CHARTER.md`](docs/CHARTER.md) · [`docs/gotchas.md`](docs/gotchas.md) · [`docs/reviews/2026-12-26-FULL-REVIEW.md`](docs/reviews/2026-12-26-FULL-REVIEW.md) · [`BACKLOG.md`](BACKLOG.md)
- **Architecture & Surfaces:** [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) · [`docs/AGENTS.md`](docs/AGENTS.md) · [`openapi/imaginarium-v1.yaml`](openapi/imaginarium-v1.yaml)
- **Audio, Visual, Licensing & Security:** [`docs/AUDIO_FORGE.md`](docs/AUDIO_FORGE.md) · [`docs/VISUAL_FORGE.md`](docs/VISUAL_FORGE.md) · [`docs/LICENSING.md`](docs/LICENSING.md) · [`SECURITY.md`](SECURITY.md) · [`docs/MULTI_NODE.md`](docs/MULTI_NODE.md) · [`docs/APEXOS_IMAGINARIUM.md`](docs/APEXOS_IMAGINARIUM.md)
- **Production Skills:** [`.agents/skills/imaginarium/SKILL.md`](.agents/skills/imaginarium/SKILL.md) · [`.agents/skills/imaginarium-music-video/SKILL.md`](.agents/skills/imaginarium-music-video/SKILL.md) · [`.agents/skills/imaginarium-short-film/SKILL.md`](.agents/skills/imaginarium-short-film/SKILL.md)

---

## 6. Self-Evolutionary Charter Loop (Unprompted)

Keep `GEMINI.md` under **~170 lines / 12 KB** (zero session logs, commit SHAs, or secrets). Whenever crates, ports, locked decisions, MCP tool counts, or hard-won invariants change, update `docs/CHARTER.md`, `docs/gotchas.md`, and this file in the **same PR**.
