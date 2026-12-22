"""Blender-only bridge for an evaluated rig, its scene markers and two surface samples."""
import json
import math
import sys
from pathlib import Path

import bpy
from mathutils import Matrix, Vector

# Payload node order. The two mesh instances share the same source triangle.
NAMES = ("root", "arm", "left-socket", "blade", "mirror", "contact-box", "camera")
PARENTS = (None, 0, 1, 0, None, 0, None)
TIMES = (0, 3, 7)
TRIANGLE = ((-0.125, 0, 0), (0.875, 0, 0), (-0.125, 0.5, 0.75))
UV = ((0, 0), (1, 0), (0, 1))
PIVOT = (0.25, 0, 0.5)


def link(name, data=None, parent=None):
    obj = bpy.data.objects.new(name, data)
    bpy.context.scene.collection.objects.link(obj)
    obj.parent = parent
    return obj


def make_fixture():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    scene.unit_settings.system = 'METRIC'
    scene.unit_settings.scale_length = 1
    scene.render.fps = 24
    scene.render.fps_base = 1
    scene.frame_start = 0
    scene.frame_end = TIMES[-1]
    root = link("root")
    rig = link("rig", bpy.data.armatures.new("rig"), root)
    bpy.context.view_layer.objects.active = rig
    rig.select_set(True)
    bpy.ops.object.mode_set(mode='EDIT')
    joint = rig.data.edit_bones.new("arm")
    joint.head = PIVOT
    joint.tail = Vector(PIVOT) + Vector((0, 0.5, 0))
    bpy.ops.object.mode_set(mode='OBJECT')
    rig.show_in_front = True
    bone = rig.pose.bones["arm"]
    bone.rotation_mode = "XYZ"
    socket = link("left-socket", parent=rig)
    socket.parent_type = 'BONE'
    socket.parent_bone = "arm"
    socket.location = (-0.125, -0.5, 0.25)
    socket.empty_display_type = "ARROWS"
    socket.empty_display_size = 0.1
    mesh = bpy.data.meshes.new("surface")
    mesh.from_pydata(TRIANGLE, [], [(0, 1, 2)])
    texture = mesh.uv_layers.new()
    for index, coord in enumerate(UV):
        texture.data[index].uv = coord
    mesh.update()
    blade = link("blade", mesh, root)
    blade.vertex_groups.new(name="arm").add([0, 1, 2], 1.0, 'REPLACE')
    blade.modifiers.new("Skin", 'ARMATURE').object = rig
    mirror = link("mirror", mesh)
    mirror.scale = (-2, 1, 0.5)
    mirror.location.x = 3
    box = bpy.data.meshes.new("contact-box")
    corners = [(x, y, z) for x in (-0.125, 0.875) for y in (-0.125, 0.5) for z in (0, 0.75)]
    edges = [(i, j) for i in range(8) for j in range(i) if i ^ j in (1, 2, 4)]
    box.from_pydata(corners, edges, [])
    link("contact-box", box, root).display_type = 'WIRE'
    camera = link("camera", bpy.data.cameras.new("camera"))
    camera.location = (0, -2, 1)
    camera.rotation_euler.x = math.pi / 2
    scene.camera = camera
    for t, pos, angle in zip(TIMES, ((0, 0, 0), (0.25, 0.125, 0), (0.375, 0.25, 0.125)), (0, 90, -30)):
        root.location = pos
        root.keyframe_insert(data_path="location", frame=t)
        bone.rotation_euler.z = math.radians(angle)
        bone.keyframe_insert(data_path="rotation_euler", frame=t)
    scene.frame_set(0)


def matrices(t):
    bpy.context.scene.frame_set(t)
    graph = bpy.context.evaluated_depsgraph_get()
    rig = bpy.data.objects["rig"].evaluated_get(graph)
    joint = rig.matrix_world @ rig.pose.bones["arm"].matrix
    return [joint if name == "arm" else bpy.data.objects[name].evaluated_get(graph).matrix_world.copy()
            for name in NAMES]


def affine(m):
    return [list(column)[:3] for column in m.col]


def local(world):
    return [affine(m if parent is None else world[parent].inverted() @ m)
            for m, parent in zip(world, PARENTS)]


def markers(name):
    if name == "contact-box":
        return [list(v.co) for v in bpy.data.objects[name].data.vertices]
    if name == "camera":
        return [[0, 0, -2]]
    if name == "left-socket":
        return [[0, 0, 0.0625]]
    return []


def surface(name, bind):
    mesh = bpy.data.objects[name].data
    mesh.calc_tangents()
    loop = mesh.loops[0]
    result = dict(node=NAMES.index(name), points=[list(v.co) for v in mesh.vertices],
                  normal=list(mesh.polygons[0].normal), tangent=[*loop.tangent, loop.bitangent_sign],
                  uv=[list(d.uv) for d in mesh.uv_layers.active.data])
    if name == "blade":
        result["skin"] = dict(joint=1, inverse_bind=affine(bind[1].inverted() @ bind[3]))
    return result


