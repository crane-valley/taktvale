"""Make an editable heron monument and export a triangulated OBJ with Blender."""

import json
import sys
from math import cos, pi, sin, tau
from pathlib import Path

import bpy
from mathutils import Vector as V


def host(p):
    x, y, z = p
    return x, -z, y


def piece(name, finish, vertices, faces):
    geom = bpy.data.meshes.new(name)
    geom.from_pydata([host(p) for p in vertices], [], faces)
    geom.update()
    geom.materials.append(bpy.data.materials[finish])
    for face in geom.polygons:
        face.use_smooth = True
    obj = bpy.data.objects.new(name, geom)
    bpy.context.collection.objects.link(obj)


def ribbon(name, finish, samples, axis=(1, 0, 0), sides=16):
    points = [V(s[:3]) for s in samples]
    verts = [points[0]]
    faces = []
    u = V(axis).normalized()
    for i in range(1, len(points) - 1):
        t = (points[i + 1] - points[i - 1]).normalized()
        if abs(t.dot(u)) > 0.999:
            u = t.orthogonal().normalized()
        v = t.cross(u).normalized()
        u = v.cross(t)
        a, b = samples[i][3:5]
        for k in range(sides):
            w = tau * k / sides
            verts.append(points[i] + u * (cos(w) * a) + v * (sin(w) * b))
    tail = len(verts)
    verts.append(points[-1])
    for j in range(sides):
        k = (j + 1) % sides
        faces.append((0, 1 + k, 1 + j))
        for base in range(1, tail - sides, sides):
            a, b = base + j, base + k
            faces.append((a, b, b + sides, a + sides))
        faces.append((tail, tail - sides + j, tail - sides + k))
    piece(name, finish, verts, faces)


def curve(name, finish, controls, axis=(1, 0, 0), sides=16, steps=5):
    rows = []
    for i in range(len(controls) - 1):
        knots = [controls[max(0, min(i + j, len(controls) - 1))] for j in (-1, 0, 1, 2)]
        for j in range(steps):
            u = j / steps

            def cubic(a, b, c, d):
                return b + 0.5 * u * (c - a + u * (2*a - 5*b + 4*c - d + u*(3*(b-c) + d-a)))

            row = [cubic(*k) for k in zip(*knots)]
            rows.append(row[:3] + [max(0.001, r) for r in row[3:]])
    ribbon(name, finish, rows + [controls[-1]], axis, sides)


def pearl(name, finish, centre, size, sides=24, rings=16):
    x, y, z = centre
    w, h, d = size
    rows = []
    for j in range(rings + 1):
        u = pi * j / rings
        rows.append((x, y - h*cos(u), z, w*sin(u), d*sin(u)))
    ribbon(name, finish, rows, sides=sides)


def cord(name, finish, points, r, sides=10):
    curve(name, finish, [(*p, r, r) for p in points], sides=sides, steps=4)


def pinion(name, finish, a, b, width, arch, ridge=None, sides=14):
    a, b = V(a), V(b)
    direction = b - a
    axis = V((0, 0, 1)).cross(direction).normalized()
    rows = []
    line = []
    for j in range(19):
        u = j / 18
        w = sin(pi*u)
        p = a + direction*u + V(arch)*w
        radius = width * w**0.62 * (1.26 - 0.62*u)
        rows.append((*p, radius, radius * 0.42))
        if 0 < j < 17:
            line.append(p + V((0, 0, 0.405*radius)))
    ribbon(name, finish, rows, axis, sides)
    if ridge:
        ribbon(name + " rib", ridge, [(*p, 0.014, 0.012) for p in line], axis, 8)


