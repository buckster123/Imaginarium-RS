# Visual Forge Mk2 — Pure-Rust GPU VJ, Visualizer & AI Video Bridge Reference

Use **Visual Forge Mk2** whenever you need `$0`-API audio-reactive 1080p60 visualizers, transparent WebM HUD/aura overlays (`beauty_alpha`), multi-pass AI video conditioning (`edges`, `depth`, `flow`), live 60 fps browser VJ performances (`/#/vj/:id` & `/#/vj/stage/:id`), custom WGSL / ISF v2.0 shaders, Post-Human `SynthAnatomy` visualizers, GPU evolutionary look discovery, or OSC / Art-Net 4 / sACN / WLED DDP room lighting sync.

---

## 1. All 10 Visual Forge MCP Tools (`imaginarium_visual_*`)

| Tool | Key Actions / Params |
|---|---|
| `imaginarium_visual_project` | `action: "create" \| "get" \| "list" \| "presets"`, `name`, `audio_source: "library:<id>"` (or `audio_project_id`), `width`, `height`, `fps`, `preset_id` |
| `imaginarium_visual_command` | `project_id`, `actor: "agent" \| "human"`, `command` or `commands` (`upsert_layer`, `remove_layer`, `set_layer_blend`, `set_param`, `eval_wgsl_shader`, `upsert_binding`, `remove_binding`, `set_camera`, `upsert_macro_cue`, `trigger_macro_cue`, `link_audio`, `set_safety_policy`, `toggle_lock`) |
| `imaginarium_visual_checkpoint` | `action: "create" \| "list" \| "rollback"`, `project_id`, `label` / `checkpoint_id` |
| `imaginarium_visual_eval_wgsl` | `project_id`, `layer_id` (default `"bg"`), `code`, `entry_point` (default `"fs_main"`), `feedback_taps` (`0..2`) — validates against `naga 30` with exact `+1` user-code line numbers and hot-swaps on success |
| `imaginarium_visual_capture` | `project_id`, `time_sec`, `width`, `height`, `audio_source` / `audio_project_id`, `bpm` — renders PNG + `VisionTelemetry` (`mean_relative_luminance`, `contrast_ratio`, `dominant_hex`, post-compositor BT.1702 safety check) |
| `imaginarium_visual_render` | `project_id`, `start_s`, `duration_s` (up to `180s`), `start_beat`, `end_beat`, `width` (`<= 1920`), `height` (`<= 1080`), `fps`, `pass` (`"beauty"` default), `extra_passes: ["beauty_alpha", "edges", "depth", "flow"]`, `alpha_luma_threshold` → pipes raw frames into `ffmpeg` → `library:{job_id}` (+ per-pass library jobs!) |
| `imaginarium_visual_events` | `project_id`, `unread_only` (default `true`), `mark_read` (default `true`) — reads/drains human VJ Deck gestures from `/ws/visual/{id}` |
| `imaginarium_visual_isf` | `action: "list_builtin" \| "transpile" \| "load"`, `project_id` (for `load`), `layer_id` (default `"bg"`), `source` (`"isf_chromatic_vortex"`, `"isf_plasma_lattice"`, inline `/*{...}*/` ISF v2.0, or confined `.fs` filename) |
| `imaginarium_visual_evolve` | `project_id`, `generations` (default `8`), `population` (default `10`), `return_top_k` (`3`), `seed`, `mount_winner: true\|false`, `target_profile` (`target_luminance`, `min_contrast`, `min_motion_energy`, `target_color_diversity`, `max_clipped_ratio`, `require_photosafe`) (~104 ms / 80 genomes on Radeon 840M!) |
| `imaginarium_visual_io` | `action: "status" \| "midi_devices" \| "osc_send" \| "dmx_send" \| "sync_lights"`, `project_id` (for `sync_lights`), `protocol: "artnet" \| "sacn" \| "wled_ddp"`, `target: "lan_ip:port"`, `address`, `args`, `universe`, `channels`, `color_hex`, `led_count`, `brightness` |

