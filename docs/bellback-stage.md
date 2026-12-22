# Lake court

Use one verified [Emberford](emberford.md) expedition to review a four-seat
fight on the Windows x64 [native stage](../rhi/d3d12/src/stage.rs). Direct
the travelers with a brief, recover their actual actions from a journal,
or inspect a named event without starting the renderer. A new court over
the lake uses the existing travelers, guardian, weapons, zones, flags,
trail history and wind. The Vulkan [Reed Hollow player](bellback-player.md)
keeps its own setting and controls.

## Make a take

In `viewer/bellback`, use the pinned toolchain. Windows builds need
`TAKTVALE_DXC` set to the x64 Windows SDK compiler [at build
time](direct-queue.md). The standalone crate has no wgpu or editor feature.
Linux builds the CPU commands only.

```sh
cargo build --release --locked
cargo run --release --locked --example playkit -- --bellback NEW_DIRECTORY
```

Use the [kit guide](../viewer/examples/playkit/BELLBACK.md) on Windows.
The builder tests the extracted brief against the original recording without
a graphics device. To exercise a GPU separately, run the following commands
in a writable folder with the executable on the path.

```sh
taktvale-bellback plan
taktvale-bellback inspect flare
taktvale-bellback watch flare
taktvale-bellback zones flare Contact.png
taktvale-bellback album Gallery
taktvale-bellback --save Gallery/save.json --scene Gallery/scene.json --wind Gallery/wind.json shot flare Again.png
```

The default guide is Cold Signal. Select either `--brief FILE` for a
[mission and cue sheet](emberford.md) or `--save FILE` for an expedition save,
including an interrupted session. Put options before the command. Verify
the final digests and replay the actual journal before indexing it. The
clock is the expedition boundary after the last accepted input. The hunt
has a separate local counter. The first contact in the example follows
expedition input 963 at boundary 964 and hunt boundary 63.

`plan` lists entry, first accepted swing, dodge, jump, first contact against
the guardian, first hurt player, defeat and the last recorded encounter
boundary. Events apply to the team. An unavailable event yields
`missing_event`. An offset beyond the fight yields `outside_encounter`.
Every frame argument accepts a shot ID or an absolute expedition boundary
inside the recorded fight. Numeric requests use the default camera.
`inspect` includes the checks, accepted inputs, strikes, wind, pose hashes
and contact points. The projected `screen_uv` is normalized from top left
and can fall outside the frame. It describes projection without occlusion.

Use `scene` to print the [default scene](../viewer/bellback/examples/dusk.json).
Change `--scene FILE` and `--wind calm|breeze|gale|combat|FILE` independently.
Each album reserves a new directory. It records the fully resolved inputs,
an image and GPU timings per available cut, the journal, JSON report and
a script-free `index.html`. A cut with collision candidates includes a
second image at the same boundary and lens. Toggle it to inspect the weapon,
hurt regions, hazard and accepted contacts. The report keeps integer
squared distances, thresholds and decisions. The page rounds centres and
radii to metres for display. A hit also depends on dodge and attack-window
rules. Use the checks when a rendered blade or flash hides a hit point.

## Take over a seat

