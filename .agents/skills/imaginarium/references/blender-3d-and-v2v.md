# Local Blender 5.2 3D & V2V Restyle Field Manual (`$0` Local Geometry)

`imaginarium_craft_blender` drives headless **Blender 4.2+ / 5.2 LTS** locally at **$0 API spend** and writes normalized H.264 `yuv420p` MP4s straight into `library:{job_id}` so they chain seamlessly into **`imaginarium_video_edit`** (pixel-locked V2V restyle), **MiniMax H3 `Ref2VA`** (`reference_videos`), or **`imaginarium_craft_video`**.

---

## 1. The 4 Built-In Presets

| Preset | What It Does | Best Use | Recommended Engine |
|---|---|---|---|
| **`motion_guide`** | Deterministic 3D camera choreography (`vortex_corridor`, `cathedral_orbit`, `monolith_rise`, `orbital_spheres`, `falling_shards`, `wave_horizon`; styles `shaded\|clay\|wireframe\|silhouette`; optional `subject_proxy`, beat-synced `choreo_motion`, `key_light_azimuth_deg`, `lens_mm`, `safe_zone_21_9`, `export_passes: ["depth","normal"]`) | Driving exact camera moves & full-body choreography in `imaginarium_video_edit` (V2V) or MiniMax H3 `Ref2VA` (`<Video 1>`)! | **`workbench`** (fast ~35–45s!) |
| **`audio_reactive`** | Procedural 3D visualizers (`chladni_grid`, `copper_filaments`, `orbital_rings`, `obsidian_monolith`, `star_tunnel`) driven directly by an analyzed `audio_job_id`'s downbeats & RMS energy curve (`in_s`, `dur_s`, `intensity`) | Millisecond beat-synced chorus/climax visualizers (standalone OR restyled via `video_edit`!) | `eevee` |
| **`parallax_3d`** | Projects Nano Banana 3 `imaginarium_image_decompose` layers (`source_job_id`) onto real 3D Z-planes with a 35mm camera move (`push_in`, `pull_back`, `arc_left`, `arc_right`, `crane_up`, `drift`), optional `dof_fstop`, and 3D `particles` (`embers\|dust\|snow`) | Atmospheric zero-drift openings, album teasers, and 2.5D motion comics | `eevee` |
| **`emblem_3d`** | Extrudes a transparent RGBA PNG or SVG (`source_job_id`, e.g. NB3 transparent logo) into metallic 3D geometry (`brushed_copper`, `obsidian_glass`, `chrome`, `matte_gold`) with sweeping tungsten rim light (`reveal_orbit`, `slow_push`, `tilt_rise`) | Reusable signature artist title cards & closing medallions | `eevee` |

---

## 2. Live-Verified Rules & Gotchas (Read Before Rendering!)

1. **RENDER BLENDER SEQUENTIALLY — ONE AT A TIME (`wait: true`)!**
   - Spawning 5–7 local headless Blender processes in parallel starves CPU/GPU and causes every process to hit the 240-second render timeout!
   - Instead, render Blender clips **one at a time** (while cloud xAI / `fal.ai` jobs run concurrently in the background!). Each sequential `workbench` guide finishes in ~35–50s.
2. **Hard `<= 8.4s` Duration Cap for xAI `video_edit` V2V:**
   - xAI's video edit endpoint enforces a hard **8.7-second** input limit. Always render Blender `motion_guide` or `audio_reactive` clips destined for `imaginarium_video_edit` at **`dur_s: 7.5` to `8.0`** (never `9.0` or `10.0`!).
   - For MiniMax H3 `Ref2VA` (`reference_videos`), `dur_s: 10.2` at `aspect_ratio: "16:9"` works great!
3. **Always Use Legacy `model: "video"` for `imaginarium_video_edit`:**
   - Pass `model: "video"` (`grok-imagine-video`) when restyling a Blender clip via `imaginarium_video_edit` (not `1.5`), ~$0.42 per 8s clip!
4. **Restyle Raw `audio_reactive` Clips Through `video_edit` for Photorealistic Cinema:**
   - Raw flat-shaded Blender `audio_reactive` scenes (`orbital_rings`, `copper_filaments`) can look stark next to photorealistic 35mm anamorphic footage.
   - Running a `5–8s` `audio_reactive` render through `imaginarium_video_edit(model: "video", prompt: "Transform these rotating 3D rings into hammered molten copper gyroscopic rings inside a misty dark stone cathedral...")` keeps **100% of the exact beat-locked 3D choreography** while turning it into seamless photorealistic cinema!
