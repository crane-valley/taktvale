# Bellback at Reed Hollow

[Control a fighter](bellback-player.md), capture any tick or resume from its turn history.

[Run a loopback party](party.md) to compare the offline result with separate client processes and a saved command stream.

## Run, edit and inspect

Build the `taktvale` CLI in [action](../action) with
`cargo build --locked --release --bin taktvale`. The commands below assume the
executable is on your path. From `action`, try the following.

```sh
taktvale hunt run --sample
taktvale hunt inspect 62 --sample
taktvale hunt inspect 63 --sample
taktvale hunt inspect 142 --sample
taktvale hunt profile < examples/bellback.json
```

Use [MCP](mcp.md) or `hunt schema` for the fields. Start with the
[example](../action/examples/bellback.json) or the `encounter` returned by
`hunt sample`. Save the object itself as a new JSON file. Use it on stdin
in place of `--sample`. Increase `weapons.heavy.windup` from 24 to 26 and
inspect tick 62. The first heavy sample moves to tick 64. Other seats
can still strike in between. Compare the attack start, window and target,
since comparing total damage alone can conceal a different path.

To take over a seat, add a row to `overrides`, for example
`{"slot":0,"tick":0,"ticks":120,"command":{"x":0,"z":1,"button":"wait"}}`.
During that half-open interval slot 0 walks away. Buttons are requests on each
tick. A busy or exhausted fighter can decline them. A seat without an override
uses a built-in controller, even before its first override. The `offline` array
uses the same fields without `command` and takes priority. Sort order does not
matter. Each array allows at most 256 rows. Ranges in the same array for the
same seat must be disjoint and fit within the script.

A valid run with no defeat by the end returns status `incomplete` and exit 5.
Invalid data returns exit 2. A difference between profiled and ordinary replays
returns exit 3. All five operations are local and read-only.

## Simulation contract

This is a separate Phase 5 experiment. Format, combat rules and content each
start at 1. There is no change to Room, the 2D wire, checkpoints, the 3D
traversal contract or any proof. Changing paths or timing changes the encounter
digest. A session must agree on it. Assets, frame rate and time measurements
have no vote in contact or rewards.

Four controlled capsules share the Phase 4 integer motion and static bounds.
Use slots 0 through 3 and a single large opponent in slot 4. The floor is
level. The arena has four walls. Bodies can pass through one another.
A tick is 1/60 s. Distances use 4,096 units per metre. Resolve a complete
command vector or reject the tick before committing state.

1. Apply seat connections. A reconnect increments its connection generation.
   A disconnected seat has neutral input. Its body remains vulnerable and
   retains its previous health, action, participation and reward counter.
2. Choose the closest standing player by horizontal distance and then slot.
   The creature can walk while looking for a target. Lock its direction and
   ground mark at the beginning of each wind-up. Alternate authored moves.
3. Step all standing players once. Dodge, attack and jump have separate
   admission rules. A sword swing locks its aim at the start. Capsule motion
   uses the previously published integer controller.
4. Sample the authored attack paths after movement. Resolve all overlaps
   against the same living targets before applying aggregate damage. Include
   exact tangency. Do not interpolate between ticks. Select the crown before
   the shell when both qualify. Count at most one hit per attacker, start tick,
   numbered window and target. Stagger or defeat on this tick cannot erase a
   simultaneous hit. Dodge protection applies only to incoming attacks.
5. Resolve knockdowns, recovery and victory. Each contributing seat gets one
   reward per defeated creature, including a participant who disconnected.
   Keep the encounter number, slot and reward count in the event. No extra
   awards during the rest period. A repeated encounter keeps the counters
   and connection state.

The simulation uses signed 64-bit vectors. The arena and all marks lie within
16 metres of the origin per axis. Samples and radii are individually bounded
to 12 metres. Even a 128-metre component difference squared and summed over
three axes is below 2^40. Normalization uses the integer square root and signed
division towards zero. Presentation can interpolate a pose but must use the
integer samples to explain disputed contacts.

