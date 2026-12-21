# Ground navigation

Use `taktvale-party route` to query one ground layer from an editor,
agent or replay test. It runs in the [headless action
crate](../action/Cargo.toml). The [crossing plan](../action/examples/log-crossing.json)
places two 8 m tiles on opposite sides of the X origin. Try a straight
path, drop a log across the border, close the preferred detour, block
the crossing, then remove the log and the barrier.

From the repository root with the [development tools](development.md)
installed, use a new checkpoint path in an existing writable directory.

```sh
cargo build --frozen --release --manifest-path action/Cargo.toml --bin taktvale-party
party="${CARGO_TARGET_DIR:-action/target}/release/taktvale-party"
plan=action/examples/log-crossing.json
for stage in 0 1 2 3 4; do "$party" route "$plan" "$stage"; done
"$party" route "$plan" 2 save 3 path-query.json
"$party" route "$plan" 2 resume path-query.json
```

On Windows use `taktvale-party.exe` with the same arguments. Each
invocation reads the plan and applies the first `stage` edit batches.
The output is one JSON object. A valid request can return `found`,
`unreachable` or `limited`. Inspect `reason` for a resource limit.
Invalid input, an incompatible checkpoint or an impossible save point
produces an error and a nonzero exit status. Only a successful save
returns `pending`. The command never replaces a checkpoint.

| Stage | Result | Cell edges | Nodes expanded | Ticks |
| --- | --- | ---: | ---: | ---: |
| 0 | Direct | 7 | 8 | 4 |
| 1 | Equal detours, lower Z wins | 9 | 25 | 13 |
| 2 | Higher Z only | 9 | 21 | 11 |
| 3 | Unreachable | — | 64 | 32 |
| 4 | Direct | 7 | 8 | 4 |

## Authoring a plan

Use version 1, a nonzero world number and integer world coordinates
in [X, Y, Z order](design.md#coordinates-and-contact). One metre is
4,096 units. Both endpoints must have their feet on `plane`. Each tile
ID counts 8 m squares along X and Z using floor division. A tile has
eight strings in increasing Z order. Each string has eight characters
in increasing X order. Use `.` for supported ground and `#` for gaps.
The author certifies support across each pair of adjacent ground cells.
The library also accepts explicit positive-X and positive-Z edge masks
for narrower connections. Missing tiles close the crossing.

Use the same integer boxes as [capsule motion](../action/src/space3.rs).
Give each obstacle a stable nonzero ID, contact faces that allow tangency and
strictly ordered bounds. An edit batch sets or removes each ID at most
once. Changes rebuild the tiles overlapping the old or new footprint,
including capsule clearance and the extra half-cell at a shared edge.
Both directions read the same edge from its lower-coordinate owner.
Validation and all tile builds finish before a single revision is
published. An identical replacement leaves the revision unchanged.

The world holds up to 256 tiles and 128 boxes with at most 64 boxes in
any extended tile. A plan fits in 128 KiB and has up to 16 stages.
Each batch accepts 16 edits and can rebuild up to 64 tiles. Larger
changes require a new plan or smaller batches.

## Deterministic search

[Navigation](../action/src/navigation.rs) checks an upright capsule with
a 1,536-unit radius and 7,168-unit height along each cardinal segment.
Touching alone is legal. A thin wall across an edge blocks traversal
even when both cell centres are clear. Each endpoint connects through
its own cell centre with X motion first and Z motion second in travel
order. A blocked connector fails the query. The solver never relocates
an endpoint to a nearby cell.

[The search](../action/src/navigation/search.rs) uses integer A* with
unit edges and a Manhattan heuristic. It orders candidates by estimated
total cost, cost so far, tile X, tile Z and row-major cell index.
Equal costs keep the first predecessor. `steps` counts edges between
centres. The ordered waypoints also include the exact endpoint connectors.
A completed path carries the request ID and geometry stamp. Check both
against the live authority before moving a body.

A request reserves 1–256 expansions per tick, a total expansion budget
at least as large as one slice, and positive limits for discovered and
queued nodes. Each total limit is at most 16,384 and the queue limit
cannot exceed the discovery limit. Advance only at `next_tick()`.
Geometry changes invalidate pending work even if the edited tile was
outside the path. The stamp includes the world, revision and a SHA-256
replay fingerprint of the ordered geometry and rules. This prevents
accidental reuse across divergent saves with equal revision numbers.
New [asset identities](virtual-assets.md) use BLAKE3-256 separately.

A checkpoint of up to 4 KiB stores the version, request and completed
slice count. Restoration verifies the inputs and replays that many
bounded slices to reconstruct the frontier. Keep the original plan
with the checkpoint. A changed request or geometry is rejected.
Treat checkpoints as local replay data. The stamp does not authenticate
the author or certify that a save belongs to an accepted session.

## Scope and checks

A fixed grid gives small, inspectable test cases with exact integer
contacts. [Recast and Detour](https://github.com/recastnavigation/recastnavigation)
offer polygon meshes and [tile obstacle updates](https://recastnav.com/classdtTileCache.html)
for more varied terrain. Revisit that approach when slopes, narrow
passages, stacked floors and measured path costs justify a more complex
cook. This prototype has no speed comparison, polygon mesh, step-up
planning, crowd avoidance or change to existing missions.

On Windows x64 and Linux x64, the five stage reports and the pending
report matched byte for byte. The stage 2 checkpoint after three slices
was identical on both hosts (387 bytes). Loading it on the other OS
in either direction reproduced the uninterrupted report, including all
waypoints, 21 expansions and 11 ticks. This test used two native builds
on one machine.

Run `cargo test --frozen --manifest-path action/Cargo.toml --lib navigation::`
and `cargo test --frozen --manifest-path action/Cargo.toml --test navigation`.
They compare local rebuilds with full reconstruction, swept clearance
with capsule placement and path lengths with breadth-first search.
[Timber Crossing](timber-crossing.md) uses the same search for a moving
creature. Replay the four recorded participants, inspect both geometry
changes and resume with a pending search. The [wider acceptance
scene](engine-targets.md#cross-platform-acceptance-scene) also calls
for scheduling and long-run checks.
