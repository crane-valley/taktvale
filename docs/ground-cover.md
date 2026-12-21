# Grass and moss on the valley surface

Use the [profile](../viewer/vegetation/cover.json) to change short-range
vegetation in [Emberford](emberford-player.md) and
[Ridgewater](ridgewater-trail.md). These are visual settings.
A player can run a different profile locally without changing any
world input, collision shape, reward or checkpoint. Use the separate
[tree profile](trees.md) to change branches, growth and leaf colour.

## Edit one field and reproduce the view

Run these commands next to the client or put `taktvale-3d` on the path.
Use a new directory for every capture. No window is needed.

```sh
taktvale-3d cover profile > valley.json
taktvale-3d cover set moss mesh_per_m2 116 > damp.json
taktvale-3d cover diff damp.json
taktvale-3d --cover damp.json cover validate
taktvale-3d --cover damp.json cover check
taktvale-3d --boulder slate cover study first
taktvale-3d --boulder slate --cover damp.json cover study changed
taktvale-3d --cover damp.json cover set moss mesh_per_m2 54 > undo.json
taktvale-3d --boulder slate --cover undo.json cover study restored
```

Review `boulder.png` and `trail.png` first. The other views are `meadow`,
`bank` and `summit`. The JSON study records the camera, profile,
adapter, frame digests and buffer counters. Compare identical recipes
and camera settings on the same build and adapter. For another random
distribution, run `cover set seed 26`. A value for `set` is one JSON
value. Replace an array as a whole, for example
`cover set grass height_m '[0.12,0.29]'`. Settings print to standard
output. Never redirect over an input file. Keep the source JSON and
mesh in version control. Keep generated frames local.

```sh
taktvale-3d --boulder slate --wind gale cover orbit trail 150 slope
taktvale-3d --cover damp.json --wind breeze cover orbit meadow 150 field
taktvale-3d --cover off cover study baseline
taktvale-3d --quality lean --cover damp.json frontier demo
```

`orbit VIEW FRAMES DIR` takes 2 to 360 images at 30 fps. Choose any
study view. The camera sweeps across the subject while the same local
[wind field](wind.md) moves grass, leaves and moss tips. Use
`--cover off` to suppress the extra geometry. Existing large plants
and the rock material remain visible. Use `--cover default` to restore
the built-in settings.

## Bring a static mesh

```sh
taktvale-3d cover model > shelf.obj
taktvale-3d --boulder shelf.obj cover validate
taktvale-3d --boulder shelf.obj --cover damp.json frontier clip 110 3 2 player lane
taktvale-3d frontier clip-check lane
```

The [included slate](../viewer/vegetation/slate.obj) is a small example.
`--boulder FILE` replaces the render model of all authored boulders in
an expedition. Edit their locations in the [mission](emberford.md).
Natural outcrops keep their generated geometry. Supply a triangulated
UTF-8 OBJ with Y up, metres, a ground pivot and outward-facing normals
or winding. The bounded [OBJ reader](scenery-import.md) ignores material
library paths. Use `default` and `stone` for growth surfaces and `bare`
for exposed stone. Keep the source within 64 KiB and 512 faces.
X and Z must be within ±1.6 m. Y spans −1 to 2.5 m. The rendering
mesh can extend past the fixed collision volume or leave a gap inside
it. Inspect the approach in a replay. This option does not scatter
on arbitrary streamed archives, moving characters or collision meshes.

Expedition reports and clips keep `cover.json` and the exact optional
`boulder.obj` alongside the other settings. OBJ comments are included.
Inspect them before sharing files. Pass those files explicitly when
reshooting. The replay tools compare the contents to the recorded
digests. They do not establish who created a report.

## Profile reference

Version 1 uses a 32-bit unsigned `seed` and two named layers, `grass`
and `moss`. Keep both layers present. Set both rates in a layer to
zero to disable it. The reader rejects extra, duplicate and unnamed
fields, invalid ranges and files over 8 KiB.

| Field | Meaning |
| --- | --- |
| `terrain_per_m2`, `mesh_per_m2` | Tufts per square metre of triangle area before masking. Ground allows 0 to 32 and static faces allow 0 to 160. |
| `patch_m` | Integer width of the coarse noise lattice in metres, 1 to 32. A secondary layer runs at four times its frequency. |
| `threshold` | Soft noise threshold from 0 to 1. Increase to leave more bare spots. |
| `min_up` | Minimum upward component of the face normal, 0 to 1. Use higher values to restrict growth to flatter surfaces. |
| `wet_bias` | Shift the threshold response toward wet or dry ground, −1 to 1. Moisture comes from distance to shore. Stone retains a local minimum. |
| `height_m` | Ordered tuft scale range, 0.01 to 0.8 m. The cushion sits lower than the tips. |
| `wind` | Tip response from 0 to 1. Roots stay fixed. |
| `colours` | Two `#rrggbb` tints mixed independently for each root. |