---

## 2. Built-In Presets, SynthAnatomy Modes & Vector Overlays

- **4 Built-In MIT WGSL Presets:**
  - `obsidian_meridian` — obsidian, brushed-gold & cyan 5-limit harmonic rings orbiting a pulsing crystalline SDF core
  - `liquid_chrome_wave` — 3D raymarched liquid-obsidian & molten-copper wave horizon displaced by sub/bass/mid
  - `aurora_ribbon` — luminous Nordic aurora silk curtains with silky ping-pong persistence trails
  - `cyber_sub_reactor` — high-voltage industrial hexagonal tunnel & seismic sub-bass shockwave core
- **2 Built-In MIT ISF v2.0 Presets:** `isf_chromatic_vortex`, `isf_plasma_lattice` (plus any custom ISF v2.0 `.fs` shader using `TIME`, `RENDERSIZE`, `AUDIO_SUB`, `AUDIO_BASS`, `AUDIO_MID`, `AUDIO_PRESENCE`, `AUDIO_AIR`, `DROP_URGENCY`, `EXPOSURE_GAIN` transpiled on the fly via `imaginarium_visual_isf`).
- **4 Post-Human `SynthAnatomy` GPU Modes:**
  - `EigenHeightfield` (3D acoustic wave topography)
  - `PartialFlock3d` (living 256-particle harmonic Boids swarm)
  - `AirwaySculpture` (sculpted vocal-tract formant rings)
  - `HyperMatrixNet` (128-param evolutionary matrix lattice)
- **`vello 0.12` GPU 2D Vector Overlays:** `Oscilloscope`, `SpectrumBars`, `RingPulse`, `TextBanner` (zero-font geometric vector typography).

---

## 3. Custom WGSL Authoring Contract (Zero Compile Errors)

Every custom WGSL fragment body receives the built-in `FrameUniforms` (`u`) and helpers automatically injected by `visual-engine`:
- **`u.time_beat_bpm_gain`**: `.x = time_sec`, `.y = beat_pos`, `.z = bpm`, `.w = master_gain`
- **`u.res_lookahead`**: `.x = width`, `.y = height`, `.z = beats_to_next_section`, `.w = next_section_energy_delta`
- **`u.bands_0_3`**: 7-band adaptive normalized audio `[sub, bass, low_mid, mid]` (each `0.0..1.0` with `p15..p98` adaptive contrast + onset punch!)
- **`u.bands_4_6_peak`**: `[upper_mid, presence, brilliance, master_peak]`
- **`u.probes_0_3` / `u.probes_4_7`** or helper **`u_probe(i)`** (`i: 0..7`): SynthAnatomy / Audio Forge telemetry probes
- **`param(i)`** (`i: 0..15`): layer parameter slot mapped via `@param name min max default` annotations!
- **Built-in WGSL convenience helpers:** `u_time()`, `u_beat()`, `u_bpm()`, `u_gain()`, `u_res()`, `u_drop_urgency()`, `u_energy_delta()`, `u_sub()`, `u_bass()`, `u_low_mid()`, `u_mid()`, `u_upper_mid()`, `u_presence()`, `u_air()`, `u_peak()`, `u_probe(idx)`, `param(idx)` (and note wgpu `in.uv.y = 0.0` is TOP — flip `-(uv.y * 2.0 - 1.0)` for sky-up horizons!).
- **Seam-Free Polar Math Invariant:** Never multiply `atan2(p.y, p.x)` by a non-integer (like `0.5`) inside `sin`/`cos` or UV lookup — that introduces a hard horizontal branch-cut seam at `±π`. Use integer multiples (`atan2(p.y, p.x) * 2.0`) or `vec2` direction cosines!
- **Always validate first** with `imaginarium_visual_eval_wgsl` before mutating a project, and inspect one frame with `imaginarium_visual_capture` before launching a full-track render.