def wings():
    for side in (-1, 1):
        bank = 0.24 * side
        curve("Shoulder", "Porcelain", [
            (0, 3.36, 0, 0, 0),
            (0.92*side, 3.75, 0.02, 0.40, 0.47),
            (1.85*side, 4.24+bank, -0.23, 0.33, 0.32),
            (2.93*side, 4.64+bank, -0.52, 0.22, 0.26),
            (3.85*side, 5.24+bank, -0.66, 0, 0),
        ], (0, 1, 0), 32, 8)
        for layer, (count, end, depth, radius, palette) in enumerate([
            (16, 1.0, -0.31, 0.29, ["Briar", "Patina", "Briar"]),
            (14, 0.82, -0.15, 0.28, ["Lagoon", "Patina"]),
            (13, 0.61, 0.04, 0.255, ["Celadon", "Lagoon", "Celadon"]),
            (12, 0.51, 0.23, 0.228, ["Lagoon", "Patina", "Lagoon"]),
        ]):
            for i in range(count):
                u = (i + (0.32 if layer % 2 else 0)) / (count - 0.7)
                root = V((side*(3.05-2.68*u), 4.74-1.38*u+bank, -0.52+0.94*u+depth))
                tip = V((side*(5.92-4.47*u**1.25), 6.63-4.85*u+bank, -0.96-0.65*u+depth))
                tip = root.lerp(tip, end)
                tip.y += 0.54*sin(pi*u)*(1-end) + 0.09*sin(pi*0.95*i)
                pinion("Flight feather", palette[i % len(palette)], root, tip, radius,
                       (-0.12*side, -0.29+0.25*u, 0.26), "Sun" if layer in (0, 2) else None)
        for i in range(14):
            u = i / 13
            root = (side*(3.04-2.61*u), 4.79-1.20*u+bank, -0.12+0.81*u)
            tip = (side*(4.36-3.54*u), 5.09-2.65*u-0.34*sin(pi*u)+bank, -0.33+0.34*u)
            pinion("Coverts", "Porcelain" if i % 4 else "Chime", root, tip, 0.196,
                   (0.16*side, -0.10, 0.235), "Sun")
        for i in range(10):
            u = i/9
            root = (side*(3.52-2.86*u), 5.01-1.37*u+bank, -0.36+1.04*u)
            tip = (side*(3.94-3.12*u), 5.04-1.86*u+bank, -0.13+0.66*u)
            pinion("Inlay", "Patina" if i % 2 else "Lagoon",
                   root, tip, 0.112, (0.064*side, 0.03, 0.14), "Chime")
        cord("Wing edge", "Sun", [(0.2*side, 3.75, 0.31),
             (1.6*side, 4.56+bank, 0.07), (2.84*side, 4.86+bank, -0.36),
             (3.87*side, 5.26+bank, -0.66)], 0.065, 14)


def bird():
    wings()
    for i in range(9):
        x = (i - 4) / 4
        pinion("Tail", ["Patina", "Celadon", "Chime"][i % 3], (0, 3.32, -0.44),
               (x*1.64, 1.10 + 0.65*x*x, -2.39 + x*x), 0.26,
               (0.61*x, -0.15, -0.46), "Sun" if i % 2 == 0 else None)
    curve("Body", "Porcelain", [
        (0, 2.22, -1.59, 0, 0), (0, 2.70, -0.78, 0.50, 0.46),
        (0, 3.24, 0, 0.72, 0.77), (0, 3.74, 0.60, 0.55, 0.54),
        (-0.12, 4.01, 0.86, 0, 0),
    ], sides=44, steps=10)
    for i in range(13):
        x = (i - 6) / 6
        pinion("Collar", "Sun" if i % 3 == 0 else "Lagoon",
               (x*0.59, 3.73+0.27*x*x, 0.92-0.53*x*x),
               (x*0.67, 2.82+0.26*x*x, 0.61-0.52*x*x),
               0.13, (0, 0, 0.26))
    pearl("Throat bezel", "Sun", (0, 3.47, 1.13), (0.26, 0.32, 0.14))
    pearl("Throat stone", "Carmine", (0, 3.47, 1.23), (0.18, 0.24, 0.10))
    curve("Neck", "Porcelain", [
        (0, 3.31, 0.57, 0, 0), (-0.03, 3.91, 0.77, 0.37, 0.35),
        (-0.34, 4.39, 1.04, 0.26, 0.28), (-0.31, 4.92, 0.97, 0.225, 0.23),
        (-0.49, 5.51, 1.04, 0.214, 0.22), (-1.02, 5.92, 1.30, 0.245, 0.24),
        (-1.40, 6.01, 1.53, 0, 0),
    ], (0, 0, 1), 36, 9)
    pearl("Head", "Porcelain", (-1.20, 5.98, 1.39), (0.54, 0.378, 0.38), 44, 26)
    pearl("Crown", "Carmine", (-1.26, 6.232, 1.42), (0.362, 0.169, 0.271))
    for i in range(3):
        pinion("Crest", ["Sun", "Carmine", "Chime"][i], (-1.29, 6.19, 1.38),
               (0.01+0.28*i, 6.64-0.27*i, 0.95), 0.117,
               (0, 0.26, 0.11))
    for side in (-1, 1):
        pearl("Mask", "Charcoal", (-1.30, 5.99, 1.39+0.299*side), (0.355, 0.175, 0.096))
        pearl("Iris", "Sun", (-1.41, 6.02, 1.39+0.376*side), (0.103, 0.103, 0.063))
        pearl("Pupil", "Briar", (-1.433, 6.014, 1.39+0.418*side), (0.051, 0.072, 0.04))
        pearl("Catchlight", "Porcelain", (-1.453, 6.047, 1.39+0.45*side), (0.021, 0.021, 0.015), 12, 8)
    for y, kind in ((0.055, "Sun"), (-0.065, "Saffron")):
        curve("Bill", kind, [
            (-1.45, 5.99+y, 1.52, 0, 0),
            (-1.70, 5.95+y, 1.61, 0.149, 0.094),
            (-2.27, 5.78+y*0.4, 1.87, 0.096, 0.048),
            (-2.91, 5.53, 2.14, 0, 0),
        ], (0, 0, 1), 16, 6)