An offline script supplies deterministic controllers, optional exact command
overrides and disconnect intervals. Bound a run to 108,000 ticks. A separate
profile pass times at most that many transitions, keeps a bounded list of slow
samples, and must reproduce the uninstrumented logical digest. Report timing
separately. An accelerated run is a duration in simulation time. Live network
and wall-clock tests need their own evidence.

## Sampling and arbitration

Every `path` row is one tick, encoded as
`[window, side, height, forward]`. Windows start at 1, increase by at most
one per sample and stop at 8. The first sample is at `start + windup`.
The hand locks to a horizontal direction scaled by 4,096, then applies the
local offset at the fighter's feet. Apply the weapon radius to this point.
The samples describe the damaging part of the animation. A heavy strike
in this example can hit once in each of two windows. The crown takes twice
the listed damage. When the creature recovers it lowers its crown.

The opponent sweeps a sphere along a forward arc, crashes onto a locked
mark, or expands a low circular wave. The wave uses the nearest radial
bearing for each capsule. For the other attacks the same sphere applies to
all targets. Compare squared centre distance with the squared sum of radii.
For an upright capsule take the closest point of its vertical segment.
Check the `result` field before reading `candidate.damage`. Only `hit` enters
the committed strike list. `miss`, `already_hit` and `dodged` are diagnostic
decisions.

A fighter starts with 100 health and 100 stamina. Light and heavy swings
cost their configured amounts and hold movement through recovery. A dodge
costs 23, permits movement, protects 16 ticks including its start and requires
40 ticks before the next dodge. Stamina rises by one on even ticks outside a
swing or dodge. A downed fighter returns at its starting position after 240
ticks while the encounter continues. A defeated opponent closes combat.
With `repeat`, the next round starts 180 ticks after the killing blow.

## Disputed contact

At tick 62, slot 0 has been winding up a heavy attack since tick 38. Its
sample 0 in window 1 lands at [−5700, 5910, 13366]. The crown is at
[0, 9750, 14068]. The squared distance is 47,728,404 and the squared
threshold is (3,040 + 3,970)² = 49,140,100. This deals 42 damage.
At tick 63 the same swing is closer but has spent its first window. Both
overlaps report `already_hit`. Slot 1 independently hits the shell for 13.
At tick 142 slots 0 and 2 both hit the shell. The run ends with one reward
each, despite slot 2 dropping at 520 and returning at 644.

## Reproduction evidence

Change only `ticks` to 108000 and `repeat` to true. Run `hunt profile` and
retain its JSON report. The trace covers the canonical script, initial state,
every submitted order vector, every resulting state and every event. The
ordinary run and an instrumented second pass must agree, including the final
state, summaries and all reward counts. The timing sample covers a single
instrumented rules step including contact diagnostics. Controller selection,
digesting, networking, rendering and report generation are outside the timer.
The report keeps at most 16 slow ticks in addition to percentiles.

Four runs on one development machine (Windows x64 and Linux x86-64, debug
and release) matched the trace
`6d867302dfbf42ffcc92fe03ec17a4433aade3e4d08bf94b86f6e9fb07af5caf`.
The controllers produced 935 ticks with simultaneous outgoing hits, 130
dodges, a disconnect and rejoin, 39 defeats and 39 awards per seat.
All 153,523 probes left the trace unchanged. The release step times below
are individual observations on a Core i5-13500. Timer resolution and other
work on the machine can affect the results.

| Platform | p50 µs | p95 µs | p99 µs | Maximum µs |
| --- | ---: | ---: | ---: | ---: |
| Windows | 0.900 | 1.100 | 1.200 | 139.800 |
| Linux | 0.713 | 0.942 | 1.349 | 44.103 |

These are accelerated, single-process runs. Separate evidence is needed for
a live host, networked players, independent agent trials and proof coverage.
