"""Preset: motion_guide — Full-viewport deterministic 3D choreography for video_edit & motion-ref models."""

import json
import math
import os
import random
import sys
import bpy

SCRIPT_DIR = os.path.dirname(os.path.abspath(__file__))
if SCRIPT_DIR not in sys.path:
    sys.path.insert(0, SCRIPT_DIR)

import common


def build_materials(style, palette):
    if style == "clay":
        primary = common.make_pbr_mat("ClayPrimary", (0.55, 0.56, 0.58), metallic=0.0, roughness=0.72)
        accent = common.make_pbr_mat("ClayAccent", (0.82, 0.80, 0.76), metallic=0.0, roughness=0.55)
        glow = common.make_pbr_mat("ClayGlow", (0.95, 0.92, 0.88), roughness=0.3, emission=(0.95, 0.92, 0.88), em_strength=2.2)
    elif style == "silhouette":
        primary = common.make_pbr_mat("SilPrimary", (0.02, 0.025, 0.03), metallic=0.1, roughness=0.8)
        accent = common.make_pbr_mat("SilAccent", palette["accent"], metallic=0.3, roughness=0.3, emission=palette["accent"], em_strength=4.5)
        glow = common.make_pbr_mat("SilGlow", palette["accent"], roughness=0.1, emission=palette["accent"], em_strength=10.0)
    elif style == "wireframe":
        primary = common.make_pbr_mat("WirePrimary", palette["primary"], metallic=0.3, roughness=0.4, emission=palette["rim"], em_strength=1.4)
        accent = common.make_pbr_mat("WireAccent", palette["accent"], metallic=0.5, roughness=0.2, emission=palette["accent"], em_strength=3.6)
        glow = common.make_pbr_mat("WireGlow", palette["accent"], roughness=0.1, emission=palette["accent"], em_strength=9.0)
    else:  # shaded (default — proven pixel-locked in Slice 0!)
        primary = common.make_pbr_mat("ShadedPrimary", palette["primary"], metallic=0.18, roughness=0.52)
        accent = common.make_pbr_mat("ShadedAccent", palette["accent"], metallic=0.90, roughness=0.22, emission=palette["accent"], em_strength=1.9)
        glow = common.make_pbr_mat("ShadedGlow", palette["accent"], roughness=0.1, emission=palette["accent"], em_strength=11.0)
    return primary, accent, glow


def maybe_wireframe(obj, style):
    if style == "wireframe":
        mod = obj.modifiers.new("Wire", "WIREFRAME")
        mod.thickness = 0.035


def look_at(obj, target):
    direction = target - obj.location
    rot_quat = direction.to_track_quat("-Z", "Y")
    obj.rotation_euler = rot_quat.to_euler()