5. **Palette Consistency:** Pass `palette: "obsidian_copper"` (or `nordic_slate`, `monochrome`, `emerald_abyss`, `solar_ember`) + `accent_color` / `bg_color` so even `motion_guide` lighting nudges V2V and `Ref2VA` color grading in the exact right direction.
6. **MiniMax H3 `Ref2VA` `<Video 1>` Guide Rules & `subject_proxy` Choreography:**
   - **Use `shaded` or `clay` — NOT `wireframe`:** H3's `VisualVAE` tracks solid silhouettes, limb occlusion, and directional shading cleanly; thin wireframe edges bleed into final renders or lose depth cues.
   - **Grounded Humanoid Proxy & Beat-Synced Choreography (`motion_guide`):**
     - `subject_proxy: true` — Spawns an articulated 1.75m low-poly clay/shaded humanoid mannequin grounded at `z=0.0` with high-contrast head/torso/limb/boot separation and forward brow/nose ridge so H3 locks scale, floor contact, and 180° turns cleanly.
     - `choreo_motion` *(implies `subject_proxy: true`; optionally pass `audio_job_id` + `in_s` to lock movement to Stage-1 DSP BPM & downbeats!)*:
       - `stage_sway_sing` — grounded vocal weight-shift, breath rise, expressive hand phrasing
       - `groove_step` — rhythmic step-touch, knee bounce & alternating beat-locked arm sweeps
       - `spin_360` — weighted 360° pivot timed to phrase peak (pair with `hero_rear34`!)
       - `walk_forward` / `walk_away_ots` — grounded walk cycle + OTS shoulder glance (`hero_rear34`)
       - `dj_deck_groove` — DJ console plinth with twin platters + mixer, hands riding decks & beat-locked head/shoulder groove (built for DJ MC!)
       - `club_shuffle` — snappy lateral Melbourne/house shuffle footwork, alternating high-knee kicks & counter-pumping forearms
       - `liquid_arms` — hypnotic rave sine-wave arm ripple passing left hand → shoulders → chest → right hand with trance torso undulation
       - `drop_headnod_deck` — heavy peak-drop DJ booth headbang with left hand slamming fader & right arm pumping skyward on beat peaks
       - `vinyl_cue_lean` — intimate nocturnal DJ booth lean with left hand cupping headphone to ear while right hand cues the vinyl platter
       - `crowd_hands_up` — euphoric 4-on-the-floor V-raised arms pulsing skyward on every kick
       - `slow_trance_sway` — dreamy half-time pendulum sway with wide sweeping wrist arcs (bridges & ~89 BPM downtempo tracks)
       - `shoulder_groove_turn` — rhythmic alternating shoulder pops with stylish 68° half-turn glances locked back toward camera
   - **Align lighting & lens to `<Picture N>`:** Pass `key_light_azimuth_deg` (`-45.0` = camera-left, `45.0` = camera-right, `0.0` = frontal) and `lens_mm` (`35.0` / `50.0`) so Blender `workbench` and `eevee` shading matches your environment plate.
   - **Respect the `21:9` vertical safe zone (`safe_zone_21_9: true`):** Automatically computes camera distance from `lens_mm` so the full 1.75m mannequin sits inside the **middle ~78% vertical band** of a `16:9` (`1344×768`) render, preventing head or boot clipping when center-cropping to `1456×624` (`21:9`).
   - **Half-res `ref_video` VRAM tip on solo `96 GB` Blackwell:** Downscaling a `13–14s` `motion_guide` MP4 to `768×336` (`21:9`) or `672×384` (`16:9`) before passing `--ref-video` to `FastH3-Omni` cuts conditioning tokens by `4×` (~3–5 GiB VRAM saved) with zero loss in orbit/motion fidelity.
   - **Always mark `<Video 1>: attribute_transfer`** in `retention_analysis:` and omit written Section 6 camera moves (see [`minimax-h3-prompt-mastery.md`](./minimax-h3-prompt-mastery.md) Template D).
7. **MCP Preset Enum Note:** Current MCP servers accept `parallax_3d` / `emblem_3d` (older builds before PR #32 used `parallax3d` / `emblem3d` — check `imaginarium_craft_blender` schema if calling a remote node).
