# Alder Reach player

Turn a [settlement brief](settlement-authoring.md) into a playable village and a pair of named shots. The four builders share one local world. A player can switch roles. A tool can edit the brief and cameras, replay them, check the result and prepare a Windows kit without opening an editor.

![Four builders gather around a cooking fire below the windmill at the harvest fair](screenshots/alder-reach.jpg)

In a visible game, open [settings](player-services.md) with **F4**, Xbox
**Menu** or DualSense **Options**. The village keeps running while the
panel is open. Use Preferences for language, display, FPS and focus policy.
Focus loss pauses local play by default. It cannot pause a remote host.

## Run Hearthstead

Use the [pinned Rust toolchain](development.md) and an installed Windows SDK, whose shader compiler the [build script](../viewer/alder-reach/build.rs) finds. From the repository root in PowerShell, with a fresh output directory name, run the following commands.

```powershell
$m = 'viewer/alder-reach/Cargo.toml'
cargo build --locked --release --manifest-path $m
$target = (cargo metadata --locked --no-deps --format-version 1 --manifest-path $m | ConvertFrom-Json).target_directory
$alder = Join-Path $target 'release/taktvale-alder.exe'
$brief = 'action/settlement/content/hearthstead.json'
$views = 'viewer/alder-reach/cameras/hearthstead.json'
& $alder cameras end $views --brief $brief
& $alder --light dusk shots end $views first --brief $brief
& $alder verify first $views --brief $brief
& $alder --fps 30 --lean demo --brief $brief
```

`cameras` returns the resolved lenses, anchors and state. At the last boundary of Hearthstead, look for cursor 83, two shots and state `15b7654a4174e4e32731cca0bdca1297163ed44fede35705f327b4365b2c969d`. Send the two PNGs along with `capture.json` for review. The state describes the simulation. It stays the same under different lighting or wind.

To move the campfire, copy the brief, change the hearth position from `[259,244]` to `[258,245]` and pass the new file to the commands above. Both cameras follow `building10002`. If you change the build order, use `inspect end` to look up the new IDs. At boundary 37 the hearth does not exist yet. The camera check will name the missing anchor and list the available ones.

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
| U, J | Activate the first unloaded region, advance 600 world ticks. Off in a hosted session. |
| P, period | Pause or resume, step one input in a paused demo. |
| H, F1, F2, F3 | Recipes, hide the HUD, depth, reach and region guides. |
| F5, F6, F11 | Change the sun, toggle the fill lights, cycle the frame limit. |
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
taktvale-alder record trip.json
taktvale-alder demo trip.json
taktvale-alder new village --fair
taktvale-alder resume village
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

## Commands

The source can be `--brief FILE`, the bundled `--hearthstead`, a version 1 plan file or the recorded harvest `--fair`. Use a count of inputs already applied, including receipts, or `end`. A count of zero selects the initial map. One input may advance many ticks.

| Command | Result |
| --- | --- |
| `plan [SOURCE]` | Export ordinary replay JSON. |
| `inspect COUNT [SOURCE]` | Print the world and camera anchors at a boundary. |
| `cameras COUNT CAMERAS [SOURCE]` | Validate the shot list and return the resolved cameras. |
| `verify DIR CAMERAS [SOURCE]` | Recompute the state and lenses, decode the listed PNGs and check pixel hashes. |
| `host ADDRESS NEW_DIR [SOURCE]` | Create a saved world and play as builder 1. |
| `rehost ADDRESS WORLD` | Resume the existing world and play as builder 1. |
| `join ADDRESS 1\|2\|3\|4\|watch` | Join a free seat or follow the players. |
| `live ADDRESS NEW_DIR [CAMERAS]` | Photograph the village at one position while others play. |
| `demo [SOURCE]` | Start at zero and play the scripted inputs. Pause at the end. |
| `play [SOURCE]` | Take control at the end of a plan. |
| `record NEW_FILE [SOURCE]` | Extend a recording. Start paused and write the verified plan on normal exit. |
| `new NEW_DIR [SOURCE]`, `resume WORLD` | Open a persistent village, initially paused. |
| `shots COUNT CAMERAS NEW_DIR [SOURCE]` | Render a named set of shots. |
| `capture COUNT NEW_DIR [SOURCE]` | Use the built-in inspection views. |
| `saved WORLD NEW_DIR [CAMERAS]` | Photograph a closed world. Supply the matching plan to verify named shots. |
| `compare [--portable] A B` | Compare two replay captures with the same plan, count, cameras and presentation. |

