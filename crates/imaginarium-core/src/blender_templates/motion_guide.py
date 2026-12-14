"""Preset: motion_guide — Full-viewport deterministic 3D choreography, articulated humanoid
subject_proxy, beat-synced choreo_motion, and H3 Ref2VA lighting/lens/21:9 safe-zone framing."""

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


def build_proxy_materials(style, palette):
    """High-contrast clay/shaded materials so H3 VisualVAE cleanly separates head, torso, limbs, and boots."""
    if style == "silhouette":
        body = common.make_pbr_mat("ProxySilBody", (0.03, 0.035, 0.045), metallic=0.05, roughness=0.75)
        acc = common.make_pbr_mat("ProxySilAcc", palette["accent"], metallic=0.2, roughness=0.35, emission=palette["accent"], em_strength=2.2)
        return body, body, body, acc, body
    skin = common.make_pbr_mat("ProxyHeadHand", (0.80, 0.77, 0.73), metallic=0.0, roughness=0.62)
    torso = common.make_pbr_mat("ProxyTorso", (0.34, 0.38, 0.44), metallic=0.05, roughness=0.68)
    limb = common.make_pbr_mat("ProxyLimb", (0.58, 0.60, 0.65), metallic=0.02, roughness=0.66)
    acc_col = palette["accent"] if style != "clay" else (0.86, 0.56, 0.28)
    accent = common.make_pbr_mat("ProxyAccent", acc_col, metallic=0.15, roughness=0.45)
    stage = common.make_pbr_mat("ProxyStageFloor", (0.14, 0.16, 0.19), metallic=0.08, roughness=0.72)
    return skin, torso, limb, accent, stage


def maybe_wireframe(obj, style):
    if style == "wireframe":
        mod = obj.modifiers.new("Wire", "WIREFRAME")
        mod.thickness = 0.035


def look_at(obj, target):
    direction = target - obj.location
    rot_quat = direction.to_track_quat("-Z", "Y")
    obj.rotation_euler = rot_quat.to_euler()


def configure_workbench_shading(scene, key_light_azimuth_deg):
    """Ensure BLENDER_WORKBENCH renders material shades, soft shadows, cavity lines, and key-light azimuth."""
    if scene.render.engine != "BLENDER_WORKBENCH":
        return
    disp = getattr(scene, "display", None)
    shading = getattr(disp, "shading", None) if disp else None
    if shading is None:
        return
    if hasattr(shading, "light"):
        shading.light = "STUDIO"
    if hasattr(shading, "color_type"):
        shading.color_type = "MATERIAL"
    if hasattr(shading, "show_shadows"):
        shading.show_shadows = True
    if hasattr(shading, "shadow_intensity"):
        shading.shadow_intensity = 0.55
    if hasattr(shading, "show_cavity"):
        shading.show_cavity = True
    if hasattr(shading, "use_world_space_lighting"):
        shading.use_world_space_lighting = True
    if key_light_azimuth_deg is not None and hasattr(shading, "studiolight_rotate_z"):
        shading.studiolight_rotate_z = math.radians(float(key_light_azimuth_deg))


def add_directional_key_rig(scene, azimuth_deg):
    """Add directional key SUN + opposite cool fill light matching key_light_azimuth_deg (-45=camera-left, +45=camera-right)."""
    from mathutils import Vector

    az = math.radians(float(azimuth_deg))
    # Camera looks along +Y from -Y, so azimuth=0 places key light at (0, -6, 5) shining toward origin
    key_pos = Vector((math.sin(az) * 6.0, -math.cos(az) * 6.0, 5.2))
    key = common.add_light(scene, "MatchedKeySun", "SUN", tuple(key_pos), 3.6, (1.0, 0.90, 0.78), 0.5)
    look_at(key, Vector((0.0, 0.0, 0.9)))

    fill_pos = Vector((-math.sin(az) * 5.0, math.cos(az) * 3.5, 3.2))
    fill = common.add_light(scene, "MatchedRimFill", "AREA", tuple(fill_pos), 650.0, (0.45, 0.65, 0.95), 2.5)
    look_at(fill, Vector((0.0, 0.0, 1.0)))


def _make_empty(scene, name, location=(0.0, 0.0, 0.0), parent=None):
    obj = bpy.data.objects.new(name, None)
    obj.empty_display_size = 0.1
    obj.location = location
    scene.collection.objects.link(obj)
    if parent is not None:
        obj.parent = parent
    return obj


def _attach_part(part, parent, mat, location=(0.0, 0.0, 0.0), scale=(1.0, 1.0, 1.0), rotation=(0.0, 0.0, 0.0)):
    part.parent = parent
    part.location = location
    part.scale = scale
    part.rotation_euler = rotation
    if mat is not None:
        part.data.materials.append(mat)
    return part


