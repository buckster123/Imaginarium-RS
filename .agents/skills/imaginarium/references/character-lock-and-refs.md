# Character Lock, Reference Kits & Slot-Packing Field Manual

Lock identity once in Nano Banana 3 (`nb3`), keep neutral-gray identity plates strictly separate from scene-matched start plates, and attach **only** the plates each shot's geometry requires.

---

## 1. The Two-Tier Reference Kit (Zero Drift)

**Rule #1 — Single-Root Lineage:** Generate ONE locked `hero_face` master first. Derive **every** other angle, expression, and choreography pose via `imaginarium_image_edit` (or NB3 `continue_job`) referencing `library:{hero_face_id}` — **never** generate new angles or expressions from fresh T2I.

### Tier 1: Neutral-Gray Identity Plates (For `Ref2VA` & Multi-Ref R2V)
Render on **flat 50% studio gray (`#808080`)** with soft, even, shadow-minimal diffused studio lighting — **zero colored neon rim lights, zero background architecture, zero dramatic shadows** (colored lighting in identity plates bleeds into unrelated scenes).

| Plate Key | AR & Framing | Exact Posture & Framing Rules | Locks |
|---|---|---|---|
| **`hero_face`** *(Required #1)* | `1:1` or `3:4`, chest-up, straight-on or 10° 3/4 | Neutral relaxed expression, eyes unobstructed, hair clear of brow/eyes, face fills ~55% of frame height | Bone structure, eyes, skin, hairline |
| **`hero_fullbody`** *(Required for dance/wide)* | `3:4` or `2:3`, head-to-toe with clear floor margin | **Relaxed athletic A-pose:** arms 15–20° clear of ribs, hands open/relaxed (not in pockets, not crossed), feet hip-width apart, hem & shoes 100% visible | Body ratio, full outfit, sleeves/waist separation, footwear |
| **`hero_rear34`** *(Orbits, spins, OTS, walk-aways)* | `3:4` or `2:3`, head-to-toe or knees-up, turned ~135° away | Slight cheek/ear turn so NB3 holds likeness; rear hair length, collar/hood, jacket back, and hem completely clear | Eliminates hallucinated rear hair/wardrobe mid-spin or in dialogue OTS |
| **`hero_prop`** *(Optional)* | `1:1`, tight macro on flat `#808080` gray | Clean grip of instrument, mask, mic, ring, emblem, or signature prop | Keeps logos, decals, and fine hand-held details intact |

> **Rescue Existing Scene Stills with NB3 `decompose`:** If a character was locked inside a rich scene still (NB3 or Grok `2.0`), run `imaginarium_image_decompose` to extract `#1` (hair-accurate RGBA cutout), then run one `imaginarium_image_edit` compositing `#1` onto flat `#808080` studio gray with neutral even lighting.

### Tier 2: Scene-Matched Performance Plates (Target Video AR — For `h3-lipsync`, I2V & `FL2VA`)
Derive by passing `hero_face` (or `hero_fullbody`) + target `env_plate` into `imaginarium_image_edit` at the **exact target video AR** (`21:9`, `16:9`, or `9:16`):
- **4 Vocal / Dialogue Expression Plates** (anti-"Botox face"):
  - Music Videos: `neutral_intimate` · `aching_plea` · `belted_catharsis` · `whispered_fragile`
  - Short Films: `calm_reflective` · `intense_urgent` · `vulnerable_whisper` · `warm_smile`
- **Choreography / Action Start-End Pairs:** Derive `pose_start` and `pose_end` from `hero_fullbody` + `env_plate` for `image` + `last_frame` interpolation (`grok-1.5` @ `720p`, `omni-1.2-flash`, or `h3-fl2va`).

---

## 2. Copy-Pasteable NB3 Kit Prompt Chain

1. **Master `hero_face` (`imaginarium_image_generate`, `model: "nb3"`, `aspect_ratio: "3:4"`, `resolution: "2k"`):**
   > `Studio identity reference portrait of [character description: age, ethnicity, hair, eyes, key collar/top]. Chest-up framing, straight-on subtle 10-degree turn, neutral calm expression, eyes unobstructed and looking into lens, hair tucked clear of brow. Flat uniform 50% neutral studio gray background (#808080), soft even shadowless diffused lighting, sharp 85mm prime lens, natural skin texture, zero colored rim light, zero bokeh clutter.`

2. **`hero_fullbody` A-Pose (`imaginarium_image_edit`, `images: ["library:{hero_face_id}"]`, `aspect_ratio: "2:3"`, `resolution: "2k"`):**
   > `Keep the exact face, hair, and identity from Image 1. Full-body head-to-toe studio reference standing in a relaxed athletic A-pose with arms held 15 degrees clear of the torso, hands relaxed and open, feet hip-width apart with full footwear and floor margin visible. Wearing [exact wardrobe_phrase: jacket, top, pants/skirt, boots/shoes]. Flat uniform 50% neutral studio gray background (#808080), soft even shadowless studio lighting, sharp 50mm lens, full garment seams clearly legible.`

3. **`hero_rear34` Turnaround (`imaginarium_image_edit`, `images: ["library:{hero_face_id}", "library:{hero_fullbody_id}"]`, `aspect_ratio: "2:3"`, `resolution: "2k"`):**
   > `Keep the exact person from Image 1 and exact full outfit from Image 2. Full-body 3/4 rear-view turnaround rotated 135 degrees away from camera with a slight glance over the shoulder showing partial jawline/ear for identity lock. Clearly display rear hairstyle, collar/hood, jacket back construction, hem, and shoes. Flat uniform 50% neutral studio gray background (#808080), soft even shadowless lighting.`

4. **Scene-Matched Expression Plate (`imaginarium_image_edit`, `images: ["library:{hero_face_id}", "library:{env_plate_id}"]`, `aspect_ratio: "<target_video_AR>"`, `resolution: "2k"`):**
   > `Place the exact person from Image 1 inside the lighting, color palette, and setting of Image 2, discarding the gray studio background of Image 1. Medium close-up centered vertically in frame, wearing [exact wardrobe_phrase]. Expression: [e.g. belted_catharsis — furrowed brows, engaged neck tension, passionate open-throated singing stance, eyes locked on lens]. Match Image 2's lens and key-light direction.`

---

## 3. Character Manifest Schema (Save per Project Before Video Spend)

```json
{
  "character_id": "castor",
  "voice_id": "Despina",
  "gender": "female",
  "wardrobe_phrase": "matte black cropped leather jacket, pleated dark charcoal cargo trousers, heavy black combat boots",
  "identity_plates_gray": {
    "hero_face": "library:<job_id>",
    "hero_fullbody": "library:<job_id>",
    "hero_rear34": "library:<job_id>",
    "hero_prop": null
  },
  "expression_plates_scene_ar": {
    "neutral_intimate": "library:<job_id>",
    "aching_plea": "library:<job_id>",
    "belted_catharsis": "library:<job_id>",
    "whispered_fragile": "library:<job_id>"
  }
}
```

---

## 4. Minimal Effective Slot-Packing Matrix (Never Over-Stuff Refs!)

Attaching unused angles degrades identity lock (pose averaging) and burns attention tokens on self-hosted `96 GB` Blackwell rigs (`93.5 GB` peak at `14.4s`). Hard `FastH3-Omni` cap: **12 total refs** (`images + videos + audios`).

| Shot Archetype | Model | Exact Refs to Attach | Key Rule |
|---|---|---|---|
| **Singing / Dialogue Close-Up** | `h3-lipsync` (cloud) or `h3-omni` (`Ref2VA` + `fully_copy`) | **1 plate:** target-AR Expression Plate (`h3-lipsync`) — OR `hero_face` + `env_plate` + `<Audio 1>` (`h3-omni`) | Match HME `facial_expression_cue`; `lipsync_max_shot_s: 14.0` for self-hosted `h3-omni` |
| **Frontal Dance / Full-Body Move** | `h3-omni` / `h3-max` (`Ref2VA`) | `hero_face` + `hero_fullbody` + `env_plate` + full-body `<Video 1>` (`attribute_transfer`) + `<Audio 1>` | Scale-match `<Video 1>` to full-body; omit `hero_rear34` if no spin/turn |
| **180°/360° Orbit, Spin, Walk-Away, OTS** | `h3-omni` / `h3-max` (`Ref2VA`) | `hero_face` + `hero_fullbody` + `hero_rear34` + `env_plate` + `<Video 1>` (`attribute_transfer`) | Use **Template D** (`[reference generation + ...]`, NOT `keyframe completion`!) |
| **Big Choreography Hit / Action Beat** | `grok-1.5` (`720p`), `omni`, or `h3-fl2va` | `pose_start` (`image`) + `pose_end` (`last_frame`) (+ optional `hero_face` ref) | Pins exact start & landing posture |
| **Hero-Free Scenic / B-Roll** | `grok-1.5` / `1.5-lite` | **ZERO `--ref` / `last_frame` / `keyframes`** | Unlocks native **1080p** on xAI (`1.5` drops to `720p` whenever refs are active) |
| **Google `omni-1.2-flash` Character Shot** | `omni` (`≤6` refs) | Max **3 plates**: `hero_face` + target expression + `env_plate` | Drop turnarounds so `omni` does not average conflicting poses |
| **Multi-Character Frame** | `h3-omni` / `grok-1.5` | Separate clean neutral-gray plate per character (**2 ideal, 3 max**) | Stagger depth; give `(Sx)` ONLY to active speaker; add `while [other]'s lips remain completely closed` |

---

## 5. Prompt-Side Lock Hygiene (Works Across H3, Grok & Omni)

1. **Bind every slot + exclude backdrops:** Every attached `<Picture N>` / `<Video N>` must be named in `subject_definitions:` and `retention_analysis:`, explicitly instructing the model to **discard the flat studio gray backgrounds** of identity plates.
2. **Omit facial prose, DO name garments:** Once `hero_face` is attached, drop detailed cheekbone/eye/nose prose (text + image averaging causes drift), **but DO repeat your short `wardrobe_phrase`** in `retention_analysis:` and action beats to lock clothing seams and colors.
3. **Never double-prompt camera motion:** When Blender `<Video 1>` (`attribute_transfer`) supplies the camera trajectory, omit Section 6 text camera moves (`Push In`, `Arc Shot`, etc.) in `detailed_description:`.
4. **Observable physical cues > abstract emotions:** Write *"weight shifts to left boot, shoulders drop on downbeat, chin lifts 10 degrees, fingers tighten on mic"* instead of *"she dances passionately and feels heartbroken."*
5. **Never mark a neutral-gray plate as `first frame`:** Only use `keyframe completion` when a composed scene-lit target-AR plate is passed as frame 0.
