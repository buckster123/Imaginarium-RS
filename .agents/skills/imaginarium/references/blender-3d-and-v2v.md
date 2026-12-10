# Local Blender 5.2 3D & V2V Restyle Field Manual (`$0` Local Geometry)

`imaginarium_craft_blender` drives headless **Blender 4.2+ / 5.2 LTS** locally at **$0 API spend** and writes normalized H.264 `yuv420p` MP4s straight into `library:{job_id}` so they chain seamlessly into **`imaginarium_video_edit`** (pixel-locked V2V restyle), **MiniMax H3 `Ref2VA`** (`reference_videos`), or **`imaginarium_craft_video`**.

---

## 1. The 4 Built-In Presets

| Preset | What It Does | Best Use | Recommended Engine |
|---|---|---|---|
| **`motion_guide`** | Deterministic 3D camera choreography (`vortex_corridor`, `cathedral_orbit`, `monolith_rise`, `orbital_spheres`, `falling_shards`, `wave_horizon`; styles `shaded\|clay\|wireframe\|silhouette`; optional `export_passes: ["depth","normal"]`) | Driving exact camera moves in `imaginarium_video_edit` (V2V) or MiniMax H3 `Ref2VA` (`@Video1`)! | **`workbench`** (fast ~35–45s!) |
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
6. **MCP Preset Enum Note:** Current MCP servers accept `parallax_3d` / `emblem_3d` (older builds before PR #32 used `parallax3d` / `emblem3d` — check `imaginarium_craft_blender` schema if calling a remote node).
