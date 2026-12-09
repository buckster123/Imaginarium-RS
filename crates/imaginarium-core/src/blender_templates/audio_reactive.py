"""Preset: audio_reactive — Beat-locked & energy-driven 3D procedural visualizers."""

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


def sample_audio_curve(params, frame, fps):
    """Return (energy_0_1, beat_pulse_0_1) at the given 1-based frame."""
    in_s = float(params.get("in_s", 0.0))
    t = in_s + (frame - 1) / float(fps)
    eps = params.get("energy_per_sec") or []
    if eps:
        idx = int(max(0, min(len(eps) - 1, math.floor(t))))
        nxt = min(len(eps) - 1, idx + 1)
        frac = max(0.0, min(1.0, t - math.floor(t)))
        energy = float(eps[idx]) * (1.0 - frac) + float(eps[nxt]) * frac
    else:
        energy = 0.5 + 0.35 * math.sin(t * 2.4)

    downbeats = params.get("downbeats_s") or []
    pulse = 0.0
    for db in downbeats:
        dt = t - float(db)
        if 0.0 <= dt < 0.35:
            pulse = max(pulse, math.exp(-dt * 11.0))
    if not downbeats:
        bpm = float(params.get("bpm") or 110.0)
        period = 60.0 / max(40.0, bpm)
        phase = (t % period) / period
        pulse = math.exp(-phase * 7.0)
    return max(0.0, min(1.0, energy)), max(0.0, min(1.0, pulse))


def look_at(obj, target):
    rot_quat = (target - obj.location).to_track_quat("-Z", "Y")
    obj.rotation_euler = rot_quat.to_euler()


