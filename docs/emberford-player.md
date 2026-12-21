# Play and photograph Emberford

Start with an [expedition](emberford.md). Edit the terrain, resources, routes, attacks or action timing in JSON. Capture a run, check a contact and share the inputs with another player. The native client and the action CLI consume the same mission and save format.

[Host or join a local party](emberford-party.md) with the same mission and recordings. The commands below also work independently of a server.

## Send a field report

Build the release executable from `viewer` with `cargo build --locked --release --no-default-features --bin taktvale-3d` and put it on the path. The following PowerShell 7 commands run without a window. Rendering requires a Vulkan device. Planning and comparison work without one.

```powershell
taktvale-3d --light dusk frontier report crossing
taktvale-3d --light dusk frontier frame 964 blades
taktvale-3d --light dusk frontier review crossing/save.json repeated
taktvale-3d frontier compare crossing repeated
```

Open `crossing/REPORT.md`. It shows the valley, work at the forge, the new campsite, arrival in the den, the first damaging hit on the guardian, victory, the return trip and the signal. Automatic views follow the actual progress of the party. Short, failed or interrupted runs can end with a final view of the stopping point. The report records the stage at the end of the supplied inputs. Check that stage even when rendering succeeds. Use a fresh directory for each run.

Send a player the relevant PNG, boundary and `save.json`. For a visual comparison retain the whole directory. The manifest includes the camera and logical digests for each boundary, the run result, model and shader digests, rendering settings, GPU name, pixel digests and terrain counters. Compare two captures on the same adapter and executable for exact RGB agreement. Use `compare --portable A B` across builds or devices. It still requires matching game inputs, shot plan, seat, settings, models and shaders. Each image must average at most 2 levels of absolute RGB error with at most 2% of pixels exceeding 24 in any channel. Comparison replays each save, checks the recorded evidence and verifies the decoded images. The files are local evidence without an authenticated signature.

## Choose an angle or a moment

```powershell
$plan = taktvale-3d frontier shots | ConvertFrom-Json
$plan.views = @($plan.views | Where-Object { $_.shot.name -eq 'contact' })
$plan.views[0].shot.eye.offset = @(6.4, 1.7, 5.9)
$plan.views[0].shot.fov_y = 52
$plan.height = 1080
$plan | ConvertTo-Json -Depth 12 > close.json
taktvale-3d --light night frontier retake crossing/save.json close.json moonlight
taktvale-3d --light day frontier album close.json daylight
```

Append a [mission file](../action/examples/emberford.json) to `report DIR`, `frame BOUNDARY DIR`, `shots` or `album STORY DIR` to replace the sample. Use `review SAVE DIR` and `retake SAVE STORY DIR` to photograph a particular input history. A story fixes times. Generate a fresh plan after changing the timing if a shot must follow an event.

- Boundary 0 is the initial state. Boundary 964 follows input tick 963, the first hit in the sample. Use `taktvale frontier inspect 963 --sample` to check the attack and damage. `frame` uses the selected player's default camera, HUD and guides. Add `--clean` before `frontier` to hide them.
- Story version 1 allows 1 to 8 views in nondecreasing boundary order, up to 16 KiB. Choose a height of 720, 1080 or 1440 at 16:9. Toggle `hud` and `guides` independently. Choose distinct shot names of 1 to 32 lowercase ASCII letters, digits or hyphens.
- Set `eye` and `target` to an anchor plus an offset in meters along X, Y and Z. Y is up. Use `traveler`, `p1` through `p4`, or `site-` followed by a site ID. The encounter adds `guardian`, `crown` and `shell`. Keep the eye above terrain and water, within 42 m of the observed traveler or den. Keep the target within 50 m of the same center. Choose a vertical field of view from 12° to 110° and roll from −180° to 180°. Check the actual image for occlusion by buildings, trees and other actors.

## Capture motion

Use [particle recipes and clips](particles.md) for moving effects.
The following examples use the sample mission. The first starts after
the campfire is lit. The second spans the first crown hit in that run.

```sh
taktvale-3d --light night frontier clip 470 120 2 hearth stove
taktvale-3d --light dusk frontier clip 935 180 1 contact first-strike
taktvale-3d frontier clip-check first-strike
```