def export(folder):
    folder.mkdir()
    make_fixture()
    bind = matrices(0)
    nodes = [dict(id=name, parent=parent, bind=m, pivot=list(bind[1].translation) if name == "arm" else [0, 0, 0],
                  rotation_order="xyz" if name in ("camera", "arm") else "matrix", markers=markers(name))
             for name, parent, m in zip(NAMES, PARENTS, local(bind))]
    poses = [dict(time=t, local=local(matrices(t))) for t in TIMES[1:]]
    sample = dict(version=1, nodes=nodes, poses=poses,
                  triangles=[surface(name, bind) for name in ("blade", "mirror")])
    settings = json.loads(Path(__file__).with_name("space-settings.json").read_text(encoding="utf-8"))
    settings["space"]["producer"] = "blender-" + ".".join(map(str, bpy.app.version))
    scene = bpy.context.scene
    if (scene.unit_settings.system != 'METRIC' or scene.unit_settings.scale_length != 1
            or scene.render.fps != 24 or scene.render.fps_base != 1):
        raise ValueError("Unexpected Blender scene units")
    for name, data in (("sample", sample), ("settings", settings)):
        with (folder / (name + ".json")).open("x", encoding="utf-8", newline="\n") as out:
            json.dump(data, out, allow_nan=False, indent=2)
            out.write("\n")
    matrices(0)
    bpy.ops.wm.save_as_mainfile(filepath=str(folder / "rig.blend"), check_existing=True)


def to_blender(v):
    return Vector((v[0], -v[2], v[1]))


def grid(v):
    return [int(math.copysign(math.floor(abs(x) * 4096 + 0.5), x)) for x in (v.x, v.z, -v.y)]


def check(folder):
    if Path(bpy.data.filepath).resolve() != (folder / "rig.blend").resolve():
        raise ValueError("Load the exported Blender fixture before checking")
    data = json.loads((folder / "local.json").read_text(encoding="utf-8"))
    if not data["source_verified"] or data["sample"]["anchor_units"] != [0, 0, 0]:
        raise ValueError("Expected a verified origin sample")
    error = {"matrix": 0, "position": 0, "surface": 0, "uv": 0}
    counts = {"vertices": 0, "contacts": 0, "markers": 0, "poses": 0}

    def close(key, actual, reference):
        distance = (Vector(actual) - Vector(reference)).length
        if not math.isfinite(distance) or distance > 2e-6:
            raise ValueError(f"{key} differs by {distance} at frame {time}")
        error[key] = max(error[key], distance)

    def marker(actual, expected, contact):
        close("position", to_blender(actual["metres"]), expected)
        if contact and grid(expected) != actual["world_units"]:
            raise ValueError(f"Contact quantization differs at frame {time}")
        counts["contacts" if contact else "markers"] += 1

    pivot = data["sample"]["nodes"][1]
    time = 0
    close("position", to_blender(pivot["pivot_m"]), bpy.data.objects["rig"].data.bones["arm"].head_local)
    frames = data["sample"]["frames"]
    if [frame["time"] for frame in frames] != list(TIMES):
        raise ValueError("Frame set changed")
    for time, frame in zip(TIMES, frames):
        world = matrices(time)
        counts["poses"] += 1
        if len(frame["nodes"]) != len(NAMES) or len(frame["triangles"]) != 2:
            raise ValueError("Incomplete scene")
        # Transform each returned frame back into the authoring application's axes.
        basis = Matrix(((1, 0, 0), (0, 0, 1), (0, -1, 0))).to_4x4()
        for m, name, node in zip(world, NAMES, frame["nodes"]):
            if node["id"] != name or len(node["matrix"]) != 4 or any(len(c) != 3 for c in node["matrix"]):
                raise ValueError(f"Expected four transform columns for {name}")
            linear_rows = zip(*node["matrix"])
            restored = basis.transposed() @ Matrix([*linear_rows, [0, 0, 0, 1]]) @ basis
            for a, b in zip(restored, m):
                close("matrix", a, b)
            local_points = markers(name)
            if len(local_points) != len(node["markers"]):
                raise ValueError(f"Marker count differs on {name}")
            for position, original in zip(node["markers"], local_points):
                marker(position, m @ Vector(original), name == "contact-box")
        graph = bpy.context.evaluated_depsgraph_get()
        for name, surface_data in zip(("blade", "mirror"), frame["triangles"]):
            instance = bpy.data.objects[name].evaluated_get(graph)
            m = instance.matrix_world.copy()
            mesh = instance.to_mesh()
            try:
                mesh.calc_tangents()
                if (surface_data["node"] != NAMES.index(name)
                        or len(surface_data["positions"]) != len(mesh.vertices)
                        or len(surface_data["uv"]) != len(mesh.uv_layers.active.data)):
                    raise ValueError(f"Incomplete surface data on {name}")
                for actual, v in zip(surface_data["positions"], mesh.vertices):
                    close("position", to_blender(actual["metres"]), m @ v.co)
                    counts["vertices"] += 1
                linear = m.to_3x3()
                mirrored = linear.determinant() < 0
                if surface_data["indices"] != ([0, 2, 1] if mirrored else [0, 1, 2]):
                    raise ValueError(f"Winding changed on {name}")
                normal = (linear.inverted().transposed() @ mesh.polygons[0].normal).normalized()
                tangent = (linear @ mesh.loops[0].tangent).normalized()
                sign = mesh.loops[0].bitangent_sign * (-1 if mirrored else 1)
                close("surface", to_blender(surface_data["normal"]), normal)
                close("surface", to_blender(surface_data["tangent"]), tangent)
                # The payload uses lower-left UVs. Restore the bitangent with V.
                close("surface", -to_blender(surface_data["bitangent"]), normal.cross(tangent) * sign)
                for (u, v), uv in zip(surface_data["uv"], mesh.uv_layers.active.data):
                    close("uv", (u, 1 - v), uv.uv)
            finally:
                instance.to_mesh_clear()
    if counts != dict(poses=3, markers=6, contacts=24, vertices=18):
        raise ValueError("Missing comparison data")
    print(json.dumps(dict(blender=bpy.app.version_string, checked=counts, max_error=error)))


if __name__ == "__main__":
    mode, destination = sys.argv[sys.argv.index("--") + 1:]
    if not bpy.app.background or mode not in ("export", "check"):
        raise ValueError("Use background mode and export or check")
    (export if mode == "export" else check)(Path(destination).resolve())
