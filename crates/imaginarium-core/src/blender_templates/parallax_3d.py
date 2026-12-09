"""Preset: parallax_3d — True 3D Z-plane camera projection for NB3 decomposed RGBA layers."""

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


def main():
    params_path = sys.argv[sys.argv.index("--") + 1]
    with open(params_path, "r", encoding="utf-8") as f:
        params = json.load(f)

    scene, frames = common.configure_scene(params, default_samples=16)
    palette = common.get_palette(params)
    common.setup_world(scene, palette["bg"], strength=0.35)

    layers = params.get("layer_paths", [])
    if not layers:
        raise RuntimeError("parallax_3d requires at least one image layer")

    w = float(params["width"])
    h = float(params["height"])
    aspect = w / max(h, 1.0)
    lens_mm = float(params.get("lens_mm", 35.0))
    sensor_w = 36.0
    fov_x = 2.0 * math.atan(sensor_w / (2.0 * lens_mm))

    cam_data = bpy.data.cameras.new("ParallaxCam")
    cam_data.lens = lens_mm
    cam_data.sensor_width = sensor_w
    cam_data.clip_start = 0.05
    cam_data.clip_end = 150.0
    cam = bpy.data.objects.new("ParallaxCam", cam_data)
    scene.collection.objects.link(cam)
    scene.camera = cam

    dof_fstop = float(params.get("dof_fstop", 0.0))
    if dof_fstop > 0.0:
        cam_data.dof.use_dof = True
        cam_data.dof.focus_distance = float(params.get("focus_distance", 7.5))
        cam_data.dof.aperture_fstop = dof_fstop

    # Distribute layer #0 (BG) deepest at z=-12m, foreground #1..#N closer toward camera
    spread = max(1.0, min(14.0, float(params.get("depth_spread_m", 7.5))))
    bg_dist = 12.0
    fg_min_dist = max(2.8, bg_dist - spread)
    n_layers = len(layers)

    for idx, img_path in enumerate(layers):
        if n_layers == 1:
            dist = bg_dist
        elif idx == 0:
            dist = bg_dist
        else:
            frac = idx / float(max(1, n_layers - 1))
            dist = bg_dist - frac * (bg_dist - fg_min_dist)

        # Overscan slightly so edge parallax never reveals empty borders
        overscan = 1.12 if idx == 0 else 1.04
        plane_w = 2.0 * dist * math.tan(fov_x / 2.0) * overscan
        plane_h = plane_w / aspect

        bpy.ops.mesh.primitive_plane_add(
            size=1.0,
            location=(0.0, dist, 0.0),
            rotation=(math.radians(90.0), 0.0, 0.0),
        )
        card = bpy.context.active_object
        card.name = f"Layer_{idx:02d}"
        card.scale = (plane_w, plane_h, 1.0)

        mat = bpy.data.materials.new(f"MatLayer_{idx:02d}")
        mat.use_nodes = True
        nt = mat.node_tree
        nt.nodes.clear()

        tex = nt.nodes.new("ShaderNodeTexImage")
        img = bpy.data.images.load(img_path, check_existing=False)
        img.alpha_mode = "STRAIGHT"
        tex.image = img
        tex.extension = "CLIP"

        bsdf = nt.nodes.new("ShaderNodeBsdfPrincipled")
        # Thin Wall mode (Blender 5.2+) keeps thin alpha cards artifact-free
        if "Thin Film Thickness" in bsdf.inputs:
            pass
        if "Subsurface Weight" in bsdf.inputs:
            bsdf.inputs["Subsurface Weight"].default_value = 0.0
        bsdf.inputs["Roughness"].default_value = 0.95
        bsdf.inputs["Specular IOR Level"].default_value = 0.02
        bsdf.inputs["Emission Strength"].default_value = 0.96

        out = nt.nodes.new("ShaderNodeOutputMaterial")
        nt.links.new(tex.outputs["Color"], bsdf.inputs["Base Color"])
        nt.links.new(tex.outputs["Color"], bsdf.inputs["Emission Color"])
        if idx > 0:
            nt.links.new(tex.outputs["Alpha"], bsdf.inputs["Alpha"])
        nt.links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])

        if hasattr(mat, "blend_method"):
            mat.blend_method = "BLEND" if idx > 0 else "OPAQUE"
        if hasattr(mat, "surface_render_method"):
            mat.surface_render_method = "BLENDED" if idx > 0 else "DITHERED"
        card.data.materials.append(mat)

    # Optional floating 3D embers/dust/snow motes drifting between depth planes
    particles_mode = (params.get("particles") or "embers").strip().lower()
    if particles_mode != "none":
        rng = random.Random(int(params.get("seed", 42)))
        p_color = (
            palette["accent"]
            if particles_mode == "embers"
            else (0.85, 0.90, 0.98)
            if particles_mode == "snow"
            else (0.65, 0.72, 0.80)
        )
        p_mat = common.make_pbr_mat(
            "ParticleMote",
            p_color,
            roughness=0.2,
            emission=p_color,
            em_strength=4.5 if particles_mode == "embers" else 1.4,
        )
        count = 48 if particles_mode == "embers" else 64
        for p_idx in range(count):
            dist_p = rng.uniform(fg_min_dist * 0.85, bg_dist * 0.92)
            span_x = dist_p * math.tan(fov_x / 2.0) * 1.05
            span_z = span_x / aspect
            x0 = rng.uniform(-span_x, span_x)
            z0 = rng.uniform(-span_z, span_z)
            radius = rng.uniform(0.012, 0.032) * (dist_p / 6.0)
            bpy.ops.mesh.primitive_ico_sphere_add(
                subdivisions=1, radius=radius, location=(x0, dist_p, z0)
            )
            mote = bpy.context.active_object
            mote.data.materials.append(p_mat)
            mote.keyframe_insert(data_path="location", frame=1)
            drift_z = rng.uniform(0.35, 1.1) if particles_mode == "embers" else rng.uniform(-1.2, -0.35)
            drift_x = rng.uniform(-0.6, 0.6)
            mote.location = (x0 + drift_x, dist_p, z0 + drift_z)
            mote.keyframe_insert(data_path="location", frame=frames)

    # Camera animation
    move = (params.get("camera_move") or "push_in").strip().lower()
    intensity = max(0.1, min(2.5, float(params.get("intensity", 1.0))))
    for f in (1, max(2, frames // 2), frames):
        t = (f - 1) / float(max(1, frames - 1))
        if move == "pull_back":
            loc = (0.0, 1.4 * intensity * (1.0 - t), 0.0)
            rot = (math.radians(90.0), 0.0, 0.0)
        elif move == "arc_left":
            x = -0.85 * intensity * t
            loc = (x, 0.55 * intensity * t, 0.08 * math.sin(t * math.pi))
            rot = (math.radians(90.0), 0.0, math.radians(-3.2 * intensity * t))
        elif move == "arc_right":
            x = 0.85 * intensity * t
            loc = (x, 0.55 * intensity * t, 0.08 * math.sin(t * math.pi))
            rot = (math.radians(90.0), 0.0, math.radians(3.2 * intensity * t))
        elif move == "crane_up":
            loc = (0.0, 0.6 * intensity * t, -0.35 * intensity + 0.70 * intensity * t)
            rot = (math.radians(90.0 - 2.4 * intensity * t), 0.0, 0.0)
        elif move == "drift":
            loc = (
                0.45 * intensity * math.sin(t * math.pi),
                0.75 * intensity * t,
                0.18 * intensity * math.sin(t * math.tau * 0.5),
            )
            rot = (
                math.radians(90.0 + 1.0 * math.sin(t * math.pi)),
                math.radians(1.2 * intensity * math.sin(t * math.pi)),
                math.radians(-1.8 * intensity * math.sin(t * math.pi)),
            )
        else:  # push_in (default)
            loc = (0.0, 1.45 * intensity * t, 0.05 * intensity * math.sin(t * math.pi))
            rot = (math.radians(90.0), 0.0, 0.0)

        cam.location = loc
        cam.rotation_euler = rot
        cam.keyframe_insert(data_path="location", frame=f)
        cam.keyframe_insert(data_path="rotation_euler", frame=f)

    common.set_bezier_interpolation(cam)
    common.setup_extra_passes(scene, params)
    bpy.ops.render.render(animation=True)
    print("PARALLAX_3D_DONE")


if __name__ == "__main__":
    main()
