# Alder Reach player

For a shared village or a two-player race across computers, use
[the private play kit](online-play.md). The authenticated room assigns
the builder. The commands below also cover local play and authoring.

![Four builders gather around a cooking fire below the windmill at the harvest fair](screenshots/alder-reach.jpg)

For the standalone Windows x64 build, start with [Alder Reach on Direct3D 12](alder-direct.md). It reads a settlement brief directly and can create a small editable kit.

The following commands use the Vulkan reference. Build the [3D player](lantern-player.md#play-and-record) and
put it on your path. Work in a scratch directory. Every output below
needs a fresh path. Use the harvest fair to see a finished settlement,
or watch four builders gather materials and raise the roofs.

```sh
taktvale-3d --light dusk camp play --fair
taktvale-3d camp demo --fair
taktvale-3d camp play
```

`play` starts on the original map with empty packs. Pass a plan path
or `--fair` to take control after its last input. `demo` runs the
64-input [crossing](alder-reach.md) by default. With either plan it
applies one recorded input every 30 simulation frames, with no extra
clock steps or acknowledgements. It pauses at the end.

## Build a storehouse

In a new game, press H for the recipes and C to look down at the
grid. Press H again to see the current target. Use Q to select timber and E to gather. Take stone and fruit
the same way. Press B to turn timber into boards. Place the site marker
on an empty cell and press V. To share a stone, select the storehouse
with Q, select stone with Tab, then press T. Switch to a nearby second
builder with 2, select the storehouse and press R. The pack and store
counts change only on accepted transfers.

| Control | Action |
| --- | --- |
| WASD or arrows | Walk relative to the view, one quarter metre per axis per step. |
| Right drag, wheel, C | Orbit, change distance, switch to a north-facing overview. |
| 1 to 4 | Follow and control another local builder. |
| Q, E, F | Cycle targets within two metres, harvest, eat one fruit. |
| B, X | Make a board or an axe. |
| G, V, N | Place a hearth, storehouse or cabin about five cells ahead. Turn the camera in orbit mode to move the site. |
| Tab, T, R | Cycle items, give one to a builder or storehouse, take one from a storehouse. |
| U, J | Activate the first unloaded region, advance 600 world ticks. |
| P, period | Pause or resume, step one input in a paused demo. |
| H, F1, F2, F3 | Recipes, hide the HUD, depth, reach and region guides. |
| F5 to F8 | Change sun, indirect light, postprocessing and bounce count where available. |
| Esc | Finish outstanding work and exit. |

The live clock requests 60 world ticks per active second. Walking is
limited to one step per six simulation frames. Each live input can
deliver up to four waiting receipts. Nearby resources and storehouses
precede builders in the target list. Use Q again after moving. The
follow camera cuts away close obstructions in colour views. Authored
camera positions and depth views keep the full scene.

## Keep a session

Choose a plan recording for a short editable run. Choose a
[world directory](settlement-storage.md) for continued play. Both start
paused. Press P to begin.

```sh
taktvale-3d camp record trip.json
taktvale-3d camp demo trip.json
taktvale-3d camp new village --fair
taktvale-3d camp resume village
taktvale-camp inspect village
```

`record` preserves the starting plan, live requests, clock changes
and acknowledgements. It pauses before exceeding 2,048 inputs or
128 KiB. Close normally to replay the result, verify it and write a
new file. An interrupted recording can be lost.

`new` and `resume` hold the exclusive writer lock. A single background
writer publishes one input at a time and returns the committed world.
While a save is pending the camera stays responsive. A busy message
means the new order was skipped. Wait and retry it. Closing the window
drains the accepted request. After a storage error, inspect the last
published cursor and receipts before resuming. The four seats share
this window and have no network connection.

## Inspect the fair

The [fair plan](../viewer/scenes/alder-fair.json) and
[camera file](../viewer/cameras/camp.json) are also embedded. In a
shell with UTF-8 redirection, run

```sh
taktvale-3d camp fair > fair.json
taktvale camp run < fair.json
taktvale-3d shots camp > cameras.json
taktvale-3d camp capture 6 crossing
taktvale-3d --light dusk camp shots 155 cameras.json from-file fair.json
taktvale-3d --light dusk camp shots 155 cameras.json embedded --fair
taktvale-3d camp compare from-file embedded
taktvale-3d --light dusk camp saved village from-disk cameras.json
```

The number is a **count**. Zero shows the initial state. Six includes
input index 5, the move waiting on a region. Compare `world.waiting` in
`capture.json` with `taktvale camp inspect 5 --sample`. `capture` saves
two views in colour, depth and contact modes. `shots` accepts a
[camera plan](cameras.md#set-the-camera). Start with
`shot-wide-colour.png` and retarget the other cameras to any player,
node or building present at that count. A still uses the logical world
clock for wind and a settled pose for each builder.

`compare` replays both embedded plans and checks the worlds, input
counts, camera bindings and decoded pixels. Use `--portable` before
the directory names for the [cross-adapter thresholds](lantern-player.md#capture-acceptance-criteria).
`saved` needs a closed world. It takes a snapshot under the lock and
releases the lock before rendering. This capture contains no original
plan. Compare its state and pixel digests directly with an equivalent
plan capture. The replay comparator requires plans on both sides.

## Stream the meadow

```sh
taktvale-3d mesh cook camp meadow.tvm
taktvale-3d mesh verify meadow.tvm
taktvale-3d --mesh meadow.tvm --cache-mib 24 --light dusk camp play --fair
taktvale-3d --mesh meadow.tvm --cache-mib 24 camp bench 360 --fair
```

## Compatibility

The 3D settlement player consumes the existing
[version 1 plan](alder-reach.md) and
[version 2 world store](settlement-storage.md). Only a host command
with an explicit directory writes the latter. The player changes no
simulation rules, receipt format, network protocol, proof obligation
or existing replay. Positions use the global XZ quarter-metre grid and
the scene origin is [256,256]. The generated meadow height, scenery,
poses, wind, light and camera are presentation only. The grid has no
tree or house collision rule.

The optional [mesh archive](mesh-streaming.md) adds scene tag 3 for
this landscape. The directory, pages and limits are unchanged. Tags
1 and 2 retain their meanings. Previous players reject tag 3. The
archive contains fixed ground and background geometry. Resources,
buildings, actors and lights come from the active state, so a cooked
meadow never overrides a plan's economy.


Buildings and resources share a retained prefix in the moving vertex
buffer. Its immutable owner changes with node stock or a building
update. Replacing the buffer also invalidates the prefix. The mill,
fire, builders and markers follow it. The same complete buffer feeds
sun shadows, voxel lighting, colour and depth.

## Local validation

The four fair builders commit 75 orders with no refusals, acknowledge
all 75 receipts and advance the clock five times. They finish at tick
775 with four cabins, two storehouses and a hearth. The ledger balances
after every input. The final state is
`47c09e233651618d56ea80f2e8d4da27570711e620eb89636bcc8f3b5d6a4bd3`.
Tests replay keyboard gathering, crafting, construction and transfers,
compare the crossing at 30, 60 and 144 display updates per second,
exercise the recording limit and close a writer during a harvest.
A synthetic recipe tests 96 fruit nodes and 64 cabins in the moving
buffer. It does not measure playability at that density.

On Windows a world upgraded from the fair yielded the same three
dusk shots as the embedded plan. The saved head stayed at publication
230 and input 155. Changing the cursor or world tick failed comparison.
An unavailable building failed before output creation.
All 30 settlement images kept identical decoded bytes on Windows
when the retained prefix was introduced. Strict repeats and portable
comparisons covered the same 30 images, six encounter images and nine
island images on Windows Vulkan and Linux software Vulkan. Both Windows
and Linux verified all 1,350 pages of each locally produced archive.
The 675 patches cover 333,420 base triangles and 2,660,230 at maximum
detail. Each file occupied 231,753,292 bytes. Native file digests
differ, so each comparison pair used the same file.

A 24 MiB [tour](mesh-streaming.md#camera-test) at two pixels on
Windows read 98,487,048 bytes and peaked at 25,159,680 bytes of detail
per archive with no read errors. The 40,010,400 decoded base bytes,
moving geometry, driver staging and lighting are separate. At zero
budget the tour read no detail.

On one Windows Vulkan RTX 4070 Ti, each `camp bench 360 --fair` run
warmed 12 frames, then took one orbit at 1280 × 720 with 169,699
moving triangles at peak. Values below are ranges over three runs per
setting. Each time includes CPU assembly, submission and a GPU wait.
The world is fixed after replay. This excludes startup, simulation,
journal writes, presentation and input latency.

| Setting | p50 ms | p95 ms | p99 ms | Worst ms | Above 16.67 ms |
| --- | --- | --- | --- | --- | --- |
| Full procedural | 3.28–3.44 | 3.62–4.08 | 4.00–4.63 | 7.48 | 0/1080 |
| Full with 24 MiB of detail | 2.93–2.97 | 3.39–3.54 | 3.74–4.09 | 5.33 | 0/1080 |
| Lean procedural | 1.46–1.53 | 1.60–1.86 | 1.72–2.12 | 2.46 | 0/1080 |

Each run uploaded the 7,211,520-byte prefix once. Rebuilding the
moving buffer with the same lot bytes every frame had taken
7.35–8.08 ms at the median in the full procedural case on this host.
One streamed frame in the earlier three runs took 17.44 ms. Different
GPU loads and detail sets affect these observations. They establish no
minimum hardware specification.