---

## 4. Battle-Tested Production Recipes

### Recipe A: Instant `$0` High-Impact Visualizer for Any Song (Dubstep / Electronica / X Drops)
1. Ensure track is in library (`library:<audio_job_id>` — from Suno, Audio Forge, Music3, or `imaginarium_import_media`).
2. `imaginarium_visual_project(action: "create", name: "...", audio_source: "library:<audio_job_id>", width: 1280, height: 720, fps: 60, preset_id: "cyber_sub_reactor")` (or `obsidian_meridian` / `aurora_ribbon` / `liquid_chrome_wave` / `SynthAnatomy`).
3. **Evolve the look in ~104 ms:** `imaginarium_visual_evolve(project_id, generations: 8, population: 10, mount_winner: true)` to dial in high-contrast, saturated, punchy visual DNA without manual slider guessing.
4. **Inspect one peak frame:** `imaginarium_visual_capture(project_id, time_sec: <drop_s>)` and verify `VisionTelemetry` (`mean_relative_luminance`, `contrast_ratio`, `dominant_hex`, post-compositor BT.1702 safety).
5. **Render full clip or teaser** (`imaginarium_visual_render` at `1080p60` or `720p60`), then optionally mux with `imaginarium_craft_video` (for intro title card, `TextBanner` / SVG lower-third, fade-out, and EBU R128 loudness) and publish to the LAN Screening Room (`imaginarium_review_create`).

### Recipe B: 5-Pass AI Video Bridge (Transparent Overlay + V2V Control Guides)
Render a single clip with `extra_passes: ["beauty_alpha", "edges", "depth", "flow"]`:
- Feed **`beauty_alpha`** (VP9 `yuva420p` alpha WebM) straight into `imaginarium_craft_video` `image_overlays` over live-action / H3 / Grok footage for crisp audio-reactive HUDs & living particle auras!
- Feed **`beauty`**, **`edges`**, or **`depth`** into `imaginarium_video_edit` (Grok `video`, `<= 8.4s`) or **`minimax-h3-omni` `Ref2VA`** (`<Video 1>` motion/structure guide) to turn pure-Rust audio-reactive math into photorealistic AI cinema!

### Recipe C: Live LAN VJ Deck, Raspberry Pi TV Stage & Room Lights
- **Control Deck:** `http://<host>:8792/#/vj/<project_id>` (live sliders, Pass Picker, `🧬 Evolve Look`, `💡 I/O` tab)
- **Zero-Chrome TV / Pi-5 Stage:** `http://<host>:8792/#/vj/stage/<project_id>` (auto-switches between WebGPU and WebGL2 GLSL ES 3.00 — smooth even on Raspberry Pi 5 over plain HTTP!)
- **Sync Room LEDs:** `imaginarium_visual_io(action: "sync_lights", project_id, protocol: "wled_ddp", target: "192.168.0.x:4048", led_count: 60)` (or `"artnet"` on `:6454`, `"sacn"` on `:5568`).

---

## 5. Field-Tested Production Lessons (7-Video Full-Length 60fps Dogfooding)

Battle-tested across 40 rendered 60 fps acts (`95,000+` Radeon 840M GPU frames, `$0.00` API):

1. **4-Act Downbeat-Synced Arcs Beat Single-Shader Fatigue (and Respect the 180s Cap):**
   - Single-call `visual_render_clip` caps at `180s`, and a single shader across a 4-minute song loses viewer retention after ~60s.
   - **Pattern:** Run `$0` Stage-1 DSP (`imaginarium audio analyze`) → split full tracks on real musical downbeats near `25% / 50% / 75%` into **4 distinct ~50–65s Acts** (mixing custom WGSL, `SynthAnatomy`, ISF v2.0, and GPU-evolved presets) → render Acts 1–3 with **`+1.0s` tail overlap** → stitch with `0.85s` varied `xfade` transitions (`dissolve`, `zoomin`, `radial`, `smoothleft`, `circleopen`) onto the untouched full-length master audio (`±0.01s` exact sync!).
