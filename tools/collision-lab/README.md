# Bellback collision laboratory

Replay an existing Emberford journal and measure movement-blocking overlap
against a [logical Bellback rig](../../action/src/hunt/bellback.physics.json). Inspect the movement
trial for one recorded boundary using the [compound tool](../../physics/compound/README.md).
All operations are headless. Only `trial` emits a new journal on stdout.
It first verifies the full source and replays exactly its recorded commands
to the requested boundary with rules 2. The input remains unchanged.

## Run

From this directory, choose a fresh destination for shell redirection.
Substitute a save path for `--sample` to use a captured expedition.
The sample compiles the repository's Cold Signal brief. `--legacy` rebuilds
the original rules 1 example with 470 health. Use either flag or a file
with every command. The source for `trial` must use rules 1.

```sh
asset=../../action/src/hunt/bellback.physics.json
cargo run --locked -- scan --legacy
cargo run --locked -- trial --legacy 1256 > replay.json
cargo run --locked -- scan replay.json
cargo run --locked -- scan --sample
cargo run --locked -- anchors --legacy
cargo run --locked -- anchors --sample
cargo run --locked -- frame --legacy 1046 > frame.json
cargo run --locked --manifest-path ../../physics/compound/Cargo.toml -- inspect "$asset" frame.json
cargo run --locked --manifest-path ../../physics/compound/Cargo.toml -- preview "$asset" frame.json > trial.html
```

Open `trial.html` and select Seat 0 and Side to compare the two foot
positions. A frame request requires a live encounter boundary. A broken
journal, even after the requested frame, fails verification. The scanner
reports the first 64 inclusive intervals as `[slot, first, last]` with
zero-based slots and the total interval count separately. Each displayed
boundary follows the preceding input.

## What the trial measures

1. Use the action crate to check the complete recording. Reconstruct the
   same expedition inputs, status and final state.
2. For each living guardian boundary, pose its shell and crown at the
   corresponding integer zone centres. Use the same local hunt sample
   index as the stage. Rotate local +Z to the recorded facing.
3. Inspect the standing travelers' actual foot positions, heights and radii.
   Count one overlap per traveler and boundary even when several head
   shapes overlap. `by_shape` counts each shape separately.
4. For head overlaps only, try a horizontal escape up to 4 m within the
   frozen rig. Check the proposed position again against the rig and keep
   the recorded player exactly where the original game put them. No trial
   displacement is fed to the next tick.
5. Recheck the final journal. The `trace` and `state` fields still refer
   to the input recording.

The diagnostic uses approximate head and torso volumes for the measured
case. It leaves cosmetic jaw opening, head tilt, leg movement and breathing
out of the host pose. It does not measure triangle overlap. The overlap
estimate `head_margin_upper_units` uses the largest combined
radius less floored core separation among the overlapping head shapes.
It can differ from the escape displacement across several shapes.

## Compare world placements

Use `anchors` with a captured save or the sample. It keeps the journal,
hunt clock and mission in the original local frame. It places the logical
bones and standing travelers at the origin and ten other anchors.
Placement uses the action world's integer `WorldAnchor`. Check every result
against the compound grid's independent region and local coordinates.

- A negative seam with a one-unit offset on either side of a region plane.
- 4096 m plus one grid unit, where converting absolute positions directly
  to binary32 can already lose a unit.
- All eight sign combinations at 64 m plus one grid unit from the nominal
  world limits. Room for the full rig and the recovery search is required.

For every living seat compare the complete ordered contacts, tangent flags,
distances, blocked paths, initial intersections, push and final foot
position after undoing the translation. Region occupancy and candidate
counts can vary, so they do not enter the comparison. A mismatch fails
with the boundary, seat and anchor. A recording with no living sample also
fails. The comparison does not move the rendered camera, the terrain,
the arena rules or the session to a new simulation owner.

## Reproduction results

For the [Bellback movement fixture](../../docs/bellback-collision.md) use
`scan` to check the three cases separately. Count only standing travelers
while the guardian lives. A change in the defeat tick changes this count.

| Source | Samples | Movement overlaps | Chin / muzzle / skull, each |
| --- | ---: | ---: | ---: |
| Original rules 1 | 1,424 | 322 | 68 |
| Same inputs and health through boundary 1256, rules 2 | 1,204 | 0 | 0 |
| Current Cold Signal, rules 2 | 1,428 | 0 | 0 |

The original journal has 68 affected boundaries at the lowered face
(1046–1101 and 1245–1256). The movement-only clearance volume also reserves
space for a hat. Including it gives 322 samples for seat 0 from 935 through
1256. These counts overlap. They do not count mesh intersections. The
largest trial push is 4,848 units at boundary 1046. The live simulation
applies corrections as the fight runs, so its displacement from an older
recording need not equal a single diagnostic push.

The coordinate check compares 14,240 translated observations with the
original journal and 14,280 with the updated guide. The former includes
3,220 translated movement overlaps. The latter has none.

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
```
