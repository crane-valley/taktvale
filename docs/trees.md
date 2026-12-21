# Growing and inspecting trees

[Emberford](emberford-player.md) and [Ridgewater](ridgewater-trail.md)
share a small tree generator. An agent can change a crown, inspect
the generated branches and make a matching set of pictures with no
window or content editor. The trees are visual. They can affect which
photograph an automatic camera chooses. A world save, collision result
or combat reward never depends on them.

## Cut one branch and restore it

Run these commands from a directory with the client on the path. Use
a new output directory each time. Save standard output as UTF-8.
The [shipped settings](../viewer/vegetation/trees.json) are built into
the executable as `default`.

```sh
taktvale-3d trees profile > grove.json
taktvale-3d trees inspect maple 0 > boughs.json
taktvale-3d trees study before
taktvale-3d trees prune maple 2 1 > trimmed.json
taktvale-3d trees diff trimmed.json
taktvale-3d --trees trimmed.json trees validate
taktvale-3d --trees trimmed.json trees study after
taktvale-3d --trees trimmed.json trees restore maple 2 1 > undo.json
taktvale-3d --trees undo.json trees study restored
```

Open `REPORT.md` in each study. It links to the same 12 views and
four branch diagrams. Compare the pixels in `study.json` on the
same build and adapter. The two numbers in a cut are a zero-based
level from the ground and a spoke within that level. A cut affects
both variants of every tree of that species. Unrelated branches
keep their random sequence. Retain at least one primary branch.
The trunk diagram gives centres and radii. Branch coordinates are
in the local frame before scaling, horizontal rotation and placement.
Each branch lists its base, elbow, tip, shoots and wind multiplier.

```sh
taktvale-3d trees set fir growth 0.54 > saplings.json
taktvale-3d --trees saplings.json --wind gale trees orbit fir 1 150 frames
taktvale-3d --trees saplings.json --wind gale --light dusk cover study river
taktvale-3d --trees saplings.json --light dusk frontier report journey
taktvale-3d --trees saplings.json --wind combat frontier clip 936 90 1 contact hits
taktvale-3d frontier clip-check hits
```

An orbit accepts 2 to 360 frames at 30 images per second, including
the endpoints of a 132 degree arc. It writes numbered PNGs. Reports,
albums and clips carry the tree recipe with the other presentation
settings. Retain it when reproducing a view. An album or clip with a
recorded profile has to match its digest. Older records without a
tree entry can still be checked without the file.

## Settings and limits

The version 1 document accepts up to 16 KiB. Keep the named fields
in each of `fir` and `maple`. The CLI prints all fields in a stable
order and sorts cuts by address. A `set` value is one JSON value.
The command never writes back into the source. Change several fields
together in a text editor when intermediate combinations would exceed
the geometry budget.

| Field | Meaning and limits |
| --- | --- |
| `seed` | Unsigned 32-bit seed for branch directions and details |
| `growth` | 0.2 to 1, controlling height, width, reach, leaf size and flexibility |
| `levels`, `spokes` | 3 to 16 levels with 1 to 9 branches each, at most 96 fir or 20 maple branches before pruning |
| `forks` | 1 to 5 pairs of fir shoots or 1 to 3 individual maple shoots |
| `first_branch` | Fraction of stem height from 0.12 to 0.49 |
| `spread` | Reach from 0.08 to 0.265 for fir or 0.32 for maple in local units |
| `lift` | Vertical reach from −0.075 to 0.14 for fir or 0.08 to 0.34 for maple |
| `twist_deg`, `lean` | Turn per level from −180 to 180 degrees and lateral stem offset from −0.11 to 0.11 |
| `leaf_scale`, `wind` | Size from 0.48 to 1.28 and response from 0 to 2 |
| `wood`, `leaves` | One bark colour and four crown colours in `#rrggbb` |
| `pruned` | Unique pairs of level and spoke within the current tree |

## Reproduction checks

```sh
taktvale-3d trees check
taktvale-3d --wind calm trees transitions
taktvale-3d --quality lean --wind calm trees transitions
```

A fixed trunk follows six rings. Each primary bough owns one pivot
on that trunk at all three levels of detail. Its shoots inherit the
pivot. A vertex samples the [shared velocity field](wind.md), bends
relative to that pivot and keeps its distance to the pivot. A root
does not need its own skeleton buffer. Four procedural masks describe
needle sprays and lobed broad leaves. Colour, shadow and water passes
sample the same masks with their own pixel footprints.

`check` runs the rendering shader's deformation function in a compute
pass with 6.3 m reference trees scaled by growth. It checks pivots and
straight-line distances from base to tip at rest, in a gale, in a
synthetic weapon jet and back at rest. This measures endpoints. It
does not prove preservation of every edge, solve elasticity, or
simulate collisions with the tree.

