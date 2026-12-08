# Imaginarium-RS — Backlog

**Updated: 2026-12-09** (PRs #21 xAI Dec 2026 parity, #22 pure-Rust music-video toolkit + transitions + uniform `yuv420p` fix, #23 `MediaProvider` trait + Google Gemini Interactions adapter, #24 Dec 2026 docs/OpenAPI refresh, #25 portable agent skills, #26 **Gemini Nano Banana 3** core + power tools live-verified, #27 RGBA `image_overlays` + Studio+ NB3 Web UI + docs/skills). Previous full-tree rematch: **2026-08-17** (`docs/audit/2026-08-17-codebase-audit.md`). Original source: 2026-07-28 pre-integration audit (`SECURITY.md`). **This file is the current ledger.**

Provenance: **[confirmed]** traced to current code · **[swarm]** audit-verified.

---

## Closed — Dec 2026 upgrade (#21, #22, #23)

- [x] **xAI Dec 2026 API parity (#21)** — `grok-imagine-video-1.5-lite` ($0.02/$0.03/$0.14 per s), Video 1.5 `last_frame` + up to 4 `keyframes` (1/3s grid collision validation), freely combinable `image` + `last_frame` + `keyframes` + 14 `reference_images` + 3 preset voices, `21:9` & `5:2` cinema aspect ratios, Image 2.0 `1.5k` + 5 edit refs, retirement note on `grok-imagine-image-quality`.
- [x] **MCP handshake & proxy parity (#21)** — `initialize` & `ping` inside main loop with `initialized: bool` guard (Antigravity CLI `server/discover` fallback + re-init safe); **MCP-05** `voice_id`/`voice` proxy parity in `VideoGenBody`.
- [x] **Pure-Rust music-video toolkit (#22)** — `audio_analysis.rs` (`ffmpeg` mono 22.05 kHz PCM → radix-2 FFT spectral-flux onset, BPM, 4/4 downbeats, RMS energy, structural sections, beat-locked 1–15s `suggested_shots` + Video 1.5 keyframes), `craft_video::extract_frame` (`first`/`last`/`timestamp_s` lossless PNG → `library:{job_id}`), CLI `library import` + MCP `imaginarium_import_media` / `imaginarium_analyze_audio` / `imaginarium_extract_frame`, HTTP `POST /v1/audio/analyze` (`Read`) + `POST /v1/videos/extract-frame` (`Write`).
- [x] **Craft v1.1 transitions & broadcast polish (#22)** — `MAX_SEGMENTS` raised 48 → 96; optional per-segment `transition: { kind, dur_s }` (`cut`, zero-overlap `dip_black` / `flash_white`, allowlisted ffmpeg `xfade` in bounded 12-clip batches with normalized `settb=AVTB,fps=…,setsar=1,format=yuv420p`, probed durations, and locked `-pix_fmt yuv420p -profile:v high` preventing `fade=c=white` `yuv444p` promotion).
- [x] **Multi-provider `MediaProvider` trait + Google Gemini Interactions (#23)** — `provider.rs` (`MediaProvider` + lazy `ProviderRouter`), `google.rs` (`gemini-nano-banana-2.1`, `gemini-3.1-flash-lite-image`, `gemini-3-pro-image`, `gemini-omni-1.2-flash`), `[google]` config block, live provider status on `/v1/models` & `imaginarium_models`.
- [x] **End-to-end production dogfood** — Full 3m 26s `21:9` anamorphic music video (*Ghost in the Copper*, 27 beat-locked shots, hybrid `1.5` + `1.5-lite`, EBU R128 mastered, `~$17` total) + 5m 07s CASTOR Single #2 (*Static Into Skin*, 30 shots, Video 1.5 `image→last_frame` morphs).
- [x] **Gemini Nano Banana 3 full integration (#26, #27 — LIVE-VERIFIED)** — `gemini-nano-banana-3` (`nb3` / default `nano-banana`) with true RGBA `background: "transparent"`, pixel-locked hard binary `mask`, prompt-driven multi-layer `image decompose`, editable layered `output_format: "svg"` (`00.svg` live `<text>` + `01.png` preview), direct `image upscale` (`2k`/`4k`/`8k`, alpha-preserving), `thinking_level`, Google Search grounding, stateful `continue_job`, extreme ARs (`1:4`/`4:1`/`1:8`/`8:1`), resolution-tiered pricing (`$0.034`–`$0.269`), 16 MCP tools, HTTP `/v1/images/{decompose,upscale}`, `craft_video` master-clock transparent RGBA `image_overlays` (with 2.5D parallax `x_end`/`y_end` & alpha fades), and upgraded Studio+ Vue 3 UI (all 11 models, real binary mask export from `ImageCraft`, multi-asset layer/SVG checkerboard viewer with `?i=` and `library:{id}#n` chaining).

---

## Next (queued)

1. **Honesty leftovers** — video `Running` after media-read fail (CORE-02);
   library walk stray/non-dir abort (CORE-01); daily spend reservation (CORE-03);
   `error_type` on MCP/HTTP 400 (MCP-04 / SEC-02).
2. **Studio U1 polish** — JobBoard prompt projection (UI-03); toast `ok=false` (UI-04);
   VideoCraft timeline transitions & `image_overlays` visual editor.
3. **MCP / CLI parity** — UTF-8 frame guard; HTTP `model:auto` on edit/extend (MCP-06);
   CLI `--model auto` (CLI-01).
4. **Provider expansion** — add `fal.ai` / self-hosted `ComfyUI` / vocal-stem lip-sync provider behind `MediaProvider`.
5. **CI honesty** — slint build; dist dirty-gate; httpmock + axum oneshot.

---

## Closed — July gating / honesty (code in tree)

- [x] **G1** Remote media gate (`MediaRef::from_remote_input` + `media_from_node_input`).
- [x] **G2** Safe asset-id on `/v1/library/{id}/content` (no `..` / traversal).
- [x] **G3** Localhost bypass uses `ConnectInfo` loopback; fail-closed.
- [x] **G4** `drawtext` uses `'\''` + 32-caption cap.
- [x] **S1** No `CORS Any` on `/v1/*`.
- [x] **S2** Trace spans are method+path only (no `?token=`).
- [x] **B1** Video poll timeout stays `Running` + `error_type=timeout` (re-pollable).
- [x] **B2** MCP / CLI tracing on stderr.
- [x] **B3** Empty 2xx → parse fail, not silent `ok=true`.
- [x] **B4** Image post-response failures `fail_job_err`; video dir/prompt too.
      *2026-08-17: video **media-read after upsert** still strands — see Still open / CORE-02. Image path stays closed.*
- [x] **B5** `auto_download` miss → `Done` + `ok=false` + `error_type=download`.
- [x] **B6** Terminal upsert not clobbered by stale `running`.
- [x] **C1** Brief/OpenAPI trimmed to shipped routes (SSE / library CRUD still absent — by design).
- [x] **C2** Import 40 MB decoded / 64 MB body — numbers aligned; size estimated **before** decode.
- [x] **C3** Token redaction matches S2.
- [x] **C4** `POST /wait` is 200 terminal / 404 unknown / 502 upstream.
- [x] **C5** HTTP `model:"auto"` via `parse_model_selector`.
      *2026-08-17: **generate + image** only. Video edit/extend HTTP still `ModelId::parse` — see Still open / MCP-06.*
- [x] **C6a** Optional `[limits] max_usd_per_job` / `max_usd_per_day` (omit or 0 = off).
- [x] **C6b / §11** Per-token paid-request token bucket (`paid_rpm` default 30,
      `paid_burst` 10; `0` = off). Minted token / node env / local CLI-MCP.

## Closed — Aug 12 slices a–d

- [x] **Image 2.0 roster** — `grok-imagine-image-2.0`, `quality=low|medium`, $0.04.
- [x] **Video 1.5 roster** — T2V/I2V/R2V (not I2V-only); 1080p T2V/I2V; R2V 720p;
      `reference_audios` preset `voice_id` (max 3). Generate default = 1.5.
- [x] **GET `/v1/jobs/{id}` polls** `video_status_once` (HTTP + MCP proxy `no_wait`).
- [x] **`content_url`** set when a local file landed (`?i=N` for batches).
- [x] **Image transport** failures mark `Failed` (never stranded `Running`).
- [x] **Craft caps** — canvas 4096/edge, 48 segs, still/card 30s, master 20 min;
      ffmpeg killed at 5 min; clip `-t` is output duration; `out_s` clamped.
- [x] **MCP typed args** — string-typed `n`/`duration`/`no_wait` rejected.
- [x] **`imaginarium mcp` honors `--config` / `--data-home`.**
      *Standalone `imaginarium-mcp` binary still ignores them (CLI-05).*
- [x] **MCP `tools/call` is spawned** — `ping` / `tools/list` not blocked by a wait.
- [x] **Craft cache** — length-prefixed captions; prune mutex + keep-set + touch hits.

---

## Still open

Track-it and rematch leftovers. Not blockers for LAN loopback.

### Honesty (Wave 1)

- [ ] **CORE-02** Video generate/edit/extend media-read after upsert uses `?` — missing `library:` leaves `Running`. `client.rs`
- [ ] **CORE-01** Library walk: non-dir under `YYYY/` / `YYYY/MM/` aborts lookup; fallback nth-media + video-first `00.mp4` can hide `00.png`. `library.rs`
- [ ] **CORE-03** Daily USD cap does not reserve in-flight `usage`; check-then-act. `client.rs` / `jobs.rs`
- [ ] **MCP-04 / SEC-02** Spend / invalid_mode: MCP `-32000` and HTTP `{ok:false,error}` omit `error_type`. `dispatch.rs` / `routes.rs`

### Studio U1 (Wave 2)

- [ ] Web studio adoption: `assetSrc` uses `?i=`; chain loads use `library:` refs;
      JobBoard shows projected prompt. *2026-08-17: still open (UI-01/02/03). Plus toast `ok=false` (UI-04).*

### MCP / CLI (Wave 3)

- [x] MCP `initialize` / `ping` loop & re-init handshake guard. `mcp/lib.rs`
- [ ] One invalid UTF-8 byte on stdin kills the MCP session. `mcp/transport.rs`
- [ ] Oversized MCP frame answered with a null-id error. `mcp/transport.rs`
- [x] **MCP-05** Proxy accepts `voice_id` / `voice` shorthand in `VideoGenBody`. `routes.rs`
- [ ] **MCP-06** HTTP video edit/extend reject `model:"auto"`. `routes.rs`
- [ ] **CLI-01** `imaginarium --model auto` is `unknown model`. `cli/main.rs`

### Parked (not Wave 1–3)

- [ ] MCP `job_wait` on craft: local errors, proxy returns current row. `backend.rs`
- [ ] `imaginarium-mcp` binary ignores `--config` / `--data-home`. `mcp/main.rs`
- [ ] Remote CLI (`IMAGINARIUM_URL` + `video gen`) — documented, not built.
- [x] `library import` on CLI + `imaginarium_import_media` MCP tool (still missing `library ls`).
- [ ] Slint 6.2 library / 6.3 video / 6.4 linuxkms.
- [ ] Additional `MediaProvider` adapters: `fal.ai`, local `ComfyUI`, vocal-stem lip-sync (`notes/queued-open-model-upstreams.md`).
- [ ] SSE / library CRUD / `GET /v1/videos/{id}` — **not in OpenAPI; do not build.**

---

## Closed — Aug 17 rematch (docs / confirmation only)

- [x] `estimate_video` quotes by resolution (1.5: $0.08 / $0.14 / $0.25). Official card still tiered. `estimate.rs`
- [x] `b64_json` persisted even when `auto_download` is off. `client.rs`
- [x] `video_extend` rejects duration outside 2–10 (no silent clamp). `models.rs`
- [x] Image AR / resolution / `n` / model validated in `validate_image`. `models.rs`
- [x] Jobs list `limit` capped at 100 (0 → 20). `jobs.rs`
- [x] `auth_headers()` returns Config error on a control char in the API key. `client.rs`
- [x] `library_content` streams the file (chunked + Content-Length). `routes.rs`
- [x] `POST /v1/estimate` is Read-scoped. Wait stays Read. `auth.rs`
- [x] MCP `model:"auto"` on **local** video generate/edit/extend uses `parse_model_selector`.

---

## Studio arc (2026-07-29 →)

Charter lives in ApexOS-RS `docs/imagine-studio.md` and `docs/STUDIO_PLUS.md`.

- [x] **U1 API** `library:{job_id}[#n]` + `?i=` + jobs-list projection
- [x] **U2a** craft normalize→concat + music bed
- [x] **U2b** timeline contract v1
- [x] **U3** thumbs + async craft render
- [x] **A7** `imaginarium_craft_video` MCP tool
- [ ] **U1 web** `assetSrc` uses `?i=`; chain loads use `library:` refs;
      JobBoard shows projected prompt
- [x] *5.1 partial (2026-08-17):* toast, chain bar, Ctrl+Enter, session prefs,
      global busy, download/copy. Still missing: Esc toast, 401 re-lock,
      `ok=false` toast, cancel on `no_wait`. `docs/STUDIO_PLUS.md` checkboxes
      are stale — rematch before rebuilding.
