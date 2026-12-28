# Import a landmark

An agent can turn a triangulated OBJ and a small placement plan into a
[streaming archive](mesh-streaming.md). The importer is part of
`taktvale-3d`. It runs on the CPU without a window, a display server,
a modelling application or a separate build of the game.

For the independently prepared conifer meshes, PBR surfaces and lighting
probes see the [Fir Creek library](forest-pack.md).

## First edit

Build the [native viewer](lantern-player.md#play-and-record). Run the
commands below from the repository root with `taktvale-3d` on the
executable search path. Use new paths in a local scratch directory.

```sh
taktvale-3d mesh plan tor > landmark.json
taktvale-3d mesh analyze landmark.obj landmark.json
taktvale-3d mesh import landmark.obj landmark.json island.tvm
taktvale-3d mesh verify island.tvm
taktvale-3d mesh tour island.tvm 24 2
taktvale-3d --mesh island.tvm --light dusk play
```

Replace the default material or add one entry per `usemtl` in the OBJ.
Move the landmark by editing `position` in metres. The coordinates are
Y-up, relative to the scene origin. A positive 90-degree yaw takes +Z
towards +X. Uniform scale applies before yaw and translation. Place
decoration on existing solids or outside the playable route. Collision,
the action trace and the save format stay unchanged. This command cannot
add a climbable platform or change combat hit zones.

`analyze` performs the full reduction and packing checks in memory. It
reports the input digests, cluster and triangle counts, the measured
maximum displacement per instance and the collision policy. `import`
also writes a new [version 2 archive](indexed-pages.md), opens it again,
checks every page and includes the verification report. Reject an error
even if an incomplete file exists. Choose a fresh path on retry.

For a quick input with no material library, save these four lines as
`landmark.obj`. The triangle remains in the base at every distance.

```obj
v -1 0 0
v 1 0 0
v 0 2 0
f 1 2 3
```

## Editable heron

The [workshop script](../tools/art/heron.py) builds an original ceramic
bird with individually editable feathers, inlays, a solar arch and
a lotus plinth. It uses the palette from the [placement plan](../viewer/scenes/heron.json).
Only this DCC step needs Blender and its embedded Python. Use an
existing scratch directory and absolute paths for the three outputs.
An OBJ export also creates a sibling material file.

```sh
blender --background --factory-startup --disable-autoexec --python-exit-code 1 --python tools/art/heron.py -- /work/heron.blend /work/heron.obj
taktvale-3d mesh analyze /work/heron.obj viewer/scenes/heron.json
taktvale-3d mesh import /work/heron.obj viewer/scenes/heron.json /work/heron.tvm
taktvale-3d --mesh /work/heron.tvm --cache-mib 48 --error-px 1 --light dusk shots 140 viewer/cameras/heron.json /work/before
```

Edit and save the model, keeping material slot names in the plan. Export
the saved file with the one-argument form. Repeating the same camera
plan gives the agent a profile, two oblique views and a close-up.

```sh
blender --background --factory-startup --disable-autoexec /work/heron.blend --python-exit-code 1 --python tools/art/heron.py -- /work/revised.obj
taktvale-3d mesh import /work/revised.obj viewer/scenes/heron.json /work/revised.tvm
taktvale-3d --mesh /work/revised.tvm --cache-mib 48 --error-px 1 --light dusk shots 140 viewer/cameras/heron.json /work/after
```

The game uses the plan's RGB and surface settings. Adjust the plan to
change a finish. The plan accepts `stone`, `grass`, `gold`, `wood`,
`cloth` and `glaze`. Gold and glaze use the [world-space reflection field](reflections.md).

Place the same sculpture over the fountain in [Lotus Crossing](lotus-crossing.md)
using the [second plan](../viewer/scenes/islander.json). Each plan selects
its own base scene and produces a separate archive.

## Input contract

This contract covers static OBJ scenery. Use the [animated GLB guide](animated-assets.md)
for skinned meshes with an embedded base colour and sampled clips.

Use trusted, local, regular files. Keep OBJ records within 4,096 bytes
and the whole UTF-8 OBJ within 64 MiB. The reader accepts XYZ positions,
nonzero normals, one to three texture components, triangle faces,
positive and relative references, smoothing groups and named materials.
Use `default` for faces without a preceding material assignment.
Object, group and material library records are metadata. The reader
does not follow paths or open external libraries or images. UV indices
preserve splits, but the game uses procedural surface shading. Provide
explicit normals for full control. Otherwise use a smoothing group for
area-weighted vertex normals or flat shading for independent faces.
Within a smoothing group the same source position shares a generated
normal across UV and material splits, even on a curved surface.
Flat triangles with no shared vertices cannot be simplified.

A version 1 plan takes up to 64 KiB. Choose `tor`, `hunt`, `camp` or `lotus`.
Use 1 to 64 materials with byte RGB triples and 1 to 32 placements.
Use unique names in each list with 1 to 64 ASCII letters, digits,
periods, underscores or hyphens. Scale ranges from 0.001 to 256, yaw from
-360 to 360 degrees and translation from -480 to 480 m on each axis.
All transformed positions must fit within ±500 m. The importer checks
for triangles that collapse or reverse orientation during placement.

Each source attribute array holds up to 1.2 million entries. The input
may have up to 800,000 triangles. The compiler simplifies once, using
the largest scale, then bakes each instance separately into the archive.
The total imported full-detail limit is 1.2 million triangles across
3,200 clusters. The combined scene must also meet the existing archive
limits, including 800,000 resident base triangles and 768 MiB on disk.

## How the levels work

The compiler splits triangle centroids at the median on the longest
axis until each group meets `cluster_triangles` (128 through 8,192).
Each group keeps the full source triangles. The reducer ranks edge
collapses by summed squared distances to incident planes and a short
edge preference. It keeps an existing endpoint along with its normal
and finish. It locks exposed and non-manifold edges, cluster cuts,
sharp creases and attribute splits. It checks shared neighbours,
incident faces, winding changes and the directed boundary after
each level. A group without a valid collapse stays in the base.

`max_displacement_m` gives the base and middle limits in decreasing
order, both between 0.0001 and 64 m. A cumulative radius limits the
movement of vertices through successive collapses. The report measures
the largest distance from an original vertex to its representative
after uniform scaling, before float rounding in the final world transform.
Targets are roughly one half and one sixth of the source triangle count
for middle and base. Safety checks, displacement limits and a 32-pass
limit per level take priority. The measured movement helps the player
choose a level. It does not bound pixel error, normal variation,
self-intersection or topology errors already present in the input.

## Local checks

The import change based on `8e1b07c` used Blender 5.3.1 on Windows.
Opening the saved model and exporting again reproduced the same text
apart from the material library filename. Both imports produced the
same ordered geometry. The 409 objects yielded 90,968 vertex records
and 180,300 triangles across 64 clusters. The middle had 95,954
triangles and the base had 61,240. Maximum measured displacements were
0.064999 and 0.179723 m respectively.

The island including the sculpture had 421,657 base and 2,304,621
full-detail triangles. The archive occupied 94,061,968 bytes including
1,554 detail pages. Windows and Linux produced equal counts. Their
locally generated scenes have different geometry digests. Exchange
the same archive when comparing adapters. Both platforms verified every
page of the other archive. Four views at 1280 × 720 with colour, depth
and contact output passed repeat and portable checks. The 48 image
pairs covered 0, 1, 24 and 48 MiB under day, dusk and night lighting.

A Windows stress run placed six copies, one at the sample transform
and five at scale 0.55 on a 22 m ring. This is a residency test only.
The resulting scene had 727,857 base and 3,206,121 full-detail triangles.
The 24 MiB tour at two pixels read 83,623,078 bytes, reached 25,165,824
resident detail bytes, evicted 1,667 pages and reported zero errors.
The zero-budget tour made no detail requests. At 128 MiB and one pixel
the tour made no evictions. The cache limit excludes the base, CPU data,
render targets and driver allocations. The test covers one computer.