def pedestal():
    for y, radius, height, material in [
        (0.01, 1.77, 0.26, "Granite"), (0.29, 1.60, 0.16, "Slate"),
        (0.46, 1.53, 0.095, "Sun"), (0.56, 1.42, 0.54, "Briar"),
        (1.09, 1.54, 0.11, "Chime"), (1.21, 1.37, 0.11, "Patina"),
    ]:
        rows = [(0, y+height*f, 0, radius*k, radius*k) for f, k in
                [(0, 0), (0, 0.96), (0.13, 1), (0.87, 1), (1, 0.96), (1, 0)]]
        ribbon("Stepped plinth", material, rows, sides=64)
    for i in range(24):
        a = tau*i/24
        x, z = sin(a), cos(a)
        pinion("Lotus", "Sun" if i % 2 else "Patina",
               (x*1.23, 1.24, z*1.23), (x*1.63, 1.96, z*1.63),
               0.25, (x*0.20, 0, z*0.20))
        pearl("Boss", "Sun", (x*1.414, 0.833, z*1.414), (0.086, 0.086, 0.086), 14, 10)
    for i in range(7):
        rows = []
        for j in range(25):
            t = j/24
            a = tau*i/7 + t*1.96
            r = 0.65+0.31*cos(t*5.68)
            p = (sin(a)*r, 1.10+t*(1.80+0.29*sin(i*1.78)), cos(a)*r-0.65*t)
            w = 0.36*(1-t**2) + 0.032
            rows.append((*p, w, w))
        ribbon("Eddy", ["Celadon", "Patina", "Lagoon"][i % 3], rows)
    for i in range(2):
        r = 2.17+i*0.21
        points = [(cos(a)*r, 4.45 + sin(a)*r, -1.28)
                  for a in [tau*j/96 for j in range(97)]]
        cord("Solar arch", ["Sun", "Chime"][i], points, 0.073-0.035*i)
    for i in range(32):
        a = tau*i/32
        pearl("Star", "Chime", (2.39*cos(a), 4.45+2.39*sin(a), -1.28),
              (0.087, 0.087, 0.064), 12, 8)


def build():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    palette = Path(__file__).resolve().parents[2] / "viewer/scenes/heron.json"
    for slot in json.loads(palette.read_text(encoding="utf-8"))["materials"]:
        mat = bpy.data.materials.new(slot["name"])
        mat.diffuse_color = [(v / 255)**2.2 for v in slot["rgb"]] + [1]
        mat.metallic = 0.85 if slot["surface"] == "gold" else 0.1
    bird()
    pedestal()


def export(path):
    if not path.is_absolute() or path.suffix != ".obj" or path.exists() or path.with_suffix(".mtl").exists():
        raise ValueError("Use a new absolute OBJ path and matching material path")
    result = bpy.ops.wm.obj_export(
        filepath=str(path), forward_axis="NEGATIVE_Z", up_axis="Y",
        export_uv=False, export_normals=True, export_colors=False,
        export_materials=True, export_triangulated_mesh=True,
    )
    if "FINISHED" not in result:
        raise ValueError("OBJ export failed")
    print(f"Exported {len(bpy.context.scene.objects)} objects")


def main(args):
    if len(args) == 2:
        blend, obj = map(Path, args)
        if not blend.is_absolute() or blend.suffix != ".blend" or blend.exists():
            raise ValueError("Use a new absolute blend path")
        build()
        bpy.ops.wm.save_as_mainfile(filepath=str(blend), check_existing=False)
    elif len(args) == 1:
        obj = Path(args[0])
    else:
        raise ValueError("Provide [NEW_BLEND] NEW_OBJ")
    export(obj)


if __name__ == "__main__":
    main(sys.argv[sys.argv.index("--") + 1:])
