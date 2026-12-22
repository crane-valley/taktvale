# Lotus Crossing

Follow the stone path across the red bridge. Pass through the gate,
turn right and jump from the bank to the small stone and then to the
last island. Each of the four folded birds lights up as you reach it.
The paper lamps on the pond change colour when you finish.

![Lanterns float among lotus flowers below a red arched bridge at dusk](screenshots/lotus-crossing.jpg)

Build the [native 3D player](lantern-player.md#play-and-record). Run
these commands from the viewer directory with the executable on the
path. Use fresh output paths.

```sh
taktvale-3d --light dusk play scenes/lotus.json
taktvale-3d record my-route.json scenes/lotus.json
taktvale-3d --light night play my-route.json
taktvale-3d --light dusk shots 112 cameras/lotus.json sunset scenes/lotus.json
taktvale-3d --light dusk route-bench scenes/lotus.json
```

Use WASD, Space and the right mouse button to explore. P restarts with the input
route. Tab pauses and N steps one tick. See the [controls](lantern-player.md)
for recording, free flight and inspection. Open `shot-wind-colour.png`
for the view over the traveller's shoulder, `shot-pond-colour.png` for
the reflection and `shot-isle-colour.png` to inspect the fountain.
The [camera plan](../viewer/cameras/lotus.json) mixes traveller-relative
and fixed positions. Change the tick or move a camera by editing JSON.

## A reproducible missed jump

The [scene](../viewer/scenes/lotus.json) uses the existing
[traversal rules](lantern-tor.md). The position unit is 1/4096 m.
The bridge has sixteen stepped sections with rails. The garden, steps
beyond the pond, lamps and falling leaves include decorative geometry.
F3 shows the actual contacts. The water plane is at zero. Dropping
below the return height of −1.5 m sends the traveller back to spawn.

```sh
taktvale room3 run < scenes/lotus.json
taktvale room3 inspect 278 < scenes/lotus.json
```

The first step is at tick 66. Pickups occur at ticks 34, 122, 233 and
361. After 397 inputs the traveller is standing on solid 4 with all four
lights and no returns. These tick indices start at zero.

Copy the file and set `route[2].jump` to `false`. Keep the other four
legs as written. Run both commands on the copy. The first jump at
tick 278 is missing, the first wall contact is at tick 304 and the
traveller returns once. The fourth light stays dark. A failed objective
returns code 3 from `room3 run`. Inspect at tick 304 and turn the jump
back on to recover the original trajectory. Route edits keep the
garden. [Move the entire layout](lantern-tor.md#place-a-room-in-the-world)
to keep the same garden at a different spawn. Changing a beacon relative
to the bridge selects the generic box view. A mismatched scenery archive
is rejected.

## Stream the garden

```sh
taktvale-3d mesh cook-indexed lotus garden.tvm
taktvale-3d mesh verify garden.tvm
taktvale-3d --mesh garden.tvm --cache-mib 24 --light dusk play scenes/lotus.json
```

To add the optional [heron sculpture](scenery-import.md#editable-heron),
export the OBJ once and use the [islander plan](../viewer/scenes/islander.json).
The sculpture stands on the western fountain and does not affect the route.

```sh
taktvale-3d mesh import heron.obj scenes/islander.json islander.tvm
taktvale-3d --mesh islander.tvm --cache-mib 48 --error-px 1 --light dusk shots 112 cameras/lotus.json heron scenes/lotus.json
```

| Windows archive | Base triangles | Full detail triangles | Pages | File bytes |
| --- | ---: | ---: | ---: | ---: |
| Garden | 270,799 | 2,190,633 | 1,062 | 83,367,012 |
| Garden and heron | 337,291 | 2,370,933 | 1,190 | 92,315,407 |

The CPU builds a complete base for [streaming](mesh-streaming.md).
The detail budget excludes the base, render targets and dynamic actors.
The Linux and Windows producers emitted the same triangle counts and
different bytes. Use the same file on both hosts for image comparison.

## Water and light

Full quality automatically enables a second camera on this pond. It
reflects the eye and the three axes across the water plane. A separate
depth test and a clip at the plane keep submerged surfaces out. The
pass shades the sky, opaque base and current moving poses under the
same sun, lamps and [indirect light](bounce.md) as the main view. It
skips the lake itself and recursive reflections. On a streamed scene it
keeps the complete base, including objects outside the main camera.
Only the main camera requests detail pages.

The mirror stores linear colour and hit depth at half the width and
height, with one sample per pixel. At 1280 × 720 the two additional
attachments total 2,764,800 bytes. The surface shader distorts the
projection using travelling waves and small wakes near moving lamps.
It softens distortion at contact edges and combines the reflected
light with a water tint, direct highlights, a view-dependent weight
and fog. The surface is opaque. Refraction, fluid dynamics and
reflections between multiple ponds remain open.

```sh
taktvale-3d --water field --light dusk shots 112 cameras/lotus.json field scenes/lotus.json
taktvale-3d --reflections only shots 112 cameras/lotus.json reflections scenes/lotus.json
taktvale-3d --quality lean --water planar play scenes/lotus.json
taktvale-3d water-lab water-test
```

- `--water field` skips the camera and follows the usual
  [reflection settings](reflections.md). Metal always uses those settings.
- `--water planar` requests reflections and diffuse light, even on lean.
  It requires reflections and the regular GI composite.
  In other bundled scenes it selects the first horizontal sea in the
  base, leaving pools at other heights on their existing path.
- The pass runs only for a colour view above the plane with reflection
  lighting active. F10 cycles the reflection view when GI is available.
  Starting with reflections off leaves the mirror unallocated. Relaunch
  to enable it. Capture manifests record the requested mode and the
  allocated plane, resolution and attachment bytes.

## Checks

The water test renders sixteen frames and reports twelve checks in
`water.json`. The target panel sits above the primary camera's field
of view. With an unobstructed red panel, the central 9 × 9 patch in
the Windows reflection averaged RGB (232, 22, 67). A solid shutter
reduced it to (0, 0, 1). A submerged blocker left it at (232, 22, 67).
Lighting a grey panel raised its red channel from 56.6 to 231.6.
The test also moves and removes the panel, advances wave time, checks
the composite and verifies depth, contact and repeated frames.

All checks passed on Windows Vulkan and Linux software Vulkan. In
twelve camera sets, all 77 images repeated exactly on each adapter and
passed the [portable thresholds](lantern-player.md) between adapters.
The worst mean channel difference was 0.346 or less on the 0–255 scale.
At most 0.12% of pixels differed by more than 24 in any channel.
These sets covered the garden, both archive producers, several detail
budgets, daylight, dusk, night, diagnostics and a forced plane in the
three other scenes. For six garden views with and without the mirror,
all twelve Windows depth and contact pairs matched exactly. These
checks ran on one machine. They do not establish portability to
other GPU families.

## Route timing

`route-bench [SCENE]` renders twelve untimed frames at spawn and then
one frame per input. It measures camera, pose and HUD preparation,
streaming work, submission and a wait for completion. Simulation,
trajectory hashing, setup and display presentation are outside the
frame interval. Streamed runs allow asynchronous fallback to coarser
geometry. Compare `layout`, `trajectory` and `complete` with
`taktvale room3 run`. The benchmark reports incomplete routes as data,
so check the flag even after a successful command.

The following timings cover three release runs per setting at dusk,
1280 × 720, on Windows Vulkan with an RTX 4070 Ti and driver 621.47.
Each range gives the lowest and highest result over those runs.
The final column gives the single slowest frame. The plain mesh uses a
24 MiB detail budget and a two-pixel threshold. The sculpture run
uses 48 MiB and one pixel. Full quality uses two diffuse bounces
and three grids. Lean uses its defaults.

| Setting | p50 ms | p99 ms | Maximum ms |
| --- | ---: | ---: | ---: |
| Procedural, planar | 6.12–6.28 | 7.28–9.27 | 10.08 |
| Procedural, field | 5.70–5.85 | 6.73–8.00 | 9.27 |
| Procedural, lean | 1.66–1.74 | 1.94–2.16 | 2.42 |
| Streamed, planar | 5.62–5.71 | 6.71–7.14 | 7.61 |
| Streamed, field | 5.30–5.60 | 6.35–7.26 | 8.18 |
| Streamed with heron, planar | 5.85–5.87 | 6.95–7.57 | 8.87 |

Across the 7,146 measured frames, none exceeded 16.67 ms. A separate
round with concurrent Linux activity had eleven frames above that
threshold, eight with streamed field reflections and three with the
sculpture. Its slowest frame took 43.26 ms. These observations do not
isolate a cause or guarantee a frame deadline.

All runs matched the headless trajectory, including a Linux software
render of the entire route with lean shading and zero detail budget.
Windows and Linux also agreed on the missed jump. The tests pin both
digests in the player.

| Route | Trajectory |
| --- | --- |
| Complete | `fada221aee06ef832f175e3d9bf87638c96bac844f691ba4c40887dbe823c02c` |
| First jump omitted | `615bb886005a7e60c44f7eafd77ba24c90899b8ddc3bd6e80a3b798906eee527` |
