# Imaginarium-RS — Failure-Earned Gotchas & Invariants Ledger

> **Rule:** Grep this file for your subsystem **before** editing code or running media production batches. Whenever a live bug, subtle upstream API quirk, DSP/GPU trap, or OS edge case burns us, append a bold-lead **"don't do X"** bullet here in the **same PR**.

---

## 1. MCP Stdio, Subprocesses & Release Binaries

- **Don't spawn `ffmpeg` (or any child process) without `-nostdin` AND `.stdin(Stdio::null())`:** `std::process::Command::output()` pipes `stdout`/`stderr` while **inheriting parent `stdin` (FD 0)**. Inside `imaginarium-mcp` (NDJSON over stdio), `ffmpeg` without `-nostdin` polls FD 0 for interactive hotkeys (`q`, `?`, `+`) and steals bytes directly off the MCP JSON-RPC pipe.
- **Don't write logs or `println!` to `stdout` in any library or MCP crate:** `stdout` is strictly reserved for newline-delimited JSON-RPC 2.0 frames. Route all `tracing` subscribers to `stderr`.
- **Don't block on `child.wait()` / `try_wait()` before draining piped `stdout`/`stderr`:** Piping raw RGBA frames into `ffmpeg` while `stderr` is `Stdio::piped()` (or probing a VST3 plugin whose `state_b64` JSON exceeds the 64 KB Linux pipe buffer) deadlocks as soon as the child's pipe fills. Always drain child pipes concurrently on reader threads/tasks and ensure kill-on-drop cleanup.
- **Don't call `std::env::set_var` inside `#[tokio::main]`:** Mutating POSIX environment variables after Tokio worker threads have spawned is data-race UB (and a hard error in Rust 2024). Pass explicit config/data-home overrides through `Config` constructors instead.
- **Don't forget to rebuild `ui-web/dist` AND `--release` binaries after edits:** `imaginarium-server` embeds `ui-web/dist` via `rust-embed` at compile time, `~/.gemini/config/mcp_config.json` executes `target/release/imaginarium mcp`, and `imaginarium.service` runs `/usr/local/bin/imaginarium`. Run `./scripts/install-local.sh` so live callers don't hit stale binaries.

---

## 2. SQLite, Spend Gate & Multi-Provider Wire Quirks

- **Don't open SQLite without `WAL` + `busy_timeout` + `0600` file mode:** CLI, MCP, and `imaginarium serve` share `imaginarium.db` and `tokens.db` across OS processes; default `DELETE` journal + `0ms` busy timeout causes immediate `SQLITE_BUSY` failures.
- **Don't use bare `?` after inserting a `Running` job row, and don't mark poll timeouts `Failed` or `ok: true`:** Once a `Running` row exists in SQLite, every pre-submit or post-response failure must route through `fail_job_err` (or `Done` + `ok: false` + `error_type: "download"` when `upstream_url` succeeded). Persist `upstream_request_id` to SQLite *immediately* before entering any poll loop, and keep poll timeouts in `Running` + `ok: false` + `error_type: "timeout"` so paid renders are never abandoned.
- **Don't concatenate Gemini 3.8 / 4 `candidates[0].content.parts` without skipping `thought: true`:** Thinking models emit `{"thought": true, "text": "..."}` reasoning blocks ahead of structured JSON outputs (`audio_semantic.rs`, `video_qa.rs`). Always filter `!part["thought"].as_bool().unwrap_or(false)`.
- **Don't send `negative_prompt` to Lightricks `LTX-2.5` (`LTX2DistilledOneStagePipeline`):** Distilled LTX-2.5 uses `guidance_scale = 1.0` positive-only conditioning; sending `negative_prompt` triggers an upstream HTTP 500 `ValueError`.
- **Don't exceed xAI resolution / V2V guardrails:** On `grok-imagine-video-1.5`, `1080p` is **solo T2V/I2V only** (attaching `reference_images`, `reference_audios`, `last_frame`, or `keyframes` requires `<= 720p`). `video_edit` (V2V) requires legacy `model: "video"` and input clips `<= 8.4s`.
- **Don't pass transparent RGBA base images with Nano Banana 3 binary masks:** NB3 pixel-locked hard binary masks require an **opaque `rgb24`** base image (`white > 127` = edit, `black <= 127` = preserve).
- **Don't pass bare prose prompts to self-hosted `vLLM-Omni` MiniMax H3 `Ref2VA`:** `Qwen3-VL` never hears raw `<Audio N>` waveforms — always include the full `H3-Context-IR` block (`retention_analysis: <Audio 1>: fully_copy` + verbatim lyrics inside `<d>[English] ...</d>`, `<Video 1>: attribute_transfer` for Blender clay guides, and `WARDROBE_UPPER` without `boots`/`shoes` on waist-up booth shots).
- **Don't send full-track WAVs as `lyria-4` `reference_audio` or `audioWeight > 0.85` on Suno covers:** Slice Audio Forge seeds to a `15–25s` 192 kbps MP3 of the peak groove for `lyria-4` (avoids payload bloat and false-positive `HTTP 400 recitation` errors), and keep Suno `upload_cover` `audioWeight <= 0.85` (`0.90+` hits catalog fingerprint rejection).

---

## 3. Audio Forge Mk2, DSP & CLAP/VST3 Plugins

