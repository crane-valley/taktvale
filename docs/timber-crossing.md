# Timber Crossing

Four recorded players fell a tree and build a shelter while a creature
tries to cross a tile border. Edit [the plan](../action/examples/timber-crossing.json)
to change geometry, prices, orders and path budgets. The same Rust
recording drives an offline inspection, a loopback host, a disk
checkpoint and [separate local peers](#join-a-local-party). No renderer, editor, art pack or graphics driver is needed.

The optional [native player](#play-and-photograph-a-take) lets you
take over any seat, watch the fox find a new route and save the result
for the same command-line tools.

![A forester waves beside a campfire while a fox explores the log pile](screenshots/timber-crossing.jpg)

[Retake the campfire portrait](#direct-a-campfire-scene) or inspect the
[forester and fox models](character-art.md#timber-crossing).

For an offline release with encrypted content, try the
[protected player and update rehearsal](protected-crossing.md). It has
a separate executable and keeps progress outside the installation.

## Create a mission

Start from the [offline kit](#make-an-offline-kit) or build the
[native player](#play-and-photograph-a-take). In a writable kit
folder, choose new paths for the project and any recordings.

```powershell
$Player = '.\taktvale-crossing.exe'
& $Player init Outpost
& $Player audit --project Outpost
& $Player survey 107 --project Outpost --svg camp.svg
& $Player probe 108 --project Outpost --save first.json
& $Player audit --take first.json
& $Player shot 70 light.png --project Outpost --clean --samples 4
& $Player play --project Outpost --host player --save evening.json
```

`init` requires a new directory under an existing parent. It
checks the guide before writing [the plan](../action/examples/frostbank-relay.json),
[a scene](../viewer/timber-crossing/frostbank.json), a JSON Schema
for the plan and [a short walkthrough](../viewer/timber-crossing/PROJECT.md).
A write failure may leave a partial directory. Keep your edits and
use a different name for a fresh copy. `schema` prints the same plan
schema. Only `plan.json` and `scene.json` affect the player.
`--project DIR` reads both files. Use `--plan` and `--scene` separately
to mix sources or use `--take` and `--scene` to revisit a recording.
A take includes its own plan.

### Assign jobs and generate a guide

To author a mission without typing movement orders, make a **brief**.
It holds a crossing plan and a sequence of team tasks. The composer
walks each worker to the target, presses the action buttons and
[replays the orders](../action/src/crossing/compose/orders.rs).
It checks the generated inputs, compares the state at the end of
the attempt and audits the guide through the last turn. The output
plan works with the existing player, server and take format.

In the kit, **Watch Team.cmd** plays `Team.json`, generated from
`Tasks.json`. Start a separate version in a writable directory.

```powershell
$Player = '.\taktvale-crossing.exe'
& $Player brief assignments.json
$result = & $Player compose assignments.json --out my-guide.json | ConvertFrom-Json
$result.composition.stages | Select-Object name, start, end, timber
$result.composition.problem
$result.audit.unmet
& $Player survey 15 --plan my-guide.json --scene Cedar/scene.json --svg pickup.svg
& $Player shot 44 carry.png --plan my-guide.json --scene Cedar/scene.json --focus 1 --distance 3.2 --samples 4 --clean
& $Player play --plan my-guide.json --scene Cedar/scene.json --save my-take.json
```

`brief` with no path prints the example. `brief-schema` prints its
JSON Schema. `compose` without `--out` returns the same plan in
`crossing` without writing files. The base plan supplies geometry,
rules, starts and time. Its orders are replaced in the result only.
Read `composition.replaced_orders` when reusing a hand-written guide.

In [the example](../action/examples/cedar-tasks.json), change seat 3
to 4 in both the pickup and deposit stages. Keep seat 3 on the last
watch. Change the depot in `crossing.hauling.depot` to
`[-5000,0,13000]` and compose again. A change to just the pickup
stage sends seat 3 to unload with empty hands.

Each stage has a short `name`, one to four `tasks` and an optional
earliest turn `start`. Use a different seat (1–4) for each task.
For example, two workers can carry bundles at once.

```json
{
  "name": "Bring both loads to the depot",
  "tasks": [
    { "seat": 1, "job": "deposit" },
    { "seat": 3, "job": "deposit" }
  ]
}
```

| Job | Completion condition |
| --- | --- |
| `move` | Reach `xz` within `radius`, both in world units. The default radius is 384. Use zero for an exact stop. |
| `fell`, `build` | Reach the corresponding solid and commit the edit. |
| `pickup`, `deposit` | Take a load at the log or deliver the carried bundle. The wrong inventory stops the attempt. |
| `warm` | Get within the hearth radius, even if the fire is out. |
| `tend` | Reach the hearth, wait out an existing fire and spend one unit on a new fire. |

Workers on a stage start together. Completed workers wait for their
teammates. Use separate stages for dependencies. If the team needs
a specific formation, replace any `warm` task with a destination such
as `{"seat":1,"job":"move","xz":[6400,21952],"radius":520}`.
An actor already in place can complete a move without using a turn.

#### Inspect a result

Each entry in `composition.stages` includes start and end boundaries
and a snapshot of timber. A task records its seat, result, feet and
completion boundary, plus a `focus` value for `probe` or `shot`.
A task still pending has no completion boundary. Use the exact
boundary in `composition.problem` to inspect the first failed stage.

A valid attempt can exit 5. With `--out` the player still saves an
ordinary plan containing the attempted orders. Remaining turns wait.
The audit covers this full replay. Check both `composition.problem`
and `composition.guide_success`. The world can meet its goals even
if an extra assignment failed. Conversely, every assignment may
finish after someone has already lost all warmth. Use
`audit.exposures` and `audit.travel` to locate those losses.
Malformed input exits 2. Existing outputs are never overwritten.

The [planner](../action/src/crossing/compose/path.rs) searches actual
single-axis inputs using the player's grounded sweep. It keeps clipped
steps and drops cached paths after a committed edit. Ties prefer more
travelled steps and then lexicographic world position. The fox uses
its own navigation budget. The composer does not search other job
orders, assign seats or retry failed interactions.

A version 1 brief is limited to 192 KiB and 64 stages. The plan's
normal bounds still apply. A search expands at most 8,192 positions
per route and 65,536 across the whole brief. `search_limit` means
a budget expired. `no_route` means the reachable positions for that
worker and geometry were exhausted. `order_limit` stops before any
part of the row would exceed 512 orders.

Use [the MCP calls](mcp.md#tool-arguments) to do this without a kit.
For the development CLI, `taktvale crossing brief` returns a
`crossing_brief` and its schema. Pipe just the value of
`crossing_brief` to `taktvale crossing compose` on standard input.

### Diagnose a guide or take

Try giving an agent this task.

> Create a project. Delay the last fuel delivery until turn 135.
> Explain the result even if everyone is warm at the end.
> Find the latest delivery that still succeeds. Show me the
> relevant turn and the changed JSON.

1. Set the last order's `tick` to 135. Run `audit --project Outpost`.
   This reads the scene and runs the guide without generating
   geometry or opening a GPU. Use `audit --plan FILE` for the
   simulation alone. Look at `complete`, `success` and `audit.unmet`.
2. Find the first zero on each seat in `audit.exposures`. The
   pulse on turn 134 leaves a loss at boundary 135, before the
   late delivery. Inspect that state with `probe 135 --project Outpost`.
   The report includes the feet, warmth range test, fire state,
   remaining timber, last attempt and last accepted fuel. Raising
   `cost` from 5 to 6 on the original plan instead produces a
   `missing_timber` attempt on turn 106 and the same later loss.
3. With cost 5, test the two adjacent turns. A delivery on 134
   counts before the pulse. On 135 it is too late. A successful
   trace describes only the specified inputs.
4. Compare a saved take with `audit --take FILE`. Only the accepted
   rows count. The 108-turn take above is incomplete even if the
   guide succeeds. Check `audit.checked` against `audit.end`.
   A partial recording can have no outstanding goals yet.

Both audits keep the normal replay digests. `audit.commands` groups
non-idle inputs by seat, action and result, with counts and inclusive
first and last turn indices. Inspect the actual turn to see a contact.
`last_route_issue` reports the last limited or unreachable search,
even if the fox later finds a path. `first_arrival_boundary` is the
first state with arrival recorded. An unsuccessful attempt or a
search limit alone does not imply mission failure.

For a missing arrival, read `audit.travel`. It gives the goal, signed
X and Z displacement from the fox to the goal, and turns left in
the mission. Each turn moves on at most one axis by at most 384
units. `minimum_moves` adds the two absolute distances divided by
384, rounding each up separately. `first_too_late_boundary` marks
the first observed state where even this optimistic count exceeds
the remaining turns. A null value leaves arrival uncertain until
it is observed. Obstacles and path searches can cost extra turns.

The player and development CLI return 0 for a successful audit, 5
for a valid incomplete or unsuccessful run and 2 for an invalid
request. `probe` remains usable on a failed run. The development
CLI accepts plan JSON on standard input for `crossing audit`, or a
whole take for `crossing audit take`. Ask `crossing sample frostbank`
for the starter under `crossing`. The [MCP tools](mcp.md#tool-arguments)
exchange the same JSON without reading the project directory.

### Map the actual routes

Ask an agent to move the goal, run the audit, then show where the fox
first ran out of time. Use `survey` to get the positions as JSON and
optionally share a self-contained SVG. Neither output needs graphics
hardware. These commands use the project and 108-turn take above.

```powershell
$guide = & $Player survey 186 --project Outpost --svg routes.svg | ConvertFrom-Json -Depth 64
$guide.survey.first_too_late
$guide.survey.seats | Select-Object seat, build_in_range, tend_in_range, inside_heat_radius
& $Player survey 108 --take first.json --scene Outpost/scene.json --svg prefix.svg
```

The number is a boundary. B0 shows the initial state and B108 includes
turns 0 through 107. A take accepts only boundaries up to the number
of recorded turns. A validated scene supplies a title. It cannot change
the simulation. Use a new `.svg` path under an existing directory. The
JSON records its byte count and SHA-256. Keep the JSON for the precise
coordinates and full trace digest. A valid survey exits 0 even when a
goal is open or lost. Use `audit` to gate a change on success.

- `survey.fox` and each `survey.seats[].track` start at B0 and add a
  point on every position change. Hold each position up to the next
  change. For waits and turns spent searching, use the boundary numbers.
  All tracks use the actual inputs. A take never plays the rest of the guide.
- `feet` use integer world coordinates. The diagram shows local metres
  from the minimum X and Z of `survey.floor`. Subtract that corner before
  dividing by `units_per_metre`. X increases right and Z increases down.
  The small open circles show starts. Seat tags point to current feet.
  The orange diamond marks the fox and the crosshair marks its goal.
- Faint dashed boxes are planned or removed objects. Check `solids` for
  the current collision set. Dashed reach guides enclose positions from
  which the distance check passes. A filled dot in the table reports
  distance only. Inventory, timing, occupancy and other seats still matter.
  A seat may be within reach of an already harvested tree.
- The gold ring marks the warmth radius. Tending has its own two-metre
  radius. Check `survey.lit` at the displayed boundary. Cold pulses
  happen during turns, after commands. Red rings mark the earliest
  observed travel shortfall and the first zero warmth for each seat.
  At `first_too_late.at.boundary` the optimistic minimum already exceeds
  `turns_left`. Exposure on turn 134 is recorded at B135. Its position
  remains in `first_exposure` even after movement or recovery.

The development CLI accepts a plan on standard input with
`crossing survey TICK` or a take with `crossing survey take TICK`.
Use `crossing survey TICK --sample` for the default crossing. The
[corresponding MCP tools](mcp.md#tool-arguments) return the same
file-free JSON. For long tracks, read all pages before comparing
positions. The dedicated player adds the scene title and handles
optional SVG output locally.

## Carry timber to camp

In [Cedar Run](../action/examples/cedar-run.json), send two foresters
to the fallen log. They must deliver enough timber for a third to
build before the party can light its fire. In the kit, try **Cedar
Run.cmd** or make an editable copy of the [project](../viewer/timber-crossing/CEDAR.md).
These commands run in the extracted folder.

```powershell
$Player = '.\taktvale-crossing.exe'
& $Player init Camp --cedar
& $Player audit --project Camp
& $Player survey 58 --project Camp --svg loads.svg
& $Player probe 58 --project Camp --save trail.json
& $Player shot 58 carry.png --take trail.json --scene Camp/scene.json --focus 1 --distance 2.7 --clean --samples 4
& $Player play --take trail.json --resume --scene Camp/scene.json --save delivery.json
& $Player audit --take delivery.json
```

Use `cedar` to print the built-in plan or `--cedar` to run it with
its [own camera and lighting](../viewer/timber-crossing/cedar.json).
The development CLI prints it with `taktvale crossing sample cedar`.
For MCP, call `taktvale_crossing_sample` with `{"variant":"cedar"}`.
Send the returned plan as `crossing` to the audit and survey tools.

- Add `"hauling":{"depot":[-6144,0,12288]}` to a plan with clear
  floor at that point. Felling puts the harvest in `state.hauling.at_log`.
  Without this rule the harvest still goes directly to shared supplies.
- Tap G or use a one-turn `haul` (code 8). With empty hands, take
  up to four units within two metres of the log. With a load, deliver
  the whole bundle within two metres of the depot. An early pickup
  reports `no_log`, an exhausted pile reports `empty_log` and an
  out-of-range attempt reports `too_far`. Plans without a depot reject
  the input. Each transfer increments the supply revision once.
- `state.hauling.carried` lists the loads in seat order. Only
  `state.supplies.timber` can pay for building and fuel. The usual
  goals still apply. A surplus can stay on the ground or in hand.
- On the map, **Pick** and **Drop** give range and **Load** gives
  quantity. Check `survey.seats[].pickup_in_range` and
  `deposit_in_range` alongside the inventory. The 3D view marks
  the depot in teal. Use `--focus depot` for a closer look.

| Guide tick | Result after the turn |
| --- | --- |
| 8 | Seat 1 fells the tree and leaves eight units at the log. |
| 41 | Seats 1 and 3 take four each. Both still carry them at boundary 58. |
| 78 | Seat 3 delivers four. The shelter costs six. |
| 86 | Seat 1 delivers first. Seat 2 builds on the same turn and leaves two. |
| 96, 178 | Seats 4 and 3 each spend one on fire. The fox arrives at boundary 240 of 248. |

Move the build from tick 86 to 85. The audit now records
`missing_timber` and returns status 5. Inspect boundaries 86 and
87 to see why the later delivery cannot rescue the earlier order.
The built-in successful guide ends with trace
`57435b54c4ca3609c9cd7e8d162c8aff89c224f8ab4dbe2c9e90a02b458b41dd`.

A loopback check exported boundary 58 on Linux. Two installed Windows
players resumed it as host and guest (seat 3) through boundary 87.
Both recordings matched the offline guide. A Linux dedicated host
and four guests then resumed the host take, confirming 644 guest
receipts over 161 turns. All five final files matched the uninterrupted
Windows take byte for byte. Both systems ran on one PC.

[Map a cell transfer](crossing-ownership.md#find-a-transfer) with
`handoff 57 --take trail.json --scene Camp/scene.json --svg transfer.svg`.
The map marks both foresters and the receiving cell. Use
`handoff 0 --project Camp` to locate the first loaded transfer after
changing a route. These commands run on the CPU.

[Save both carriers](timber-field-saves.md) with `world save 58 Camp58 --cedar`.
Use `play --world Camp58 --resume --seat 1 --save mine.json` to
take over, or export just the accepted inputs. A separate branch
can keep your choices alongside the original guide.

[Cross an ownership boundary](crossing-ownership.md) with the two
loads at 58. Use the guide or a saved take, vary the worker schedule
and retry the same transfer after a restart.

## Keep the camp warm

The [Hearth plan](../action/examples/crossing-hearth.json) uses the
same clearing, pathfinding and four seats. There is enough timber for
the shelter and two fires. All four players must avoid exposure, the
party must light the fire at least once and the fox must still reach
its goal. This exercise runs for 180 turns.

Try this task in a coding agent.

> Record the Hearth guide. How long can the second fire be delayed?
> Change only the accepted action at turn 98, then light the fire again
> before anyone reaches zero. Show the first changed outcome, the wood
> balance and the four warmth values at the end.

1. Ask `taktvale_crossing_sample` for `{"variant":"hearth"}`. The CLI
   equivalent is `crossing sample hearth`. Keep the returned `crossing`
   object. Omitting the variant selects the original plan.
2. Pass it to `taktvale_crossing_record` with `tick` set to 98. This is
   the boundary before seat 4 lights the fire again. In
   `taktvale_crossing_extend`, supply the returned `take` and `steps`
   in `crossing_extension`. The first row
   `[null,null,null,"wait"]` skips the second fire. A later row
   `[null,null,null,"tend"]` spends the last piece of timber.
   Intervening and remaining `[null,null,null,null]` rows use the
   guide. Supply 82 rows total to reach the end.
3. Inspect `replay.state.fire` and `replay.success`. Try turns 130
   and 131. Cold is applied after the actions on each pulse, so turn
   130 still works. Turn 131 is too late. The first fall to zero is
   recorded even when a player later recovers.
4. To retune the rule instead, record through turn 180, shorten
   `survival.fuel_ticks` from 60 to 30 in a copy of the plan and
   use `taktvale_crossing_retake`. The first changed command outcome
   at turn 34 has a different `burn_until`. Both recordings have the
   same `input_sha256`.

| Optional `survival` field | Units and bounds |
| --- | --- |
| `hearth` | A clear integer floor point outside the tree, log and shelter. The pit adds no solid. |
| `radius` | Inclusive horizontal distance in 1/4096 m, from 1 to 32,768. Heat is radial and ignores occlusion. |
| `cold_from` | First pulse turn, from zero to one less than the turn count. |
| `pulse_ticks` | Interval between pulses, 1–4,096 turns. |
| `fuel_ticks` | Burn duration per piece, 1–4,096 turns. |
| `warmth_max` | Initial and maximum warmth per seat, 1–255. |

A one-turn `tend` needs survival rules, a built shelter, a cold hearth
within 2 m and one timber. The first eligible seat spends it. Later
seats see `already_lit`. A fire lit at turn T warms players from T
through `T + fuel_ticks - 1`. A purchase updates the supply revision
without invalidating the route. Each pulse adds one to the warmth of
every seat within range of the lit hearth and subtracts one from the
rest, clamped to the configured interval. Inspect `exposed_at` in seat
order. The existing action codes retain their meanings. Code 7 is
`tend`. Plans without survival omit the rule and fire state from
canonical JSON. Existing checkpoints and recordings keep their digests.

In the supplied guide, seats 3 and 4 try to light the fire on turn 34.
Only seat 3 succeeds. Seat 4 moves one step east on turn 48. Remove
that step to leave the seat just outside the warmth radius and observe
exposure on turn 70. The unedited plan finishes with no spare timber
and two warmth points each.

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

## Record and replay a take

A take stores the normalized plan, one row of four accepted actions per
turn and a checkpoint at the final recorded boundary. This lets an
agent replay a human detour after editing the terrain or a recipe.
The original plan and take remain separate inputs. The tools work in
read-only mode and return the new recording inline.

1. Call `taktvale_crossing_record` with `{"tick":7}`. For a custom plan
   add `crossing`. Use zero for an empty take or 180 for the whole
   sample.
2. Pass the returned `take` and `"steps":[["wait",null,null,null]]`
   inside `crossing_extension` to `taktvale_crossing_extend`. Seat 1
   waits while seat 2 fells the tree. Each row lists seats 1–4.
   A null follows that seat's authored order. An explicit action,
   including `wait`, replaces it for that turn. Append 1–128 rows at
   once, within the plan's duration. The recorded rows contain only
   resolved actions.
3. Pass the new take as `crossing_take` with `tick: 7` to
   `taktvale_crossing_playback`. Check the world in `view`, the
   prefix in `replay` and seat 2's claim in `next.frame.commands`.
   At boundary 8, `next` is null. The entire take must validate even
   when inspecting its first turn.
4. To test the recipe, start with the 180-turn take. Copy its plan,
   set `cost` to 6 and clear `orders` in the copy. Pass the original
   take and edited `crossing` inside `crossing_edit` to
   `taktvale_crossing_retake`. The first difference remains at 33.
   The input digest stays the same because the recorded commands
   override the new guide for the entire take.

| CLI operation | Standard input |
| --- | --- |
| `crossing record TICK [--sample]` | Plan, or omit with `--sample` |
| `crossing extend` | Object containing `take` and `steps` |
| `crossing playback TICK` | The `take` value alone |
| `crossing retake` | Object containing `take` and the edited `crossing` |

All four operations exit zero for a valid result, including a partial
recording or a changed outcome. Check `replay.complete` and
`replay.success` separately. Take format 1 allows 384 KiB.
Extensions and edits allow 516 KiB. Keep the original take intact.
The loader checks the schema, replays its commands, compares the
entire checkpoint and restores any pending search. A retake rejects a
plan shorter than the recording. The comparison covers the recorded
prefix only. It compares initial state and turn outcomes, including
AI decisions and resulting state. Check `same_plan` for changes
outside those observations. The trace digest includes plan identity.
The input digest covers the length and four decoded actions per turn
independently of the plan.

To check a nonempty suffix over TCP, write only the returned `take`
value to a new file. For a recording of at least 36 turns, try
`taktvale-party crossing take.json playback player 12` and
`taktvale-party crossing take.json playback dedicated 35`.
Each peer stays connected for the suffix and checks the host's reply.
The lab compares each committed turn to a separate offline replay and
checks the final checkpoint. A failed delivery closes the session.
Restart from a verified take. A take with manual overrides needs
its recorded inputs, so use playback even if it contains a checkpoint.

## Play and photograph a take

On Windows x64, [captures](device-lifetime.md#group-independent-captures)
groups independent `shot` commands, including different guides and cameras.

Use the [startup probe](stage-startup.md) to check the first local frame
with or without early device creation. It never publishes a take.

The [standalone player](../viewer/timber-crossing/Cargo.toml) uses the
[Direct3D 12 stage](native-stage.md) on Windows x64. It reads a plan
or a take directly. The default is the same built-in sample as the
development CLI. The [scene](../viewer/timber-crossing/scene.json) is
separate from the plan. You can change the sun, camera or landscape
seed without rewriting the accepted turns. The opt-in
[material comparison](procedural-materials.md#timber-crossing-comparison)
bakes bark and rock colours into a separate build.

From the repository root, use the pinned compiler and set
`TAKTVALE_DXC` to the absolute path of the trusted Windows SDK x64
`dxc.exe`. The shader compiler is only needed at build time.

```powershell
$Project = 'viewer/timber-crossing/Cargo.toml'
cargo fetch --locked --manifest-path $Project
cargo build --frozen --release --manifest-path $Project
$Target = (cargo metadata --frozen --no-deps --format-version 1 --manifest-path $Project | ConvertFrom-Json).target_directory
$Player = Join-Path $Target 'release/taktvale-crossing.exe'
& $Player play --host player --save session.json
& $Player play --practice --save manual.json
$Dusk = 'viewer/timber-crossing/dusk.json'
& $Player play --hearth --scene $Dusk --host player --save fireside.json
& $Player shot 70 fire.png --hearth --scene $Dusk --focus hearth --distance 4.8 --clean
& $Player shot 74 route.png --path
& $Player shot 154 fox.png --focus fox --distance 3.2 --size 1080 --clean
```

A single-window session starts paused. Space plays, N advances one turn and 1–4
select a seat. Press 0 to follow the input again. Try F with seat 1
and B with seat 4 in practice. See the [controls and recording
instructions](../viewer/examples/playkit/TIMBER-CROSSING.md). The
practice plan has 1,800 turns and no orders. The regular sample has
180 turns. Both support an offline session or the existing local
`player` and `dedicated` loopback roles. One person controls one
seat at a time. These roles do not accept remote users.

- `--cedar` loads the [hauling guide](#carry-timber-to-camp) and uses
  eight turns per second. `probe` and `shot` include `depot_px`.
- `--hearth` loads the second guide. Run `hearth` by itself for the
  editable plan, or pass your copy with `--plan`. Use the
  [dusk scene](../viewer/timber-crossing/dusk.json) for a cooler light
  and 10 turns per second. T adds fuel for the selected seat. P shows
  the planned route and the warmth radius. `probe` and `shot` report
  `hearth_px` and the survival rules for this variant. The graphical
  flame, sparks and light use the recorded turn and the remaining fuel.
- `--take FILE` plays the recorded prefix. Add `--start N` to seek,
  or use `--resume` to continue at the last checkpoint. The latter
  returns to the authored plan for subsequent turns. `--seat 1`
  replaces seat 1's action with live input, including a wait if idle.
- `--save NEW.json` writes only the current attempt on normal exit.
  If a display error interrupts play after a turn, the player tries
  to preserve the accepted prefix and still reports the failure.
  A failed write can leave an incomplete file. The player refuses
  to overwrite an existing output. Use the [host save
  commands](#check-host-traffic-and-recover-a-save) for world recovery.
- `--scene FILE` reads a strict version 1 object up to 16 KiB.
  Angles are in degrees, distances in metres and light colours in
  linear RGB. The accepted size is 320–4096 by 180–4096. Use
  `--size hd`, `1080` or `4k` for a preset. Use `--focus` with
  `camp`, `tree`, `shelter`, `fox`, a seat number or `hearth` in a
  plan with survival rules. The report
  includes the resolved scene. The reported pixel coordinates are
  projections of ground positions and do not test visibility.
- `title` sets the window and overlay label. Use 1–16 ASCII letters,
  digits, spaces or `-+./`, with no leading or trailing space.
  The default is Timber Crossing. The HUD displays upper case.
  The dirt path follows the initial start-to-goal direction. A
  `firebreak` radius of 0–3 metres clears a patch of grass at
  the fire in a survival plan. The default is 0. The path and the
  clearing affect scenery only.
- `lamp_shadow_size` is the width in pixels of each of the six
  [local shadow faces](native-stage.md#local-shadows). Use 0 (the
  default when omitted), 128, 256 or 512. The dusk scene uses 256.
  The lamp moves from the shelter to the fire while it is burning.
- `samples` selects one sample per pixel (the default when omitted)
  or 4× MSAA. `--samples 1` or `--samples 4` overrides the scene in
  either flag order. Camera, accepted inputs and saves are unchanged.
  Use one sample for the smallest memory cost or if the device cannot
  support four. See [coverage and timing](native-stage.md#coverage-and-gpu-intervals).
- `fps` caps redraws. `turns_per_second` paces playback. Both accept
  1–120. The defaults are 30 FPS and 15 turns per second. The player
  advances whole turns, clips a single delay to 1.25 s and excludes
  time spent minimized, suspended or unfocused. Presentation time
  never enters the replay.
- `probe N` builds the presentation and reports JSON without creating
  a graphics device. It also works on Linux. Add `--save NEW.json`
  to export the accepted prefix. `shot N NEW.png` renders one frame,
  reports the uncompressed RGBA digest and includes the latest GPU
  timings. `--debug` requests the D3D12 debug layer. `--warp` selects
  software rendering.

### Direct a campfire scene

[Hollow Watch](../viewer/timber-crossing/watch/README.md) gives the
four foresters separate marks around a fire. Use the standalone
player from the previous section. The extracted kit includes this
project as `Watch`. Choose a new directory when using `init`.

```powershell
& $Player init Camp --watch
& $Player acting-schema
& $Player probe 110 --project Camp --acting Camp/acting.json
& $Player play --project Camp --acting Camp/acting.json --start 110
& $Player shot 172 wave.png --plan Camp/plan.json --scene Camp/portrait.json --acting Camp/acting.json --clean --samples 4
```

Add `--size 4k` to the `shot` command to reproduce the opening image
before it was scaled to 1280 × 720 for this guide.

The local player samples the last two accepted turns when the frame
cap exceeds the turn rate. This adds up to one turn of visual delay
(125 ms at eight turns per second). The follow camera moves with the
same sample. Pausing, stepping, seeking, taking a still or watching a
network party shows the accepted boundary. Cargo, the fire and new
structures change on their boundaries. A forester braces through a
successful chop, the crown tips away and wood chips scatter. The
collision map and the fox route still change on the committed turn.

The [cue sheet](../viewer/timber-crossing/watch/acting.json) controls
presentation. Each peer can use a different sheet and camera. Supply
`--acting` explicitly when playing or inspecting a guide or a take.
A recording keeps the accepted inputs. To repeat a shot, keep its scene,
sheet and camera overrides alongside the recording. Changing the sheet
does not change the plan, the network messages or the replay digest.

```json
{
  "version": 1,
  "cues": [
    { "seat": 1, "start": 160, "end": 205, "fade": 4, "look": "camera", "face": "smile", "gesture": "wave" },
    { "seat": 2, "start": 164, "end": 201, "look": "seat1", "face": "joy", "gesture": "cheer" }
  ]
}
```

- Use at most 64 cues and 32 KiB. `seat` runs from 1 to 4. Give the
  inclusive boundaries `start` and `end` in the original mission, even
  for a partial take. Cues on the same seat must have disjoint intervals.
- `fade` eases in and out over this many turns at each end. Its default
  is four or half the interval rounded down, whichever is smaller.
  Both endpoints have zero weight when the fade is positive. Set it to
  zero to include both at full strength. A single-boundary pose is valid.
- `look` accepts `camera`, `fox`, `hearth`, `depot` or another forester
  (`seat1` through `seat4`). The plan must provide the named landmark.
  The head turns within limits while walking. Idle foresters can pivot
  toward the target.
- `face` accepts `neutral`, `smile`, `joy`, `worry` or `rest`.
  `gesture` accepts `none`, `wave`, `cheer` or `warm`. Omit unused
  fields. Provide at least one target, expression or gesture with
  an effect. Tools and carried wood take priority over gestures.
- Use `probe` to inspect the pose at a boundary on either OS. When
  cues are active, `poses` has four entries in seat order. A null
  slot uses the usual animation. Angles are radians. `yaw` is the
  body angle, `turn` is relative head yaw and `pitch` is positive
  downward. `weight` is the cue blend, `reach` the available arm
  motion and `beat` the gesture phase signal. The player samples
  accepted turns, so looking at the camera depends on the current
  view. Use `audit` or `survey` without presentation cues.

### Choose and capture a storyboard

Run `storyboard` without `--out` on either OS to locate events, evaluate
the cameras and inspect poses without opening a window or graphics
device. Supply a project, plan, take or built-in guide. For a task
brief use `--tasks` to compile and photograph the attempted inputs in
one process. This also locates the first assignment that stopped the
composer, including a task that produced no controller input.

```powershell
$board = & $Player storyboard --tasks Camp/tasks.json --scene Camp/scene.json | ConvertFrom-Json -Depth 64
$board.events
$board.problem
$board.shots | Select-Object title, tick, camera
& $Player storyboard --project Camp --acting Camp/acting.json --shots Camp/shots.json --out Album --samples 4
```

An observation exits 0 even when a job or mission failed. Inspect
`outcome` for `assignment_failed`, `missed_goals`, `partial` or
`complete`. Check `through`, `end`, `unmet` and the full replay digest.
An early take only offers events from the accepted prefix. A rejected
action can precede a successful finish. A task issue belongs to the
brief and cannot be recovered from the compiled plan alone.

Without `--shots` the player suggests views for the opening, the
first occurrence of each available event and the last available
boundary. A command on turn 8 first appears in the state at boundary
9. Locations use the event seat when relevant. Adjust the camera
if scenery hides a subject. Projected pixels can fall outside the
frame and give no occlusion guarantee.

For editorial control, supply a [shot list](../viewer/timber-crossing/watch/shots.json).
This example takes a close-up ten turns after the fire first catches
and a wide shot at a fixed boundary.

```json
{
  "version": 1,
  "shots": [
    {
      "title": "First watch",
      "on": "light",
      "offset": 10,
      "camera": {
        "focus": "seat1",
        "target_offset": [0, 0.5, 0],
        "azimuth": 132,
        "elevation": 22,
        "distance": 3.6,
        "vertical_fov": 36
      }
    },
    { "title": "Across the clearing", "tick": 172 }
  ]
}
```

- The file accepts 1 to 12 shots in 16 KiB. Use a title of 1 to 96
  UTF-8 bytes with no control characters or surrounding whitespace.
  Omit unused fields. Use either `tick` or `on` with an optional
  signed turn `offset`. The player sorts by boundary and preserves
  the listed order at ties.
- Events are `opening`, `fell`, `pickup`, `deposit`, `build`, `light`,
  `arrival`, `rejected` (first refused tool or interaction), `exposure`,
  `too_late` (the travel lower bound exceeds the remaining turns),
  `problem` (task brief only) and `closing`.
- A missing event or out-of-range shot fails before capture. Without a
  camera, fixed shots inherit the scene camera and event shots use the
  suggested view. Use the complete scene camera shape for an override.
  Camera-facing actors follow each shot. Use `--path` to add the route.
- On Windows x64, give `--out` a new directory with an existing parent.
  The exporter shares one offscreen D3D12 stage across all views.
  Shots are clean 1280 × 720 frames at the scene sample count or
  `--samples 1|4`. The exporter writes numbered PNGs, an `overview.png`
  contact sheet for chat and a `board.json` with the per-shot replay
  digests, state, poses, cameras and RGBA hashes. The offline gallery
  `index.html` shows shared timber and per-seat load and warmth
  (seats 1 through 4 when those rules apply). A failed job includes
  the stage and boundary. The gallery is written last. If interrupted, earlier captures may
  remain in the folder. Retry in a fresh directory.

### Connect two views on one PC

Use the [local party protocol](#join-a-local-party) from two Windows
processes. Run the following lines in separate terminals within 30
seconds. Use a free loopback port. The kit provides **Host Hearth.cmd**
and **Join Hearth.cmd** for this example.

```powershell
& $Player host 37831 4 --hearth --scene $Dusk --guide --background-fps 5 --save host.json
& $Player join 37831 4 --hearth --scene $Dusk --guide --background-fps 5 --save guest.json
```

The player host owns seat 1. Invite guest seats with a comma-separated
list after the port, for example `2,3,4`. A host using port 0 reports
its assigned port in the `listening` line. To use a headless host,
replace the first command with the following in a shell which has
`taktvale-party` on the path.

```sh
taktvale-party crossing action/examples/crossing-hearth.json serve dedicated 37831 4 --rate 10 --save host.json
```

This runs at up to ten turns per second. The dedicated process
can also invite seat 1. Match the plan and starting boundary in every
process. Set `--stop N` on the host to stop early. To resume, use
`--take host.json --resume` on every graphical peer with new output
paths and the same port and seat arguments.

Play starts when all invited seats are present. The host scene sets
the pace, up to 30 turns per second. Space toggles local assistance.
With `--guide`, a turn without manual input follows the authored plan.
With manual control, idle turns send a wait. Held actions clear on focus
loss. Each seat has its own camera. Pause, restart, stepping and seat
switching stay with single-window play.

By default a background window receives every row and repaints on
connection or completion. For side-by-side viewing, the two shortcuts
above opt into `--background-fps 5`. This setting accepts 1–10 and
never exceeds the foreground cap. It repaints on a changed view only.
Minimized, suspended and occluded windows do not schedule paints.

Close each window after the run to write its requested take. A
connection error after play starts can also produce a verified prefix,
including the initial boundary when no new row was accepted. Use the host's
take to restart if the peers finished on different boundaries. A
failure to join does not produce a take. Use a trusted PC only.

### Check a party without manual input

Add `--smoke` to both commands for hidden 480 × 270 windows. They
close after the agreed interval. This differs from the original
ten-frame `smoke` command. The display can skip paints while the
worker verifies every turn. Inspect `party`, `session.replay` and
`display.frames`. The first two cover confirmed input. The last
counts actual submissions.

```powershell
cargo test --manifest-path viewer/timber-crossing/Cargo.toml --frozen --release --test party_windows -- --ignored
```

The [Windows test](../viewer/timber-crossing/tests/party_windows.rs)
uses the debug layer, a single-sample host and a four-sample guest.
The guest waits instead of adding fuel at 98. Both save at 104,
reopen the host take and finish at 134. The test compares the take
bytes, input digest and trace against an offline run. Set
`TAKTVALE_CROSSING_WARP=1` to select software rendering.

An additional Windows check ran from 92 to 134 with the two
[orders](#join-a-local-party) for seat 4. A native host with three
headless guests checked 126 receipts. A dedicated host with four
guests, including one native view, checked 168. All processes wrote
the same take. The native view in the unpaced run submitted two
frames while applying all 42 rows. Rendering time never selects
which rows to accept.

### Compare edge coverage

```powershell
& $Player shot 70 fire.png --hearth --scene $Dusk --focus hearth --distance 4.8 --clean --samples 4
& $Player profile 60 24 --hearth --scene $Dusk --samples 1
& $Player profile 60 24 --hearth --scene $Dusk --samples 4
& $Player coverage 70 --hearth --scene $Dusk --focus hearth --distance 4.8
& $Player coverage 154 --focus fox --distance 5.5
```

`profile FIRST COUNT` measures 1–240 consecutive boundaries within
the selected plan or take. Four unreported warm-up frames repeat the
first view. Each measured frame waits for its own submission. Inspect
`frames[].gpu` for pose, sun, lamp, scene, overlay, resolve and total
nanoseconds. The total includes `pose_ns` for the animated parts.
`actor_triangles` counts both posed parts and generated details. Check
`session.replay` for the last measured boundary. Sampling changes
the GPU work. These intervals exclude readback, display and CPU work
and cannot predict a frame rate in a window.

Use `coverage TICK` to compare one and four samples at 1280 × 720
against a 3840 × 2160 single-sample reference. It renders three clean
views without saving images. Ordinary hardware captures retain the
device across all three views and release it before the CPU comparison.
Debug and software runs still open on demand.
`views` identifies each capture and its
RGBA digest. Each 3 × 3 reference block is averaged in linear light.
`coverage.one` and `coverage.four` report errors over all pixels and
over a common subset. This subset contains pixels whose downsampled
linear Rec. 709 luminance differs from any orthogonal neighbour by
at least 0.04. Code errors use the nearest sRGB byte per channel.
An empty subset has a count of zero and null errors.

Before adding local shadows and the new water (revision `de340d6`),
one Windows x64 system with an RTX 4070 Ti gave these mean
absolute channel errors, in sRGB codes. The reference is a spatial
comparison. It cannot establish motion stability or preferred style.

| View | Edge pixels | All, 1× | All, 4× | Edges, 1× | Edges, 4× |
| --- | ---: | ---: | ---: | ---: | ---: |
| Hearth at 70 | 56,891 | 0.771 | 0.337 | 6.272 | 2.576 |
| Fox at 154 | 159,216 | 0.979 | 0.445 | 4.833 | 2.118 |

For the same close Hearth camera, run `profile 60 32` with
`--hearth --scene $Dusk --focus hearth --distance 4.8 --clean` at
720p. The run order for `--samples` was 1, 4, 4, 1, 1, 4. All six
runs agreed on the accepted trace through tick 91. Across the 96
samples per setting, total GPU p50/p95 rose from 0.173/0.199 ms to
0.245/0.274 ms. The median resolve took 0.007 ms. Even the unchanged
sun pass varied across these short runs. Keep the lighter default and
choose four samples for captures or interactive quality checks.

### Check a fire shadow

Copy `dusk.json` and change only `lamp_shadow_size` to 0. Run the
same close camera with both scene paths. At boundary 70, look for
shadows from the foresters, log and grass. Check the light at the
door while the fire is out at 98. `graphics.device.lamp_rebuilds` and
`lamp_reuses` include warm-up frames. An unlit frame does neither.

```powershell
& $Player profile 90 12 --hearth --scene $Dusk --focus hearth --distance 4.8 --clean --debug
& $Player profile 60 24 --hearth --scene $Dusk --focus hearth --distance 4.8 --clean --samples 1
```

On the same GPU, the first run rebuilt the static cache three times
and reused it thirteen times, including four warm-ups. A hidden
window test across both changes of light and two resizes reported
three rebuilds and seven reuses with one and four samples. The debug
layer reported no warnings.

At 720p the timing runs used the second command with one and four
samples. For each setting use face widths 0, 256, 256, 0, 0, 256
and swap 0 with 256 in that sequence for four samples. Each row summarizes 72
frames after warm-up with the same actions and camera, in milliseconds.
Small jobs are sensitive to clock changes. Even the unchanged sun
interval varied between runs. In a preliminary session with the same
camera and no lamp shadows the one-sample median was 0.293 ms. Use
paired results from a single session for tuning.

| Samples | Face | Lamp depth p50 | Lit scene p50 | GPU total p50 | p95 | p99 |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 0 | 0 | 0.074 | 0.182 | 0.210 | 0.218 |
| 1 | 256 | 0.020 | 0.101 | 0.229 | 0.254 | 0.275 |
| 4 | 0 | 0 | 0.121 | 0.250 | 0.274 | 0.305 |
| 4 | 256 | 0.020 | 0.138 | 0.290 | 0.342 | 0.398 |

A preliminary single-sample trial rendered 111,576 immutable triangles
and about 13,000 actor triangles per face. Redrawing both sets cost
0.062 ms median for the six 256-pixel faces (24 frames). Restoring the
static depth and drawing the current actors cost 0.020 ms (28 frames)
with the same single filtered lookup. The table uses the final disk
filter, which adds work to the lit scene. Choose 0 in an older or
lighter scene and 256 at dusk to preserve shadows near the fire.

Repeating `coverage` with the updated water and dusk light gave 5.828
and 2.502 codes across 52,599 Hearth edge pixels at one and four
samples. The fox view gave 4.982 and 2.142 across 151,108 edge pixels.
The sets of edges differ from the earlier exercise.

### Repeat an intervention

```powershell
& $Player smoke --debug --host player --seat 1 --save detour.json
& $Player probe 10 --take detour.json --save copy.json
& $Player smoke --debug --host dedicated --take detour.json --resume
& $Player shot 8 felled.png --take detour.json --focus 1 --distance 4.7
```

The hidden smoke check submits ten frames, resizes and tests
zero-size suspension. It advances one turn per frame until the end of
the input. Seat 1 waits throughout the first run. Seat 2 fells the
tree. Check 30 guest acknowledgements, identical take bytes and 40
guest acknowledgements on the next ten turns after resuming.
The `session.replay` object includes the input and trace digests.

The render world uses the log's horizontal centre as its origin.
Scenery, motion and the optional route overlay are illustrative.
They add no collision or steering. The log has a slightly thicker
silhouette for readability. Read the integer solids and decisions
to inspect the actual rules. The renderer reconstructs motion from
the accepted prefix, including on a seek. The route can include
waypoints already visited.

### Make an offline kit

From the repository root, prepare the
[artifact launcher](artifact-retention.md#project-commands) for the tests
and the package check. The second command prints the retained package path.

```powershell
& $Artifacts run $Scratch cargo crossing-tests local -- cargo test --frozen --release --manifest-path $Project --all-targets
& $Artifacts project $Scratch . playkit timber-crossing --timber-crossing
```

The packager builds the dedicated executable with a static CRT, copies
the JSON files and notices, checks the archive inventory and exercises
the installed player from a path with spaces. The final ZIP and checksum
appear in `dist` only after the checks pass. The packager uses
`init` to create the bundled Frostbank project. It checks that
the installed player can create a separate project with the same
schema, audit result and expected trace. The bundled `Frostbank.svg`
is a static map of the original guide. Packaging compares its bytes
with a new survey from the installed player. The same checks cover
Cedar Run and the in-transit survey in `Cedar.svg`.

The local Windows check used an RTX 4070 Ti. A ten-turn player
intervention at 480 × 270 survived a 513 × 297 resize and zero-size
suspension with no debug warnings. A Linux probe replayed and
re-exported those ten turns byte for byte. Windows replayed the Linux
35- and 180-turn takes byte for byte. Resuming the former on the
dedicated loopback host produced the same input and trace digests
at turn 45 as a fresh run. These checks do not exercise physical
keyboard input, device loss or remote connections.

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

`fell`, `build` and the optional `tend` and `haul` actions each take
one turn. The server considers seats in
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

## Join a local party

Run separate processes on one trusted computer. The host binds only
IPv4 loopback. The guest accepts a port and always connects to the same
machine. This exercise requires no graphics device or shared memory.
No authentication, remote transport, late join or automatic reconnection
is provided.

Build `cargo build --locked --release --manifest-path action/Cargo.toml --bin taktvale-party`.
Put the resulting executable on your path for these examples. From the
repository root, start a host in one terminal.

```sh
taktvale-party crossing action/examples/crossing-hearth.json serve player 0 4 --start 98 --save host.json
```

The host prints and flushes a JSON line with `event` set to `listening`
and the chosen `port`. Zero requests a free port. In a second terminal,
save this array as `late.json`. The guest will wait on the scheduled
refuel and spend the remaining timber on the last safe turn.

```json
[
  {"tick": 98, "action": "wait"},
  {"tick": 130, "action": "tend"}
]
```

Replace PORT with the announced number. Allow up to 30 seconds for all
guests to arrive. When trying this by hand, prepare the files first.

```sh
taktvale-party crossing action/examples/crossing-hearth.json join PORT 4 --start 98 --orders late.json --save guest.json
```

Both commands print a final JSON object. Compare `replay.input_sha256`,
`replay.trace_sha256` and the two new takes. Check the host's
`traffic.receipts` for one confirmation per guest per completed turn.
Use `probe 180 --take host.json` in the player to inspect the result.

- A player host owns seat 1. A dedicated host has no seat. Invite
  one or more distinct guests with a comma-separated list such as
  `2,3,4` or `1,2,3,4` after the port. Each guest joins one seat.
  Unclaimed seats and turns without a local order follow the plan.
- `--orders FILE` replaces only this process's seat. Supply 1–4096
  named orders within 128 KiB, one per tick, in the range from the
  starting boundary up to but excluding the stop. `wait` explicitly
  suppresses a guided action. A dedicated host accepts no orders.
- Choose `--start N` to replay N guided turns first. To continue a
  verified recording, pass the same take in place of the plan and
  `--resume` in every process. The host can limit the session with
  `--stop N` or pace it with `--rate N` for 1–30 turns per second.
  Default runs stop at the mission end and advance as inputs arrive.
- Use a fresh `.json` path for every `--save`. A failure after play
  begins exits nonzero and still attempts to save that peer's accepted
  prefix. Check the resulting file with `Take::read` or the player.
  The host can be one row ahead after a dropped reply. Restart every
  process from the verified **host** take. A killed process or failed
  write can leave no usable file.

### Wire and failure boundaries

The [lobby](../action/src/crossing/lobby/handshake.rs) compares the
seat, plan identity, tick and cumulative trace before starting. A 73-byte
hello starts with `TVL1`. The 79-byte welcome echoes it and adds the
roster, host role and exclusive stop. The listener holds up to eight
incomplete hellos and releases closed seats before starting. The listener
closes when the roster is full.

The [turn exchange](../action/src/crossing/lobby.rs) uses little-endian
fixed fields. A guest sends a tick, zero-based seat and action (6 bytes).
The host orders actions by seat, commits once and sends the tick, all
four codes and trace (40 bytes). Each guest checks the tick and its
action, independently runs the row and verifies the digest before
sending the tick and digest back (36 bytes). These sizes exclude TCP
and IP headers. Digests detect disagreement on trusted input.

The host shares one two-second input budget across seats, followed by
a separate two-second delivery and receipt budget. A fast guest allows
seven seconds for the previous receipts, pacing and the next row. A
failed exchange ends the session. A partial or divergent guest turn
never becomes its restart point. The host retains a committed turn even
if the final receipt was lost.

### Cross-platform replay check

The test used one host process and one process per invited guest.
Each session used loopback on one OS. Transfer only a closed take
between the two sessions.

| Host | Boundaries | Guest seats | Receipts |
| --- | --- | --- | ---: |
| Windows x64 player | 0 to 98 | 2, 3, 4 | 294 |
| Linux x64 dedicated | 98 to 131 | 1, 2, 3, 4 | 132 |
| Linux x64 dedicated | 131 to 180 | 1, 2, 3, 4 | 196 |
| Windows x64 player | 131 to 180 | 2, 3, 4 | 147 |
| Windows x64 player | 0 to 180 | 2, 3, 4 | 540 |

Seat 4 used the two orders above on each run spanning ticks 98 and
130. Both continuations from 131 and the continuous Windows run
produced identical take bytes, including after a player `probe` and
re-export on both systems. The trace ends in
`6d515b49766464017b437b91d51fa0b4c1d3742d9ca13717a2bb6d9e24df935d`.
The tests also cover an interrupted input, lost receipt after purchase,
a divergent reply, delayed submissions and a seat that disconnects
while others are joining. See the [protocol tests](../action/src/crossing/lobby/tests.rs)
and [process tests](../action/tests/crossing_party.rs).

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

For Hearth, Windows x64 and Linux x64 produced matching take bytes at
boundaries 34, 35, 70, 94, 98, 99, 158 and 180. Each side read and
re-exported the other's takes. A Windows disk save at 35 resumed on
Linux, advanced there to 94 and resumed on Windows to the same final
state. Both parts of the turn trace from 30 through 179 matched byte
for byte. Player and dedicated loopback from 35 checked 435 and 580
guest replies. Dedicated playback of a complete take from boundary 34
checked 584. The MCP extension tests cover the one-turn difference
between lighting the fire at 130 and 131. The complete Hearth trace
is `41305cdc886f4966bf775704ad3d7d70feee8a06071832c7d9ee1efac735c1a0`.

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

For a take that replaced seat 1's action at turn 7 with `wait`,
seat 2 felled the tree. The compact 180-turn recording occupied 7,034
bytes. Windows and Linux produced byte-identical JSON for 15 commands
including six boundary inspections, an edited recipe and both host
roles. The player host checked 504 guest replies from boundary 12.
The dedicated host checked 580 from boundary 35. Windows also
replayed takes made on Linux at boundaries 8, 35 and 180, matching
the input and trace digests both offline and with dedicated guests.

The tests inject write failures after a partial write, flush, verification
and replacement. The first three recover the prior save, the last
recovers the new one. These are injected errors on cooperating local
filesystems. Power loss, worker starvation, host migration, remote
transport, paced performance and long-running worlds remain separate
[acceptance checks](engine-targets.md#cross-platform-acceptance-scene).
This 3D recording has executable comparisons only. The 2D proofs do
not extend to its transitions.
