"""Preset: emblem_3d — Metallic 3D extrusion & studio rim-lit reveal from transparent PNG or SVG."""

import json
import math
import os
import sys
import bpy
from mathutils import Vector

SCRIPT_DIR = os.path.dirname(os.path.abspath(__file__))
if SCRIPT_DIR not in sys.path:
    sys.path.insert(0, SCRIPT_DIR)

import common


MATERIALS = {
    "brushed_copper": {"base": (0.86, 0.48, 0.20), "metallic": 0.95, "roughness": 0.24, "em": (0.95, 0.55, 0.20), "em_s": 0.35},
    "obsidian_glass": {"base": (0.04, 0.05, 0.07), "metallic": 0.25, "roughness": 0.08, "em": (0.35, 0.55, 0.85), "em_s": 0.15},
    "chrome": {"base": (0.90, 0.92, 0.96), "metallic": 1.0, "roughness": 0.10, "em": (0.80, 0.85, 0.95), "em_s": 0.10},
    "matte_gold": {"base": (0.92, 0.72, 0.28), "metallic": 0.94, "roughness": 0.30, "em": (0.95, 0.72, 0.28), "em_s": 0.28},
}


def look_at(obj, target):
    rot_quat = (target - obj.location).to_track_quat("-Z", "Y")
    obj.rotation_euler = rot_quat.to_euler()


def build_svg_emblem(svg_path, extrude_depth, mat):
    bpy.ops.import_curve.svg(filepath=svg_path)
    objs = [o for o in bpy.context.scene.objects if o.type == "CURVE"]
    if not objs:
        raise RuntimeError("SVG import produced no curves")
    # Normalize bounds around origin
    for o in objs:
        o.data.dimensions = "2D"
        o.data.extrude = max(0.002, extrude_depth * 0.05)
        o.data.bevel_depth = max(0.0008, extrude_depth * 0.012)
        o.data.bevel_resolution = 3
        o.data.materials.clear()
        o.data.materials.append(mat)
    # Create parent pivot and scale nicely to ~2.4 units wide
    pivot = bpy.data.objects.new("EmblemPivot", None)
    bpy.context.scene.collection.objects.link(pivot)
    xs, ys, zs = [], [], []
    for o in objs:
        for v in o.bound_box:
            co = o.matrix_world @ Vector(v)
            xs.append(co[0])
            ys.append(co[1])
            zs.append(co[2])
    cx = (min(xs) + max(xs)) * 0.5
    cy = (min(ys) + max(ys)) * 0.5
    cz = (min(zs) + max(zs)) * 0.5
    span = max(0.001, max(max(xs) - min(xs), max(ys) - min(ys)))
    scale = 2.4 / span
    for o in objs:
        dx = (o.location.x - cx) * scale
        dy = (o.location.y - cy) * scale
        dz = (o.location.z - cz) * scale
        # After +90deg X rotation, local Y becomes world Z and local Z becomes -world Y.
        o.location.x = dx
        o.location.y = -dz
        o.location.z = dy
        o.scale = (scale, scale, scale)
        o.rotation_euler = (math.radians(90.0), 0.0, 0.0)
        o.parent = pivot
    return pivot


def build_png_emblem(png_path, extrude_depth, mat_spec):
    """Build a crisp multi-slice 3D embossed metallic relief stack from a transparent RGBA PNG."""
    pivot = bpy.data.objects.new("EmblemPivot", None)
    bpy.context.scene.collection.objects.link(pivot)

    img = bpy.data.images.load(png_path, check_existing=False)
    img.alpha_mode = "STRAIGHT"
    aspect = float(img.size[0]) / float(max(1, img.size[1]))
    plane_h = 2.2
    plane_w = plane_h * aspect

    mat = bpy.data.materials.new("EmblemMetallicPNG")
    mat.use_nodes = True
    nt = mat.node_tree
    nt.nodes.clear()

    tex = nt.nodes.new("ShaderNodeTexImage")
    tex.image = img
    tex.extension = "CLIP"

    bsdf = nt.nodes.new("ShaderNodeBsdfPrincipled")
    bsdf.inputs["Metallic"].default_value = mat_spec["metallic"]
    bsdf.inputs["Roughness"].default_value = mat_spec["roughness"]
    bsdf.inputs["Emission Strength"].default_value = max(0.45, mat_spec["em_s"] * 1.6)

    out = nt.nodes.new("ShaderNodeOutputMaterial")
    nt.links.new(tex.outputs["Color"], bsdf.inputs["Base Color"])
    nt.links.new(tex.outputs["Color"], bsdf.inputs["Emission Color"])
    nt.links.new(tex.outputs["Alpha"], bsdf.inputs["Alpha"])
    nt.links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])

    if hasattr(mat, "blend_method"):
        mat.blend_method = "CLIP"
    if hasattr(mat, "surface_render_method"):
        mat.surface_render_method = "DITHERED"

    # Stack thin crisp slices along Y to give solid 3D rim thickness when orbiting
    slices = 7
    thickness = max(0.03, min(0.18, extrude_depth * 0.6))
    for i in range(slices):
        y_off = -thickness * 0.5 + (i / float(slices - 1)) * thickness
        bpy.ops.mesh.primitive_plane_add(
            size=1.0, location=(0.0, y_off, 0.0), rotation=(math.radians(90.0), 0.0, 0.0)
        )
        card = bpy.context.active_object
        card.scale = (plane_w, plane_h, 1.0)
        card.data.materials.append(mat)
        card.parent = pivot

    # Subtle obsidian reflective floor plane beneath the emblem
    bpy.ops.mesh.primitive_plane_add(size=18.0, location=(0.0, 0.0, -1.55))
    floor = bpy.context.active_object
    floor.data.materials.append(common.make_pbr_mat("ObsidianFloor", (0.015, 0.018, 0.024), metallic=0.2, roughness=0.14))
    return pivot


