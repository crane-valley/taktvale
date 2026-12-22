# Lantern Tor

This local Phase 4 experiment adds a versioned 3D ruleset beside the 2D
samples. The existing replays, worker bytes and proofs keep their meanings.
No rendering result enters the simulation. All gameplay quantities use integers.

[Play the room](lantern-player.md) on Windows or Linux. Record an input route,
capture the contact at tick 134 or compare two sets of nine images.

## Reproduce the route

From `action`, use the Rust CLI to replay the [editable scene](../action/examples/lantern-tor.json)
and inspect the first wall hit.

```sh
cargo run --locked --release --bin taktvale -- room3 run --sample
cargo run --locked --release --bin taktvale -- room3 inspect 134 --sample
cargo run --locked --release --bin taktvale -- room3 schema
cargo run --locked --release --bin taktvale -- room3 run < examples/lantern-tor.json
```

The player starts on a high terrace. The route crosses a low step at tick 28
and collects the first light at tick 42. At tick 134, wall 3 limits the
requested positive X movement from 384 to 256 units. The capsule stops
at X = −5,632, one radius from the box face at −4,096. A jump at 142 clears
the wall. The other two lights activate at 152 and 270. After 306 ticks
the player stands on platform 4 with all three lights.

To author a variation, use the `scene` field of `room3 sample` or copy the
example. Edit its `solids`, `beacons` and `route`. Each leg holds X and Z
directions (−1, 0 or 1) for its duration. A true `jump` requests a jump on
the first tick only. Use 1–128 boxes, 1–16 beacons and 1–128 route legs
totalling at most 3,600 ticks. A scene is at most 65,536 bytes. Supply it on
stdin in place of `--sample`. These commands also work through [MCP](mcp.md).

For a negative control, set the third leg's `jump` to false. The run ends
with only light 1 and exit 3. Pass an object with `expected` and `observed`
scenes (131,072 bytes total) to `room3 compare`. The first input and event
differences occur at tick 142. The first changed state is at boundary 143.
The comparison returns 3 for different layouts or traces, including
length differences. Permuting box and beacon lists preserves layout and trace.
A tick inspection returns the two states, input, ordered contacts, touched
boxes and goal events without requiring later goals to succeed. Invalid
scenes, out-of-range ticks and overflows return 2.

## Place a room in the world

Set the **absolute spawn** with `room3 place X Y Z [FIRST_TICK]`. Give
three signed integers in units of 1/4096 m. Supply the room on stdin or use
`--sample`. This PowerShell example moves the spawn to (1000 km, 0, −1000 km)
and starts the third input at world tick 2³².

```powershell
$placed = taktvale --read-only room3 place 4096000000 0 -4096000000 4294967294 --sample | ConvertFrom-Json
$scene = $placed.scene | ConvertTo-Json -Depth 12 -Compress
$scene | taktvale --read-only room3 run
$scene | taktvale --read-only room3 inspect 134
$feet = $placed.world.final_feet
taktvale-3d --wind gale wind world-probe $placed.world.end_tick @feet
```

