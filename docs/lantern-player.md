# Lantern Tor player and capture checks

The Phase 4 viewer uses the [same Rust scene and integer contact rules](lantern-tor.md)
as the CLI. Presentation can use floating point. The orbit controller converts
movement to eight world directions before sending a tick. Only those integer
commands and jump edges enter the replay. The frame interval, camera, adapter
and pixels stay outside the simulation.

## Play and record

From `viewer` with the [pinned Rust toolchain](development.md) and a Vulkan
driver, build and run the native player. Linux windowed play also needs X11.
On Windows use the executable under `target\\release` if no target directory
override is set.

```sh
cargo build --locked --release --no-default-features --bin taktvale-3d
cargo run --locked --release --no-default-features --bin taktvale-3d -- play
```

Measure the [first rendered image](cold-startup.md#traversal) with
`taktvale-3d startup` or `taktvale-3d --light dusk startup scenes/lotus.json`.
Insert `--late-instance` immediately after `startup` for a serial control.

The [presentation options](rendering.md#presentation-options) select lighting,
vegetation detail and HUD visibility. Try [Lotus Crossing](lotus-crossing.md)
for a second traversal layout with a stepped bridge and a pond. Follow the
paving from the spawn to the raised platforms. Each folded crane over a
lotus changes from amber to jade when the beacon is lit. The moving lamp,
wings and sparks use the replay tick. The carved trim, suspended lights
and vines are decorative. Use contact mode to see the exact boxes.

The bundled island keeps flower stems away from the paved route and
ground-level solid footprints. Append a scene file to `play`, `record` or
`capture` to replace the bundled example. The following commands assume
the executable is on your path.

A [uniform translation](lantern-tor.md#place-a-room-in-the-world) of
Lantern Tor or Lotus Crossing keeps its artwork, matching
[mesh archive](mesh-streaming.md) and camera coordinates. The viewer
subtracts the integer shift before converting positions to metres. Route
edits keep the same art. Move an individual beacon or change a collider
and the viewer draws the actual boxes instead. The far plane remains
320 m in this single-room view.

| Key | Action |
| --- | --- |
| WASD or arrows, Space | Move and jump. In fixed view W moves towards negative Z. |
| C | Cycle orbit, fixed and free cameras. Only orbit shortens its arm near walls. |
| Right drag, wheel | Turn and tilt the camera, zoom in orbit. |
| Q / E | Turn in orbit. Move down or up in free view. WASD flies in free view and leaves the player idle. |
| P / R | Restart the authored replay or start a fresh live run. |
| Tab / N | Pause or resume, advance a single tick when paused. Cameras remain live. |
| F1 / F2 / F3 | Colour, depth visualization, capsule and contacts. |
| H / Esc | Cycle help and overlay visibility, exit. |

```sh
taktvale-3d record my-route.json
taktvale room3 run < my-route.json
taktvale-3d play my-route.json
```

Recording starts paused. Press Tab to begin. R clears the tape and pauses.
P is disabled while recording. Esc or a normal window close saves to a new file
after a replay checks the final state. The tape pauses at 3,600 inputs or
before a new segment would exceed 128. Recording a jump always begins a new
segment. An empty recording fails. The CLI returns 3 for a valid unfinished
route. In `play`, P replays the saved inputs.

## Inspect a wall hit

```sh
taktvale room3 inspect 134 --sample
taktvale-3d capture 134 first
taktvale-3d capture 134 repeat
taktvale-3d compare first repeat
taktvale-3d compare --portable first another-adapter
```

Each capture needs a new directory. Inspect `free-contact.png` and the
`frame` in `capture.json`. Box 3 clips X from 384 to 256. Box 1 stops a
32-unit fall. The overlay shows the capsule, contacted boxes in gold, and
requested versus accepted motion. Depth is a display image. Use the integer
frame for measurements. Each manifest includes the scene and digests of the
executable, shader and decoded pixels. Compare reconstructs the tick and
camera poses, verifies the image digests and checks all nine pairs. Use
trusted local inputs. These hashes identify content and do not authenticate it.

## Capture acceptance criteria

Freeze the display at the boundary after input 134 of the bundled scene.
Capture the same fixed, orbit and free cameras at 1280 × 720. Record the view basis,
projection constants, scene layout, input, before and after states, contacts,
adapter and driver. Save separate colour, depth and contact views.

Compare the logical frame and camera parameters first. Require exact logical
equality. In the same build on the same adapter, require identical decoded RGBA
pixels on a repeat. For a comparison across Vulkan adapters allow a mean
absolute RGB error of at most 2.0 eight-bit levels and at most 2% of pixels with
any RGB component more than 24 levels apart, in each view independently.
Require identical image dimensions and opaque alpha. Changes above the limits
need investigation. A match on the sample does not qualify an untested adapter.
Keep the rules trace independent of captures. Include a deliberately changed
view as a negative control.

A new capture of a shifted built-in layout records `translated_art` and
the exact shift in `origin`. The reader checks the layout against the
named scene. Earlier captures of shifted rooms without this field still
use their original box view and rounded origin. The normal `compare`
command requires the same absolute scene in both captures.

Use `compare --translated` for a strict test with different absolute
spawns. For example, run these commands in a new folder with PowerShell 7
and both executables on the path.

```powershell
$result = taktvale --read-only room3 place -1 4096 4096000000 --sample | ConvertFrom-Json
$result.scene | ConvertTo-Json -Depth 12 -Compress | Set-Content -Encoding utf8NoBOM placed.json
taktvale-3d --quality lean capture 134 source
taktvale-3d --quality lean capture 134 shifted placed.json
taktvale-3d compare --translated source shifted
```

The command first verifies each capture against its own replay. It
requires one nonzero translation of the same layout and route. The shift
must also carry the view origin. It checks every input, including those
after the shot, for equal relative positions, vertical speed, support,
contacts, returns and pickups. It then applies the usual strict camera,
presentation, binary, adapter and pixel checks. The JSON report gives
both layout IDs, the shift, capture tick, input count and image errors.
Run the comparison on the CPU after capture. It does not need a new render.

## Recorded run

On the scene introduced in `bc97dee`, the native 64-bit Windows build used
a GeForce RTX 4070 Ti with driver 621.47. The Linux x86-64 build used
llvmpipe with Mesa 25.2.8 and LLVM 20.1.2. Both used Vulkan. For tick 134,
the frame matched the CLI and all nine images on each adapter repeated
exactly. Across the two adapters the largest mean was 0.112 levels and
the largest fraction over 24 was 0.0233%, both rounded up. Each camera
component matched within 0.00001. Comparing with tick 152 failed at the
logical check. Separate tests reject altered cameras and images beyond either
tolerance.

The hidden-window `smoke` command presented nine frames in 54 simulated
ticks on each platform. Scripted playback matched at 30, 60 and 144 simulated
display updates per second. A jump edit and undo exercised the same 12-tick
history used in 2D. The recorded build generated its own geometry,
animation and lettering.

This local run does not measure a minimum hardware budget or independent
agent performance. The 3D rules have no new formal proof.