- **Don't call Linux VST3 `ModuleExit()` before dropping all COM pointers (`ComPtr<IPluginFactory>`, `IComponent`, `IEditController`, `IAudioProcessor`):** `ModuleExit()` destroys module-global singletons and allocators; dropping a `ComPtr` afterward calls `release()` through a freed vtable (UAF). Always drop all COM pointers first, then call `ModuleExit()`, then drop `libloading::Library` (`dlclose`).
- **Don't migrate VST3 `IComponent` / `IEditController` across threads or assume 2-channel single-bus layouts:** Keep VST3 instances pinned to a single worker thread (like `ClapSynthHost`), negotiate stereo via `setBusArrangements`, and size channel buffer arrays dynamically from `getBusInfo`.
- **Don't allow non-finite floats (`NaN` / `Inf`) into synth/filter state or JSON project files:** In Rust, `f32::NAN.clamp(lo, hi)` returns **`NaN`** (and `x.clamp(NaN, NaN)` **panics**!), while `serde_json` serializes `NaN`/`Inf` as `null`, permanently breaking `project.json` deserialization on reload. Always guard `.is_finite()` at parameter/script/OSC boundaries and inside IIR/ZDF filter feedback loops.
- **Don't double-apply pitch-ratio or equal-power gain on `unison_voice_spread`:** `primitives::drift::unison_voice_spread` *already* returns `(pitch_ratio, pan_l_norm, pan_r_norm)` with `2^(cents/1200)` and `1/sqrt(voices)` baked in.
- **Don't allocate on per-sample DSP loops or forget `libclang-dev` on ARM64 / Pi builds:** `UniversalSynth::process_block` must remain allocation-free. When compiling on Raspberry Pi OS / minimal Debian, install `libclang-dev` (required by `signalsmith-stretch`'s `bindgen` `build.rs`).

---

## 4. Visual Forge Mk2 (`wgpu 30`), Craft, Blender & Browser Studio+

- **Don't split `wgpu 30`, `naga 30`, and `vello 0.12` versions or leave `wgpu` default error panics uncaught:** `vello 0.12.1` pins `wgpu 30.0`; register `device.on_uncaptured_error` and finite `device.poll` timeouts so bad user WGSL never poisons `SHARED_GPU` or hangs software `llvmpipe`.
- **Don't rely on optional shader `* u_gain()` or `t - 1` frame deltas alone for ITU-R BT.1702 flash safety:** Enforce photosensitivity clamping post-compositor (across both headless renders and live `visualEngine.js` browser stages) and track turning-point extrema so 3.5–4 Hz multi-frame ramps cannot slip under per-frame delta thresholds.
- **Don't confuse WGSL `%` with GLSL `mod(x, y)` or multiply `atan2` by non-integers:** WGSL `%` is truncated remainder (negative UVs mirror across `0`; use `fract()` or Euclidean `x - y * floor(x / y)`), and multiplying `atan2(p.y, p.x)` by non-integers creates a hard horizontal seam at `-π/+π`. Note `wgpu` screen `uv.y` runs `0.0` top -> `1.0` bottom.
- **Don't run headless Blender renders in parallel or launch Chromium without `--user-data-dir`:** Parallel `blender --background` processes thrash CPU/iGPU and hit 240s timeouts (always serialize via `BLENDER_LOCK`, using `workbench` for `motion_guide`). Headless Chromium in `svg_render.rs` MUST use an isolated `TempDir` `--user-data-dir` + `--proxy-bypass-list=<-loopback>` + CDP `Fetch.enable` aborting non-`about:blank`/`data:` URLs so it never collides with desktop Chromium's `SingletonLock` or reads `file://` / loopback URLs.
- **Don't use `transition.kind = "dissolve"` or non-zero `in_s` on lip-sync clips in `craft_video`:** FFmpeg's `xfade=dissolve` is a noisy pixel-stipple dither — use `"fade"`, `"dip_black"`, `"cut"`, or intentional rhythmic pixel `xfade`s (`zoomin`, `pixelize`, `radial`, `hblur`), and always keep `in_s: 0.0` on lip-sync / `Ref2VA` clips so mouth sync stays at `0.000s` drift. Pre-crop `16:9` / `1536×672` H3 clips edge-to-edge before assembling onto `21:9` (`1456×624`) timelines (`craft_video` pads rather than crops).
- **Don't serve `.svg` inline without `Content-Security-Policy: sandbox` or leak browser `AudioContext`s:** Top-level navigation to `/v1/library/{id}/content` on `image/svg+xml` executes `<script>` same-origin unless sandboxed. In Vue components, always `.close()` temporary Web Audio `AudioContext`s, stop mic `MediaStreamTrack`s, and cancel WebGPU/RAF loops on `onUnmounted` (Chromium caps tabs at ~6 active `AudioContext`s).
- **Don't accept bare host paths, arbitrary upload/plugin extensions, or unconfined SFZ `sample=` paths over HTTP/WS:** Every HTTP/WS media route must enforce `G1` (`library:{job_id}[#n]`), `library::import_bytes` must enforce `SAFE_IMPORT_EXTS`, `sfz.rs` must verify canonical containment inside `base_dir`, and external `.clap`/`.vst3` loading must stay behind `TokenScope::Admin` confined to system plugin directories.
- **Don't skip `Host`/`Origin` guards on `--allow-localhost-no-auth` or allow unrestricted UDP/HTTP egress:** Loopback HTTP and WS routes must reject DNS-rebinding `Host` headers and cross-origin browser `Origin`/`Sec-Fetch-Site` frames (CSWSH/CSRF), `visual-io` OSC/DMX targets must pass `resolve_lan_udp_target` (LAN/loopback/sACN multicast only), and external media fetches must use `fetch_safe_external_media_url` (`redirect::Policy::none()` + private/metadata IP block).