def build_subject_proxy(scene, style, palette, choreo_motion):
    """Build a grounded 1.75m articulated clay/shaded humanoid mannequin at world origin (feet at z=0, facing -Y)."""
    skin_mat, torso_mat, limb_mat, accent_mat, stage_mat = build_proxy_materials(style, palette)

    # Grounded stage floor at z=0 with concentric floor-contact reference rings
    bpy.ops.mesh.primitive_plane_add(size=42.0, location=(0.0, 0.0, 0.0))
    floor = bpy.context.active_object
    floor.name = "ProxyStageFloor"
    floor.data.materials.append(stage_mat)
    for r in (1.35, 2.75):
        bpy.ops.mesh.primitive_torus_add(
            major_segments=48, minor_segments=8, major_radius=r, minor_radius=0.014, location=(0.0, 0.0, 0.008)
        )
        ring = bpy.context.active_object
        ring.data.materials.append(accent_mat)

    root = _make_empty(scene, "ProxyRoot", (0.0, 0.0, 0.0))
    pelvis = _make_empty(scene, "ProxyPelvis", (0.0, 0.0, 0.90), parent=root)
    torso = _make_empty(scene, "ProxyTorso", (0.0, 0.0, 0.06), parent=pelvis)
    head = _make_empty(scene, "ProxyHead", (0.0, 0.0, 0.46), parent=torso)

    shoulder_l = _make_empty(scene, "ProxyShoulderL", (-0.21, 0.0, 0.39), parent=torso)
    elbow_l = _make_empty(scene, "ProxyElbowL", (0.0, 0.0, -0.28), parent=shoulder_l)
    shoulder_r = _make_empty(scene, "ProxyShoulderR", (0.21, 0.0, 0.39), parent=torso)
    elbow_r = _make_empty(scene, "ProxyElbowR", (0.0, 0.0, -0.28), parent=shoulder_r)

    hip_l = _make_empty(scene, "ProxyHipL", (-0.105, 0.0, -0.02), parent=pelvis)
    knee_l = _make_empty(scene, "ProxyKneeL", (0.0, 0.0, -0.43), parent=hip_l)
    hip_r = _make_empty(scene, "ProxyHipR", (0.105, 0.0, -0.02), parent=pelvis)
    knee_r = _make_empty(scene, "ProxyKneeR", (0.0, 0.0, -0.43), parent=hip_r)

    # Pelvis block
    bpy.ops.mesh.primitive_uv_sphere_add(segments=16, ring_count=10, radius=1.0)
    _attach_part(bpy.context.active_object, pelvis, torso_mat, (0.0, 0.0, 0.0), (0.165, 0.105, 0.095))
    # Belt accent band (locks waistline cleanly)
    bpy.ops.mesh.primitive_cylinder_add(vertices=20, radius=1.0, depth=0.045)
    _attach_part(bpy.context.active_object, pelvis, accent_mat, (0.0, 0.0, 0.045), (0.158, 0.102, 1.0))

    # Tapered torso + shoulder yoke
    bpy.ops.mesh.primitive_cone_add(vertices=16, radius1=0.145, radius2=0.195, depth=0.40)
    _attach_part(bpy.context.active_object, torso, torso_mat, (0.0, 0.0, 0.22), (1.0, 0.62, 1.0))
    bpy.ops.mesh.primitive_uv_sphere_add(segments=16, ring_count=10, radius=1.0)
    _attach_part(bpy.context.active_object, torso, torso_mat, (0.0, 0.0, 0.39), (0.215, 0.105, 0.075))

    # Neck + Head ovoid (crown at world z = 0.90 + 0.06 + 0.46 + 0.19 + 0.14 = 1.75m!)
    bpy.ops.mesh.primitive_cylinder_add(vertices=14, radius=0.052, depth=0.11)
    _attach_part(bpy.context.active_object, head, skin_mat, (0.0, 0.0, 0.04))
    bpy.ops.mesh.primitive_uv_sphere_add(segments=18, ring_count=12, radius=1.0)
    _attach_part(bpy.context.active_object, head, skin_mat, (0.0, 0.0, 0.19), (0.098, 0.112, 0.14))
    # Subtle forward brow/visor & nose bridge facing -Y so head facing & 180-deg spins are unambiguous
    bpy.ops.mesh.primitive_cube_add(size=1.0)
    _attach_part(bpy.context.active_object, head, accent_mat, (0.0, -0.102, 0.21), (0.13, 0.032, 0.032))
    bpy.ops.mesh.primitive_cone_add(vertices=6, radius1=0.022, radius2=0.008, depth=0.045)
    _attach_part(bpy.context.active_object, head, accent_mat, (0.0, -0.115, 0.175), (1.0, 1.0, 1.0), (math.radians(-90.0), 0.0, 0.0))

    # Arms (distinct shoulder ball, upper arm, elbow joint, forearm, paddle hand)
    for sh, el in ((shoulder_l, elbow_l), (shoulder_r, elbow_r)):
        bpy.ops.mesh.primitive_uv_sphere_add(segments=12, ring_count=8, radius=0.058)
        _attach_part(bpy.context.active_object, sh, limb_mat, (0.0, 0.0, 0.0))
        bpy.ops.mesh.primitive_cone_add(vertices=14, radius1=0.042, radius2=0.052, depth=0.27)
        _attach_part(bpy.context.active_object, sh, limb_mat, (0.0, 0.0, -0.14))
        bpy.ops.mesh.primitive_uv_sphere_add(segments=12, ring_count=8, radius=0.044)
        _attach_part(bpy.context.active_object, el, limb_mat, (0.0, 0.0, 0.0))
        bpy.ops.mesh.primitive_cone_add(vertices=14, radius1=0.034, radius2=0.042, depth=0.24)
        _attach_part(bpy.context.active_object, el, limb_mat, (0.0, 0.0, -0.13))
        bpy.ops.mesh.primitive_cube_add(size=1.0)
        _attach_part(bpy.context.active_object, el, skin_mat, (0.0, -0.01, -0.30), (0.055, 0.095, 0.11))

    # Legs + grounded boots (sole touches z=0.000 exactly)
    for hp, kn in ((hip_l, knee_l), (hip_r, knee_r)):
        bpy.ops.mesh.primitive_uv_sphere_add(segments=12, ring_count=8, radius=0.068)
        _attach_part(bpy.context.active_object, hp, limb_mat, (0.0, 0.0, 0.0))
        bpy.ops.mesh.primitive_cone_add(vertices=14, radius1=0.054, radius2=0.072, depth=0.41)
        _attach_part(bpy.context.active_object, hp, limb_mat, (0.0, 0.0, -0.215))
        bpy.ops.mesh.primitive_uv_sphere_add(segments=12, ring_count=8, radius=0.054)
        _attach_part(bpy.context.active_object, kn, limb_mat, (0.0, 0.0, 0.0))
        bpy.ops.mesh.primitive_cone_add(vertices=14, radius1=0.044, radius2=0.054, depth=0.38)
        _attach_part(bpy.context.active_object, kn, limb_mat, (0.0, 0.0, -0.20))
        # Boot (bottom at 0.90 - 0.02 - 0.43 - 0.405 - 0.045 = 0.000m, toe pointing -Y)
        bpy.ops.mesh.primitive_cube_add(size=1.0)
        _attach_part(bpy.context.active_object, kn, accent_mat, (0.0, -0.045, -0.405), (0.095, 0.24, 0.09))

    # Optional DJ console / modular deck plinth for DJ-booth choreography moves
    if choreo_motion in ("dj_deck_groove", "drop_headnod_deck", "vinyl_cue_lean"):
        console_mat = common.make_pbr_mat("DjConsoleMat", (0.10, 0.12, 0.15), metallic=0.35, roughness=0.42)
        bpy.ops.mesh.primitive_cube_add(size=1.0, location=(0.0, -0.48, 0.46))
        plinth = bpy.context.active_object
        plinth.scale = (1.36, 0.50, 0.92)
        plinth.data.materials.append(console_mat)
        # Twin deck platters + center mixer fader strip
        for px in (-0.38, 0.38):
            bpy.ops.mesh.primitive_cylinder_add(vertices=28, radius=0.145, depth=0.032, location=(px, -0.48, 0.936))
            platter = bpy.context.active_object
            platter.data.materials.append(accent_mat)
        bpy.ops.mesh.primitive_cube_add(size=1.0, location=(0.0, -0.48, 0.935))
        mixer = bpy.context.active_object
        mixer.scale = (0.30, 0.36, 0.03)
        mixer.data.materials.append(limb_mat)

    return {
        "root": root,
        "pelvis": pelvis,
        "torso": torso,
        "head": head,
        "shoulder_l": shoulder_l,
        "elbow_l": elbow_l,
        "shoulder_r": shoulder_r,
        "elbow_r": elbow_r,
        "hip_l": hip_l,
        "knee_l": knee_l,
        "hip_r": hip_r,
        "knee_r": knee_r,
    }


