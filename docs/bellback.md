# Bellback at Reed Hollow

[Control a fighter](bellback-player.md), capture any tick or resume from its turn history.

[Run a loopback party](party.md) to compare the offline result with separate client processes and a saved command stream.

## Run, edit and inspect

Build the `taktvale` CLI in [action](../action) with
`cargo build --locked --release --bin taktvale`. The commands below assume the
executable is on your path. From `action`, try the following.

```sh
taktvale hunt run --sample
taktvale hunt inspect 63 --sample
taktvale hunt inspect 64 --sample
taktvale hunt inspect 86 --sample
taktvale hunt profile < examples/bellback.json
```

Use [MCP](mcp.md) or `hunt schema` for the fields. Start with the
[example](../action/examples/bellback.json) or the `encounter` returned by
`hunt sample`. Save the object itself as a new JSON file. Use it on stdin
in place of `--sample`. Increase `weapons.heavy.windup` from 24 to 26 and
inspect tick 77. The first heavy sample moves to tick 79. Other seats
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

Use format 1 and content 1. Choose rules 2 for a fixed sequence or
[rules 3](guardian-phases.md) for attack cycles that change with HP.
Both use the versioned [compound obstacle](bellback-collision.md) on the
host. Rules 1 preserve the original movement. The script digest covers
the rules, phase plan, attack paths and timing. Every participant must agree
on that digest. Visual assets, frame rate and time measurements have no
vote in combat. The existing 2D proofs do not cover this 3D extension.

Four controlled capsules share the Phase 4 integer motion and static bounds.
Use slots 0 through 3 and a single large opponent in slot 4. The floor is
level. The arena has four walls. Players can pass through each other.
In rules 2 and 3 the chest, carapace and head obstruct player movement.
A tick is 1/60 s. Distances use 4,096 units per metre. Resolve a complete
command vector or reject the tick before committing state.

1. Apply seat connections. A reconnect increments its connection generation.
   A disconnected seat has neutral input. Its body remains vulnerable and
   retains its previous health, action, participation and reward counter.
2. Choose the nearest standing player by horizontal distance, then slot.
   Rules 1 measure from the body centre. Rules 2 and 3 use the shorter distance
   from the centre or the current crown.
   The creature can walk while looking for a target. Lock its direction and
   ground mark and select the move at the beginning of each wind-up.
3. Step all standing players once. Dodge, attack and jump have separate
   admission rules. A sword swing locks its aim at the start. Capsule motion
   uses the integer controller and, under rules 2 and 3, the posed guardian.
   A turn or lowering of the head can push a stationary fighter.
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

[Edit a recorded attack](../tools/strikes/README.md) in JSON or Blender.
Check the first accepted zone at two adjacent weapon heights, then replay
the same four input lanes in an expedition.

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

Under rules 2, slot 1 starts a light swing at tick 53. At tick 63 the
crown is out of range. Sample 0 hits the shell for 13 damage at a squared
distance of 101,309,940, within (2,440 + 8,560)² = 121,000,000. At tick
64 the shell reports `already_hit`. At tick 86 both heavy swings reach
their second window. Slot 0 hits the crown for 42 and slot 3 hits the
shell for 21. The opponent falls at tick 2,259. All four travelers earn a
reward, including slot 2 who leaves on 520 and returns on 644.

With the same defaults and `rules` set to 1, slot 0 still hits the crown
on tick 62 and the opponent falls on tick 2,620. The regression suite
checks both complete transcripts.

## Reproduction evidence

The original measurements below use rules 1. Select that version before
attempting to reproduce the historical workload.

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