`transitions` brackets the two detail changes for both variants of
each species from three directions. It compares a depth image with
and without the tree on each side of the change. A channel difference
over four levels counts as coverage. Each row reports the pixel
counts, the far to near area ratio and the intersection over union
(`iou`) of the silhouettes, including the trunk. A ratio near one
can still hide a change of shape. Look at both values. The two
camera distances differ slightly. These measurements cover a fixed
instant on isolated trees. Expect some visible changes in motion.

## Measurements with the shipped trees

The library includes two variants of each tree species, five kinds
of ground plants and three detail levels for each model. The GPU
payload is 4,361,440 bytes inside the 5 MiB reservation. This includes
the four 256 × 256 two-channel masks with mipmaps (699,048 bytes),
197 joint records including the reserved slot (6,304 bytes), 32,768
roots, 32,768 draw indices and model vertices. The client rejects a
recipe over budget before starting a study. One trial with 96 fir
branches and five fork pairs, plus 20 maple branches and three
forks, needed 5,772,352 bytes and failed validation. The limit
excludes staging, driver allocations and transient construction.

| Crown | Distant triangles | Middle | Close |
| --- | ---: | ---: | ---: |
| Fir | 336 | 1,008 | 3,864 |
| Maple | 602 | 1,232 | 2,744 |

On Windows x64 with an RTX 4070 Ti, an early version dropped the
second fir spray on distant branches. A side view lost about a third
of the tree at the transition. Restoring that spray and tuning maple
clusters gave the following six-view averages in still air. Each
group includes two variants and three directions per variant.

| Species and transition | Full area ratio | Lean area ratio | Full mean IoU | Lean mean IoU |
| --- | ---: | ---: | ---: | ---: |
| Fir, close to middle | 0.960 | 0.957 | 0.959 | 0.957 |
| Fir, middle to distant | 0.948 | 0.948 | 0.948 | 0.948 |
| Maple, close to middle | 0.958 | 0.952 | 0.940 | 0.930 |
| Maple, middle to distant | 0.991 | 0.985 | 0.942 | 0.931 |

Every measured silhouette overlap was at least 0.916 on that adapter
after rounding to three decimals. The earlier fir area ratios were
0.693 full and 0.636 lean for the middle to distant transition.
These measurements use the mesh tiers. Distant volume rendering and
temporal blending remain open.

On that machine, cutting maple branch `[2, 1]` changed only the six
maple pictures. Changing fir growth to 0.54 changed only the six fir
pictures. Restoring the branch returned identical profile bytes and
pixel digests for all twelve pictures. A three-frame clip verified
with the trimmed tree file and failed with either a changed or a
missing file. Setting both wind gains to zero held all tips still.

The standard shader probe on Windows and on Linux x64 with software
Vulkan measured 196 boughs. All moved in a gale, 195 in the jet and
none at rest. Maximum tip movement was about 0.177 m in a gale and
0.123 m in the jet. All pivot errors were zero and span errors were
under 0.000001 m. A pruned study loaded the same canonical JSON on
Linux. The expedition save and both 54-input window recordings were
byte-identical between platforms. Across 32 paired field images,
the worst mean absolute RGB difference was 0.782 levels and the
highest fraction with a channel difference over 24 was 0.505%.
All passed the existing limits. Thirteen repeat images on each
adapter matched exactly.

### Rendering cost

On a Core i5-13500 with the same Windows GPU, two local release pairs
ran in opposite order at 1280 × 720 with dusk lighting, HUD and
particles. The baseline was `099b3be9`. Each process waited for the
GPU at each frame. The rows give milliseconds for `frontier bench 1`
(3,791 frames) and `wilds bench 1024`. Both runs on each route ended
in the same state as the baseline. Frame times exclude startup.

| Route and quality | Previous median | Tree median | Tree p99 | Tree worst |
| --- | ---: | ---: | ---: | ---: |
| Emberford full | 6.73, 6.65 | 6.88, 6.89 | 10.90, 11.63 | 15.10 |
| Emberford lean | 2.22, 2.21 | 2.30, 2.29 | 3.13, 3.07 | 5.58 |
| Ridgewater full | 6.83, 6.77 | 7.10, 7.14 | 10.66, 11.12 | 16.00 |
| Ridgewater lean | 2.79, 2.73 | 2.87, 3.19 | 3.83, 5.64 | 6.04 |

The new trees cost frame time on both paths. The largest retained
terrain payload across both routes rose from 33,615,016 to
36,168,968 GPU bytes and from 34,833,312 to 36,382,272 CPU bytes.
The first Emberford render, including scene and GPU initialization,
took 6.01 s for the baseline and 5.95 s with trees on the first
full run of each executable. The repeat took 0.26 and 0.31 s
respectively. These are measurements on one machine with different
cache states. They do not guarantee a frame or startup deadline.