def build_vortex_corridor(scene, frames, mats, style, speed, seed):
    from mathutils import Vector

    primary, accent, glow = mats
    # Build tunnel strictly along +Y (camera starts at Y=0 looking along +Y, flying forward to Y=+20)
    for i in range(22):
        y_pos = 2.0 + i * 2.0
        bpy.ops.mesh.primitive_torus_add(
            major_segments=6,
            minor_segments=12,
            major_radius=3.5,
            minor_radius=0.28,
            location=(0.0, y_pos, 0.0),
            rotation=(math.radians(90.0), i * 0.20, 0.0),
        )
        rib = bpy.context.active_object
        rib.data.materials.append(primary)
        maybe_wireframe(rib, style)
        rib.keyframe_insert(data_path="rotation_euler", frame=1)
        rib.rotation_euler[1] += math.radians((32.0 if i % 2 == 0 else -32.0) * speed)
        rib.keyframe_insert(data_path="rotation_euler", frame=frames)

        if i % 2 == 0:
            bpy.ops.mesh.primitive_torus_add(
                major_segments=48,
                minor_segments=12,
                major_radius=2.15,
                minor_radius=0.05,
                location=(0.0, y_pos + 0.5, 0.0),
                rotation=(math.radians(90.0), 0.0, 0.0),
            )
            ring = bpy.context.active_object
            ring.data.materials.append(accent)
            ring.keyframe_insert(data_path="scale", frame=1)
            ring.scale = (1.16, 1.16, 1.16)
            ring.keyframe_insert(data_path="scale", frame=max(2, frames // 2))
            ring.scale = (1.0, 1.0, 1.0)
            ring.keyframe_insert(data_path="scale", frame=frames)

    rng = random.Random(seed)
    for j in range(14):
        a0 = j * (math.tau / 7.0)
        y_pos = 5.0 + j * 2.4
        r = 1.1 + (j % 3) * 0.35
        bpy.ops.mesh.primitive_ico_sphere_add(
            subdivisions=2, radius=0.18 + (j % 2) * 0.07, location=(math.cos(a0) * r, y_pos, math.sin(a0) * r)
        )
        orb = bpy.context.active_object
        orb.data.materials.append(accent if j % 2 == 0 else primary)
        for f in range(1, frames + 1, max(1, frames // 12)):
            t = (f - 1) / float(max(1, frames - 1))
            a = a0 + t * math.tau * 0.7 * speed
            orb.location = (math.cos(a) * r, y_pos, math.sin(a) * r)
            orb.keyframe_insert(data_path="location", frame=f)

    # Twin-star beacon at end of corridor
    for sx in (-0.42, 0.42):
        bpy.ops.mesh.primitive_uv_sphere_add(radius=0.25, location=(sx, 48.0, 0.25))
        bpy.context.active_object.data.materials.append(glow)

    cam_data = bpy.data.cameras.new("GuideCam")
    cam_data.lens = 28.0
    cam = bpy.data.objects.new("GuideCam", cam_data)
    scene.collection.objects.link(cam)
    scene.camera = cam

    for f in (1, max(2, frames // 3), max(3, (2 * frames) // 3), frames):
        t = (f - 1) / float(max(1, frames - 1))
        cam.location = (math.sin(t * math.pi) * 0.22, 0.5 + t * 20.0 * speed, math.cos(t * math.tau) * 0.10)
        cam.rotation_euler = (math.radians(90.0), math.radians(-14.0 + 28.0 * t), 0.0)
        cam.keyframe_insert(data_path="location", frame=f)
        cam.keyframe_insert(data_path="rotation_euler", frame=f)

    common.add_light(scene, "CoreWarm", "POINT", (0.0, 34.0, 0.5), 16000.0, (1.0, 0.65, 0.28), 3.0)
    common.add_light(scene, "MidWarm", "POINT", (0.0, 14.0, -0.5), 5500.0, (0.95, 0.60, 0.25), 2.0)
    common.add_light(scene, "RimCool1", "POINT", (-2.6, 8.0, 2.2), 3000.0, (0.35, 0.56, 0.88), 2.0)
    common.add_light(scene, "RimCool2", "POINT", (2.6, 24.0, 2.2), 3500.0, (0.35, 0.56, 0.88), 2.0)
    return cam


def build_cathedral_orbit(scene, frames, mats, style, speed, seed):
    from mathutils import Vector

    primary, accent, glow = mats
    # Ground mirror floor
    bpy.ops.mesh.primitive_plane_add(size=40.0, location=(0.0, 0.0, -2.5))
    bpy.context.active_object.data.materials.append(primary)

    # Central monumental spire
    bpy.ops.mesh.primitive_cone_add(vertices=8, radius1=1.35, radius2=0.18, depth=9.5, location=(0.0, 0.0, 2.2))
    spire = bpy.context.active_object
    spire.data.materials.append(primary)
    maybe_wireframe(spire, style)

    # Floating ring of gothic columns
    for i in range(12):
        a = i * (math.tau / 12.0)
        bpy.ops.mesh.primitive_cylinder_add(
            vertices=6, radius=0.32, depth=8.0, location=(math.cos(a) * 5.2, math.sin(a) * 5.2, 1.5)
        )
        col = bpy.context.active_object
        col.data.materials.append(primary)
        maybe_wireframe(col, style)

    # Three counter-rotating glowing celestial rings around spire
    for k in range(3):
        bpy.ops.mesh.primitive_torus_add(
            major_segments=64, minor_segments=12, major_radius=2.3 + k * 0.75, minor_radius=0.055, location=(0.0, 0.0, 1.6 + k * 0.6)
        )
        ring = bpy.context.active_object
        ring.data.materials.append(accent)
        ring.rotation_euler = (math.radians(25 * (k + 1)), math.radians(15 * k), 0.0)
        ring.keyframe_insert(data_path="rotation_euler", frame=1)
        ring.rotation_euler[2] += math.radians((120.0 if k % 2 == 0 else -120.0) * speed)
        ring.rotation_euler[0] += math.radians(40.0 * speed)
        ring.keyframe_insert(data_path="rotation_euler", frame=frames)

    # Beacon orb above spire
    bpy.ops.mesh.primitive_uv_sphere_add(radius=0.45, location=(0.0, 0.0, 7.6))
    bpy.context.active_object.data.materials.append(glow)

    cam_data = bpy.data.cameras.new("GuideCam")
    cam_data.lens = 30.0
    cam = bpy.data.objects.new("GuideCam", cam_data)
    scene.collection.objects.link(cam)
    scene.camera = cam

    target = Vector((0.0, 0.0, 2.0))
    for f in range(1, frames + 1, max(1, frames // 16)):
        t = (f - 1) / float(max(1, frames - 1))
        ang = t * math.tau * 0.45 * speed
        cam.location = (math.cos(ang) * 9.5, math.sin(ang) * 9.5, 0.8 + t * 2.8)
        look_at(cam, target)
        cam.keyframe_insert(data_path="location", frame=f)
        cam.keyframe_insert(data_path="rotation_euler", frame=f)

    common.add_light(scene, "KeyWarm", "POINT", (0.0, 0.0, 7.6), 14000.0, (1.0, 0.62, 0.25), 2.5)
    common.add_light(scene, "RimCool", "POINT", (-8.0, -8.0, 5.0), 8000.0, (0.35, 0.58, 0.90), 3.0)
    return cam


def build_monolith_rise(scene, frames, mats, style, speed, seed):
    from mathutils import Vector

    primary, accent, glow = mats
    rng = random.Random(seed)
    # Parting monumental obelisks flanking a central glowing fissure
    for i in range(18):
        side = -1.0 if i % 2 == 0 else 1.0
        row = i // 2
        x0 = side * (2.2 + (row % 3) * 0.85)
        y0 = 3.0 + row * 2.8
        h = rng.uniform(5.0, 11.0)
        bpy.ops.mesh.primitive_cube_add(size=1.0, location=(x0, y0, h * 0.35 - 2.0))
        ob = bpy.context.active_object
        ob.scale = (rng.uniform(0.6, 1.3), rng.uniform(0.6, 1.3), h)
        ob.data.materials.append(primary)
        maybe_wireframe(ob, style)
        ob.keyframe_insert(data_path="location", frame=1)
        ob.location.z += (0.8 + (row % 3) * 0.4) * speed
        ob.keyframe_insert(data_path="location", frame=frames)

    # Central glowing copper fissure beam
    bpy.ops.mesh.primitive_cube_add(size=1.0, location=(0.0, 16.0, -1.6))
    beam = bpy.context.active_object
    beam.scale = (0.35, 32.0, 0.12)
    beam.data.materials.append(glow)

    # Floating glowing monolith crest ahead
    bpy.ops.mesh.primitive_ico_sphere_add(subdivisions=1, radius=1.2, location=(0.0, 26.0, 4.5))
    crest = bpy.context.active_object
    crest.data.materials.append(accent)
    crest.keyframe_insert(data_path="rotation_euler", frame=1)
    crest.rotation_euler = (math.radians(60 * speed), 0.0, math.radians(140 * speed))
    crest.keyframe_insert(data_path="rotation_euler", frame=frames)

    cam_data = bpy.data.cameras.new("GuideCam")
    cam_data.lens = 26.0
    cam = bpy.data.objects.new("GuideCam", cam_data)
    scene.collection.objects.link(cam)
    scene.camera = cam

    for f in (1, max(2, frames // 2), frames):
        t = (f - 1) / float(max(1, frames - 1))
        cam.location = (0.0, 0.0 + t * 11.0 * speed, -0.8 + t * 4.6)
        look_at(cam, Vector((0.0, 26.0, 3.8 + t * 1.2)))
        cam.keyframe_insert(data_path="location", frame=f)
        cam.keyframe_insert(data_path="rotation_euler", frame=f)

    common.add_light(scene, "FissureLight", "POINT", (0.0, 14.0, 0.5), 12000.0, (1.0, 0.60, 0.22), 2.5)
    common.add_light(scene, "SkyRim", "POINT", (0.0, 22.0, 12.0), 9000.0, (0.38, 0.58, 0.88), 4.0)
    return cam


def build_orbital_spheres(scene, frames, mats, style, speed, seed):
    from mathutils import Vector

    primary, accent, glow = mats
    # Central luminous core
    bpy.ops.mesh.primitive_uv_sphere_add(radius=0.85, location=(0.0, 0.0, 0.0))
    bpy.context.active_object.data.materials.append(glow)

    # Nested gyroscope astrolabe rings + orbiting moons
    for k in range(5):
        r = 1.9 + k * 0.95
        bpy.ops.mesh.primitive_torus_add(major_segments=64, minor_segments=12, major_radius=r, minor_radius=0.055)
        ring = bpy.context.active_object
        ring.data.materials.append(accent if k % 2 == 0 else primary)
        ring.rotation_euler = (math.radians(22 * k), math.radians(31 * k), 0.0)
        ring.keyframe_insert(data_path="rotation_euler", frame=1)
        ring.rotation_euler[0] += math.radians((75 if k % 2 == 0 else -65) * speed)
        ring.rotation_euler[2] += math.radians((95 if k % 2 == 1 else -85) * speed)
        ring.keyframe_insert(data_path="rotation_euler", frame=frames)

        # Moon on this orbit
        bpy.ops.mesh.primitive_ico_sphere_add(subdivisions=2, radius=0.22 + (k % 2) * 0.14)
        moon = bpy.context.active_object
        moon.data.materials.append(primary if k % 2 == 0 else accent)
        maybe_wireframe(moon, style)
        for f in range(1, frames + 1, max(1, frames // 14)):
            t = (f - 1) / float(max(1, frames - 1))
            a = k * 1.1 + t * math.tau * (0.55 + 0.1 * k) * speed
            moon.location = (math.cos(a) * r, math.sin(a) * r, math.sin(a * 1.5) * 0.8)
            moon.keyframe_insert(data_path="location", frame=f)

    cam_data = bpy.data.cameras.new("GuideCam")
    cam_data.lens = 32.0
    cam = bpy.data.objects.new("GuideCam", cam_data)
    scene.collection.objects.link(cam)
    scene.camera = cam

    for f in range(1, frames + 1, max(1, frames // 12)):
        t = (f - 1) / float(max(1, frames - 1))
        ang = t * math.tau * 0.30 * speed
        cam.location = (math.cos(ang) * 9.2, math.sin(ang) * 9.2, 2.2 - t * 2.8)
        look_at(cam, Vector((0.0, 0.0, 0.0)))
        cam.keyframe_insert(data_path="location", frame=f)
        cam.keyframe_insert(data_path="rotation_euler", frame=f)

    common.add_light(scene, "CoreGlow", "POINT", (0.0, 0.0, 0.0), 15000.0, (1.0, 0.65, 0.25), 1.5)
    common.add_light(scene, "BackRim", "POINT", (-6.0, 8.0, 5.0), 6000.0, (0.35, 0.55, 0.88), 3.0)
    return cam


def build_falling_shards(scene, frames, mats, style, speed, seed):
    from mathutils import Vector

    primary, accent, glow = mats
    rng = random.Random(seed)
    for i in range(42):
        x = rng.uniform(-5.5, 5.5)
        y = rng.uniform(3.0, 24.0)
        z = rng.uniform(-3.0, 6.0)
        bpy.ops.mesh.primitive_cone_add(
            vertices=rng.choice([3, 4, 5]),
            radius1=rng.uniform(0.18, 0.65),
            radius2=0.02,
            depth=rng.uniform(0.8, 2.4),
            location=(x, y, z),
            rotation=(rng.uniform(0, 6.2), rng.uniform(0, 6.2), rng.uniform(0, 6.2)),
        )
        shard = bpy.context.active_object
        shard.data.materials.append(accent if i % 4 == 0 else primary)
        maybe_wireframe(shard, style)
        shard.keyframe_insert(data_path="location", frame=1)
        shard.keyframe_insert(data_path="rotation_euler", frame=1)
        shard.location.z -= rng.uniform(1.8, 4.5) * speed
        shard.rotation_euler[0] += rng.uniform(-1.5, 1.5) * speed
        shard.rotation_euler[2] += rng.uniform(-1.8, 1.8) * speed
        shard.keyframe_insert(data_path="location", frame=frames)
        shard.keyframe_insert(data_path="rotation_euler", frame=frames)

    # Distant horizon sun/orb
    bpy.ops.mesh.primitive_uv_sphere_add(radius=1.4, location=(0.0, 32.0, -1.0))
    bpy.context.active_object.data.materials.append(glow)

    cam_data = bpy.data.cameras.new("GuideCam")
    cam_data.lens = 28.0
    cam = bpy.data.objects.new("GuideCam", cam_data)
    scene.collection.objects.link(cam)
    scene.camera = cam

    for f in (1, max(2, frames // 2), frames):
        t = (f - 1) / float(max(1, frames - 1))
        cam.location = (math.sin(t * math.pi) * 0.6, 0.0 + t * 9.0 * speed, 2.6 - t * 3.8 * speed)
        look_at(cam, Vector((0.0, 22.0, -0.5 - t * 1.2)))
        cam.keyframe_insert(data_path="location", frame=f)
        cam.keyframe_insert(data_path="rotation_euler", frame=f)

    common.add_light(scene, "HorizonWarm", "POINT", (0.0, 26.0, 0.0), 16000.0, (1.0, 0.62, 0.24), 3.0)
    common.add_light(scene, "TopCool", "POINT", (0.0, 8.0, 9.0), 6000.0, (0.35, 0.56, 0.88), 4.0)
    return cam


def build_wave_horizon(scene, frames, mats, style, speed, seed):
    from mathutils import Vector

    primary, accent, glow = mats
    # Undulating grid terrain
    bpy.ops.mesh.primitive_grid_add(x_subdivisions=42, y_subdivisions=42, size=34.0, location=(0.0, 14.0, -1.5))
    grid = bpy.context.active_object
    grid.data.materials.append(primary)
    maybe_wireframe(grid, style)

    # Animate wave displacement with a Wave modifier (fast & native across Blender 4.x–5.2!)
    wave = grid.modifiers.new("OceanWave", "WAVE")
    wave.height = 0.65
    wave.width = 2.6
    wave.speed = 0.08 * speed
    wave.narrowness = 1.6

    # Glowing twin stars over horizon
    for sx in (-1.2, 1.2):
        bpy.ops.mesh.primitive_uv_sphere_add(radius=0.65, location=(sx, 34.0, 3.8))
        bpy.context.active_object.data.materials.append(glow)

    # Floating luminous rings skimming above waves
    for k in range(3):
        bpy.ops.mesh.primitive_torus_add(
            major_segments=64, minor_segments=12, major_radius=3.5 + k * 2.2, minor_radius=0.06, location=(0.0, 18.0 + k * 4.0, 1.2 + k * 0.5)
        )
        ring = bpy.context.active_object
        ring.data.materials.append(accent)
        ring.rotation_euler = (math.radians(78.0), 0.0, 0.0)
        ring.keyframe_insert(data_path="rotation_euler", frame=1)
        ring.rotation_euler[1] = math.radians((30 if k % 2 == 0 else -30) * speed)
        ring.keyframe_insert(data_path="rotation_euler", frame=frames)

    cam_data = bpy.data.cameras.new("GuideCam")
    cam_data.lens = 28.0
    cam = bpy.data.objects.new("GuideCam", cam_data)
    scene.collection.objects.link(cam)
    scene.camera = cam

    for f in (1, max(2, frames // 2), frames):
        t = (f - 1) / float(max(1, frames - 1))
        cam.location = (math.sin(t * math.pi) * 0.8, 0.0 + t * 8.5 * speed, 1.2 + math.sin(t * math.pi) * 0.5)
        look_at(cam, Vector((0.0, 32.0, 2.2)))
        cam.keyframe_insert(data_path="location", frame=f)
        cam.keyframe_insert(data_path="rotation_euler", frame=f)

    common.add_light(scene, "TwinWarm", "POINT", (0.0, 30.0, 4.5), 18000.0, (1.0, 0.62, 0.25), 4.0)
    common.add_light(scene, "SkyFill", "POINT", (0.0, 8.0, 10.0), 5000.0, (0.35, 0.56, 0.88), 5.0)
    return cam


SCENES = {
    "vortex_corridor": build_vortex_corridor,
    "cathedral_orbit": build_cathedral_orbit,
    "monolith_rise": build_monolith_rise,
    "orbital_spheres": build_orbital_spheres,
    "falling_shards": build_falling_shards,
    "wave_horizon": build_wave_horizon,
}


def main():
    params_path = sys.argv[sys.argv.index("--") + 1]
    with open(params_path, "r", encoding="utf-8") as f:
        params = json.load(f)

    style = (params.get("style") or "shaded").strip().lower()
    if style == "clay" and not params.get("engine"):
        params["engine"] = "workbench"
    scene, frames = common.configure_scene(params, default_samples=16)
    palette = common.get_palette(params)
    common.setup_world(scene, palette["bg"], strength=0.75)

    mats = build_materials(style, palette)
    scene_name = (params.get("scene") or "vortex_corridor").strip().lower()
    builder = SCENES.get(scene_name, build_vortex_corridor)
    speed = max(0.2, min(3.0, float(params.get("speed", 1.0))))
    seed = int(params.get("seed", 42))

    cam = builder(scene, frames, mats, style, speed, seed)
    common.set_bezier_interpolation(cam)
    common.setup_extra_passes(scene, params)
    bpy.ops.render.render(animation=True)
    print("MOTION_GUIDE_DONE")


if __name__ == "__main__":
    main()