def main():
    params_path = sys.argv[sys.argv.index("--") + 1]
    with open(params_path, "r", encoding="utf-8") as f:
        params = json.load(f)

    scene, frames = common.configure_scene(params, default_samples=24)
    palette = common.get_palette(params)
    common.setup_world(scene, palette["bg"], strength=0.4)

    src_path = params.get("source_path") or ""
    if not src_path or not os.path.isfile(src_path):
        raise RuntimeError("emblem_3d requires a valid source PNG or SVG file")

    mat_name = (params.get("material") or "brushed_copper").strip().lower()
    mat_spec = MATERIALS.get(mat_name, MATERIALS["brushed_copper"])
    extrude_depth = float(params.get("extrude_depth", 0.14))

    if src_path.lower().endswith(".svg"):
        mat = common.make_pbr_mat(
            "EmblemSVG", mat_spec["base"], mat_spec["metallic"], mat_spec["roughness"], mat_spec["em"], mat_spec["em_s"]
        )
        pivot = build_svg_emblem(src_path, extrude_depth, mat)
    else:
        pivot = build_png_emblem(src_path, extrude_depth, mat_spec)

    # Animated sweeping warm tungsten rim light across the metallic relief
    key = common.add_light(scene, "SweepKey", "AREA", (-3.2, -3.5, 2.0), 900.0, palette["accent"], 2.2)
    key.keyframe_insert(data_path="location", frame=1)
    key.location = (3.4, -3.2, 2.2)
    key.keyframe_insert(data_path="location", frame=frames)
    common.add_light(scene, "CoolRim", "AREA", (0.0, 3.8, 2.6), 750.0, palette["rim"], 3.0)

    cam_data = bpy.data.cameras.new("EmblemCam")
    cam_data.lens = 50.0
    cam = bpy.data.objects.new("EmblemCam", cam_data)
    scene.collection.objects.link(cam)
    scene.camera = cam

    move = (params.get("camera_move") or "reveal_orbit").strip().lower()
    for f in (1, max(2, frames // 2), frames):
        t = (f - 1) / float(max(1, frames - 1))
        if move == "slow_push":
            cam.location = (0.0, -7.2 + t * 1.4, 0.15 - t * 0.15)
        elif move == "tilt_rise":
            cam.location = (0.0, -6.5, -1.0 + t * 1.5)
        else:  # reveal_orbit
            ang = math.radians(-18.0 + t * 36.0)
            dist = 6.6 - t * 0.65
            cam.location = (math.sin(ang) * dist, -math.cos(ang) * dist, 0.20 * math.sin(t * math.pi))
        look_at(cam, Vector((0.0, 0.0, 0.0)))
        cam.keyframe_insert(data_path="location", frame=f)
        cam.keyframe_insert(data_path="rotation_euler", frame=f)

    # Subtle emblem hover rotation
    pivot.keyframe_insert(data_path="rotation_euler", frame=1)
    pivot.rotation_euler = (0.0, 0.0, math.radians(10.0))
    pivot.keyframe_insert(data_path="rotation_euler", frame=frames)

    common.set_bezier_interpolation(cam)
    common.setup_extra_passes(scene, params)
    bpy.ops.render.render(animation=True)
    print("EMBLEM_3D_DONE")


if __name__ == "__main__":
    main()