The [shared wind](wind.md) drives both the character and the surroundings.
A report or clip includes `effects.json`, `wind.json` and
[`cover.json`](ground-cover.md) beside the recording. A custom
boulder adds the source `boulder.obj`. Pass the files explicitly
with `--effects`, `--wind`, `--cover` and, when present, `--boulder`
when repeating a tuned shot.

## Take control and resume

```powershell
taktvale-3d frontier demo
taktvale-3d frontier --slot 1 play
taktvale-3d frontier record outing.json
taktvale-3d frontier replay outing.json
taktvale-3d frontier resume outing.json continuation.json
Get-Content -Raw outing.json | taktvale frontier resume
```

Use `--slot 0` through `--slot 3` after `frontier` to choose a traveler. The default is P1. The other three seats follow their scripted commands. Append a mission file to `play`, `demo` or `record NEW_SAVE` to try an edit. Escape or closing the window finalizes a recording. Resume an **unfinished** run to a new path. The 3D client gives you control after the prefix. The action CLI continues with the script. The new recording includes the entire prefix. Camera, lighting and pause history stay local to the presentation.

| Input | Action |
| --- | --- |
| WASD or arrows | Move relative to the camera in orbit view. Follow the diamond to the next waypoint. |
| E or left click outdoors | Use the nearby resource or station. Wait for supplies or teammates if needed. |
| Q | Eat a berry for warmth. Wade through the river at higher exposure. |
| J or left click in combat, K | Cut or make a heavy attack. Hold to repeat. |
| Left Shift, Space | Dodge or jump in combat. |
| G | Hand the selected seat to the guide or take it back in play and record modes. Steer back to the route if a prop blocks the next waypoint. |
| Right drag, wheel, L, C | Orbit, zoom, toggle combat lock and switch to an overhead view. |
| P or Tab, period | Pause and step a single input while paused. |
| F1, F2, F3 | Hide the interface, inspect depth or show combat contacts. |

The ground meshes follow the same triangle diagonals as the rules. Both field scenes use [shared vegetation](ridgewater-trail.md#shared-vegetation) and report the same memory counters. Only authored solid props block travel. Decorative foliage, structures, wildlife and other travelers can overlap. The field clock stops during battle. Local combat poses, blade trails, hit zones and the guardian move into the den together. The field resumes after the celebration. These commands run locally. A recording is finalized on a normal exit and requires replay from the beginning when loaded.

## Measure a complete trip

`frontier smoke NEW_SAVE` exercises nine hidden window presentations. `frontier march NEW_SAVE` plays the whole script in a hidden window with at most two inputs per presentation. Both commands accept an optional final mission file. The smoke test exercises presentation controls and the march tests traversal. Neither measures frame pacing.

`taktvale-3d --light dusk frontier bench 1` advances one tick per measured offscreen frame. Use a stride of 1 to 120, stopping at stage changes. The first frame includes mission setup in the client, GPU initialization and the initial page fill. After 12 warmup frames, the JSON separates simulation, scene assembly and GPU submission through completion. It includes up to 128 stage or page transitions, the 16 slowest frames above 1/60 s and the replay-checked result. Larger strides include more simulation work per image.

Before shared vegetation, two Windows x64 release runs per tier on an RTX 4070 Ti drew 3,791 frames each at 1280 × 720 with dusk light, HUD, no readback and stride 1. The order was full, lean, full, lean. These measurements exclude display presentation, driver installation, network traffic and build time.

| Tier | First frame ms | p50 ms | p99 ms | Maximum ms | Late frames |
| --- | ---: | ---: | ---: | ---: | ---: |
| Full | 233.38 / 230.15 | 6.00 / 5.95 | 9.04 / 9.06 | 14.34 / 12.66 | 0 / 7,582 |
| Lean | 166.79 / 183.60 | 1.92 / 1.94 | 2.38 / 2.39 | 4.29 / 6.14 | 0 / 7,582 |

The Windows march presented 1,896 frames and wrote the same save bytes as the offscreen run. Windows and Linux under WSL wrote identical 54-input smoke saves. On the Windows GPU and Linux software renderer, 31 portable comparisons passed across the sample, attack HUD, high water at night, freezing, an incomplete trip, a 36,000-input route and a battle prefix. All eight dusk views also matched exactly on repeat within each platform. These results describe the tested routes and devices. See the [longer terrain tests](ridgewater-trail.md) for observed stalls.
