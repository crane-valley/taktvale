# Fir Creek

Walk along a stream to a small camp. Look up through the canopy, crouch
near the moss on the fallen trunk, or photograph the needles on a young fir.
This naturalistic woodland is an independent visual sample. It has its
own [scene](../viewer/scenes/fir-creek.json), [fire](../viewer/effects/fir-creek.json),
lighting and [forest library](forest-pack.md). No change to another
world's settings is required.

For repeat launches of a fixed forest, [cook a client](forest-cook.md)
with prebuilt terrain and placement tables. The original scene and fire
remain the inputs for editing.

![A fallen trunk spans the stream below a campsite among sunlit firs](screenshots/fir-creek.jpg)

## Start

Use the [pinned toolchain](development.md) on Windows x64 for the current reference client. Build the
[CC0 forest pack](forest-pack.md#prepare-the-pack) once. Keep it under a
trusted local path, outside the repository. The commands below assume
`$HOME/fir-creek.tvf`. Only the packer's explicit `fetch` command downloads
art. Running the sample needs no account, network, DCC software or editor.
For editing, walking and photography on Windows x64, start with the
[dedicated Direct3D 12 player](direct-forest.md#dedicated-player).
It shares the scene, controls, recipes and capture format with the
comparison viewer.

### Comparison viewer

The commands below use the comparison viewer. By default it uses Vulkan
with BC textures, multisampling and compute. Windows x64 also has a
[wgpu DX12 control](forest-backends.md) and the
[native Direct3D 12 renderer](direct-forest.md). The Linux reference
path needs X11 for windowed play.

From the repository root, build and test the comparison viewer.

```sh
cd viewer
cargo test --locked --release --no-default-features --features fir-creek --bin taktvale-3d
cargo build --locked --release --no-default-features --features fir-creek --bin taktvale-3d
cargo run --locked --release --no-default-features --features fir-creek --bin taktvale-3d -- creek validate "$HOME/fir-creek.tvf"
cargo run --locked --release --no-default-features --features fir-creek --bin taktvale-3d -- creek tour "$HOME/fir-creek.tvf"
```

For the remaining examples put the release binary on the path or use
its full path. With no target override Cargo writes it under
`viewer/target/release`. Run the examples in PowerShell on Windows or a POSIX shell on Linux. Use a fresh destination for every file and
directory created by the viewer. PowerShell 7.3 or newer is recommended
for passing inline JSON to native applications.

```sh
taktvale-3d creek play "$HOME/fir-creek.tvf"
taktvale-3d --light dusk --wind gale creek tour "$HOME/fir-creek.tvf"
taktvale-3d --quality lean --light night creek play "$HOME/fir-creek.tvf"
```

| Control | Action |
| --- | --- |
| WASD or arrows | Walk, or take control during the tour |
| Left Shift or C | Hold to walk faster or crouch |
| Right mouse drag and wheel | Look around and adjust the focal length |
| R or T | Return to the start or restart the guided tour |
| Space or N | Pause or advance one tick while paused |
| 1 through 9, then 0 | Choose one of the first ten named cameras in alphabetical order |
| Left or right bracket | Cycle through all named cameras |
| P | Print the current tick and camera as JSON to the terminal |
| F5, F6, F7 | Cycle time of day, indirect light and post effects |
| F8, F9, F10 | Change bounce count, gather radii and reflections when GI is available |
| F11 | Cycle the temporary frame limit through 30, 60, 90, 120, 144 and unlimited |
| Escape | Exit |

`play` and `tour` default to a 60 FPS ceiling. Use `creek --fps 72 play`
or `creek --fps unlimited tour` before the pack path. The display
and driver can still limit throughput. `--size hd|1080|1440|2160` requests
a physical window size. Alternatively, `--fullscreen` opens a borderless
window on the primary monitor. Paused views redraw on changes. An inactive
window stops drawing and clears held input. Frame limits leave the
60 Hz clock, offline shots, clips and benchmarks independent.
See [frame timing](forest-timing.md) for window, queue and GPU pass
measurements.

The terrain covers the view beyond the 32 × 32 metre walking area.
Foot travel follows the ground and wades at water level. Horizontal
circles approximate solids, including the shelter, logs and trees. The
recorded tour follows authored keys, with a two-second hold at the end
when playing in a window. It does not steer around moved props.
The client runs a presentation clock at 60 ticks per second. It does
not add combat, inventory, networking or authoritative physics to this
woodland.

## Windows field kit

For the dedicated Windows x64 player, follow the [native kit instructions](direct-forest.md#offline-kit).
Use `Preview.cmd` for a Lean window at 1280 × 720 with a 30 FPS limit.
Use `Temporal Preview.cmd` to try wind tracking at the same settings.
`Full Preview.cmd` uses Full quality at the same size and frame limit.
Inspect a single [command graph](direct-forest.md#inspect-a-command-graph)
to see which passes and uploads a camera needs. Use `Temporal.cmd` to try [wind history](direct-forest.md#wind-history)
or `Shoot-4K.cmd` to take independent 3840 × 2160 photographs.
The commands below build the Vulkan reference kit.

To give someone a standalone copy, build the dedicated ZIP on Windows x64.
Use the raw release pack or its [mesh-compressed version](mesh-compression.md).
Keep it outside the repository. The [kit builder](play-kit.md) checks the
length and full SHA-256 against the [release pins](forest-pack.md#local-checks)
before and after copying. The standard kit does not contain the forest.

From the repository root in PowerShell, prepare the
[artifact launcher](artifact-retention.md#project-commands) on a trusted
local disk. Use the default build lane. Allow about 2 GB beyond the original pack and
Cargo caches. Once the dependencies are present, packaging runs offline.

```powershell
cargo fetch --locked --manifest-path viewer/Cargo.toml --target x86_64-pc-windows-msvc
$previousStage = $env:TAKTVALE_STAGE_KEY
$key = [guid]::NewGuid().ToString('N')
try {
    $env:TAKTVALE_STAGE_KEY = $key
    & $Artifacts project $Scratch . playkit viewer --fir-creek "$HOME/fir-creek.tvf"
} finally {
    $env:TAKTVALE_STAGE_KEY = $previousStage
}
Set-Location -LiteralPath "$Scratch/taktvale-stage-playkit/product-$key/dist"
$zip = Get-Item -LiteralPath 'taktvale-fir-creek-x86_64-pc-windows-msvc.zip'
$expected = (Get-Content -LiteralPath ($zip.FullName + '.sha256')).Substring(0,64)
if ((Get-FileHash -LiteralPath $zip.FullName).Hash -ne $expected) { throw 'Checksum mismatch' }
```

The builder compiles the player with the forest feature and a static
C runtime. It includes the scene, fire, display settings, pack, [instructions](../viewer/examples/playkit/FIR-CREEK.md),
art credits, licenses and dependency inventory. It extracts the ZIP to
a path with spaces, checks every file, runs the installed tools without
a display, validates all pack regions, checks tour clearance, edits and
restores the sun, then checks every file again. The source cache, build
tools and generated images stay out of the archive.

Extract the whole ZIP into a writable location. Use `Tour.cmd` for the
walk, `Night.cmd` for the fire, `Start.cmd` or `Lean.cmd` to explore,
and `Shoot.cmd` to create and check an album. Edit `scene.json`, `fire.json`
or `display.json` and relaunch. The player also accepts all commands below.
Archive hashes detect accidental damage. Authenticate a transferred
build and its expected hash separately.

An earlier local build without the display file included 226 files. An independent extraction to a path
with spaces started the full, lean and night modes with no build tools
on the path. The shooting shortcut produced twelve verified 1080p
views. An immediate retake, a new sun angle and a restored sun angle
changed zero, twelve and zero images respectively. This ran under an
existing Windows installation with a working graphics driver.

## Work without a window

[Compare two observers](distant-views.md) with separate origins and
motion history. Plan the shots and verify the saved images without a
graphics device. Use the dedicated Windows player to make the captures.

```sh
taktvale-3d creek profile
taktvale-3d creek --scene scenes/fir-creek.json validate
taktvale-3d creek probe -1.76 0
taktvale-3d creek inspect "$HOME/fir-creek.tvf"
taktvale-3d creek set /sky/haze 0.019 mist.json
taktvale-3d creek --scene mist.json set /sky/sun_degrees/0 24 afternoon.json
taktvale-3d creek diff afternoon.json
taktvale-3d creek --scene afternoon.json validate "$HOME/fir-creek.tvf"
```

These commands need no GPU. `profile` prints the selected source.
`validate` checks the scene and the camera at every tour tick. Supply a
pack to check model references, build the placements and verify the
whole payload. `inspect` reports model identifiers, bounds, triangle
counts by level, placements, lights and tour clearance against the
walking obstacles. It reads only the regions needed to build the site.
`probe X Z` reports terrain height, slope normal, water depth, surface
masks and a standing eye position. A zero count of overlapping ticks
does not guarantee an unobstructed line of sight.

Use `set /path JSON [NEW_FILE]` for a number, string, array or a named
camera or landmark. Without the output path it prints the whole scene.
With a path it writes the scene once and reports the changed fields.
`diff OTHER` compares the selected scene to another one. To capture a
camera from the player, copy just the `camera` object printed by P into
a new name and pass its tick to `shot`.

```sh
taktvale-3d creek set /cameras/detail '{"eye":[1.86,1.1,6.32],"aim":[1.27,1.228,6.13],"focal":2.37,"aperture_mm":9.2}' detail.json
taktvale-3d creek --scene detail.json --tick 146 --size 1080 shot "$HOME/fir-creek.tvf" detail close
```

| Scene field | Meaning |
| --- | --- |
| `seed` and `forest` | Repeatable placement and terrain variation. Adjust fir, undergrowth and moss densities independently between 0 and 1.6. Named landmarks stay present. |
| `sky` | Choose `monks_forest` or `mossy_forest`. Set solar azimuth and elevation in degrees, power, sky light, haze, exposure and leaf transmission. Dusk lowers the sun. Night uses a dim, cool directional light. |
| `creek` | Width in metres on either side of the centre, ripple strength, flow speed and absorption. Moving a bank can change the walk's elevation. |
| `camp` | Anchor XZ, yaw in degrees, fire and lantern strength and canvas tint. A zero flame removes the fire source. |
| `landmarks` | Up to 96 named placements. Model identifier, XZ, yaw, scale, height offset relative to terrain and local roll in degrees. |
| `cameras` | One to 24 named shots. Eye and target XYZ in metres, focal multiplier and optional pupil diameter in millimetres. At zero diameter the whole view stays sharp. |
| `walk` | Two to 64 keys with increasing integer ticks from zero through at most 18,000. Set XZ, height above ground or water, and an absolute target. |

Names start with a lowercase ASCII letter and contain up to 40 lowercase
letters, digits or hyphens. Keep `walk` for the moving camera and avoid
reserved device names. The source is bounded to 64 KiB. See
[scene validation](../viewer/src/expedition/creek/scene.rs) for numeric
limits and [placement](../viewer/src/expedition/creek/site.rs) for
procedural rules. JSON changes are ordinary text diffs.

## Photograph, retake and check

```sh
taktvale-3d creek --size 2160 shot "$HOME/fir-creek.tvf" crossing crossing-day
taktvale-3d --light night creek --size 1080 shot "$HOME/fir-creek.tvf" camp camp-night
taktvale-3d creek album "$HOME/fir-creek.tvf" first
taktvale-3d creek check first
taktvale-3d creek retake "$HOME/fir-creek.tvf" first repeat
taktvale-3d creek --scene afternoon.json retake "$HOME/fir-creek.tvf" first later
taktvale-3d --look first --wind gale creek retake "$HOME/fir-creek.tvf" first gust
taktvale-3d --look first look set /effects/emitters/hearth/rate_hz 0 smoke
taktvale-3d --look smoke creek retake "$HOME/fir-creek.tvf" first smoke-only
taktvale-3d creek --size 1080 clip "$HOME/fir-creek.tvf" walk 0 466 2 stroll
taktvale-3d creek check stroll
```

Global look options precede `creek`. Place `--scene`, `--size` and
`--tick` before the operation. Use `hd` (1280 × 720, the default), `1080`,
`1440` or `2160` (3840 × 2160). The 12 GiB raw image budget permits up to
388 frames at 2160p per clip. A shot or album defaults to tick 146.
The album photographs every named camera. A clip takes a camera, starting tick, frame count
and tick stride. The call above samples both ends of the default walk at
30 frames per second. A clip may contain up to 1,800 frames with a stride
of 1 to 600 ticks, subject to a 12 GiB raw pixel limit. Allow several
gigabytes for this example. The images are usable directly. To encode
an optional local preview with an existing video encoder, run

```sh
ffmpeg -n -framerate 30 -i stroll/frame-%04d.png -c:v libx264 -crf 16 -pix_fmt yuv420p -movflags +faststart stroll.mp4
```

Open `REPORT.md` for the frames or a selection from a clip. An agent
can read `creek.json` for the schedule, camera records, scene and pack
directory digests, adapter, executable, shader and pixel digests.
`check` re-derives filenames and lenses, checks the saved scene and
[look](looks.md), and verifies every PNG without a pack or GPU.
It checks internal consistency. Keep the originals on a trusted system.

`retake` checks the source, requires the same pack directory and
replays the plan. With no overrides it restores the saved scene and look.
With native D3D12, a retake also restores the clip's wind history mode.
Choose `--temporal off` explicitly to repeat it without accumulation.
Specify `--scene` for a new scene. Place `--look DIR` first when changing
the lighting, wind or particle sources. The generic look includes
`trees.json` and `cover.json` for compatibility. Forest placement comes
from `scene.json` and ignores those two procedural recipes.
Changing a camera position, direction or field of view requires a new
shot or clip. A retake adds `retake.json` with field changes, comparison
of sources, changed frame count and RGB errors per frame. Compare
like hardware and builds before attributing a change to an edit.

For [exact pixel verification on native D3D12](particle-blending.md),
use `creek --exact` for both the original capture and the retake.
Both use split particle blending. A standard reference needs a fresh
capture. Any changed pixel fails the exact retake.

## Compare rendering choices

Use [`creek workload`](forest-timing.md#indexed-draw-diagnostics) on native
D3D12 to inspect one camera and tick by mesh, material and level of detail.
Use a regular trace to measure frame time.

```sh
taktvale-3d --gi only creek shot "$HOME/fir-creek.tvf" crossing bounce
taktvale-3d --reflections only creek shot "$HOME/fir-creek.tvf" crossing reflections
taktvale-3d --post shafts creek shot "$HOME/fir-creek.tvf" canopy beams
taktvale-3d --quality full creek --size 1080 bench "$HOME/fir-creek.tvf" 360
taktvale-3d --quality lean creek --size 1080 bench "$HOME/fir-creek.tvf" 360
```

The [renderer](../viewer/src/expedition/gpu/woodland.rs) uses the current
Vulkan client. Keep this route and the camera records as a reference
for the Windows rendering work. The frame samples below describe this
client only.

- Blend litter, dirt, gravel and stone using slope, banks, a trail mask,
  material height and noise. Seed close moss on upward-facing triangles.
  Use BC3 colour and material channels, BC5 normals, a roughness-dependent
  highlight and wrapped, transmitted light for leaves.
- Deform trunks, branch sprays, ground cover and the shelter fabric from
  the shared [wind volume](wind.md). Near saplings use the supplied
  needle meshes. Fitted branches bend from stored pivots. Distant trees
  use layered silhouettes. This is a visual wind response.
- Rotate the chosen HDR environment, use diffuse sky coefficients and
  sample the sky mips for glossy surfaces. Two snapped directional shadow
  maps cover the forest. Static shadow faces at the hearth and lantern
  use a variable-width filter. The lights flicker without recomputing
  these faces. Moving vegetation affects the sun shadows.
- Estimate terrain radiance in a 51.2 metre square, gathering one to
  three radii with an optional second diffuse pass. `--gi only` shows
  the returned light before receiver tint, amplified 3.6 times.
  `--gi off` retains skylight. These passes approximate outdoor bounce.
  They cannot transport arbitrary indoor or off-map geometry.
- Reflect the banks through a half-resolution camera. Perturb its
  projection and the view of the bed, attenuate by water depth and add
  shallow foam and caustics. `--water field` uses the environment here.
  `--reflections only` isolates the reflection terms. The stream uses a
  horizontal water plane and procedural waves.
- Reconstruct [particles](particles.md) at the requested tick. Fade
  flame and smoke against the opaque depth. Composite ambient occlusion,
  light shafts and bloom in HDR. Close-up cameras can gather a depth-aware
  blur disk of up to 17 pixels before tone mapping. `--post off` disables
  that lens effect. The surface depth drives the focus approximation
  even where transparent particles are in front.
- In Full with normal post processing and no lens blur or wind
  history, [reduce isolated bright and dark pixels](forest-canopy.md#subpixel-detail)
  in the final view. This helps fine moving needles against the sky.
  It can soften a newly visible sliver of light. Lean skips the filter.
- Keep coarse mesh pages resident. During native device setup,
  [prepare terrain and fine pages for the initial camera](forest-timing.md#initial-camera-and-mesh-preparation).
  As the camera moves, request nearby fine pages through a bounded
  worker, retaining a fallback during loading. Adjacent levels
  share complementary screen samples during the main view transition.
  After 180 unused frames a fine page can be evicted. Photography waits
  for requested detail so worker timing does not select a capture's level.
  The 144 MiB full and 48 MiB lean limits apply to packed model buffers.
  Terrain, the shelter, instances, textures, staging and render targets
  have separate allocations. The scene's eligible model pages must fit
  the selected budget. The lean preset skips the top mip of surfaces
  at least 1024 pixels wide and reduces shadow and detail ranges.
  Material mips for the selected tier load during setup.

`bench` accepts 16 to 3,600 samples per lap. It measures setup, a first
frame and two laps of evenly spaced route ticks. Read `samples_ns` for
the individual samples, `passes` for nearest-rank distributions,
`examples` for page activity and `end` for the last frame's resource
counters. Each timed sample includes CPU work, GPU submission and a wait
for completion. It excludes presentation, pixel readback and encoding.
These are wall times, with no separate GPU timing or driver residency
measurement. A lap revisits the same ticks regardless of throughput.
Resource counters describe logical payloads. They do not measure total
process or device memory.

## Reference checks

One Windows x64 release build on a Core i5-13500 and a GeForce RTX 4070 Ti
used the pinned pack, the default scene and daylight. Run the two 1080p
benchmark commands above three times each, in full/lean, lean/full,
full/lean order. The table pools the six 360-frame laps per tier. Setup
and the first frame are separate ranges over the three processes.
The OS file and shader caches were left in place.

| Tier | Setup (ms) | First frame (ms) | Median (ms) | p95 (ms) | p99 (ms) | Max (ms) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Full | 772–826 | 31.83–36.28 | 10.29 | 11.38 | 12.10 | 13.67 |
| Lean | 656–673 | 19.36–19.69 | 4.96 | 5.69 | 6.49 | 10.86 |

The full run reported 362.67 MiB of texture payload and a 56.55 MiB
peak for streamed model buffers. Lean reported 98.67 MiB and 33.90 MiB.
The first and second full laps read 28,708,344 and 248,280 mesh bytes
after the initial frame. The corresponding lean laps read 12,835,284
and 3,278,712. The smaller budget evicted more detail. Keep individual
samples and the hashes printed by `bench` when comparing revisions.
The observed times cover one device and one path.

The route visits 931 ticks over 14.75 metres. All were clear of the
walking obstacles, with at least 0.40 metres to spare. The scene placed
36,266 instances. The 466-frame 1080p clip and three 12-view albums
(day, dusk and night) passed `check`. A repeat of the HD album and a
retake after restoring the original sun matched all 12 images exactly.
Changing the solar azimuth from −18 to 24 degrees changed 12. Setting
the hearth emitter's rate to zero changed eight. Replaying 29 frames
from the other worlds on the same machine preserved every pixel.

A software Vulkan run on Linux repeated the crossing shot, checked a
lean night shot and read the Windows HD album. These checks cover a
second implementation of the graphics API. They do not establish equal
pixels across drivers or performance on another GPU.
