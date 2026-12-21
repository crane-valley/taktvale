# Timber Crossing

Four recorded players fell a tree and build a shelter while a creature
tries to cross a tile border. Edit [the plan](../action/examples/timber-crossing.json)
to change geometry, prices, orders and path budgets. The same Rust
recording drives an offline inspection, a loopback host and a disk
checkpoint. No renderer, editor, art pack or graphics driver is needed.

## Ask an agent to make a change

Try this task with the [local MCP server](mcp.md).

> Make the shelter cost six timber. Find the first affected turn and
> explain the creature's route. Restore the original cost, save while
> the creature is searching and check the final trace against a fresh run.

1. Call `taktvale_crossing_sample`. Keep the returned `crossing` and
   change `cost` from 3 to 6 in a copy. Call `taktvale_crossing_run`
   with each plan as `crossing`. The copy has only five timber. Its
   status is `incomplete` even if the creature arrives.
2. Give `taktvale_crossing_compare` the original and copy as
   `crossings.expected` and `crossings.observed`. Check
   `first_difference.tick` (33). Call `taktvale_crossing_inspect` at
   that tick with each plan and read `turn.frame.commands`. Without
   the building, the earlier route stays open.
3. Use `taktvale_crossing_checkpoint` with `{"tick":35}` to capture
   the sample just before turn 35. Pass its entire `save` object as
   `crossing_save` to `taktvale_crossing_resume`. Compare the result
   to `taktvale_crossing_run` with `{}`. These calls only exchange JSON.
   See `taktvale_crossing_schema` for limits.

The development CLI exposes the same commands on standard input.
With the [development tools](development.md) installed, run from the
repository root. On Windows use the matching `.exe` names.

```sh
cargo build --frozen --release --manifest-path action/Cargo.toml --bins
bin="${CARGO_TARGET_DIR:-action/target}/release"
plan=action/examples/timber-crossing.json
"$bin/taktvale" crossing run < "$plan"
"$bin/taktvale" crossing inspect 7 --sample
"$bin/taktvale" crossing checkpoint 35 --sample
```

For `crossing resume`, send only the returned `save` value.
For `crossing compare`, send an object with `expected` and `observed`.
Check `same_plan` separately from `same_replay`. A change in price can
leave the simulated turns unchanged. Comparison exits 3 for any plan
or turn difference. Run and resume exit 5 if felling, building or
arrival is missing at the end. Invalid requests exit 2.

## How the recording works

A turn is 1/60 second. Boundaries count completed turns. Positions
are integer `[x,y,z]` in units of 1/4096 m. All actors start at ground
height zero. Tile origin uses X and Z tile coordinates. Extent is one
to eight 8 m tiles on each axis. Each ground box has a positive
height and a distinct unsigned ID above 1. ID 1 belongs to the floor.
The log and shelter must fit together. Keep the creature's endpoints
clear and connected to their respective [ground cells](navigation.md).

The maximum input is 128 KiB with 1 to 4,096 turns and at most 512
orders. A seat from 1 through 4 gets one command per turn. Idle seats
wait. Use `west`, `east`, `north` or `south` for one to 128 turns
(`count` defaults to 1). East increases X and south increases Z.
A grounded sweep moves up to 384 units along one axis per turn.
Players and the creature collide with the world. Actor separation,
slopes, jumping and animation are outside this trial.

`fell` and `build` each take one turn. The server considers seats in
increasing order. It checks reach (2 m in the horizontal plane) and
available timber before committing. An occupied location or invalidated
endpoint rejects the edit without spending timber or replacing any
tiles. A committed change updates contacts, materials, affected tiles
and the creature's request together. The creature can spend at most
`budget.per_tick` expansions on the current revision. An unfinished
search holds its pose. Motion starts after the path is reported.
A limited or unreachable search waits for a geometry change.

| Sample turn | Observable result |
| --- | --- |
| 1 | Seat 3 cannot pay for a shelter yet. |
| 3 | The first route takes seven steps across the border. |
| 7 | Seat 1 replaces the tree with solid 11 and receives five timber. Seat 2 sees the claim. Two of three tiles rebuild. |
| 28 | The new 11-step path detours through Z = 6144. |
| 33 | Seat 3 spends three timber on solid 14. Seat 4 sees the claim. Two timber remain. |
| 50 | The next 11-step route passes the other side of the log at Z = 22528. |
| 172 | The creature reaches `[14336,0,14336]`. The recording ends at boundary 180. |

## Check host traffic and recover a save

Use a new directory inside a trusted local project.

```sh
party="$bin/taktvale-party"
"$party" crossing "$plan" run
"$party" crossing "$plan" trace 0 128
"$party" crossing "$plan" trace 128 52
"$party" crossing "$plan" lab player
"$party" crossing "$plan" lab dedicated
"$party" crossing "$plan" save 12 timber-world
"$party" crossing "$plan" advance 35 timber-world
"$party" crossing "$plan" resume timber-world
"$party" crossing "$plan" lab dedicated timber-world
"$party" crossing "$plan" compare "$plan"
```

This diagnostic CLI exits zero for a valid report including a
difference or a missed goal. Inspect the JSON. `trace FIRST COUNT`
returns the preceding state, 1–128 turns and the resulting summary.
Each turn carries its command outcomes, AI decision, next state and
the cumulative SHA-256 digest. The versioned replay binds the normalized
plan and initial state, then each turn in order. Digests detect drift.
They provide no authentication.

The loopback lab runs all endpoints in one process with recorded
inputs. A player host has one local seat and three TCP guests. A
dedicated host has four TCP guests. Guests send inputs in rotating
order. A local submission uses the same seat and turn checks. After
decoding, the host commits one turn and compares its digest to a
separate offline run. Each guest checks the returned turn, commands
and digest against that reference. Guests do not simulate the world.
The lab runs as fast as the peers permit and accepts no remote address.

The disk save references the plan. Retain the same plan and close the
writer before copying the world directory between hosts. The process
holds a cooperating writer lock for each read or update. `advance`
requires a strictly later boundary. `resume` and `lab` leave the saved
boundary unchanged. A restore validates the canonical checkpoint
against a replay from the start. A pending search also rebuilds its
frontier from the recorded slice count. This bounded replay trades
restore work for a small checkpoint. It does not support arbitrary
sessions or migration across changes to the rules.

## Verification

On one x64 machine, Windows MSVC and Linux GNU release builds produced
byte-identical summaries, both trace ranges (103,911 and 35,209 bytes),
both full lab reports and the two inline saves. At boundaries 12 and
35 the pending searches had completed five and two slices. The disk
checkpoints occupied 1,108 and 1,107 bytes respectively. Copying each
closed directory in both directions and resuming reproduced the
uninterrupted summary. Both dedicated labs also matched byte for byte
after loading the other platform's save. The complete sample has
`trace_sha256` equal to
`28642adb26d5ee1a2a7adfff5edbb536e4ac7fc00bec2834acf4ffb61a944907`.

```sh
cargo test --frozen --release --manifest-path action/Cargo.toml --lib crossing::
cargo test --frozen --release --manifest-path action/Cargo.toml --test crossing
cargo test --frozen --release --manifest-path action/Cargo.toml --test cli mcp::
```

The tests inject write failures after a partial write, flush, verification
and replacement. The first three recover the prior save, the last
recovers the new one. These are injected errors on cooperating local
filesystems. Power loss, worker starvation, host migration, remote
transport, paced performance and long-running worlds remain separate
[acceptance checks](engine-targets.md#cross-platform-acceptance-scene).
This 3D recording has executable comparisons only. The 2D proofs do
not extend to its transitions.