`play NEW_SAVE` controls the scene's zero-based seat from entry. When
a journal ends during the encounter, resume at its last boundary.
`play FRAME NEW_SAVE` takes over an earlier cut. All four input streams
before the cut stay intact. From the cut, the three other travelers use
the party policy on the actual state. A paused start lets you orient
the camera. Use the [controls](../viewer/examples/playkit/BELLBACK.md#play-a-seat)
or `hud FRAME NEW.png` to check the game view without opening a window.

The game records world-space commands. WASD rotates with the camera in
45-degree increments. A tap latches for a turn. Holding J or K keeps
asking for attacks. Jump and dodge trigger on key-down. Releasing focus
clears the latch and held keys. A normal close during combat saves the
current prefix. After the crew leaves the arena, closing completes the
return trip with the party policy. Keep the output path private and
new. The window reserves the path at launch and verifies the recording
before writing on exit. Crashes or power loss can leave an empty or
partial output. `play-smoke NEW_SAVE` exercises six hidden paints and
a short fixed input sequence with the debug layer.

## Try a different decision

The CPU command `branch PLAN NEW_SAVE` replays a verified prefix,
takes over one seat and verifies the resulting journal. It works
on Windows and Linux. A version 1 plan is at most 16 KiB. Set `seat`
to 0–3 and `from` to an event in the **source** recording and a
signed `shift` of up to 3600 boundaries. The resolved boundary is the
first input index to replace. Supply 1–128 `steps` with positive
`ticks` totalling at most 3600. Each step repeats a world-space
`input` with `x` and `z` in −1, 0, 1 and `button` from
`wait`, `light`, `heavy`, `dodge` or `jump`. An overrun fails the
plan. Set `finish` to `pause` to retain the prefix or `party` to let
all four agents finish. The report splits accepted actions and damage
during manual control from final receipts. The anchor shows the original
event boundary in both histories, or null for a shorter branch.
`first_changed_input` covers overlapping rows only.

```sh
taktvale-bellback branch examples/commit.json Long.json
taktvale-bellback branch examples/evade.json Short.json
taktvale-bellback --save Short.json inspect 1020
taktvale-bellback compare examples/commit.json examples/evade.json Pair
```

The two [heavy](../viewer/bellback/examples/commit.json) and
[light](../viewer/bellback/examples/evade.json) plans differ in the
very first button. Both start at input 954 and run through 1026. Both
request a dodge on 1016. Across the four seats only one of these 292
commands differs. P4 is still recovering from the heavy attack on 1016.
In the other history the light attack has finished. At boundary 1020 the
same sweep hits P4 or meets an active dodge.

| Choice | Damage dealt / taken in the span | P4 HP on 1020 | Delivery boundary | Rewards |
| --- | --- | --- | --- | --- |
| Heavy | 42 / 24 | 76 | 1623 | One per seat |
| Light | 13 / 0 | 100 | 1645 | One per seat |

`compare` uses the native Windows renderer. Both plans must share a source,
seat, reference boundary, start and duration, and still contain the
reference boundary in combat. The original camera tracks the selected
seat once, then both outcomes reuse that lens. Open `Pair/index.html` or
inspect `Pair/report.json`. The report includes input differences by
seat so an agent can detect changes in the other players' responses.
Retake the pair with `--save Pair/source.json --scene Pair/scene.json
--wind Pair/wind.json compare Pair/left.plan.json Pair/right.plan.json NewPair`.

## Edit a scene

The version 1 document has a 16 KiB ceiling. Unknown keys are errors.

| Field | Domain |
| --- | --- |
| `size`, `fps` | 320–3840 × 180–2160, window cap 1–240. Default 1280 × 720 at 30 fps. The hunt runs at 60 inputs/s. |
| `samples`, `shadow_size` | 1 or 4 samples. Square solar map of 512, 1024 or 2048 texels per side. |
| `seat`, `indicators` | Focus traveler 0–3 and toggle markers. The recording drives all four. |
| `leaves`, `sparks` | 0–512 wind-blown leaves and 0–128 tapered sparks per accepted strike. Zero disables each detail. |
| `lighting` | Sun direction toward the light with positive Y and length 0.5–2. RGB sunlight, sky and ground 0–5, mist 0–1 and fog density 0–0.01. |
| `camera` | Aim at `court`, `guardian`, `player` or `pair`. Azimuth ±360°, elevation 0–85°, distance 1–40 m, focus height 0.25–7 m, vertical field of view 20–86°. Pair expands the radius with separation. |
| `shots` | 1–16 entries. Unique lowercase IDs start with a letter and allow digits and hyphens up to 28 characters. Each has an event, signed boundary shift within ±3600 and a camera. |

`watch` plays from entry. `watch FRAME` opens paused. The window uses the
same redraw pacer and fractional clock as Timber Crossing. A pause or lost
focus stops continuous draws. The clock resets on resize, suspension and
focus changes. `smoke` is a six-frame hidden window check at 30 fps with
resize, a zero-size interval, reverse seek, a contact view and restoration.
Use a machine with the debug layer for `smoke` and `verify`.

## Articulation boundary

The original player already constructs a compact book of indexed rigid
parts and animates their joints. Sharing the CPU pose builder preserves
weapon placement, wind flex and event history. A separate native pass
expands each pose once for the depth and colour passes. CPU expansion
would write about 21.7 MiB for 568,716 vertices on every sample frame.
The example instead supplies 11,312 joint bytes and 18,016 tile bytes,
plus the separate effect geometry. The expansion still consumes device
space. Compare indexed vertex pulling or a smaller working set if the
compute write or vertex bandwidth limits a larger party.

The single direct queue binds the book, joints, tile lookup and vertex UAV
through [raw root descriptors](https://learn.microsoft.com/en-us/windows/win32/direct3d12/using-descriptors-directly-in-the-root-signature).
The CPU checks complete part ranges, absolute point indices, palette
selectors, every joint destination and every tile before dispatch.
One [dispatch group](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-id3d12graphicscommandlist-dispatch)
covers up to 128 consecutive vertices. Caps are 512 parts, 4096 joints,
65,535 tiles and 64 MiB each for the book and expanded stream. The queue
uses [buffer transitions and decay](https://learn.microsoft.com/en-us/windows/win32/direct3d12/using-resource-barriers-to-synchronize-resource-states-in-direct3d-12).
A slot cannot reuse its upload inputs until its fence retires. Keep replaced
output allocations alive across submissions. Window draws avoid per-frame
readback. Only the painted pipeline uses the lake court material response.

`verify FRAME` compares every field in a separate scalar evaluation with
device readback, then rebinds the exact readback as conventional geometry
and compares RGBA. On one RTX 4070 Ti, `verify flare` checked 568,716 vertices
at 1280 × 720 with four samples. Maximum absolute error was below 0.000001,
all 921,600 pixels matched and the debug layer reported no warnings.
Windows and Linux agreed on the serialized CPU inspection of this frame
with the pinned build. This checks a given recording and driver. It leaves
cross-device images, sustained frame pacing and a comparison with the
original court open. The game state and its digests never consume pixels,
GPU time or simulated wind.
