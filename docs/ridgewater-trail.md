# A field trip in Ridgewater

Follow a moving animal, compare light on the same terrain or record a walk for someone else to replay. [Ridgewater](ridgewater.md) owns the paths and herds. The 3D client adds a river valley, hills, seasonal trees, ruins, flowers, lamps, moving water and articulated animals.

## Make a report without opening a window

Use the release `taktvale-3d` executable. From `viewer`, build it with `cargo build --locked --release --no-default-features --bin taktvale-3d`. Put it on the path for these PowerShell 7 examples. The commands that draw images need a compatible Vulkan device. Planning and comparison can run without one. No editor or display server is needed for the following commands.

```powershell
taktvale-3d wilds scout 111
taktvale-3d wilds track 2148008960 0,38,111,138,205 > follow.json
taktvale-3d --light dusk wilds album follow.json deer
taktvale-3d --light dusk wilds album deer/album.json repeat deer/world.json
taktvale-3d wilds compare deer repeat
```

Open `deer/REPORT.md` or send one of the linked images with the tick, target ID and motion. Each cue includes the nearest hart, boar and hare where present, measured horizontally from the traveler. The report lists all actors in the neighborhood by count, including ones outside the frame. Check the manifest for the world digest, exact target, nearest positions, camera, pixel digest, model and render settings, plus residency counters. Retain the whole directory for comparison. Use a new directory for each run.

To frame the same route by hand, start with the built-in album.

```powershell
taktvale-3d wilds shots > views.json
taktvale-3d --light day wilds album views.json morning
taktvale-3d --light night wilds album views.json moon
```

- Edit a world in a text file. Append its path after the other arguments to `scout`, `track`, `album`, `bench`, `play`, `record` or `demo`. Default to the [sample](../action/examples/ridgewater.json). Select an observer with `wilds --slot 1 scout 80`, for example. Slots start at zero. Traveler IDs start at one.
- Ask `scout` for IDs before using `track`. Supply one to eight strictly increasing ticks. Keep the actor in this observer's neighborhood and the aim point within 37 m of the observer's feet. The planner samples 12 angles at three heights. It favors continuity, clear ground, visible faces and views past other bodies. Five sight lines use simplified obstacles. Fine leaves, poses, water and small details can still hide a target. Inspect the result and edit the proposed JSON as needed.
- Album version 1 accepts 1 to 8 cues in nondecreasing tick order, up to 16 KiB. Set `height` to 720, 1080 or 1440 for 16:9 images. Each cue contains a tick and a [shot](cameras.md) with a distinct name of 1 to 32 lowercase ASCII letters, digits or hyphens. Set each eye and target relative to `feet`, `traveler`, the nearest `hart`, `hare` or `boar`, or a specific `id-<number>`. Species anchors can change identity between cues. Keep the eye within 44 m and the target within 52 m of the traveler. Use meters, Y up and a vertical field of view between 12 and 110 degrees.
- `compare` replays both sets of evidence, checks the subject and lens, verifies the PNGs and requires identical pixels, executable and adapter by default. For equivalent settings across machines, use `wilds compare --portable DIR_A DIR_B`. The mean absolute RGB error may reach 2 levels out of 255. At most 2% of pixels may have a channel error above 24. Use the same camera file on both platforms. The two lighting studies above intentionally use different settings and cannot verify each other.

## Walk or replay

```powershell
taktvale-3d --light dusk wilds play
taktvale-3d wilds record walk.json
Get-Content -Raw walk.json | taktvale wilds run
taktvale-3d wilds demo walk.json
```

Move with WASD or arrows, hold left Shift to run, drag with the right mouse button to orbit and scroll to zoom. C toggles the fixed view. F follows the nearest animal within 24 m and toggles back to the traveler. The lens returns to the traveler if the target disappears or gets 31 m away. Use P to pause, period to advance one tick, F1 to hide the HUD, F2 and F3 to inspect depth and contact shading and F5 through F10 for lighting controls. Escape closes the player.

