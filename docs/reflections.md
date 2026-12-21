# Reflections in metal and water

Use the [native 3D player](rendering.md) to inspect reflected geometry.
Try a fight with moving armour, weapons and local lights. Each command
below that writes files needs a new directory.

```sh
taktvale-3d --light dusk hunt demo
taktvale-3d --reflections off --light dusk hunt shots 62 cameras/hunt.json base
taktvale-3d --reflections on --light dusk hunt shots 62 cameras/hunt.json full
taktvale-3d --reflections only --light dusk hunt shots 62 cameras/hunt.json surfaces
taktvale-3d reflection-lab mirrors
```

Full quality enables reflections with diffuse GI. Selecting lean quality
leaves them off unless requested. An explicit `--reflections on` or
`--reflections only` enables a grid on lean. Add `--gi-levels 3` for all
three. Reflections need the ordinary GI view. If GI is disabled at startup
the player can skip all grid storage. F10 cycles the reflection views when
the field is available. F6 controls the underlying diffuse view.

In the isolated reflection view, lit geometry appears only on the surfaces
that reflect it. Sky misses and matte surfaces are black. The diagnostic
shows incident radiance before material tint and Fresnel weighting. It
bypasses the post effects. The depth and contact views keep the original
materials. Compare command bytes between the three captures. Compare
images against a repeat with the same options, plan and shader.

[Lotus Crossing](lotus-crossing.md#water-and-light) adds a separate
camera pass for the pond at full quality. Select `--water field` to use
the method below for the pond. Both paths keep metal on the grids.

## What the renderer traces

1. Voxelize the coarse static scene and the current posed geometry.
   Calculate [light transport](bounce.md) for all active grids. Retain
   the filtered probes for diffuse lighting.
2. Reuse each grid's raw gather texture after its final read. Store
   outgoing direct light, any second-pass contribution and an ambient
   term for each occupied cell. Empty cells are transparent black. A
   4 × 4 × 4 workgroup also produces the two coarser resolutions of
   premultiplied colour and coverage. They occupy the same texture.
3. Reflect the eye ray about the surface normal. For water, perturb the
   normal using replay time. Clip the ray against the outer field. A
   visible surface can start outside it. Advance up to 88 samples, stop
   at the boundary or near opacity and composite front to back. The
   accumulated distance controls the footprint, grid choice and stride.
   Move to the next available coarser grid as the footprint grows or
   the current grid ends. Bound the distance spent on fine cells so a
   narrow ray can still reach distant objects.
4. In the composite, fill remaining coverage with the sky or ground
   approximation and weight the result by the material and viewing angle.
   The local trace fades between 35 and 72 m of eye distance. Surfaces
   beyond that use the base material. Full and lean use the same input
   history and collision shapes.

A grid costs 4.75 MiB before driver overhead with or without reflections.
Three grids cost 14.25 MiB. The renderer does extra work every enabled
colour frame. The specular pass does not use a previous frame, screen
colour feedback or a second camera.

## Controlled experiment

The lab saves fifteen PNGs and `reflection.json`. Its mirror lies at z = 0.
The camera faces negative z from z = 3 m. A red panel at z = 5.5 m sits
behind the camera, entirely outside its primary image. A shutter can
block the reflected ray without crossing the primary ray. The sample
centres are projections of the virtual image in the mirror. The distant
case scales the panel to keep its projection and moves its centre to
z = 31 m. The lab averages 9 × 9 patches after tone mapping.

The implementation based on `0cb6571` passed all eleven checks on Windows
Vulkan (RTX 4070 Ti) and Linux software Vulkan (llvmpipe). Values are
channel means on a 0–255 scale.

| Sample | Windows | Linux |
| --- | ---: | ---: |
| Red panel at right, red | 198.0 | 198.0 |
| After shutter, red | 1.0 | 0.0 |
| Moved blue panel at left, blue | 200.8 | 200.7 |
| Satin centre, red | 167.2 | 167.0 |
| Satin beside the panel, red | 147.0 | 146.9 |
| Grey panel without local light, red | 132.0 | 132.0 |
| Same panel with local light, red | 215.9 | 215.9 |
| Distant panel, two grids, red | 0.0 | 0.0 |
| Distant panel, three grids, red | 201.0 | 201.0 |

The first implementation ran out of samples before reaching the distant
panel. The outer-grid test caught the missing reflection on both adapters.
The revised trace also checks the shaded composite, equality of depth
with reflections enabled and disabled, exact removal and exact restoration.

## Limits

The result approximates low-frequency reflected light. Thin surfaces can
drop out, nearby geometry can occlude itself and a grid transition can
change the image. Very bright sources saturate in the outgoing light
buffer. The grids omit fine terrain pages, foliage cards, transparent
effects and the water surface itself. The reflected colour of a lit wall
can respond to a lamp even when the bulb is absent from the grid.
Sharp mirror images, further specular bounces, a second physical GPU and
large camera movements need separate evaluation.

## Scene checks and cost

All 61 scene and camera images repeated exactly on each adapter and
passed the [portable criteria](lantern-player.md#capture-acceptance-criteria)
between adapters. The 28 depth and contact images in the Windows scene
set also matched the previous build byte for byte. The turn 62 party
prefix matched with reflections on, off and isolated.

For [frame timing](rendering.md#frame-measurement), each Windows
configuration ran three trials of 360 frames at 1280 × 720 on one
RTX 4070 Ti with driver 621.47. The first two settings in each scene
use the same full three-grid scene with procedural geometry. The
streamed trials enable reflections with a 24 MiB detail cache. Lean
uses its defaults. Times are milliseconds.

| Scene | Setting | Frame p50 | Frame p99 | Frames over 1/60 s |
| --- | --- | ---: | ---: | ---: |
| Fight | Off | 4.99–5.00 | 5.36–5.70 | 0 |
| Fight | On | 5.63–5.65 | 6.12–6.81 | 1 |
| Fight | Streamed | 5.30–5.31 | 6.71–8.18 | 3 |
| Fight | Lean | 1.70–1.75 | 2.23–2.81 | 0 |
| Fair | Off | 5.59–5.64 | 6.85–7.01 | 0 |
| Fair | On | 6.19–6.28 | 7.04–7.63 | 1 |
| Fair | Streamed | 5.81–5.84 | 6.63–6.76 | 0 |
| Fair | Lean | 1.50–1.55 | 1.79–1.91 | 0 |

All trials agreed on one encounter trace and one fair state. The
largest frame was 20.56 ms. These measurements exclude rule execution,
window presentation and startup. They cannot guarantee a frame rate.
