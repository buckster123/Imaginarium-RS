"""Shared helpers for Imaginarium-RS headless Blender 4.2–5.2+ render presets."""

import math
import os
import bpy

PALETTES = {
    "obsidian_copper": {
        "bg": (0.012, 0.016, 0.024),
        "primary": (0.09, 0.12, 0.16),
        "accent": (0.95, 0.56, 0.22),
        "rim": (0.32, 0.52, 0.82),
    },
    "nordic_slate": {
        "bg": (0.018, 0.026, 0.038),
        "primary": (0.14, 0.20, 0.27),
        "accent": (0.68, 0.82, 0.96),
        "rim": (0.88, 0.62, 0.34),
    },
    "monochrome": {
        "bg": (0.015, 0.015, 0.017),
        "primary": (0.22, 0.22, 0.24),
        "accent": (0.92, 0.92, 0.95),
        "rim": (0.55, 0.55, 0.60),
    },
    "emerald_abyss": {
        "bg": (0.008, 0.022, 0.020),
        "primary": (0.06, 0.16, 0.14),
        "accent": (0.20, 0.90, 0.64),
        "rim": (0.85, 0.65, 0.25),
    },
    "solar_ember": {
        "bg": (0.022, 0.010, 0.008),
        "primary": (0.15, 0.08, 0.07),
        "accent": (1.00, 0.42, 0.12),
        "rim": (0.95, 0.78, 0.38),
    },
}


def parse_hex_color(value, fallback):
    if not isinstance(value, str):
        return fallback
    s = value.strip().lstrip("#")
    if len(s) != 6:
        return fallback
    try:
        r = int(s[0:2], 16) / 255.0
        g = int(s[2:4], 16) / 255.0
        b = int(s[4:6], 16) / 255.0
        # Convert approximate sRGB to linear for Blender shaders
        return tuple(pow(c, 2.2) for c in (r, g, b))
    except ValueError:
        return fallback


def get_palette(params):
    name = (params.get("palette") or "obsidian_copper").strip().lower()
    base = dict(PALETTES.get(name, PALETTES["obsidian_copper"]))
    if params.get("bg_color"):
        base["bg"] = parse_hex_color(params["bg_color"], base["bg"])
    if params.get("accent_color"):
        base["accent"] = parse_hex_color(params["accent_color"], base["accent"])
    return base


def available_engines():
    return [
        e.identifier
        for e in bpy.types.RenderSettings.bl_rna.properties["engine"].enum_items
    ]


def configure_scene(params, default_samples=16):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    scene.render.resolution_x = int(params["width"])
    scene.render.resolution_y = int(params["height"])
    scene.render.resolution_percentage = 100
    scene.render.fps = int(params["fps"])
    frames = max(1, int(round(float(params["dur_s"]) * float(params["fps"]))))
    scene.frame_start = 1
    scene.frame_end = frames

    req_engine = (params.get("engine") or "eevee").strip().lower()
    avail = available_engines()
    if req_engine == "workbench" and "BLENDER_WORKBENCH" in avail:
        scene.render.engine = "BLENDER_WORKBENCH"
    elif req_engine == "cycles" and "CYCLES" in avail:
        scene.render.engine = "CYCLES"
        scene.cycles.samples = int(params.get("samples", max(16, default_samples)))
        scene.cycles.use_denoising = True
    else:
        if "BLENDER_EEVEE" in avail:
            scene.render.engine = "BLENDER_EEVEE"
        elif "BLENDER_EEVEE_NEXT" in avail:
            scene.render.engine = "BLENDER_EEVEE_NEXT"
        elif avail:
            scene.render.engine = avail[0]
        if hasattr(scene, "eevee"):
            if hasattr(scene.eevee, "taa_render_samples"):
                scene.eevee.taa_render_samples = int(params.get("samples", default_samples))
            if hasattr(scene.eevee, "use_shadows"):
                scene.eevee.use_shadows = True

    scene.render.image_settings.file_format = "PNG"
    scene.render.image_settings.color_mode = "RGB"
    out_dir = params["beauty_dir"]
    os.makedirs(out_dir, exist_ok=True)
    scene.render.filepath = os.path.join(out_dir, "frame_")
    return scene, frames


def setup_world(scene, bg_rgb, strength=0.8):
    world = bpy.data.worlds.new("ImaginariumWorld")
    scene.world = world
    world.use_nodes = True
    bg = world.node_tree.nodes.get("Background")
    if bg:
        bg.inputs[0].default_value = (*bg_rgb, 1.0)
        bg.inputs[1].default_value = strength
    return world


def make_pbr_mat(name, base_color, metallic=0.0, roughness=0.45, emission=None, em_strength=0.0):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    # Also populate viewport diffuse_color so BLENDER_WORKBENCH (color_type='MATERIAL') renders distinct shades
    m.diffuse_color = (*base_color, 1.0)
    bsdf = m.node_tree.nodes.get("Principled BSDF")
    bsdf.inputs["Base Color"].default_value = (*base_color, 1.0)
    bsdf.inputs["Metallic"].default_value = metallic
    bsdf.inputs["Roughness"].default_value = roughness
    if emission is not None and em_strength > 0.0:
        bsdf.inputs["Emission Color"].default_value = (*emission, 1.0)
        bsdf.inputs["Emission Strength"].default_value = em_strength
    return m


