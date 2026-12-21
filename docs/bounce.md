# Dynamic diffuse light

The native viewer updates a world-space lighting volume for the
[traversal and combat scenes](rendering.md). The host, replay verifier
and collision system have no GPU dependency. The full tier enables the
volume by default. Lean defaults to off. All display options precede the
command.

```sh
taktvale-3d --light dusk --gi on hunt demo
taktvale-3d --quality lean --gi on play
taktvale-3d --clean --gi only hunt capture 62 reflected
taktvale-3d --clean --gi off hunt capture 62 base
taktvale-3d --gi on lighting-lab new-room
```

In a window press F5 to change the time of day. With GI allocated,
F6 cycles the composite, the isolated bounce and base lighting. The
window title reports the mode. Launching with `--gi off` avoids the
field allocation and compute passes. A hot switch to off keeps the
allocation until exit. The diagnostic view increases exposure of the
indirect term by 3.6 before tone mapping. Use matching settings for
[image comparisons](lantern-player.md#capture-acceptance-criteria).

## What the renderer computes

1. Voxelize opaque triangles in a 64 × 16 × 64 grid. Each cell measures
   0.625 m per side. The 40 × 10 × 40 m volume follows the integer-metre
   scene focus. Cache the static layer, copy it at each update and
   voxelize the current actors over it. A packed normal and surface
   colour give a stable priority when several triangles hit one cell.
2. Compute outgoing diffuse colour from the directional shadow map and
   nearby lamps. Check visibility from the voxel to each local emitter.
   Water, foliage cards, luminous effects and debugging geometry are
   excluded from occupancy. Lamps represent selected luminous objects.
3. Trace 64 fixed directions from each empty cell, stopping at the first
   occupied cell, the grid edge or 12 steps. Accumulate RGB coefficients
   for the constant and three directional terms, plus nearby occlusion.
4. Average probes across open neighbours. Skip diagonals if either
   crossing is occupied. Reconstruct the diffuse contribution in the
   receiving normal's direction with filtered 3D texture lookups. Use
   occupancy along the line to a lamp to shade the local direct light.
   Recompute each frame without a history buffer.

The three grids and two RGBA16F coefficient volumes occupy 4,980,736
bytes (4.75 MiB) before driver overhead. The estimate excludes scene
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

This local model has one diffuse bounce. Thin geometry can disappear or
thicken at the voxel scale, moving coverage can change abruptly, and
a small light may miss a cell. The field fades out at its boundary.
Distant light transport, multiple bounces, glossy reflections, large
world coverage and validation on a second physical GPU remain open.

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
