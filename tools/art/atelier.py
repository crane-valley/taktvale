"""Blender bridge for the local character workshop. Run from Blender."""

import json
import struct
import sys
from pathlib import Path

import bmesh
import bpy
from mathutils import Matrix, Vector


AXES = Matrix(((1, 0, 0), (0, 0, -1), (0, 1, 0)))
PREVIEW = (0xFFFFFF, 0xE94A25, 0x90FFE8, 0xFCA73F)


def colour(rgb):
    return [(rgb >> k & 255) / 255.0 for k in (16, 8, 0)]


def material(rgb, kind, slot):
    key = f"Finish {kind}.{slot} {rgb:06x}"
    if key not in bpy.data.materials:
        mat = bpy.data.materials.new(key)
        mat["tv_kind"] = kind
        mat["tv_slot"] = slot
        mat["tv_colour"] = f"{rgb:06x}"
        tint = colour(PREVIEW[slot])
        mat.diffuse_color = [(a * b) ** 2.2 for a, b in zip(colour(rgb), tint)] + [1.0]
        mat.metallic = 0.8 if kind in (6, 21) else 0.0
        mat.roughness = 0.32 if kind in (6, 19, 21) else 0.62
    return bpy.data.materials[key]


def draft(path):
    source = json.loads(path.read_text(encoding="utf-8"))
    if source["version"] != 1:
        raise ValueError("Unknown draft")
    bpy.ops.wm.read_factory_settings(use_empty=True)
    for part in source["parts"]:
        mesh = bpy.data.meshes.new(part["name"])
        obj = bpy.data.objects.new(part["name"], mesh)
        obj["tv_part"] = part["name"]
        bpy.context.collection.objects.link(obj)
        obj.location = AXES @ Vector(part["origin"])
        basis = AXES @ Matrix(part["axes"]).transposed() @ AXES.transposed()
        obj.matrix_basis = Matrix.Translation(obj.location) @ basis.to_4x4()
        points = [AXES @ Vector(p[:3]) for p in part["points"]]
        mesh.from_pydata(points, [], [p[2] for p in part["faces"]])
        for paint in part["materials"]:
            mesh.materials.append(material(*paint))
        for poly, (slot, smooth, _) in zip(mesh.polygons, part["faces"], strict=True):
            poly.material_index = slot
            poly.use_smooth = smooth
        gust = mesh.attributes.new("tv_bend", "FLOAT", "POINT")
        gust.data.foreach_set("value", [p[3] for p in part["points"]])
        bm = bmesh.new()
        bm.from_mesh(mesh)
        bmesh.ops.recalc_face_normals(bm, faces=bm.faces[:])
        bm.to_mesh(mesh)
        bm.free()
        mesh.update()
    bpy.context.view_layer.update()


def export(path):
    parts = sorted((o for o in bpy.context.scene.objects if "tv_part" in o),
                   key=lambda o: o["tv_part"])
    graph = bpy.context.evaluated_depsgraph_get()
    inv = AXES.transposed()
    with path.open("xb") as dest:
        dest.write(struct.pack("<8sI", b"TVPART01", len(parts)))
        for part in parts:
            obj = part.evaluated_get(graph)
            mesh = obj.to_mesh(preserve_all_data_layers=True, depsgraph=graph)
            try:
                mesh.calc_loop_triangles()
                name = part["tv_part"].encode("ascii")
                if len(name) > 24:
                    raise ValueError("Use shorter part names")
                dest.write(struct.pack("<24sI", name, len(mesh.loop_triangles)))
                gust = mesh.attributes.get("tv_bend")
                for tri in mesh.loop_triangles:
                    mat = mesh.materials[tri.material_index]
                    paint = bytes.fromhex(mat["tv_colour"])
                    if len(paint) != 3:
                        raise ValueError("Expected six hex digits")
                    for i in tri.loops:
                        index = mesh.loops[i].vertex_index
                        pos = inv @ mesh.vertices[index].co
                        normal = inv @ mesh.corner_normals[i].vector
                        weight = gust.data[index].value if gust else 0.0
                        dest.write(struct.pack("<7fBB3s", *pos, *normal, weight,
                                               mat["tv_kind"], mat["tv_slot"], paint))
            finally:
                obj.to_mesh_clear()


args = sys.argv[sys.argv.index("--") + 1:]
if len(args) == 3:
    source, blend, output = map(Path, args)
    if blend.exists() or output.exists():
        raise FileExistsError("Choose new output paths")
    draft(source)
    bpy.ops.wm.save_as_mainfile(filepath=str(blend))
    export(output)
elif len(args) == 1:
    export(Path(args[0]))
else:
    raise ValueError("Use DRAFT NEW_BLEND NEW_EXPORT or open a model and use NEW_EXPORT")
