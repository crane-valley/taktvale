# Dynamic diffuse light

The native viewer updates nested world-space lighting grids for
[traversal, combat and settlement scenes](rendering.md). The host, replay verifier
and collision system have no GPU dependency. The full tier enables the
three grids with two diffuse bounces by default. Lean defaults to off
and uses one grid and one bounce if enabled with `--gi on`. Set `--bounces 1` or
`--bounces 2` to enable the field and choose the count on either tier.
Set `--gi-levels 1`, `2` or `3` to choose the number of grids.
Either count enables indirect light. Combining an explicit count with
`--gi off` is an error. Put display options
before the command.

```sh
taktvale-3d --light dusk --gi on hunt demo
taktvale-3d --quality lean --gi on play
taktvale-3d --clean --gi only hunt capture 62 reflected
taktvale-3d --clean --gi off hunt capture 62 base
taktvale-3d --bounces 1 lighting-lab new-room
taktvale-3d --gi only --bounces 2 hunt demo
taktvale-3d relay-lab new-relay
taktvale-3d --light night --gi-levels 3 camp play --fair
taktvale-3d grid-lab new-grids
```

In a window press F5 to change the time of day. With GI allocated,
F6 cycles the composite, indirect light alone and base lighting. F8
switches between one and two bounces and enables the allocated field
if disabled. F9 cycles the available grid counts, up to the number
allocated at startup. The window title reports the change. Launching with `--gi off` avoids the
field allocation and compute passes. A hot switch to off keeps the
allocation until exit. The diagnostic view increases exposure of the
indirect term by 3.6 before tone mapping. Use matching settings for
[image comparisons](lantern-player.md#capture-acceptance-criteria).

## What the renderer computes

Each grid contains 64 × 16 × 64 cells. All follow the same scene focus.
Only the cells intersecting the active volume receive triangle data.

| Grids enabled | Additional grid | Cell width | Extent in metres (X × Y × Z) | Total field storage |
| --- | --- | --- | --- | --- |
| 1 | Base | 62.5 cm | 40 × 10 × 40 | 4.75 MiB |
| 2 | Near | 25 cm | 16 × 4 × 16 | 9.5 MiB |
| 3 | Outer | 1.25 m | 80 × 20 × 80 | 14.25 MiB |

1. Round the shared anchor to a multiple of 1.25 m. A step moves the
   grids by two, five and one cells respectively. Voxelize the opaque
   triangles. Split large static meshes at complete triangles that
   meet the device buffer alignment, binding size and dispatch limits.
   All batches contribute to the same cells by atomic maximum.
   Cache the static layer, copy it at each update and
   voxelize the current actors over it. A packed normal and surface
   colour give a stable priority when several triangles hit one cell.
2. Compute outgoing diffuse colour from the directional shadow map and
   nearby lamps. Check visibility from the voxel to each local emitter.
   Water, foliage cards, luminous effects and debugging geometry are
   excluded from occupancy. Lamps represent selected luminous objects.
   A hearth distributes its power among four points over the fire.
   Static mesh archives still encode single point lamps.
3. Trace 64 fixed directions from each empty cell. Stop at the first
   occupied cell. A ray that leaves the grid or uses its 12 steps can
   continue up to 12 steps in the next coarser grid. Finish emission
   at every scale before tracing. Accumulate RGB coefficients
   for the constant and three directional terms, plus nearby occlusion.
4. Average probes across open neighbours. Skip diagonals if either
   crossing is occupied. Reconstruct the diffuse contribution in the
   receiving normal's direction with filtered 3D texture lookups. Use
   occupancy along the line from a lamp to shade local direct light.
   Start at the emitter to keep the sample locations around a small
   blocker stable as the receiving point moves. Blend grids around
   the continuous focus with a half-step guard for the snapped anchor.
   Round the world position used for probe interpolation to 1/4096 of
   a cell before translating to the current volume.
5. For the second bounce, each occupied voxel samples the finished
   coefficients in the adjacent cell along its stored normal. Skip
   missing or occupied neighbours. Multiply the incoming light by local
   diffuse reflectance and a damping factor of 0.82. Add it to the
   original exitance of that voxel, then repeat the gather and filter.
   The first probe field is read-only during re-emission. The writable exitance buffer
   has one writer per voxel. Each new frame starts with direct lighting.

Three 32-bit cell buffers and two RGBA16F coefficient volumes per level
occupy 4,980,736 bytes (4.75 MiB) before driver overhead. The estimate excludes scene
vertices, attachment memory and shadow maps. Base lighting includes the
existing ambient and contact approximations. With the field disabled
it omits the voxel-based visibility and occlusion terms as well.

## Controlled exercise

The lighting lab saves PNGs and a JSON report in a new directory.
It disables sky and sunlight in a room with a white floor, a red wall
and a blue wall. The short-range white lamp has a 1.9 m radius and
cannot illuminate the central 34 × 34 pixel floor patch directly.
Moving it between walls tests colour transport. An opaque black screen
moves between the left wall and the patch. Removing it must restore the
original decoded pixels exactly. A narrow field of view puts the source
wall outside the image. A second lamp range of 4.2 m tests nearby direct
visibility. Failed checks leave the report and return a failing status.

### Two reflections

`relay-lab` uses an unlit divider between a red wall and the observed
floor patch. Light must travel from a small white lamp to the red wall,
then the ceiling, then the floor. The centre stays dark with direct or
single-bounce lighting. It must turn red with two bounces and go dark
again with an absorbing ceiling or disabled lamp. The last frame must
match the first two-bounce frame exactly. The command writes six images
and `relay.json` with the colour means and the checks.

### Near and distant receivers

`grid-lab` needs all three grids. It writes 27 frames and `grids.json`.
A white lamp of radius 43.5 cm illuminates a small red wall whose
reflected colour is lost on the base grid. Another lamp and blue wall
sit by a receiver 27.5 m from the focus, outside the base grid.
The camera looks at the floor. Separate the focused and distant
contributions by enabling the grids in sequence. A dark partition
must block each path. Removing the lamp must leave no stored light.

Shift the lighting anchor by 1.25 m with the distant receiver and
camera fixed. Require identical decoded pixels, including after
returning to the initial pose. Then move the focus 4 m in 25 cm steps
across the inner transition. The maximum step in patch red must stay
below 38% of the initial near signal. The endpoints must keep over
90% and under 20% respectively. This exercises a specific handover
with a stationary receiver. It does not bound arbitrary camera motion.

### Limits

Thin geometry can disappear or thicken at the voxel scale. Moving
coverage can change abruptly and a small light may miss a cell. During
the relay test, a 1.01 m gap between the divider and ceiling left no
open probe row below the ceiling above the divider. The test uses
a 2.59 m gap so the path can be sampled. Reflected radiance can
saturate or round to zero in the packed outgoing colour. The outer grid
fades to zero at its boundary. Fine rays can continue into one parent.
The sunlight map still covers a 52 m span along its two projected axes.
The outermost field can be outside that coverage. Local occluders use
the base of a streamed scene plus moving geometry. Transport at world
scale and validation on a second physical GPU remain open. The
[specular pass](reflections.md) uses the same occupied cells to trace
reflections in polished surfaces and water.

## Local measurements

The field pass based on `fcc8c13` passed all eight lab checks on Windows
(Vulkan, RTX 4070 Ti, 621.47) and Linux (Vulkan, llvmpipe, Mesa 25.2.8).
On Windows the isolated red channel averaged 154.7 on the patch with
the left lamp, fell to zero behind the screen and returned to 154.7.
With the right lamp the blue channel averaged 151.3. Both adapters
restored the entire left frame exactly.

The 33 image pairs from the three lighting modes on turn 62, lean
with GI at night on turn 142 and dusk traversal at input 134 repeated
exactly per adapter. The worst portable mean was below 0.189 levels
and fewer than 0.014% of pixels differed by over 24 in any channel.
Turn histories matched across adapters and lighting modes. Switching
only the GI setting caused the image comparison to reject the pair.

Three alternating pairs of [360-frame runs](rendering.md#frame-measurement)
on Windows gave median times of 2.58, 2.60 and 2.71 ms with the field
disabled and 2.98, 3.16 and 3.13 ms with it enabled. In the final pair
both paths took over 16.67 ms on three frames. The longest frames were
30.67 ms off and 25.51 ms on. The machine also ran other checks.
For 48 frames each on software Vulkan the medians were 347.4 ms off and
445.0 ms on. These observations do not guarantee frame pacing.

### Second pass

On the implementation based on `69073d6`, Windows Vulkan with an RTX
4070 Ti (621.47) and Linux Vulkan with llvmpipe (Mesa 25.2.8, LLVM
20.1.2) passed all eight lighting and six relay checks. The relay target
was black for direct and single-bounce lighting. Its red channel rose
to 30.50 on Windows and 30.53 on Linux with two bounces. The green and
blue channels stayed at zero. Replacing the white ceiling with black or
disabling the lamp removed the red contribution on both adapters.

Three sequences of 360 measured frames per setting, reversing order in
the middle sequence, gave the following ranges on the Windows release
build at 1280 by 720. All nine runs produced the same input trace.

| Full detail | Frame p50 in ms | Frame p99 in ms | Slowest frame in ms |
| --- | ---: | ---: | ---: |
| GI off | 2.083–2.118 | 2.539–2.912 | 7.478 |
| One bounce | 2.522–2.619 | 3.536–4.143 | 16.574 |
| Two bounces | 2.858–2.912 | 3.557–4.483 | 7.472 |

The second pass added 0.284–0.374 ms to the observed median within a
sequence. It reuses the field storage. The result covers this scene
and one physical GPU. See [frame measurement](rendering.md#frame-measurement)
for the timing boundaries.

### Nested grid measurements

Windows Vulkan on an RTX 4070 Ti and Linux software Vulkan on the same
computer passed the diffuse and relay exercises at each grid count.
The 27-frame grid exercise produced the following 8-bit patch means
with one bounce. Use each value as evidence for this fixture only.

| Observation | Windows | Linux |
| --- | ---: | ---: |
| Small wall, base grid, red | 0 | 0 |
| Small wall, near grid, red | 49.87 | 49.96 |
| Distant receiver without outer grid, blue | 0 | 0 |
| Distant receiver with outer grid, blue | 100.08 | 100.10 |
| Largest 25 cm transition step in red | 7.97 | 7.97 |
| Changed pixels after the 1.25 m anchor shift | 0 | 0 |

Each blocker reduced its patch to black. Turning off the lamp also
returned black. Before rounding the interpolation coordinates in
world space, shifting the grid on Linux changed one blue value by
one in a 1280 × 720 frame. The exact comparison now passes.
The two-bounce relay patch averaged 28.50 in red on Windows and 28.57
on Linux with three grids. The direct, single-bounce, black ceiling
and dark controls stayed at zero.

Both adapters passed strict repeats for 61 images. The same 61 passed
[portable comparison](lantern-player.md#capture-acceptance-criteria).
The largest per-image RGB mean error was 0.455. At most 0.020% of the
pixels in any image exceeded a channel difference of 24. Cases covered
all three scenes, streamed and procedural geometry, the three lighting
resolutions, an indirect-only view, lean quality and authored shots.

The Windows release build ran three 360-frame trials per scene and
setting at 1280 × 720. Times below include submission and waiting for
the GPU. The [encounter benchmark](rendering.md#frame-measurement)
advances the script. The [settlement benchmark](alder-player.md#local-validation)
orbits the completed fair. Use `--gi-levels N` before `hunt benchmark 360`
or `camp bench 360 --fair`. The streamed trials use three grids and a
24 MiB detail budget. Lean uses the default of no grids.

| Scene and setting | p50 ms | p99 ms | Worst ms |
| --- | ---: | ---: | ---: |
| Encounter, base | 3.18–3.32 | 3.53–4.37 | 6.72 |
| Encounter, base and near | 4.02–4.06 | 4.44–4.61 | 6.91 |
| Encounter, all | 4.86–4.92 | 5.50–5.87 | 15.72 |
| Encounter, streamed | 4.58–4.65 | 5.27–6.13 | 11.13 |
| Encounter, lean | 1.68–1.72 | 2.00–2.21 | 4.82 |
| Settlement, base | 3.55–3.61 | 3.91–4.07 | 6.72 |
| Settlement, base and near | 4.77–4.80 | 5.08–5.20 | 7.69 |
| Settlement, all | 5.46–5.56 | 5.98–6.03 | 9.49 |
| Settlement, streamed | 5.17–5.23 | 5.87–6.48 | 7.04 |
| Settlement, lean | 1.43–1.50 | 1.65–1.85 | 2.13 |

The encounter trace stayed identical across its 15 trials. Every
settlement trial kept the same final state. None of the 10,800 measured
frames exceeded 16.67 ms on this device. Startup, display presentation,
server load and disk saves are outside the measurement. Each scene has
a different workload. Compare settings within a scene.