All 306 inputs keep their local tick numbers. Expect the same step at 28,
wall at 134 and three pickups. The optional [wind diagnostic](wind.md#probe-a-long-running-world)
samples the final feet at world boundary `"4294967600"`. Only the last command
uses the viewer binary. To capture the placed room, save `$scene` as UTF-8
without a BOM and pass it to the [player](lantern-player.md#play-and-record).

The response includes the source layout ID, the translated scene and its
ordinary `run` report. Subtract `world.translation_units` from absolute
points to compare them with the source. The layout and trajectory hashes
still include absolute positions. Place the room back at the original
spawn to recover the source hashes. The scene stays at version 1.

The optional world clock defaults to zero. Use canonical unsigned decimal
strings for `world.first_tick` (inclusive) and `world.end_tick` (exclusive)
to preserve the full 64 bits. The interval covers one continuous run.
Store it separately if you need it again. Replaying the scene alone starts
the local clock at zero.

Placement checks all solids, beacons, the return plane, the compact scene
size, the clock interval and the entire route before returning a scene.
A bad layout, an overflowing movement or an unrepresentable final boundary
returns 2. A valid placement returns 0 even if `run.complete` is false.
Replaying that missed objective with `room3 run` returns 3.

## Motion contract

Use right-handed XYZ coordinates with Y up. The input to a room uses absolute
world units. One metre is 4,096 units. To store a point, floor-divide each axis
by 262,144 and keep the nonnegative remainder below 262,144. A signed 32-bit
region index puts each absolute component in [−2⁴⁹, 2⁴⁹). Reject overflow at
the boundary. Tick frequency is 60 Hz.

The foot point P carries a vertical capsule of radius 1,536 and height 7,168.
Its centre line goes from P.y + 1,536 to P.y + 5,632. Boxes have positive
extent and unique positive IDs. Tangency is legal, penetration is not.
Reject any initial overlap. For a foot point, expand each box vertically
to [min.y − 5,632, max.y − 1,536]. Its squared distance from P now gives the
squared distance between the original box and the capsule's centre line.

Sweep the full displacement one axis at a time in X, Z, Y order. This defines
the path, including at corners. For each box, measure the squared distance
D from the two fixed components to the expanded intervals. If D is below
radius squared, extend the moving interval on both ends by
ceil(sqrt(radius² − D)). Stop at its near endpoint when approaching its open
interior. This leaves zero extra skin and rounds outward to the closest legal
lattice point. Choose the smallest travel magnitude, then smallest collider
ID. An endpoint touch without clipping produces no blocking event. A separate
one-unit downward probe determines support. Resolve each axis once, with no
iteration on residual motion.

A cardinal move requests 384 units and a diagonal requests 271 per component.
A grounded jump sets upward velocity to 640. Otherwise subtract 32 per tick
down to −2,048. A clipped vertical sweep clears the velocity. Once per tick,
a grounded non-jumping actor blocked horizontally may try a step up to 1,280
units. Sweep vertically to the top of the first obstacle, then retry the
whole axis. Require clear headroom and strictly more horizontal progress.
Settle back toward the old height by at most the rise. A failed attempt
leaves the original clipped move. Movement across empty space has no invisible
floor. Falling below the room's return height resets the pose to spawn.

Absolute coordinate differences are below 2⁵⁰ before expansion. Including
capsule offsets and a single velocity still leaves them below 2⁵¹. Test
each fixed-axis distance against the radius before squaring. The two retained
squares sum to less than 2 × 1,536². Apply the same bound with three terms
and radius 4,096 for beacon collection, centred one metre above the foot.
Beacon IDs are distinct numbers from 1 to 16. Collect every newly reached
beacon in ID order after movement. A return preserves collected beacons.
These bounds explain the arithmetic. Formal proofs of 3D physics remain open.

## Evidence and limits

The layout digest covers the compact JSON tuple of format, rules, content,
spawn, return height and the sorted box and light lists. The trajectory
digest covers the compact initial state followed by the compact JSON
tuple of input, resulting state and events at every tick, in Rust field
order. Both use SHA-256. Keep the scene alongside the digest. A digest
alone cannot reproduce a run.

Debug and release on Windows and Linux x64 produced the same route digest
`b5cf0fc3ffda80d5a9b1f8b96df6272b2e1434190f44f123285c40e3e2d59623`.
Concatenating the run response and inspections at 28, 134, 142, 152, 270 and
305, each with a trailing LF, gave SHA-256
`bd01f99a981403205d61e9e0dbaa89c2cf86ba060233c4d1fed63b4b702abb2a`.
The [motion tests](../action/src/space3/tests.rs) independently check initial
overlap on 2,400 seeded draws and compare legal starts to unit-by-unit
motion. Other tests cover overflow, rounded edges, ceiling clearance, steps,
corner ties, thin walls, death-plane returns and changed routes. The tests
exercise a specified axis path. They do not establish continuous diagonal
physics, dynamic obstacle support or a proof of collision correctness.