With no source, `host`, `play`, `record` and `new` start empty. The other commands that take a source default to the original Alder Reach example. The first four commands also build and run on Linux without a window system, shader compiler or graphics device. They print JSON on success and exit unsuccessfully on invalid input. The display and capture commands require Windows x64.

Place display options before the command. Choose `--light day|dusk|night`, `--wind calm|breeze|gale|combat` or a weather JSON path, `--clean` to suppress the HUD, `--lean` for a lighter scene and `--fps 1` through `--fps 240` or `--fps unlimited`. The default limit is 60. Active simulation and demo stepping use their own fixed clock. F11 cycles the cap. Pause, switch to the overview or change builders with P, C and 1 to 4. F5 cycles sunlight, F6 toggles the fill lights. See the [building controls](#build-a-storehouse) and [save rules](settlement-storage.md). Close the host before copying its store.

A plan capture embeds its inputs. `saved` records the state and no plan. `verify` checks the matching supplied history up to the recorded boundary. It cannot prove who made a capture or recover missing inputs. Strict comparison also checks executable and adapter identity. `--portable` permits a different binary or adapter under the existing image tolerance. Both modes still require matching shader metadata. Inspect alternate looks side by side.

## Share a village on one computer

Across machines use [private play](online-play.md) for the shared village or a race.

Choose a trusted PC. A [settlement session](settlement-session.md) uses IPv4 loopback only. Any local process can read the settlement and claim an open seat. There are no accounts or network authentication. Use one host per port and a separate save directory for each village.

In the first terminal, start from the end of the brief. The player starts a headless writer and claims builder 1 before printing the address. A port of zero chooses an unused port. Pass the printed address to the other commands.

```powershell
taktvale-alder host 127.0.0.1:42730 Cooperative --hearthstead
```

Run each of the following separately while the host is open. A human, another window or an agent using `taktvale-camp join` can take each of the three remaining seats.

```powershell
taktvale-alder join 127.0.0.1:42730 2
taktvale-alder --fps 30 join 127.0.0.1:42730 watch
taktvale-alder --light dusk live 127.0.0.1:42730 Visit $views
```

The observer can follow any builder with 1 to 4. The builders can only control their own seat. P pauses the local view. The host continues advancing while a builder is connected, even if that window is paused or in the background. Time skips with J are disabled. A worker replays every commit as soon as the host sends it and proves the state before the window shows it. One order can be on its way at a time.

Close guests before leaving the player host with Esc. Use `taktvale-alder rehost 127.0.0.1:42730 Cooperative` to continue. If a connection breaks, inspect the saved world or rejoin to check which actions committed before repeating an order. A connection loss does not start a local game. If the host cannot bind the port after creating a new save, use `rehost` with a free port.

For automated tours, run a [dedicated writer](settlement-session.md#reproduce-an-authored-settlement) in guided mode instead. The player can watch the director but cannot take a builder seat in that mode. The `live` command releases its observer connection before creating the graphics device. All cameras use the same checked state. Find its input cursor and `session.tip` in `capture.json`. Supply the corresponding recording for `verify`. That command checks the world, camera and image data. It does not validate the tip. For a hidden nine-frame window test, use `host-smoke` or `join-smoke` with the corresponding command arguments. Host and builder smoke tests open real seats and can advance a live world. Use a disposable save.

## Make a kit

In the same Windows build environment, prepare the [artifact launcher](artifact-retention.md#project-commands) from the repository root. Each command prints its own retained package directory.

```powershell
cargo fetch --locked --manifest-path $m --target x86_64-pc-windows-msvc
& $Artifacts project $Scratch . playkit alder-reach --alder-reach
& $Artifacts project $Scratch . playkit alder-reach --settlement $brief --cameras $views
```

Distribute `dist/taktvale-alder-reach-x86_64-pc-windows-msvc.zip` from the chosen directory. The packager validates the compiled inputs and final cameras with the staged executable, creates fixed launchers, then checks the extracted archive. The [kit guide](../viewer/alder-reach/examples/playkit/HEARTHSTEAD.md) covers playback, free play, local sessions, persistence and photography. The kit includes the player and the headless settlement host. New villages read the local JSON. A changed brief only affects a new game. Keep the original archive to reproduce the shipped version.

## Rules behind the view

Positions use the global XZ quarter-metre grid and the scene origin is
[256,256]. The generated meadow height, scenery, poses, wind, light and
camera are presentation only. The grid has no tree or house collision
rule. The player consumes the [version 1 plan](alder-reach.md) and the
[world file](settlement-storage.md) and changes no rule,
receipt or protocol. Only a command with an explicit directory writes a
store.

The bundled fair has four builders commit 75 orders with no refusals.
It ends at tick 775 with four cabins, two storehouses and a hearth. The
final state is
`47c09e233651618d56ea80f2e8d4da27570711e620eb89636bcc8f3b5d6a4bd3`.

## Rendering and limits

The Windows executable starts from the [game client](adr/0006-one-crate-to-start-a-game.md) and draws with the [rendering layers](adr/0002-rendering-layers.md) over Direct3D 12. Its window, menu and renderer are the [player that it shares with Emberford](adr/0009-share-the-player-between-two-games.md). [One plan](../viewer/player/src/gpu/plan.rs) orders the passes of a frame. The terrain stays resident.

* Full uses four samples, a 2048-square sun shadow and a 256-square cube face for the nearest light. Lean uses one sample, a 1024-square sun shadow and no local shadow cube. Four additional lamps can provide fill.
* The landscape is uploaded once. The ground and all that stands on it lie in 100 patches of 16 × 16 m. Each patch has a bounding sphere with 18 cm to spare for the wind, and the view, the sun and the lamp skip a patch that they do not reach. The sky, the water and the mountains are one mesh that every pass draws. It comes after the patches, so it shades only what they leave open.
* Of the 4,318,368 vertices of the full landscape, 217,659 belong to that mesh. By calculation for a player near the middle of the village, the view draws about 2.1 million vertices in 36 patches, the sun 2.3 to 2.9 million and the six faces of a still lamp together 5.6 million. Patches of 8 m would save about a sixth of that in the view for three times the draws.
* Landscape buffers split on whole triangles at 128 MiB. A separate resident layer changes when the resources or buildings change. Replacement invalidates cached local shadows. Actors and the overlay are written anew for every frame.
* One 32 × 8 × 32 signed wind lattice drives cloth on the CPU and grass, leaves and flags on the GPU. Colour and sun passes sample the same field. Unchanged views reuse it. The lamp cube caches static geometry in its rest pose. The small wind deflections in the sun shadow can differ from that local shadow.
* Geometry in `capture.json` reports vertex bytes and cumulative uploads. These are distinct from total device memory use. Wind, light selection and cutaways affect the display only.

## Reproduce the checks

```powershell
cargo test --release --locked --manifest-path $m --all-targets
cargo test --release --locked --manifest-path $m --test hearthstead -- --ignored
& $alder --debug --lean smoke --hearthstead
```

The last two commands need Windows Graphics Tools. The window check fails if a frame does not reach the window within five seconds.

On a GeForce RTX 4070 Ti, the built-in brief, a file and a world continued from a Linux save at input 37 produced identical pixels for both 1920 × 1080 dusk shots at 83. Each pair uploaded the scenery and wind once. The full landscape contained 172,734,720 vertex bytes, the lean landscape 53,471,760. A Linux build verified both shots in all three captures and in the calm, breeze and gale runs. The hidden Lean run submitted nine frames over 54 display ticks. DXGI reported all nine as occluded. These checks cover image reproduction and command submission. Interactive frame times and display latency remain open.

### Connected player checks

On the same computer, a Linux debug writer and the Windows release player ran the guided Hearthstead tour. The player connected as an observer and took two 1920 × 1080 dusk shots while the writer still owned the directory. At input 83 and tick 600 both PNG files matched a local replay of the server recording byte for byte on the same GPU. A second tour to the same boundary found the original tip unchanged. The Windows kit reproduced both images with its own writer.

For free play, the hidden Windows player hosted a fresh village as builder 1. A separate terminal client took seat 2 and gathered node 101. After both closed, the reopened world had two inputs, the second one the acknowledgement for seat 2. A controller test also pressed the gather key, checked that a spectator could follow the work but could not gather, and verified that the builder could not switch seats or skip time. The tests did not measure visible latency or run on separate machines.

The kit check replays the player's generated plan through the extracted headless host, reopens the world and compares every field.