`demo` runs all paths. `play` and `record` use the selected starting point in a solo world. The other travelers are absent. At 60 Hz each live step clamps at the map edge. The recorder combines consecutive equal inputs, then replays the finished route, including sleeping herds, before creating the new file on exit. Move or let time advance for at least one tick. Recording stops at 1,024 legs or the earlier of 36,000 ticks and the [work budget](ridgewater.md#world-version-1). Version 1 now accepts up to 1,024 legs per path, up from 64. The 65,536 byte input limit and prior replay results are unchanged. Older readers can refuse longer paths.

This is an observation walk. The feet follow the rendered terrain. World movement remains horizontal. Trees, landmarks, wildlife and water do not block the player. There is no combat or gathering in this mode.

## How the valley streams

Ground, water, trees and structures live in 32 m squares. Flowers, grass and bank details use 16 m squares. The full tier keeps 7 × 7 and 5 × 5 visible pages respectively. The lean tier uses 5 × 5 and 3 × 3. The origin follows the starting region to preserve precision near the map edge. Ground heights sample the same triangles used by the mesh. The distant mountains are scenery. Page positions remain local to the selected start.

The CPU prepares nearby pages ahead of travel. The renderer can upload one spare per frame and promote it on entry. A missing page is built on demand. Active pages participate in the color, shadow, reflection and indirect light passes. This procedural cache is independent of the [mesh archive](mesh-streaming.md). The retained terrain payload limits are 112 MiB on the CPU and 64 MiB on the GPU including spare pages. These limits exclude the rest of the scene, allocation overhead, temporary construction, staging, driver storage and render targets.

## Local checks

```powershell
taktvale-3d wilds bench 1024
taktvale-3d --quality lean wilds bench 1024
```

The benchmark warms 12 offscreen frames at tick zero. It distributes 12 to 1,800 measured frames over the entire route. The default world with 1,024 measured frames advances one tick per frame. Timing covers simulation, actor sampling, terrain, pose construction, drawing and waiting for GPU completion at 1280 × 720. It excludes setup, the HUD, presentation and image export. `crossings` records terrain page changes during measurement. These occur more often than the simulation's 64 m region changes.

Six release processes per tier ran on an i5-13500 and an RTX 4070 Ti under Windows x64. Three pairs ran full first and three ran lean first. Each row gives the median of six per-process percentiles, the worst frame, the total frames above 1/60 s and the peak retained page payloads.

| Tier | p50 / p99 ms | Worst ms | Late / 6,144 | Late page changes / 48 | Peak CPU / GPU bytes |
| --- | ---: | ---: | ---: | ---: | ---: |
| Full | 6.04 / 9.67 | 110.88 | 59 | 1 | 77,893,320 / 66,835,080 |
| Lean | 2.50 / 3.57 | 32.49 | 12 | 0 | 31,088,640 / 26,651,160 |

All twelve replays reached the same state. After the initial fill, all 68 entering full pages and 44 entering lean pages per run came from prefetch. One pair accounted for 70 of the 71 late frames. That full run spent up to 107.71 ms inside renderer submission and completion. Only one late frame coincided with a change of pages, at tick 1,024, with no new upload. These measurements include scheduling effects. The cause of the stalls is unresolved. Do not infer a frame rate guarantee or a device limit from this route.

A hidden window test presented nine frames on Windows and Linux under WSL, recording identical 54-tick routes across a region boundary. Each replay matched the CLI. Offscreen Vulkan checks on the same Windows GPU and Linux software rendering passed 25 portable comparisons covering the daylight, dusk, night, lean and tracked views, plus five strict dusk repeats per platform. The Markdown and routes matched. Two more portable views used traveler slot 2 and a 62,440 byte world with 2,490 legs. A mismatched manifest and an out-of-range camera were rejected.
