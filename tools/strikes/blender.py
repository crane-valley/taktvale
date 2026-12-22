"""Blender bridge for an editable sword and a sampled contact marker."""
import json
import sys
from pathlib import Path

import bpy
from mathutils import Vector


def insert(name, data=None, parent=None):
    ob = bpy.data.objects.new(name, data)
    bpy.context.scene.collection.objects.link(ob)
    ob.parent = parent
    return ob


def sword(feet):
    mesh = bpy.data.meshes.new("Blade proxy")
    # A 1.125 m blade with a diamond section, guard and grip.
    vertices = []
    faces = []
    rings = ((-0.28, 0.025, 0.025), (-0.035, 0.025, 0.025), (-0.02, 0.22, 0.05),
             (0.02, 0.22, 0.05), (0.04, 0.07, 0.022), (0.92, 0.05, 0.016))
    for z, width, depth in rings:
        i = len(vertices)
        vertices.extend([(width, 0, z), (0, depth, z), (-width, 0, z), (0, -depth, z)])
        if i:
            for a in range(i, i + 4):
                b = i + (a + 1) % 4
                faces.append((a - 4, b - 4, b, a))
    end = len(vertices)
    vertices.append((0, 0, 1.125))
    for i in range(4):
        faces.append((end - 4 + i, end - 4 + (i + 1) % 4, end))
    faces.append((3, 2, 1, 0))
    mesh.from_pydata(vertices, [], faces)
    mesh.update()
    blade = insert("blade", mesh, feet)
    blade.rotation_mode = "QUATERNION"
    return blade


def build(project, folder):
    original = json.loads((project / "original.json").read_text(encoding="utf-8"))
    track = json.loads((project / "strike.json").read_text(encoding="utf-8"))
    attack = track["attack"]
    path = original["mission"]["weapons"][attack]["path"]
    if attack not in ("light", "heavy") or not 1 <= len(path) <= 64:
        raise ValueError("Use a project made by taktvale-strike init")
    folder.mkdir()
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    scene.unit_settings.system = 'METRIC'
    scene.unit_settings.scale_length = 1
    scene.render.fps = 60
    scene.render.fps_base = 1
    scene.frame_start = 1
    scene.frame_end = len(path)
    feet = insert("feet")
    feet.empty_display_type = "ARROWS"
    blade = sword(feet)
    tip = insert("tip", parent=blade)
    tip.location.z = 1.125
    tip.empty_display_type = "SPHERE"
    tip.empty_display_size = 0.07
    tip.show_name = True
    previous = None
    window = 0
    for frame, (number, side, height, forward) in enumerate(path, 1):
        point = Vector((side, forward, height)) / 4096
        axis = point - Vector((0.25, 0, 1.4))
        if axis.length_squared < 1e-10:
            axis = Vector((0, 1, 0))
        q = axis.to_track_quat("Z", "Y")
        if previous is not None and previous.dot(q) < 0:
            q.negate()
        previous = q
        blade.rotation_quaternion = q
        blade.location = point - q @ tip.location
        for field in ("rotation_quaternion", "location"):
            blade.keyframe_insert(data_path=field, frame=frame)
        if number != window:
            window = number
            scene.timeline_markers.new(f"Window {window}", frame=frame)
    scene.frame_set(1)
    blade.select_set(True)
    bpy.context.view_layer.objects.active = blade
    bpy.ops.wm.save_as_mainfile(filepath=str(folder / "strike.blend"), check_existing=True)


def columns(m):
    return [list(c)[:3] for c in m.col]


def evaluate(scene, frame):
    scene.frame_set(frame)
    graph = bpy.context.evaluated_depsgraph_get()
    feet, blade, tip = [bpy.data.objects[name].evaluated_get(graph).matrix_world.copy()
                        for name in ("feet", "blade", "tip")]
    return [columns(feet), columns(feet.inverted() @ blade), columns(blade.inverted() @ tip)]


def export(folder):
    if not bpy.data.filepath:
        raise ValueError("Open the sword project first")
    scene = bpy.context.scene
    if (scene.unit_settings.system != "METRIC" or scene.unit_settings.scale_length != 1
            or scene.render.fps != 60 or scene.render.fps_base != 1):
        raise ValueError("Use metric units at scale one and 60 fps")
    if scene.frame_start != 1 or not 1 <= scene.frame_end <= 64:
        raise ValueError("Start at frame one and export up to 64 active samples")
    poses = [dict(time=t, local=evaluate(scene, t)) for t in range(1, scene.frame_end + 1)]
    # The visible sword carries a separately editable contact socket.
    nodes = [dict(id=name, parent=parent, bind=m, rotation_order="matrix",
                  pivot=[0, 0, 0], markers=[[0, 0, 0]] if name == "blade" else [])
             for name, parent, m in zip(("feet", "grip", "blade"), (None, 0, 1), poses[0]["local"])]
    motion = dict(version=1, nodes=nodes, poses=poses, triangles=[])
    basis = dict(axes=["+x", "+z", "-y"], front="+y", metres_per_unit=[1, 1], seconds_per_unit=[1, 60])
    producer = "blender-" + ".".join(map(str, bpy.app.version))
    settings = dict(space=dict(producer=producer, exporter="strike-1", authored=basis, payload=basis))
    folder.mkdir()
    for filename, data in (("settings.json", settings), ("motion.json", motion)):
        with (folder / filename).open("x", encoding="utf-8", newline="\n") as dest:
            json.dump(data, dest, allow_nan=False, indent=2)
            dest.write("\n")


if __name__ == "__main__":
    args = sys.argv[sys.argv.index("--") + 1:]
    if not bpy.app.background:
        raise ValueError("Use background mode")
    if len(args) == 3 and args[0] == "build":
        build(Path(args[1]).resolve(), Path(args[2]).resolve())
    elif len(args) == 2 and args[0] == "export":
        export(Path(args[1]).resolve())
    else:
        raise ValueError("Use build PROJECT NEW_DIR or export NEW_SOURCE")