2. **Shader Art Direction & Human-Eye Heuristics:**
   - **Smooth Background + Transient 8-Bit Glitches > Full-Screen Pixelation:** For arcade/chiptune tracks, NEVER quantize the whole viewport `uv` (causes harsh PS1 stair-step lines). Render a silky anti-aliased neon canvas and pop crisp 8-bit sprite blocks **only** on sharp snare/presence peaks (`smoothstep(0.46, 0.88, pres*0.72 + umid*0.45 + peak*0.42)`).
   - **Wide-Angle Camera Framing (`scale 1.35–1.45`) Beats Close-Up Wave Ceilings:** Pull horizons back (`horizon ~ -0.16`, compact sun/moon `rad ~ 0.24–0.30`, silhouetted horizon mountains + sweeping twilight spotlights) so retro/funk/disco scenes feel vast and breathable.
   - **Forward Fly-Through Motion for 140+ BPM Tracks:** Static rotating shapes feel sluggish on high-BPM colour-bass/riddim — use forward radial depth flow (`1.25 / r + t * 2.6`), cycling outward-expanding rings (`fract(t * 0.48 + k/6.0)`), bass-driven camera tilt, and target `min_motion_energy: 0.12–0.15` in `imaginarium_visual_evolve`.
   - **Luxury Contrast Sweetspot (`mean_relative_luminance ~ 0.20–0.34`):** Deep dark backdrops (`0.008..0.04` RGB) + Reinhard tone-mapping (`col / (1.0 + col * 0.55)`) prevent white-out centers while making glowing ribbons and prisms pop.
   - **Always Inspect a Quick Contact Sheet Before Long Renders:** One 2-second multi-shader capture grid catches upside-down `uv.y` horizons, hot luminance cores, and tight framing before spending minutes rendering 60 fps acts!
3. **Throughput, Encoding & Screening Room Guardrails:**
   - **Resolution Sweetspot:** `1280×720 @ 60fps` renders at **`1.7×–3.05×` realtime** on integrated Vulkan (Radeon 840M) vs `~1.06×` at `1080p60` — crisp on X/YouTube/Pi-5 and ~2.2× faster!
   - **Use VBV Rate-Control for High-Entropy 60fps Shaders:** Uncapped `-crf 18` on glowing particle/magma shaders balloons to `365+ MB` per 4-min video (`~13 Mbps`). Use **`-c:v libx264 -preset fast -crf 21 -maxrate 6500k -bufsize 13000k -pix_fmt yuv420p -profile:v high -movflags +faststart`** → razor-sharp `110–185 MB` files that upload fast to X and scrub smoothly on LAN.
   - **Large Masters in LAN Screening Room:** Over HTTP `POST /v1/reviews`, `item.source` requires `library:{job_id}` (per `G1` remote path confinement); local CLI/MCP `imaginarium_review_create` on the fat node can pass either `library:{job_id}` or a local MP4 path directly (zero file duplication, full HTTP Range scrubbing!).
   - **HTTP Wire Gotchas:** Live WGSL route is `POST /v1/visual-forge/projects/{id}/eval-wgsl`; ISF load route is `POST /v1/visual-forge/projects/{id}/isf` with `{ layer_id, source }` (and ISF GLSL audio macros are `AUDIO_SUB`, `AUDIO_BASS`, `AUDIO_MID`, `AUDIO_PRESENCE`, `AUDIO_AIR`, `DROP_URGENCY`, `EXPOSURE_GAIN` — not `u_sub()`!).
   - **Close Idle Browser VJ Tabs During Offline Batches:** A live 60 fps `/#/vj/` tab in Firefox continuously uses ~1–2 CPU threads while open.