def sample_audio_curve(params, frame, fps):
    """Return (energy_0_1, beat_pulse_0_1) at the given 1-based frame from DSP downbeats/RMS or BPM fallback."""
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


def add_light(scene, name, ltype, loc, energy, color, radius=1.5):
    ld = bpy.data.lights.new(name, type=ltype)
    ld.energy = energy
    ld.color = color
    if ltype == "POINT" and hasattr(ld, "shadow_soft_size"):
        ld.shadow_soft_size = radius
    elif ltype == "AREA" and hasattr(ld, "size"):
        ld.size = radius
    obj = bpy.data.objects.new(name, ld)
    obj.location = loc
    scene.collection.objects.link(obj)
    return obj


def set_bezier_interpolation(obj):
    if not obj or not obj.animation_data or not obj.animation_data.action:
        return
    act = obj.animation_data.action
    # Blender 5.0+ layered Actions
    if hasattr(act, "layers") and len(act.layers) > 0:
        for layer in act.layers:
            for strip in layer.strips:
                for cb in getattr(strip, "channelbags", []):
                    for fc in cb.fcurves:
                        for kp in fc.keyframe_points:
                            kp.interpolation = "BEZIER"
    elif hasattr(act, "fcurves"):
        for fc in act.fcurves:
            for kp in fc.keyframe_points:
                kp.interpolation = "BEZIER"


def setup_extra_passes(scene, params):
    """Enable optional depth/normal compositor file outputs (Blender 4.x & 5.x safe)."""
    passes = [p.lower() for p in params.get("export_passes", [])]
    want_depth = "depth" in passes and bool(params.get("depth_dir"))
    want_normal = "normal" in passes and bool(params.get("normal_dir"))
    if not want_depth and not want_normal:
        return

    view_layer = scene.view_layers[0]
    if want_depth:
        view_layer.use_pass_z = True
    if want_normal:
        view_layer.use_pass_normal = True

    # Acquire or create compositor node tree (5.x uses compositing_node_group; 4.x uses scene.node_tree)
    tree = None
    if hasattr(scene, "compositing_node_group"):
        if scene.compositing_node_group is None:
            tree = bpy.data.node_groups.new("ImaginariumComp", "CompositorNodeTree")
            scene.compositing_node_group = tree
        else:
            tree = scene.compositing_node_group
        if hasattr(scene, "use_nodes"):
            scene.use_nodes = True
    else:
        scene.use_nodes = True
        tree = scene.node_tree

    if tree is None:
        return

    tree.nodes.clear()
    rl = tree.nodes.new("CompositorNodeRLayers")
    rl.location = (-300, 0)

    # Preserve beauty output
    if "CompositorNodeComposite" in dir(bpy.types):
        comp = tree.nodes.new("CompositorNodeComposite")
        comp.location = (300, 200)
        if "Image" in rl.outputs and "Image" in comp.inputs:
            tree.links.new(rl.outputs["Image"], comp.inputs["Image"])
    elif hasattr(tree, "interface"):
        # Blender 5.2 node-group compositor uses Group Output
        if not any(i.in_out == "OUTPUT" for i in tree.interface.items_tree):
            tree.interface.new_socket(name="Image", in_out="OUTPUT", socket_type="NodeSocketColor")
        go = tree.nodes.new("NodeGroupOutput")
        go.location = (300, 200)
        if "Image" in rl.outputs and len(go.inputs) > 0:
            tree.links.new(rl.outputs["Image"], go.inputs[0])

    def wire_file_out(name, out_dir, source_socket, y_offset):
        os.makedirs(out_dir, exist_ok=True)
        fo = tree.nodes.new("CompositorNodeOutputFile")
        fo.name = name
        fo.location = (300, y_offset)
        if hasattr(fo.format, "media_type"):
            fo.format.media_type = "IMAGE"
        fo.format.file_format = "PNG"
        fo.format.color_mode = "RGB"
        if hasattr(fo, "directory"):
            fo.directory = out_dir
            if hasattr(fo, "file_output_items"):
                fo.file_output_items.clear()
                fo.file_output_items.new("RGBA", "frame_")
            if len(fo.inputs) > 0:
                tree.links.new(source_socket, fo.inputs[0])
        else:
            fo.base_path = out_dir
            fo.file_slots[0].path = "frame_"
            tree.links.new(source_socket, fo.inputs[0])

    if want_depth and "Depth" in rl.outputs:
        norm = tree.nodes.new("CompositorNodeNormalize")
        norm.location = (0, -40)
        tree.links.new(rl.outputs["Depth"], norm.inputs[0])
        wire_file_out("DepthOut", params["depth_dir"], norm.outputs[0], -40)

    if want_normal and "Normal" in rl.outputs:
        wire_file_out("NormalOut", params["normal_dir"], rl.outputs["Normal"], -220)