def animate_subject_proxy(rig, params, frames, fps, choreo_motion, speed, intensity):
    """Keyframe beat-synced procedural choreography on the articulated humanoid rig.
    Returns a callable proxy_center_at(t_norm) -> (x, y, z) so the camera tracks moving choreography."""
    motion = choreo_motion or "stage_sway_sing"
    step = max(1, int(fps // 6))  # 6 keyframes/sec catches beat pulses cleanly
    key_frames = list(range(1, frames + 1, step))
    if key_frames[-1] != frames:
        key_frames.append(frames)

    dur_s = float(params.get("dur_s", frames / float(fps)))
    bpm = max(50.0, float(params.get("bpm") or 110.0))
    beat_hz = (bpm / 60.0) * speed
    walk_dist = 0.72 * dur_s * speed

    # Default relaxed A-pose baseline (arms 16 deg clear of torso)
    a_roll = math.radians(16.0)

    def insert(obj, frame, loc=None, rot=None):
        if loc is not None:
            obj.location = loc
            obj.keyframe_insert(data_path="location", frame=frame)
        if rot is not None:
            obj.rotation_euler = rot
            obj.keyframe_insert(data_path="rotation_euler", frame=frame)

    for f in key_frames:
        t_norm = (f - 1) / float(max(1, frames - 1))
        t_s = (f - 1) / float(fps)
        e, p = common.sample_audio_curve(params, f, fps)
        amp = max(0.35, min(2.0, intensity))
        phi = t_s * beat_hz * math.tau

        if motion == "stage_sway_sing":
            sway = math.sin(phi * 0.5) * 0.08 * amp
            bounce = -0.020 * p * amp
            insert(rig["root"], f, (0.0, 0.0, 0.0), (0.0, 0.0, 0.0))
            insert(rig["pelvis"], f, (sway, 0.0, 0.90 + bounce), (0.0, math.radians(-3.5) * math.sin(phi * 0.5), math.radians(5.0) * math.sin(phi * 0.5)))
            insert(rig["torso"], f, (0.0, 0.0, 0.06 + 0.015 * e), (math.radians(4.0 * p), math.radians(4.5) * math.sin(phi * 0.5), math.radians(-8.0) * math.sin(phi * 0.5)))
            insert(rig["head"], f, rot=(math.radians(-6.0 * e + 4.0 * p), math.radians(5.0) * math.sin(phi * 0.25), math.radians(10.0) * math.sin(phi * 0.25)))
            # Limbs hang along -Z: negative Rx swings forward (-Y); +Ry opens left limb (-X), -Ry opens right limb (+X)
            insert(rig["shoulder_r"], f, rot=(math.radians(-(28.0 + 24.0 * e)), -(a_roll + math.radians(8.0 * p)), 0.0))
            insert(rig["elbow_r"], f, rot=(math.radians(-(58.0 + 22.0 * e)), 0.0, 0.0))
            insert(rig["shoulder_l"], f, rot=(math.radians(-(10.0 + 12.0 * math.sin(phi * 0.5))), a_roll + math.radians(8.0 * e), 0.0))
            insert(rig["elbow_l"], f, rot=(math.radians(-(22.0 + 14.0 * p)), 0.0, 0.0))
            knee_bend = math.radians(8.0 * p)
            insert(rig["hip_l"], f, rot=(-knee_bend, math.radians(3.5), 0.0))
            insert(rig["knee_l"], f, rot=(1.7 * knee_bend, 0.0, 0.0))
            insert(rig["hip_r"], f, rot=(-knee_bend, math.radians(-3.5), 0.0))
            insert(rig["knee_r"], f, rot=(1.7 * knee_bend, 0.0, 0.0))

        elif motion == "groove_step":
            step_x = math.sin(phi * 0.5) * 0.17 * amp
            l_lift = max(0.0, math.sin(phi * 0.5))
            r_lift = max(0.0, -math.sin(phi * 0.5))
            # Grounded athletic knee bounce (stance stays planted cleanly on z=0)
            kl = math.radians(8.0 + 11.0 * r_lift * amp)
            kr = math.radians(8.0 + 11.0 * l_lift * amp)
            avg_k = 0.5 * (kl + kr)
            drop_z = -(0.43 * (1.0 - math.cos(avg_k)) + 0.38 * (1.0 - math.cos(avg_k * 0.7)))
            insert(rig["root"], f, (step_x, 0.0, 0.0), (0.0, 0.0, math.radians(9.0) * math.sin(phi * 0.5)))
            insert(rig["pelvis"], f, (0.0, 0.0, 0.90 + drop_z), (0.0, math.radians(-5.0) * math.sin(phi * 0.5), math.radians(10.0) * math.sin(phi * 0.5)))
            insert(rig["torso"], f, (0.0, 0.0, 0.06), (math.radians(5.0 * p), math.radians(6.0) * math.sin(phi * 0.5), math.radians(-12.0) * math.sin(phi * 0.5)))
            insert(rig["head"], f, rot=(math.radians(8.0 * p - 4.0 * e), 0.0, math.radians(11.0) * math.sin(phi * 0.5)))
            # Beat-locked alternating forward arm sweeps (clear of torso!)
            insert(rig["shoulder_l"], f, rot=(math.radians(-(20.0 + 44.0 * l_lift * amp)), a_roll + math.radians(22.0 * l_lift), 0.0))
            insert(rig["elbow_l"], f, rot=(math.radians(-(36.0 + 38.0 * (0.4 + 0.6 * p))), 0.0, 0.0))
            insert(rig["shoulder_r"], f, rot=(math.radians(-(20.0 + 44.0 * r_lift * amp)), -(a_roll + math.radians(22.0 * r_lift)), 0.0))
            insert(rig["elbow_r"], f, rot=(math.radians(-(36.0 + 38.0 * (0.4 + 0.6 * p))), 0.0, 0.0))
            # Open athletic stance (thighs angle forward -Rx, knees bend back +Rx)
            insert(rig["hip_l"], f, rot=(-kl, math.radians(5.0), 0.0))
            insert(rig["knee_l"], f, rot=(1.65 * kl, 0.0, 0.0))
            insert(rig["hip_r"], f, rot=(-kr, math.radians(-5.0), 0.0))
            insert(rig["knee_r"], f, rot=(1.65 * kr, 0.0, 0.0))

        elif motion == "spin_360":
            # Groove 0..0.22, smooth weighted 360-deg pivot 0.22..0.78, settle front 0.78..1.0
            if t_norm < 0.22:
                yaw = math.radians(-12.0 * (t_norm / 0.22))
                spin_vel = 0.0
            elif t_norm < 0.78:
                u = (t_norm - 0.22) / 0.56
                s = u * u * (3.0 - 2.0 * u)
                yaw = math.radians(-12.0 + 372.0 * s)
                spin_vel = math.sin(u * math.pi)
            else:
                yaw = math.tau
                spin_vel = 0.0
            bounce = -0.025 * p * amp
            insert(rig["root"], f, (0.0, 0.0, 0.0), (0.0, 0.0, yaw))
            insert(rig["pelvis"], f, (0.0, 0.0, 0.90 + bounce), (0.0, 0.0, math.radians(8.0 * spin_vel)))
            insert(rig["torso"], f, (0.0, 0.0, 0.06), (math.radians(5.0 * p), 0.0, math.radians(14.0 * spin_vel)))
            insert(rig["head"], f, rot=(math.radians(-4.0 * e), 0.0, math.radians(16.0 * spin_vel)))
            # Arms arc outward during spin momentum then settle cleanly
            arm_flare = math.radians(46.0 * spin_vel * amp)
            insert(rig["shoulder_l"], f, rot=(math.radians(-(16.0 + 22.0 * spin_vel)), a_roll + arm_flare, 0.0))
            insert(rig["elbow_l"], f, rot=(math.radians(-(28.0 + 22.0 * p)), 0.0, 0.0))
            insert(rig["shoulder_r"], f, rot=(math.radians(-(22.0 + 28.0 * spin_vel)), -(a_roll + arm_flare), 0.0))
            insert(rig["elbow_r"], f, rot=(math.radians(-(36.0 + 24.0 * p)), 0.0, 0.0))
            kb = math.radians(9.0 * p + 10.0 * spin_vel)
            insert(rig["hip_l"], f, rot=(-kb, math.radians(4.0), 0.0))
            insert(rig["knee_l"], f, rot=(1.65 * kb, 0.0, 0.0))
            insert(rig["hip_r"], f, rot=(-kb * 0.6, math.radians(-4.0), 0.0))
            insert(rig["knee_r"], f, rot=(1.35 * kb, 0.0, 0.0))

        elif motion in ("walk_forward", "walk_away_ots"):
            away = motion == "walk_away_ots"
            sign_y = 1.0 if away else -1.0
            y_pos = sign_y * (t_norm - 0.5) * walk_dist
            yaw_base = math.pi if away else 0.0
            stride_phi = t_s * max(1.2, beat_hz * 0.75) * math.tau
            swing = math.sin(stride_phi)
            bob = 0.028 * abs(math.cos(stride_phi)) * amp
            insert(rig["root"], f, (0.0, y_pos, 0.0), (0.0, 0.0, yaw_base))
            insert(rig["pelvis"], f, (math.sin(stride_phi) * 0.025, 0.0, 0.90 + bob), (0.0, math.radians(-3.5) * swing, math.radians(8.0) * swing))
            insert(rig["torso"], f, (0.0, 0.0, 0.06), (math.radians(4.0), math.radians(2.5) * swing, math.radians(-10.0) * swing))
            ots_glance = math.radians(42.0) * math.sin(t_norm * math.pi) if away else math.radians(6.0) * math.sin(stride_phi * 0.5)
            insert(rig["head"], f, rot=(math.radians(-3.0), 0.0, ots_glance))
            # Opposite leg/arm swing (negative Rx = forward, positive knee Rx = natural backward knee bend)
            leg_a = math.radians(24.0 * amp)
            arm_a = math.radians(20.0 * amp)
            l_hip = -leg_a * swing
            r_hip = leg_a * swing
            l_knee = max(0.0, math.cos(stride_phi)) * math.radians(36.0 * amp)
            r_knee = max(0.0, -math.cos(stride_phi)) * math.radians(36.0 * amp)
            insert(rig["hip_l"], f, rot=(l_hip, math.radians(2.0), 0.0))
            insert(rig["knee_l"], f, rot=(l_knee, 0.0, 0.0))
            insert(rig["hip_r"], f, rot=(r_hip, math.radians(-2.0), 0.0))
            insert(rig["knee_r"], f, rot=(r_knee, 0.0, 0.0))
            insert(rig["shoulder_l"], f, rot=(arm_a * swing, a_roll, 0.0))
            insert(rig["elbow_l"], f, rot=(math.radians(-(16.0 + 10.0 * max(0.0, -swing))), 0.0, 0.0))
            insert(rig["shoulder_r"], f, rot=(-arm_a * swing, -a_roll, 0.0))
            insert(rig["elbow_r"], f, rot=(math.radians(-(16.0 + 10.0 * max(0.0, swing))), 0.0, 0.0))

        elif motion == "dj_deck_groove":
            # Grounded behind DJ console: hands forward (-Rx) riding twin platters & mixer, head nodding on beat!
            bounce = -0.032 * p * amp
            sway = math.sin(phi * 0.5) * 0.06 * amp
            insert(rig["root"], f, (0.0, 0.0, 0.0), (0.0, 0.0, 0.0))
            insert(rig["pelvis"], f, (sway, 0.0, 0.90 + bounce), (0.0, math.radians(-3.0) * math.sin(phi * 0.5), math.radians(6.0) * math.sin(phi * 0.5)))
            insert(rig["torso"], f, (0.0, 0.0, 0.06), (math.radians(10.0 + 5.0 * p), math.radians(5.0) * math.sin(phi * 0.5), math.radians(-8.0) * math.sin(phi * 0.5)))
            insert(rig["head"], f, rot=(math.radians(10.0 + 12.0 * p), math.radians(4.0) * math.sin(phi * 0.5), math.radians(10.0) * math.sin(phi * 0.25)))
            # Left hand forward over left platter/mixer; right hand cues right deck & lifts on high-energy drops!
            drop_lift = max(0.0, e - 0.58) * 2.0
            insert(rig["shoulder_l"], f, rot=(math.radians(-(34.0 + 6.0 * p)), a_roll * 0.7, math.radians(10.0)))
            insert(rig["elbow_l"], f, rot=(math.radians(-(52.0 + 12.0 * math.sin(phi))), 0.0, 0.0))
            insert(rig["shoulder_r"], f, rot=(math.radians(-(36.0 + 44.0 * drop_lift * amp)), -(a_roll * 0.8 + math.radians(12.0 * drop_lift)), math.radians(-10.0)))
            insert(rig["elbow_r"], f, rot=(math.radians(-(50.0 + 22.0 * p)), 0.0, 0.0))
            kb = math.radians(8.0 * p)
            insert(rig["hip_l"], f, rot=(-kb, math.radians(4.0), 0.0))
            insert(rig["knee_l"], f, rot=(1.65 * kb, 0.0, 0.0))
            insert(rig["hip_r"], f, rot=(-kb, math.radians(-4.0), 0.0))
            insert(rig["knee_r"], f, rot=(1.65 * kb, 0.0, 0.0))

        elif motion == "club_shuffle":
            # Crisp Melbourne/house shuffle: snappy lateral glide, alternating high-knee heel-toe kicks, counter-pumping arms!
            lat = math.sin(phi * 0.5) * 0.28 * amp
            l_kick = max(0.0, math.sin(phi))
            r_kick = max(0.0, -math.sin(phi))
            bounce = -0.042 * abs(math.sin(phi)) * amp
            insert(rig["root"], f, (lat, 0.0, 0.0), (0.0, 0.0, math.radians(16.0) * math.cos(phi * 0.5)))
            insert(rig["pelvis"], f, (0.0, 0.0, 0.90 + bounce), (0.0, math.radians(-8.0) * math.sin(phi), math.radians(14.0) * math.sin(phi)))
            insert(rig["torso"], f, (0.0, 0.0, 0.06), (math.radians(8.0 + 6.0 * p), math.radians(7.0) * math.sin(phi), math.radians(-16.0) * math.sin(phi)))
            insert(rig["head"], f, rot=(math.radians(9.0 * p), 0.0, math.radians(10.0) * math.sin(phi * 0.5)))
            insert(rig["shoulder_l"], f, rot=(math.radians(-(24.0 + 52.0 * r_kick * amp)), a_roll + math.radians(24.0 * l_kick), 0.0))
            insert(rig["elbow_l"], f, rot=(math.radians(-(52.0 + 34.0 * r_kick)), 0.0, 0.0))
            insert(rig["shoulder_r"], f, rot=(math.radians(-(24.0 + 52.0 * l_kick * amp)), -(a_roll + math.radians(24.0 * r_kick)), 0.0))
            insert(rig["elbow_r"], f, rot=(math.radians(-(52.0 + 34.0 * l_kick)), 0.0, 0.0))
            insert(rig["hip_l"], f, rot=(math.radians(-(10.0 + 36.0 * l_kick * amp)), math.radians(7.0), 0.0))
            insert(rig["knee_l"], f, rot=(math.radians(18.0 + 48.0 * l_kick * amp), 0.0, 0.0))
            insert(rig["hip_r"], f, rot=(math.radians(-(10.0 + 36.0 * r_kick * amp)), math.radians(-7.0), 0.0))
            insert(rig["knee_r"], f, rot=(math.radians(18.0 + 48.0 * r_kick * amp), 0.0, 0.0))

        elif motion == "liquid_arms":
            # Hypnotic rave liquid-wave passing smoothly from left hand -> shoulders -> chest -> right hand!
            w0 = math.sin(phi * 0.5)
            w1 = math.sin(phi * 0.5 - 0.85)
            w2 = math.sin(phi * 0.5 - 1.70)
            w3 = math.sin(phi * 0.5 - 2.55)
            insert(rig["root"], f, (math.sin(phi * 0.25) * 0.12 * amp, 0.0, 0.0), (0.0, 0.0, math.radians(8.0) * w1))
            insert(rig["pelvis"], f, (0.0, 0.0, 0.90 - 0.022 * p * amp), (0.0, math.radians(5.0) * w1, math.radians(7.0) * w2))
            insert(rig["torso"], f, (0.0, 0.0, 0.06), (math.radians(6.0 * w1), math.radians(8.0 * w2), math.radians(-10.0 * w1)))
            insert(rig["head"], f, rot=(math.radians(-5.0 * w2), math.radians(8.0 * w1), math.radians(14.0 * w2)))
            insert(rig["shoulder_l"], f, rot=(math.radians(-(52.0 + 36.0 * w0 * amp)), a_roll + math.radians(48.0 + 28.0 * w1), math.radians(16.0 * w0)))
            insert(rig["elbow_l"], f, rot=(math.radians(-(44.0 + 44.0 * w1 * amp)), 0.0, 0.0))
            insert(rig["shoulder_r"], f, rot=(math.radians(-(52.0 + 36.0 * w2 * amp)), -(a_roll + math.radians(48.0 + 28.0 * w3)), math.radians(-16.0 * w2)))
            insert(rig["elbow_r"], f, rot=(math.radians(-(44.0 + 44.0 * w3 * amp)), 0.0, 0.0))
            kb = math.radians(10.0 + 8.0 * p)
            insert(rig["hip_l"], f, rot=(-kb, math.radians(5.0), 0.0))
            insert(rig["knee_l"], f, rot=(1.65 * kb, 0.0, 0.0))
            insert(rig["hip_r"], f, rot=(-kb, math.radians(-5.0), 0.0))
            insert(rig["knee_r"], f, rot=(1.65 * kb, 0.0, 0.0))

        elif motion == "drop_headnod_deck":
            # Peak-drop DJ booth energy: heavy headbang on every beat + double-hand fader slam / sky pump!
            slam = max(0.0, math.sin(phi))
            bounce = -0.055 * slam * amp
            insert(rig["root"], f, (0.0, 0.0, 0.0), (0.0, 0.0, 0.0))
            insert(rig["pelvis"], f, (math.sin(phi * 0.5) * 0.05 * amp, 0.0, 0.90 + bounce), (0.0, 0.0, math.radians(7.0) * math.sin(phi * 0.5)))
            insert(rig["torso"], f, (0.0, 0.0, 0.06), (math.radians(14.0 + 14.0 * slam * amp), math.radians(5.0) * math.sin(phi * 0.5), math.radians(-8.0) * math.sin(phi * 0.5)))
            insert(rig["head"], f, rot=(math.radians(12.0 + 26.0 * slam * amp), 0.0, math.radians(8.0) * math.sin(phi * 0.5)))
            # Left hand rides filter/fader hard; right arm pumps high on beat peaks
            pump = math.sin(phi) * 0.5 + 0.5
            insert(rig["shoulder_l"], f, rot=(math.radians(-(42.0 + 14.0 * slam)), a_roll * 0.8, math.radians(12.0)))
            insert(rig["elbow_l"], f, rot=(math.radians(-(58.0 + 18.0 * slam)), 0.0, 0.0))
            insert(rig["shoulder_r"], f, rot=(math.radians(-(85.0 + 55.0 * pump * amp)), -(a_roll + math.radians(24.0 * pump)), math.radians(-10.0)))
            insert(rig["elbow_r"], f, rot=(math.radians(-(36.0 + 42.0 * (1.0 - pump))), 0.0, 0.0))
            kb = math.radians(14.0 * slam * amp)
            insert(rig["hip_l"], f, rot=(-kb, math.radians(5.0), 0.0))
            insert(rig["knee_l"], f, rot=(1.7 * kb, 0.0, 0.0))
            insert(rig["hip_r"], f, rot=(-kb, math.radians(-5.0), 0.0))
            insert(rig["knee_r"], f, rot=(1.7 * kb, 0.0, 0.0))

        elif motion == "vinyl_cue_lean":
            # Intimate nocturnal DJ booth: left hand holds headphone cup to ear, torso leans over vinyl deck, right hand nudges platter!
            sway = math.sin(phi * 0.25) * 0.05 * amp
            bounce = -0.018 * p * amp
            insert(rig["root"], f, (0.0, 0.0, 0.0), (0.0, 0.0, math.radians(-8.0 + 10.0 * math.sin(phi * 0.25))))
            insert(rig["pelvis"], f, (sway, 0.0, 0.90 + bounce), (0.0, math.radians(-4.0), math.radians(4.0) * math.sin(phi * 0.25)))
            insert(rig["torso"], f, (0.0, 0.0, 0.06), (math.radians(16.0 + 4.0 * p), math.radians(-8.0), math.radians(6.0)))
            insert(rig["head"], f, rot=(math.radians(12.0 + 6.0 * p), math.radians(16.0), math.radians(-10.0 + 8.0 * math.sin(phi * 0.25))))
            # Left arm raised tightly to left ear (headphone cue!), right hand smoothly sweeps across turntable/crossfader
            insert(rig["shoulder_l"], f, rot=(math.radians(-68.0), a_roll + math.radians(22.0), math.radians(-26.0)))
            insert(rig["elbow_l"], f, rot=(math.radians(-108.0), 0.0, 0.0))
            insert(rig["shoulder_r"], f, rot=(math.radians(-(38.0 + 10.0 * math.sin(phi * 0.5))), -(a_roll * 0.65), math.radians(-14.0 + 16.0 * math.sin(phi * 0.5))))
            insert(rig["elbow_r"], f, rot=(math.radians(-(54.0 + 14.0 * math.cos(phi * 0.5))), 0.0, 0.0))
            kb = math.radians(6.0 + 5.0 * p)
            insert(rig["hip_l"], f, rot=(-kb, math.radians(4.0), 0.0))
            insert(rig["knee_l"], f, rot=(1.6 * kb, 0.0, 0.0))
            insert(rig["hip_r"], f, rot=(-kb, math.radians(-4.0), 0.0))
            insert(rig["knee_r"], f, rot=(1.6 * kb, 0.0, 0.0))

        elif motion == "crowd_hands_up":
            # Euphoric 4-on-the-floor climax: both arms raised skyward pulsing on every kick with open joyful torso sway!
            pulse = max(0.0, math.sin(phi))
            sway = math.sin(phi * 0.5) * 0.14 * amp
            bounce = -0.045 * pulse * amp
            insert(rig["root"], f, (sway, 0.0, 0.0), (0.0, 0.0, math.radians(10.0) * math.sin(phi * 0.25)))
            insert(rig["pelvis"], f, (0.0, 0.0, 0.90 + bounce), (0.0, math.radians(-5.0) * math.sin(phi * 0.5), math.radians(8.0) * math.sin(phi * 0.5)))
            insert(rig["torso"], f, (0.0, 0.0, 0.06), (math.radians(-8.0 + 8.0 * pulse), math.radians(7.0) * math.sin(phi * 0.5), math.radians(-10.0) * math.sin(phi * 0.5)))
            insert(rig["head"], f, rot=(math.radians(-14.0 + 10.0 * pulse), 0.0, math.radians(12.0) * math.sin(phi * 0.25)))
            # High V-shape raised arms pumping skyward
            lift = 132.0 + 26.0 * pulse * amp
            insert(rig["shoulder_l"], f, rot=(math.radians(-lift), a_roll + math.radians(32.0), 0.0))
            insert(rig["elbow_l"], f, rot=(math.radians(-(18.0 + 28.0 * (1.0 - pulse))), 0.0, 0.0))
            insert(rig["shoulder_r"], f, rot=(math.radians(-lift), -(a_roll + math.radians(32.0)), 0.0))
            insert(rig["elbow_r"], f, rot=(math.radians(-(18.0 + 28.0 * (1.0 - pulse))), 0.0, 0.0))
            kb = math.radians(10.0 + 12.0 * pulse * amp)
            insert(rig["hip_l"], f, rot=(-kb, math.radians(6.0), 0.0))
            insert(rig["knee_l"], f, rot=(1.65 * kb, 0.0, 0.0))
            insert(rig["hip_r"], f, rot=(-kb, math.radians(-6.0), 0.0))
            insert(rig["knee_r"], f, rot=(1.65 * kb, 0.0, 0.0))

        elif motion == "slow_trance_sway":
            # Dreamy half-time pendulum sway with wide atmospheric wrist arcs (ideal for bridges & 89 BPM tracks!)
            s = math.sin(phi * 0.25)
            c = math.cos(phi * 0.25)
            insert(rig["root"], f, (s * 0.14 * amp, 0.0, 0.0), (0.0, 0.0, math.radians(12.0) * s))
            insert(rig["pelvis"], f, (0.0, 0.0, 0.90 - 0.018 * abs(s) * amp), (0.0, math.radians(-6.0) * s, math.radians(8.0) * s))
            insert(rig["torso"], f, (0.0, 0.0, 0.06), (math.radians(-5.0 * c), math.radians(9.0) * s, math.radians(-12.0) * s))
            insert(rig["head"], f, rot=(math.radians(-8.0 * c), math.radians(10.0) * s, math.radians(14.0) * s))
            insert(rig["shoulder_l"], f, rot=(math.radians(-(24.0 + 38.0 * max(0.0, s) * amp)), a_roll + math.radians(36.0 * (0.5 + 0.5 * s)), 0.0))
            insert(rig["elbow_l"], f, rot=(math.radians(-(22.0 + 26.0 * (0.5 + 0.5 * c))), 0.0, 0.0))
            insert(rig["shoulder_r"], f, rot=(math.radians(-(24.0 + 38.0 * max(0.0, -s) * amp)), -(a_roll + math.radians(36.0 * (0.5 - 0.5 * s))), 0.0))
            insert(rig["elbow_r"], f, rot=(math.radians(-(22.0 + 26.0 * (0.5 - 0.5 * c))), 0.0, 0.0))
            kb = math.radians(7.0 + 6.0 * abs(s))
            insert(rig["hip_l"], f, rot=(-kb, math.radians(5.0), 0.0))
            insert(rig["knee_l"], f, rot=(1.6 * kb, 0.0, 0.0))
            insert(rig["hip_r"], f, rot=(-kb, math.radians(-5.0), 0.0))
            insert(rig["knee_r"], f, rot=(1.6 * kb, 0.0, 0.0))

        elif motion == "shoulder_groove_turn":
            # Rhythmic alternating shoulder pops + stylish 90-degree half-turn glances back over shoulder toward camera!
            pop = math.sin(phi)
            turn_phase = math.sin(t_norm * math.pi)
            body_yaw = math.radians(68.0 * turn_phase)
            insert(rig["root"], f, (math.sin(phi * 0.5) * 0.12 * amp, 0.0, 0.0), (0.0, 0.0, body_yaw))
            insert(rig["pelvis"], f, (0.0, 0.0, 0.90 - 0.028 * p * amp), (0.0, math.radians(-6.0) * pop, math.radians(14.0) * pop))
            insert(rig["torso"], f, (0.0, 0.0, 0.06), (math.radians(6.0 * p), math.radians(10.0) * pop, math.radians(-18.0) * pop))
            # Counter-rotate head so eyes stay magnetically locked toward camera during the half-turn!
            insert(rig["head"], f, rot=(math.radians(-4.0 + 6.0 * p), math.radians(-5.0) * pop, -body_yaw * 0.72 + math.radians(8.0) * pop))
            insert(rig["shoulder_l"], f, rot=(math.radians(-(18.0 + 34.0 * max(0.0, pop) * amp)), a_roll + math.radians(26.0 * max(0.0, pop)), 0.0))
            insert(rig["elbow_l"], f, rot=(math.radians(-(42.0 + 28.0 * max(0.0, pop))), 0.0, 0.0))
            insert(rig["shoulder_r"], f, rot=(math.radians(-(18.0 + 34.0 * max(0.0, -pop) * amp)), -(a_roll + math.radians(26.0 * max(0.0, -pop))), 0.0))
            insert(rig["elbow_r"], f, rot=(math.radians(-(42.0 + 28.0 * max(0.0, -pop))), 0.0, 0.0))
            kb = math.radians(9.0 + 9.0 * p)
            insert(rig["hip_l"], f, rot=(-kb, math.radians(5.0), 0.0))
            insert(rig["knee_l"], f, rot=(1.65 * kb, 0.0, 0.0))
            insert(rig["hip_r"], f, rot=(-kb, math.radians(-5.0), 0.0))
            insert(rig["knee_r"], f, rot=(1.65 * kb, 0.0, 0.0))

    for obj in rig.values():
        common.set_bezier_interpolation(obj)

    def proxy_center_at(t_norm):
        if motion == "walk_forward":
            return (0.0, -(t_norm - 0.5) * walk_dist, 0.90)
        if motion == "walk_away_ots":
            return (0.0, (t_norm - 0.5) * walk_dist, 0.90)
        if motion in ("dj_deck_groove", "drop_headnod_deck", "vinyl_cue_lean"):
            return (0.0, -0.14, 1.05)
        return (0.0, 0.0, 0.90)

    return proxy_center_at


def frame_camera_for_subject_proxy(scene, cam, frames, params, scene_name, choreo_motion, speed, proxy_center_at):
    """Frame the 1.75m mannequin accurately using lens_mm, output AR, and optional safe_zone_21_9 (middle ~78% band)."""
    from mathutils import Vector

    width = float(params["width"])
    height = float(params["height"])
    lens_mm = float(params.get("lens_mm") or 35.0)
    safe_zone_21_9 = bool(params.get("safe_zone_21_9", False))

    cam.data.lens = lens_mm
    cam.data.sensor_width = 36.0
    cam.data.sensor_fit = "HORIZONTAL"

    # Compute exact vertical half-FOV at target plane
    tan_half_vfov = (18.0 / max(14.0, lens_mm)) * (height / max(1.0, width))
    # 16:9 -> 21:9 center-crop preserves ~76.2% vertical height; 0.64 fill leaves comfortable headroom + boot margin!
    target_fill = 0.64 if safe_zone_21_9 else 0.78
    base_dist = (1.75 / target_fill) / max(0.08, 2.0 * tan_half_vfov)
    base_dist = max(2.6, min(11.5, base_dist))

    motion = choreo_motion or "stage_sway_sing"
    if motion in ("dj_deck_groove", "drop_headnod_deck", "vinyl_cue_lean"):
        base_dist *= 0.80  # Medium-wide booth shot (console + upper body/head centered cleanly!)

    # Clear existing scene camera animation before writing proxy-locked path
    if cam.animation_data:
        cam.animation_data_clear()

    step = max(1, frames // 16)
    key_frames = list(range(1, frames + 1, step))
    if key_frames[-1] != frames:
        key_frames.append(frames)

    for f in key_frames:
        t = (f - 1) / float(max(1, frames - 1))
        cx, cy, cz = proxy_center_at(t)
        target = Vector((cx, cy, cz))

        if motion in ("dj_deck_groove", "drop_headnod_deck", "vinyl_cue_lean"):
            ang = math.radians((-36.0 + 72.0 * t) * min(1.4, speed))
            r = base_dist * (1.03 - 0.06 * math.sin(t * math.pi))
            cam_z = 1.24 + 0.12 * math.sin(t * math.pi)
            cam.location = (cx + math.sin(ang) * r, cy - math.cos(ang) * r, cam_z)
        elif motion in ("walk_forward", "walk_away_ots"):
            drift_x = math.sin(t * math.pi) * 0.55
            r = base_dist * (1.02 - 0.04 * t)
            cam_z = 1.18 + 0.10 * math.sin(t * math.pi)
            cam.location = (cx + drift_x, cy - r, cam_z)
        elif scene_name in ("cathedral_orbit", "orbital_spheres"):
            sweep_deg = min(220.0, 150.0 * speed)
            ang = math.radians(-sweep_deg * 0.5 + sweep_deg * t)
            r = base_dist
            cam_z = 1.08 + 0.34 * t
            cam.location = (cx + math.sin(ang) * r, cy - math.cos(ang) * r, cam_z)
        else:
            ang = math.radians((-24.0 + 48.0 * t) * min(1.5, speed))
            r = base_dist * (1.06 - 0.12 * t)
            cam_z = 1.12 + 0.16 * math.sin(t * math.pi)
            cam.location = (cx + math.sin(ang) * r, cy - math.cos(ang) * r, cam_z)

        look_at(cam, target)
        cam.keyframe_insert(data_path="location", frame=f)
        cam.keyframe_insert(data_path="rotation_euler", frame=f)


def build_vortex_corridor(scene, frames, mats, style, speed, seed, subject_proxy=False):
    from mathutils import Vector

    primary, accent, glow = mats
    # Build tunnel along +Y (offset start behind mannequin when subject_proxy=True)
    y_start = 2.6 if subject_proxy else 2.0
    for i in range(22):
        y_pos = y_start + i * 2.0
        bpy.ops.mesh.primitive_torus_add(
            major_segments=6,
            minor_segments=12,
            major_radius=3.8 if subject_proxy else 3.5,
            minor_radius=0.28,
            location=(0.0, y_pos, 1.4 if subject_proxy else 0.0),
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
                major_radius=2.35 if subject_proxy else 2.15,
                minor_radius=0.05,
                location=(0.0, y_pos + 0.5, 1.4 if subject_proxy else 0.0),
                rotation=(math.radians(90.0), 0.0, 0.0),
            )
            ring = bpy.context.active_object
            ring.data.materials.append(accent)
            ring.keyframe_insert(data_path="scale", frame=1)
            ring.scale = (1.16, 1.16, 1.16)
            ring.keyframe_insert(data_path="scale", frame=max(2, frames // 2))
            ring.scale = (1.0, 1.0, 1.0)
            ring.keyframe_insert(data_path="scale", frame=frames)

    for j in range(14):
        a0 = j * (math.tau / 7.0)
        y_pos = 5.0 + j * 2.4
        r = 1.4 + (j % 3) * 0.35
        bpy.ops.mesh.primitive_ico_sphere_add(
            subdivisions=2, radius=0.18 + (j % 2) * 0.07, location=(math.cos(a0) * r, y_pos, (1.4 if subject_proxy else 0.0) + math.sin(a0) * r)
        )
        orb = bpy.context.active_object
        orb.data.materials.append(accent if j % 2 == 0 else primary)
        for f in range(1, frames + 1, max(1, frames // 12)):
            t = (f - 1) / float(max(1, frames - 1))
            a = a0 + t * math.tau * 0.7 * speed
            orb.location = (math.cos(a) * r, y_pos, (1.4 if subject_proxy else 0.0) + math.sin(a) * r)
            orb.keyframe_insert(data_path="location", frame=f)

    # Twin-star beacon at end of corridor
    for sx in (-0.42, 0.42):
        bpy.ops.mesh.primitive_uv_sphere_add(radius=0.25, location=(sx, 48.0, 1.65 if subject_proxy else 0.25))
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


def build_cathedral_orbit(scene, frames, mats, style, speed, seed, subject_proxy=False):
    from mathutils import Vector

    primary, accent, glow = mats
    if not subject_proxy:
        # Ground mirror floor
        bpy.ops.mesh.primitive_plane_add(size=40.0, location=(0.0, 0.0, -2.5))
        bpy.context.active_object.data.materials.append(primary)

        # Central monumental spire (omitted when subject_proxy stands at world origin!)
        bpy.ops.mesh.primitive_cone_add(vertices=8, radius1=1.35, radius2=0.18, depth=9.5, location=(0.0, 0.0, 2.2))
        spire = bpy.context.active_object
        spire.data.materials.append(primary)
        maybe_wireframe(spire, style)

    # Ring of gothic columns around the stage perimeter (clear of center mannequin!)
    col_r = 6.2 if subject_proxy else 5.2
    col_z = 4.0 if subject_proxy else 1.5
    for i in range(12):
        a = i * (math.tau / 12.0)
        bpy.ops.mesh.primitive_cylinder_add(
            vertices=6, radius=0.32, depth=8.0, location=(math.cos(a) * col_r, math.sin(a) * col_r, col_z)
        )
        col = bpy.context.active_object
        col.data.materials.append(primary)
        maybe_wireframe(col, style)

    # Three counter-rotating glowing celestial rings overhead (kept high above mannequin when subject_proxy=True)
    ring_base_z = 4.6 if subject_proxy else 1.6
    for k in range(3):
        r_maj = (4.2 + k * 0.65) if subject_proxy else (2.5 + k * 0.75)
        bpy.ops.mesh.primitive_torus_add(
            major_segments=64, minor_segments=12, major_radius=r_maj, minor_radius=0.055, location=(0.0, 0.0, ring_base_z + k * 0.55)
        )
        ring = bpy.context.active_object
        ring.data.materials.append(accent)
        if subject_proxy:
            ring.rotation_euler = (math.radians(8 * (k + 1)), math.radians(6 * k), 0.0)
            ring.keyframe_insert(data_path="rotation_euler", frame=1)
            ring.rotation_euler[2] += math.radians((90.0 if k % 2 == 0 else -90.0) * speed)
            ring.rotation_euler[0] += math.radians(10.0 * speed)
        else:
            ring.rotation_euler = (math.radians(25 * (k + 1)), math.radians(15 * k), 0.0)
            ring.keyframe_insert(data_path="rotation_euler", frame=1)
            ring.rotation_euler[2] += math.radians((120.0 if k % 2 == 0 else -120.0) * speed)
            ring.rotation_euler[0] += math.radians(40.0 * speed)
        ring.keyframe_insert(data_path="rotation_euler", frame=frames)

    # Beacon orb high above center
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


def build_monolith_rise(scene, frames, mats, style, speed, seed, subject_proxy=False):
    from mathutils import Vector

    primary, accent, glow = mats
    rng = random.Random(seed)
    for i in range(18):
        side = -1.0 if i % 2 == 0 else 1.0
        row = i // 2
        x0 = side * (2.6 + (row % 3) * 0.85)
        y0 = 3.0 + row * 2.8
        h = rng.uniform(5.0, 11.0)
        bpy.ops.mesh.primitive_cube_add(size=1.0, location=(x0, y0, h * 0.35 - (0.0 if subject_proxy else 2.0)))
        ob = bpy.context.active_object
        ob.scale = (rng.uniform(0.6, 1.3), rng.uniform(0.6, 1.3), h)
        ob.data.materials.append(primary)
        maybe_wireframe(ob, style)
        ob.keyframe_insert(data_path="location", frame=1)
        ob.location.z += (0.8 + (row % 3) * 0.4) * speed
        ob.keyframe_insert(data_path="location", frame=frames)

    if not subject_proxy:
        bpy.ops.mesh.primitive_cube_add(size=1.0, location=(0.0, 16.0, -1.6))
        beam = bpy.context.active_object
        beam.scale = (0.35, 32.0, 0.12)
        beam.data.materials.append(glow)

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


def build_orbital_spheres(scene, frames, mats, style, speed, seed, subject_proxy=False):
    from mathutils import Vector

    primary, accent, glow = mats
    z_off = 3.2 if subject_proxy else 0.0
    if not subject_proxy:
        bpy.ops.mesh.primitive_uv_sphere_add(radius=0.85, location=(0.0, 0.0, 0.0))
        bpy.context.active_object.data.materials.append(glow)

    for k in range(5):
        r = (2.4 if subject_proxy else 1.9) + k * 0.95
        bpy.ops.mesh.primitive_torus_add(
            major_segments=64, minor_segments=12, major_radius=r, minor_radius=0.055, location=(0.0, 0.0, z_off)
        )
        ring = bpy.context.active_object
        ring.data.materials.append(accent if k % 2 == 0 else primary)
        ring.rotation_euler = (math.radians(22 * k), math.radians(31 * k), 0.0)
        ring.keyframe_insert(data_path="rotation_euler", frame=1)
        ring.rotation_euler[0] += math.radians((75 if k % 2 == 0 else -65) * speed)
        ring.rotation_euler[2] += math.radians((95 if k % 2 == 1 else -85) * speed)
        ring.keyframe_insert(data_path="rotation_euler", frame=frames)

        bpy.ops.mesh.primitive_ico_sphere_add(subdivisions=2, radius=0.22 + (k % 2) * 0.14)
        moon = bpy.context.active_object
        moon.data.materials.append(primary if k % 2 == 0 else accent)
        maybe_wireframe(moon, style)
        for f in range(1, frames + 1, max(1, frames // 14)):
            t = (f - 1) / float(max(1, frames - 1))
            a = k * 1.1 + t * math.tau * (0.55 + 0.1 * k) * speed
            moon.location = (math.cos(a) * r, math.sin(a) * r, z_off + math.sin(a * 1.5) * 0.8)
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

    common.add_light(scene, "CoreGlow", "POINT", (0.0, 0.0, z_off), 15000.0, (1.0, 0.65, 0.25), 1.5)
    common.add_light(scene, "BackRim", "POINT", (-6.0, 8.0, 5.0), 6000.0, (0.35, 0.55, 0.88), 3.0)
    return cam


def build_falling_shards(scene, frames, mats, style, speed, seed, subject_proxy=False):
    from mathutils import Vector

    primary, accent, glow = mats
    rng = random.Random(seed)
    for i in range(42):
        x = rng.uniform(-5.5, 5.5)
        y = rng.uniform(3.5 if subject_proxy else 3.0, 24.0)
        z = rng.uniform(0.5 if subject_proxy else -3.0, 6.5)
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

    bpy.ops.mesh.primitive_uv_sphere_add(radius=1.4, location=(0.0, 32.0, 2.5 if subject_proxy else -1.0))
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


def build_wave_horizon(scene, frames, mats, style, speed, seed, subject_proxy=False):
    from mathutils import Vector

    primary, accent, glow = mats
    bpy.ops.mesh.primitive_grid_add(
        x_subdivisions=42, y_subdivisions=42, size=34.0, location=(0.0, 20.0 if subject_proxy else 14.0, -0.5 if subject_proxy else -1.5)
    )
    grid = bpy.context.active_object
    grid.data.materials.append(primary)
    maybe_wireframe(grid, style)

    wave = grid.modifiers.new("OceanWave", "WAVE")
    wave.height = 0.65
    wave.width = 2.6
    wave.speed = 0.08 * speed
    wave.narrowness = 1.6

    for sx in (-1.2, 1.2):
        bpy.ops.mesh.primitive_uv_sphere_add(radius=0.65, location=(sx, 34.0, 3.8))
        bpy.context.active_object.data.materials.append(glow)

    for k in range(3):
        bpy.ops.mesh.primitive_torus_add(
            major_segments=64, minor_segments=12, major_radius=3.5 + k * 2.2, minor_radius=0.06, location=(0.0, 18.0 + k * 4.0, 1.8 + k * 0.5)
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
    choreo_motion = params.get("choreo_motion")
    if isinstance(choreo_motion, str):
        choreo_motion = choreo_motion.strip().lower() or None
    subject_proxy = bool(params.get("subject_proxy", False)) or (choreo_motion is not None)
    key_light_azimuth_deg = params.get("key_light_azimuth_deg")
    lens_mm = params.get("lens_mm")

    if style == "clay" and not params.get("engine"):
        params["engine"] = "workbench"
    scene, frames = common.configure_scene(params, default_samples=16)
    palette = common.get_palette(params)
    common.setup_world(scene, palette["bg"], strength=0.75)

    mats = build_materials(style, palette)
    scene_name = (params.get("scene") or ("cathedral_orbit" if subject_proxy else "vortex_corridor")).strip().lower()
    builder = SCENES.get(scene_name, build_vortex_corridor)
    speed = max(0.2, min(3.0, float(params.get("speed", 1.0))))
    intensity = max(0.1, min(3.0, float(params.get("intensity", 1.0))))
    seed = int(params.get("seed", 42))
    fps = int(params["fps"])

    cam = builder(scene, frames, mats, style, speed, seed, subject_proxy=subject_proxy)

    if subject_proxy:
        rig = build_subject_proxy(scene, style, palette, choreo_motion)
        proxy_center_at = animate_subject_proxy(rig, params, frames, fps, choreo_motion, speed, intensity)
        frame_camera_for_subject_proxy(scene, cam, frames, params, scene_name, choreo_motion, speed, proxy_center_at)
        add_directional_key_rig(scene, key_light_azimuth_deg if key_light_azimuth_deg is not None else -35.0)
    else:
        if lens_mm is not None:
            cam.data.lens = max(14.0, min(135.0, float(lens_mm)))
        if key_light_azimuth_deg is not None:
            add_directional_key_rig(scene, key_light_azimuth_deg)

    configure_workbench_shading(scene, key_light_azimuth_deg if key_light_azimuth_deg is not None else (-35.0 if subject_proxy else None))
    common.set_bezier_interpolation(cam)
    common.setup_extra_passes(scene, params)
    bpy.ops.render.render(animation=True)
    print("MOTION_GUIDE_DONE")


if __name__ == "__main__":
    main()