def main():
    from mathutils import Vector

    params_path = sys.argv[sys.argv.index("--") + 1]
    with open(params_path, "r", encoding="utf-8") as f:
        params = json.load(f)

    scene, frames = common.configure_scene(params, default_samples=16)
    palette = common.get_palette(params)
    common.setup_world(scene, palette["bg"], strength=0.65)
    fps = int(params["fps"])
    intensity = max(0.2, min(3.0, float(params.get("intensity", 1.0))))
    scene_name = (params.get("scene") or "chladni_grid").strip().lower()

    mat_primary = common.make_pbr_mat("AudioPrimary", palette["primary"], metallic=0.35, roughness=0.4)
    mat_accent = common.make_pbr_mat(
        "AudioAccent", palette["accent"], metallic=0.88, roughness=0.22, emission=palette["accent"], em_strength=2.6
    )
    mat_glow = common.make_pbr_mat(
        "AudioGlow", palette["accent"], roughness=0.1, emission=palette["accent"], em_strength=9.0
    )

    cam_data = bpy.data.cameras.new("AudioCam")
    cam_data.lens = 30.0
    cam = bpy.data.objects.new("AudioCam", cam_data)
    scene.collection.objects.link(cam)
    scene.camera = cam

    step = max(1, int(fps // 6))  # 6 keyframes/sec catches every beat pulse cleanly!
    key_frames = list(range(1, frames + 1, step))
    if key_frames[-1] != frames:
        key_frames.append(frames)

    if scene_name == "orbital_rings":
        bpy.ops.mesh.primitive_uv_sphere_add(radius=0.65, location=(0.0, 0.0, 0.0))
        core = bpy.context.active_object
        core.data.materials.append(mat_glow)
        rings = []
        for k in range(7):
            bpy.ops.mesh.primitive_torus_add(
                major_segments=64, minor_segments=12, major_radius=1.5 + k * 0.65, minor_radius=0.055
            )
            r = bpy.context.active_object
            r.data.materials.append(mat_accent if k % 2 == 0 else mat_primary)
            rings.append(r)

        for f in key_frames:
            t = (f - 1) / float(max(1, frames - 1))
            e, p = sample_audio_curve(params, f, fps)
            s_core = 0.85 + (0.45 * e + 0.55 * p) * intensity
            core.scale = (s_core, s_core, s_core)
            core.keyframe_insert(data_path="scale", frame=f)
            for k, r in enumerate(rings):
                s = 1.0 + (0.14 * e + 0.22 * p * (1.0 - k * 0.08)) * intensity
                r.scale = (s, s, s)
                r.rotation_euler = (
                    t * math.pi * (0.8 + 0.15 * k) * (1 if k % 2 == 0 else -1),
                    t * math.pi * 0.5 + p * 0.25 * intensity,
                    k * 0.5 + t * math.tau * 0.35,
                )
                r.keyframe_insert(data_path="scale", frame=f)
                r.keyframe_insert(data_path="rotation_euler", frame=f)
            ang = t * math.tau * 0.25
            cam.location = (math.cos(ang) * 9.5, math.sin(ang) * 9.5, 2.2 * math.sin(t * math.pi))
            look_at(cam, Vector((0.0, 0.0, 0.0)))
            cam.keyframe_insert(data_path="location", frame=f)
            cam.keyframe_insert(data_path="rotation_euler", frame=f)

    elif scene_name == "copper_filaments":
        strands = []
        for k in range(18):
            a0 = k * (math.tau / 18.0)
            bpy.ops.mesh.primitive_cylinder_add(
                vertices=10, radius=0.045, depth=14.0, location=(math.cos(a0) * 1.8, math.sin(a0) * 1.8, 0.0)
            )
            st = bpy.context.active_object
            st.data.materials.append(mat_accent if k % 2 == 0 else mat_primary)
            strands.append((k, a0, st))

        for f in key_frames:
            t = (f - 1) / float(max(1, frames - 1))
            e, p = sample_audio_curve(params, f, fps)
            for k, a0, st in strands:
                ang = a0 + t * math.tau * 0.5
                rad = 1.4 + (0.8 * e + 1.1 * p) * intensity * (0.7 + 0.3 * math.sin(k * 1.3 + t * 6.0))
                st.location = (math.cos(ang) * rad, math.sin(ang) * rad, math.sin(ang * 2.0) * 0.5)
                st.rotation_euler = (math.radians(18.0 * math.sin(ang)), math.radians(18.0 * math.cos(ang)), ang)
                st.keyframe_insert(data_path="location", frame=f)
                st.keyframe_insert(data_path="rotation_euler", frame=f)
            cam.location = (0.0, -7.8 + t * 2.2, 0.6 * math.sin(t * math.tau))
            look_at(cam, Vector((0.0, 0.0, 0.0)))
            cam.keyframe_insert(data_path="location", frame=f)
            cam.keyframe_insert(data_path="rotation_euler", frame=f)

    elif scene_name == "obsidian_monolith":
        # Central breathing molten core surrounded by 16 fractured monolith slabs
        bpy.ops.mesh.primitive_ico_sphere_add(subdivisions=2, radius=1.1, location=(0.0, 0.0, 0.0))
        core = bpy.context.active_object
        core.data.materials.append(mat_glow)
        slabs = []
        rng = random.Random(int(params.get("seed", 42)))
        for k in range(16):
            a = k * (math.tau / 16.0)
            z = rng.uniform(-1.5, 1.5)
            bpy.ops.mesh.primitive_cube_add(size=1.0, location=(math.cos(a) * 1.8, math.sin(a) * 1.8, z))
            s = bpy.context.active_object
            s.scale = (0.45, 0.9, rng.uniform(1.6, 3.2))
            s.rotation_euler = (0.0, 0.0, a)
            s.data.materials.append(mat_primary)
            slabs.append((k, a, z, s))

        for f in key_frames:
            t = (f - 1) / float(max(1, frames - 1))
            e, p = sample_audio_curve(params, f, fps)
            sc = 0.8 + (0.45 * e + 0.6 * p) * intensity
            core.scale = (sc, sc, sc)
            core.keyframe_insert(data_path="scale", frame=f)
            for k, a, z, s in slabs:
                spread = 1.65 + (0.65 * e + 1.15 * p) * intensity
                ang = a + t * 0.7
                s.location = (math.cos(ang) * spread, math.sin(ang) * spread, z + math.sin(t * 5.0 + k) * 0.25)
                s.rotation_euler = (0.12 * p, 0.0, ang)
                s.keyframe_insert(data_path="location", frame=f)
                s.keyframe_insert(data_path="rotation_euler", frame=f)
            ang_c = t * math.tau * 0.22
            cam.location = (math.cos(ang_c) * 8.2, math.sin(ang_c) * 8.2, 1.4 - t * 1.2)
            look_at(cam, Vector((0.0, 0.0, 0.0)))
            cam.keyframe_insert(data_path="location", frame=f)
            cam.keyframe_insert(data_path="rotation_euler", frame=f)

    elif scene_name == "star_tunnel":
        rings = []
        for k in range(20):
            bpy.ops.mesh.primitive_torus_add(
                major_segments=32, minor_segments=8, major_radius=2.8, minor_radius=0.05,
                location=(0.0, 2.5 + k * 2.0, 0.0), rotation=(math.radians(90.0), k * 0.25, 0.0)
            )
            r = bpy.context.active_object
            r.data.materials.append(mat_accent if k % 2 == 0 else mat_primary)
            rings.append((k, r))
        for f in key_frames:
            t = (f - 1) / float(max(1, frames - 1))
            e, p = sample_audio_curve(params, f, fps)
            for k, r in rings:
                sc = 1.0 + (0.18 * e + 0.28 * p) * intensity * (0.6 + 0.4 * math.sin(k * 0.8 + t * 8.0))
                r.scale = (sc, sc, sc)
                r.keyframe_insert(data_path="scale", frame=f)
            cam.location = (0.0, 0.5 + t * 22.0, 0.0)
            cam.rotation_euler = (math.radians(90.0), math.radians(t * 36.0), 0.0)
            cam.keyframe_insert(data_path="location", frame=f)
            cam.keyframe_insert(data_path="rotation_euler", frame=f)

    else:  # chladni_grid (default — iconic CASTOR acoustic standing-wave plate!)
        bars = []
        n = 11
        spacing = 0.72
        offset = (n - 1) * spacing * 0.5
        for ix in range(n):
            for iy in range(n):
                x = ix * spacing - offset
                y = iy * spacing - offset
                bpy.ops.mesh.primitive_cube_add(size=0.42, location=(x, y, 0.0))
                b = bpy.context.active_object
                dist = math.hypot(x, y)
                b.data.materials.append(mat_accent if (ix + iy) % 2 == 0 else mat_primary)
                bars.append((ix, iy, x, y, dist, b))

        for f in key_frames:
            t = (f - 1) / float(max(1, frames - 1))
            e, p = sample_audio_curve(params, f, fps)
            for ix, iy, x, y, dist, b in bars:
                # Chladni standing-wave mode: cos(3*x)*cos(2*y) - cos(2*x)*cos(3*y)
                mode = abs(
                    math.cos(0.95 * x + t * 3.0) * math.cos(0.65 * y - t * 2.0)
                    - math.cos(0.65 * x) * math.cos(0.95 * y)
                )
                h_scale = 0.25 + (0.9 + 2.4 * mode) * (0.35 + 0.85 * e + 0.9 * p) * intensity
                b.scale = (1.0, 1.0, h_scale)
                b.location.z = h_scale * 0.21
                b.keyframe_insert(data_path="scale", frame=f)
                b.keyframe_insert(data_path="location", frame=f)
            ang = -0.6 + t * 1.15
            cam.location = (math.sin(ang) * 9.8, -math.cos(ang) * 9.8, 5.2 - t * 1.2)
            look_at(cam, Vector((0.0, 0.0, 0.4)))
            cam.keyframe_insert(data_path="location", frame=f)
            cam.keyframe_insert(data_path="rotation_euler", frame=f)

    common.add_light(scene, "KeyWarm", "POINT", (4.0, -5.0, 7.0), 12000.0, palette["accent"], 2.5)
    common.add_light(scene, "RimCool", "POINT", (-6.0, 6.0, 5.0), 7500.0, palette["rim"], 3.0)
    common.set_bezier_interpolation(cam)
    common.setup_extra_passes(scene, params)
    bpy.ops.render.render(animation=True)
    print("AUDIO_REACTIVE_DONE")


if __name__ == "__main__":
    main()