## Budget and placement

Terrain pages retain a two-byte mask per metre cell for path access
and moisture. Terrain access falls near the shore and trails. Sites,
structure footprints, solid props and the den clear nearby cells.
The renderer gathers eligible triangles when pages change or focus
moves to the next 4 m cell. Each 48-byte work item holds one face
and up to 16 candidates per layer. Large triangles can occupy up to
64 items. At most 8,192 items reach the compute pass.

The GPU samples uniformly within the rendered triangles, rejects
roots below 2.5 cm above the water plane and evaluates slope, noise
and moisture. The seed uses the face centroid in world space.
A parallel prefix sum assigns offsets in face order. A final pass
writes 32-byte roots into one table. The main view, reflected view
and sun draw indirectly from the table with matching wind transforms.
Normal playback never reads it back. Local light grids still use
the underlying terrain. The extra plants do not inject indirect light.

| Tier | Gather radius | Fade ends | Density factor | Root limit | GPU buffers |
| --- | ---: | ---: | ---: | ---: | ---: |
| Full | 16 m | 12.7 m | 1 | 16,384 | 987,568 B |
| Lean | 10 m | 6.95 m | 0.46 | 4,096 | 590,752 B |

The reserve fits inside the 64 MiB terrain budget. When the work
limit is reached, later blocks are omitted. When root capacity is
exceeded, the GPU keeps a regularly spaced subset of the accepted
sequence. The subset can change when the gather window moves.
Tune the rates to avoid saturation on the intended route.
`pages.vegetation.cover` reports work, omissions, uploads and capacity.
`cover check` reads back actual counts and root digests at selected
locations. The first pair of counts in each probe covers terrain,
the second covers static meshes. Each pair lists grass then moss.
The check uses a reference profile for the mask and capacity cases.
It also tests the selected profile on the valley and reports how many
nearby roots were identical after a shift when both windows fit.

## Local checks

Windows x64 on an RTX 4070 Ti and Linux x64 on the software Vulkan
adapter both passed the slope and area checks on known triangles,
the exclusion and layer controls, a 17-root cap, a seed change, a
shift and a return to the starting point. In the default sample,
the first full view at [21, 15] drew 8,530 roots. The four distinct
probes peaked at 9,677 full and 1,685 lean. After a 4 m shift, the
8 × 8 m shared square retained 1,555 full and 721 lean roots.
Root bytes matched on repeat within each adapter. The buffers
differed across adapters. The authoritative history uses no GPU data.

The sample expedition save and both 54-input window recordings
matched across platforms. All 32 cross-platform frames passed the
existing image limits. The largest mean absolute RGB difference
was 0.535 levels and the largest share beyond the outlier threshold
was 0.045%. The 13 local replay views matched exactly on each adapter.
Changing only the mesh moss density from 54 to 116 changed one
line and all five study views. Restoring the setting restored the
original profile and every image byte. The clip checker rejected
a changed OBJ and a changed recipe in separate cases. Three
150-frame camera sweeps each needed one placement dispatch sequence.

Two Windows pairs used the same release binary on a Core i5-13500
and RTX 4070 Ti at 1280 × 720 with dusk lighting, particles and HUD.
Each run waited for GPU completion on all 3,791 frames of
`frontier bench 1`. The second pair reversed the order. Times in
milliseconds cover the whole run, including the encounter. The
travel column isolates the field. Each run ended in the same state.

| Tier and additional cover | Median | p99 | Worst | Frames over 1/60 s | Travel median |
| --- | --- | --- | --- | --- | --- |
| Full off | 6.52, 6.51 | 10.89, 10.67 | 33.70, 13.46 | 2, 0 | 6.24, 6.24 |
| Full on | 6.57, 6.63 | 10.99, 11.18 | 32.29, 14.01 | 2, 0 | 6.38, 6.36 |
| Lean off | 2.22, 2.18 | 2.86, 2.80 | 6.67, 4.22 | 0, 0 | 2.28, 2.21 |
| Lean on | 2.30, 2.15 | 3.04, 2.96 | 4.13, 4.33 | 0, 0 | 2.37, 2.20 |

The additional buffers brought peak resident terrain to 32,909,776 B
full and 16,886,800 B lean. Full placement refreshed 49 times and
uploaded 2,792,672 B. Lean refreshed 42 times and uploaded 1,026,576 B.
Neither tier omitted face blocks on this route. The timing runs had
no readback of the root count. These observations cover one route
under local load. They do not establish a frame deadline on other
maps, drivers or devices.
