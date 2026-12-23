# Emberford

Four travelers gather supplies, forge equipment, light a hearth, face a creature in its den and carry a seal to a signal tower. Edit the entire expedition in [one JSON file](../action/examples/emberford.json). Run it offline with the action CLI or [local MCP tools](mcp.md). The four seats share a clock, a camp inventory and one instance of the [wildlife simulation](ridgewater.md).

[Play in 3D or capture a report](emberford-player.md) from the same mission or checkpoint. A report can include both exploration and combat.

Start with [Cinder Bend](expedition-projects.md) to design another
expedition. Change its routes, camera shots, wind, events and success
criteria in JSON. A single command rehearses the party and checks the
result without opening a window.

Chain missions into [The Beacon Road](expedition-campaigns.md). A party
can bring home supplies, choose its next route and resume on another host.

## Direct a fight and the return trip

**Cold Signal** is a shorter guide through Emberford. It uses 525
health for the guardian and [four cues](../action/examples/emberford-cues.json).
The normal mission still uses 2,600 health. Each cue replaces one
seat's input for an interval measured from the first input in a
stage. Move the den, change the route or retime the boss, then
compile the brief again. The compiler discovers when the party
actually enters the fight and when it returns to the valley.

```powershell
$brief = (taktvale frontier brief | ConvertFrom-Json).expedition_brief
$base = $brief | ConvertTo-Json -Depth 32 -Compress | taktvale frontier compose | ConvertFrom-Json
$den = $brief.mission.land.sites | Where-Object id -eq crater
$den.at[0] = 91
$changed = $brief | ConvertTo-Json -Depth 32 -Compress | taktvale frontier compose | ConvertFrom-Json
$base.resolved[0]
$changed.resolved[0]
if (!$changed.won) { $changed.error; throw "Review the cues and the route" }
$changed.save.mission | ConvertTo-Json -Depth 32 -Compress | Out-File -NoClobber -Encoding utf8NoBOM guide.json
$changed.save | ConvertTo-Json -Depth 32 -Compress | Out-File -NoClobber -Encoding utf8NoBOM trip.json
$hit = $changed.resolved[0].first_hit.tick
Get-Content -Raw guide.json | taktvale frontier inspect $hit
Get-Content -Raw trip.json | taktvale frontier resume
```

| Expedition input or event | Original den [85, 14] | Moved den [91, 14] |
| --- | ---: | ---: |
| Party enters | 900 | 948 |
| First encounter input | 901 | 949 |
| Seat 0 starts the heavy attack | 939 | 987 |
| Seat 1 starts dodging | 950 | 998 |
| Seat 2 jumps | 961 | 1,009 |
| First crown hit, 42 damage | 964 | 1,012 |
| First input on the return trip | 1,358 | 1,406 |
| Seal delivered | 1,623 | 1,719 |

Use the unwrapped `save.mission` with `frontier play` and
[party hosts](emberford-party.md) or `save` with
[replay and review](emberford-player.md). The
[play kit](play-kit.md) includes the brief, guide and recording
and separate play and watch shortcuts. Once compiled, the guide
uses ordinary absolute controls. If a human delays the party during
play, those inputs stay on the compiled ticks. A recording keeps
the exact mission and inputs that produced it. A new brief cannot
replace the mission inside an old save.

### Write and check a cue

The `frontier brief` response includes the input schema and size
limits. Its `expedition_brief` contains the original mission and
a version 1 `sheet`. The first cue is

```json
{"stage":"encounter","offset":38,"slot":0,"ticks":1,"input":{"x":0,"z":0,"button":"heavy"}}
```

- Use `encounter` or `return`, zero-based seats 0–3, a nonnegative
  offset and a positive duration. The first input follows the event
  that changes stage. An interval may end exactly on that stage's
  final boundary. The encounter includes the post-defeat celebration.
- Use `wait` with any valid axis input for either stage. The encounter
  also accepts `light`, `heavy`, `jump` and `dodge`. The return accepts
  `use` and `eat`. A button is requested on every tick of its interval.
- The original `mission.controls` still apply. The combined limit is
  1,024 spans. Same-seat overlaps, even with identical input, are
  invalid. The request limit is 266,240 bytes. The compact sheet and
  each compact mission, including the generated one, must each fit
  in 131,072 bytes.
- `resolved` follows input order. Each row reports its zero-based
  cue number, stage, seat, anchor and absolute starting tick.
  `first_start` reports the first accepted swing, dodge or takeoff
  in the interval, even if a lethal hit interrupts it on that tick.
  Busy players may never start it. `first_hit`
  follows a swing started in this interval, even after the cue ends.
  Its `tick` and `swing_tick` use the expedition clock. The
  `frontier inspect` combat event's `start` uses the fight clock.
  For interactions check `first_receipt`, including refusals.
  Missing or inapplicable observations are null.
- Read `compiled` separately from `won`. A generated save is returned
  only after the ordinary guide reproduces the command lanes, tick,
  trace and state of the trial. Exit 0 means victory, 3 means frozen
  and 5 means incomplete. A stage never reached produces exit 5 with
  `cue_unreached` and no save. A cue that overshoots the time budget
  or extends past its stage produces exit 2. Check `error.cue`,
  `error.tick`, `error.boundary` and progress when present.

## Change a mission and find the first difference

Build the [action CLI](development.md) and put `taktvale` on the path. The examples use PowerShell 7.

```powershell
taktvale frontier schema
taktvale frontier run --sample
$base = (taktvale frontier sample | ConvertFrom-Json).mission
$edit = (taktvale frontier sample | ConvertFrom-Json).mission
$edit.boss.moves[0].windup = 84
$edit | ConvertTo-Json -Depth 32 -Compress > crossing.json
Get-Content -Raw crossing.json | taktvale frontier run
$pair = @{ expected = $base; observed = $edit }
$diff = $pair | ConvertTo-Json -Depth 32 -Compress | taktvale frontier compare | ConvertFrom-Json
$diff.first
```

An intentional difference returns exit 3. Inspect `first.mission` for the changed field. Check `first.input`, `first.events` and `first.party` independently. Party comparisons include expedition and encounter state at each boundary. A change at input tick T can first affect boundary T + 1. Wildlife contributes to the final state digests. Its individual animals are outside the first-field comparison. The result also includes digests of the inputs and events. Reordering disjoint control spans has no effect after normalization.

In this edit, the first input changes from wait to heavy at tick 997. Stamina first differs at boundary 999 under `/battle/members/2/stamina`. The first event difference is at 998. Inspect the two commands and the stamina change as well as the strikes.

Shift the river and move resources on the edited map. Save the mission object itself.

```powershell
$edit.land.sites[0].at = @(2,17)
$edit.land.props[1].at = @(-3,14)
$edit.land.river_z = 9
$edit.land.hills[2].rise_cm = 1845
$edit | ConvertTo-Json -Depth 32 -Compress > high-water.json
Get-Content -Raw high-water.json | taktvale frontier run
```

Read `progress` for milestone ticks, `remaining` for the next goal and missing timber or stone, and `survey` for site names, coordinates, resource cooldowns, traveler warmth and the next route waypoint. A successful delivery exits 0. Invalid input exits 2. Freezing exits 3. An unfinished expedition at its tick limit or an exhausted navigation budget exits 5. An inspection succeeds if the requested tick can run, regardless of the eventual outcome.

## Check a contact and resume in another process

To keep an expedition’s fixed XYZ anchor and the times when wildlife pauses for combat, [save a placed expedition](world-checkpoint.md).

```powershell
$hit = taktvale frontier inspect 964 --sample | ConvertFrom-Json
$hit.events.combat.strikes
$hit.contacts
$save = (taktvale frontier checkpoint 1263 --sample | ConvertFrom-Json).save
$save | ConvertTo-Json -Depth 32 -Compress > approach.json
Get-Content -Raw approach.json | taktvale frontier resume
```

The sample enters the encounter on tick 900. The first combat input is 901. At expedition tick 964, slot 1 hits the shell for 13. In Cold Signal, slot 0 hits the crown for 42 on the same input. Inspect the previous and following inputs to check the attack window. `before.game` and `after.game` include the valley positions where the party will return. During the fight use `before.battle` and `after.battle` for the local arena positions.

A checkpoint at T contains all admitted inputs **before** T. Store the returned `save` object. Its four text lanes use one character per traveler per tick. Each represents one of nine directions including idle and one of seven buttons. Replay rebuilds the world, including dormant wildlife, from the initial mission. It checks the mission digest, transcript and boundary state before continuing with the remaining script. Verification takes time proportional to the prefix. These are local replay files. For a recoverable local server, seed an [expedition directory](emberford-recovery.md) with this file. The separate [settlement host](settlement-storage.md) tests receipt delivery and idempotent requests.

### Explain a recorded decision

Use an expedition save when a player disputes a hit. Pass the **boundary**
of the displayed pose. The command reads the saved controls, including
manual changes and party input. For example, use the checkpoint above.

```powershell
$why = Get-Content -Raw approach.json | taktvale frontier explain 965 | ConvertFrom-Json
$why.contacts
$why.nearby
$cost = Get-Content -Raw approach.json | taktvale frontier profile 965 | ConvertFrom-Json
$cost.timing
```

Boundary 965 shows the result of input 964, or fight tick 63. Each
`contacts` entry includes the engine's candidate, animation sample,
zone, two spheres and squared distance test. Positions and radii use
4096 units per metre. The candidate's `start` is a fight tick.
`window.start_input` is the expedition input that started the attack.
The authored window runs from `open_input` through the input before
`close_exclusive`. Its scheduled end can extend past the recording.
The zero-based sample counts from the start of the active path and
continues through successive windows.

Read `check.result` first. Out of range takes precedence. Within reach,
an earlier strike in the same window takes precedence over protection.
`earlier_hit` gives the boundary and zone of that strike, if present.
Only a hit spends HP. `hp_removed` accounts for overkill in strike order.
For incoming attacks, `defence[slot]` includes the latest dodge attempt
and the first gate that prevented it. A repeated request can fail while
a previous dodge still protects the player. The end of protection is
exclusive. Recovery and cooldown dates describe individual gates.

Both commands verify the whole save, then replay again using inspection
around the selected input. They require the final state and transcript
to match the ordinary replay. `state` and `trace` are for the selected
boundary. `end_state` and `end_trace` are for `verified_end`.
`nearby` includes up to eight combat inputs on either side, clipped to
the recording. A quiet combat input can have an empty `contacts` list.
A missing boundary, a noncombat input or a corrupt suffix fails the
request. No future input is generated.

`profile` adds a separate `timing` array with at most 17 rows. Each
`inspect_ns` measures one CPU journal inspection, including the step,
check collection and journal append. Input decoding, report building,
GPU work and the ordinary verification pass are outside the interval.
Treat the samples as local diagnostics. Compare the other fields exactly.
For the visible poses and the same sweep against two defensive choices,
see [the counterattack](bellback-stage.md#try-a-different-decision).

### Find a dodge in a recording

Use `frontier evade BOUNDARY SLOT` on a verified save. The boundary follows
the hit. Slots 0 through 3 correspond to P1 through P4. This example uses
the original version 1 movement rules so the input times stay fixed.

```powershell
$mission = (taktvale frontier sample | ConvertFrom-Json).mission
$mission.rules = 1
$tape = ($mission | ConvertTo-Json -Depth 40 -Compress | taktvale --read-only frontier checkpoint 1045 | ConvertFrom-Json).save
$study = $tape | ConvertTo-Json -Depth 40 -Compress | taktvale --read-only frontier evade 1020 3 | ConvertFrom-Json
$study.trials | Select-Object plan, edits, outcome, first_damage_input
if ($null -ne $study.selected) {
    $study.changes
    $study.save | ConvertTo-Json -Depth 40 -Compress | taktvale --read-only frontier explain 1020
}
```

The original sweep removes 24 HP from P4 at input 1019. Protection lasts
16 inputs, so try pressing dodge at each input from 1004 through 1019.
A shorter fight starts at its first combat input. If a swing blocks
the button, test the following edits at the same dodge input.

| Policy | Buttons to change |
| --- | --- |
| `press` | Request the dodge. |
| `lighten` | Replace the heavy attack that blocked it with a light attack. |
| `light_once` | If another swing blocks the lighter version, also release attack from the light swing's scheduled end until the dodge. |
| `hold_fire` | Suppress attack buttons from the blocking swing's start until the dodge. |

The search preserves both movement axes and every other slot's commands.
All players still respond to the new simulation state. It checks at most
64 candidates. The slot must actually dodge the same incoming sample and
take no damage from the proposed edit through the last active input.
An earlier knockout, a miss or a delayed hit cannot stand in for a
successful dodge. Each trial records the gate at the proposed input,
the decision at the original contact and the first damage input if any.

Read `selected` as a zero-based index into `trials`. The winner minimizes
the number of changed buttons among the tested candidates. Ties follow
the policy order above and then prefer the latest dodge. `changes` gives
the exact input indices and button replacements. The ordinary journal
replays the winner and verifies the resulting `save`. Its last boundary
is `original.window.close_exclusive`. Pass that save to `frontier resume`
to explore what scripted teammates do next.

A valid search returns 0 even when no candidate qualifies. A null
`selected` and `save` leave the source unchanged. Check for a truncated
recording before drawing conclusions. At boundary 1020 the example still
needs input evidence through 1044. No extrapolated inputs enter the search.
A corrupt save, an unknown slot or a boundary without a new incoming hit
on that slot returns 2. The [offline player](bellback-stage.md#try-a-different-decision)
can also open a recorded scene and export a local comparison.

## Authoring rules

- Set `format` to 1 for standalone missions and campaign templates. A [campaign departure](expedition-campaigns.md#source-and-save-contract) generates format 2 with a dispatch and initial supplies. Use `rules` 2 for [compound movement](bellback-collision.md), 3 to add [guardian phases](guardian-phases.md), or 1 to reproduce the original traversal. The simulation runs at 60 Hz. Use 1 to 36,000 ticks, 1 to 16 animals per region, a radius from 1 to 4,096 and a 32-bit seed. The upper bound on simulated animal steps is `ticks × 4 × 9 × herd`, limited to 12 million. Mission input is capped at 131,072 bytes. Checkpoints allow the mission cap plus four full lanes and 4,096 envelope bytes. Each comparison accepts two bounded missions and 4,096 envelope bytes.
- Place spawns, hills, props and sites in whole meters on the X,Z plane. Runtime positions use 4,096 units per meter. Heights are signed centimeters. The river winds around `river_z` and repeats every 192 m. `half_width` controls the banks. Hills add or subtract elevation. The den has a flat approach around a 30 m square combat area. Lattice samples interpolate on fixed triangle diagonals. Crossing water halves walking speed and quadruples exposure.
- Put up to 96 solid pine trees, maples, boulders or lanterns in `land.props`. Players sweep X then Z against their footprints with a 38 cm body radius. Players can overlap. Keep spawn points clear. Leave the den and its perimeter free of props. Use up to 48 sites with distinct names of 1 to 24 lowercase ASCII letters, digits or hyphens. Keep sites four meters apart and three meters from props. Include one forge, hearth, den and beacon. Put other sites and props at least 19 m from the den on one axis.
- Give each traveler a route of up to 32 named sites. A deterministic four-neighbor A* search plans around props with separate approaches for the four seats and a shared 32,768 expansion budget. A post is a waypoint. At other destinations the traveler attempts the local interaction until it succeeds. A route can wait on a missing resource or teammate. An empty route leaves the traveler idle in the valley. During the encounter, the existing [combat controllers](bellback.md) take over. Customize `boss` and `weapons` using the same timings and path samples as the encounter.
- Use up to 1,024 non-overlapping overrides per mission, across all seats. Each entry supplies `slot` from 0 to 3, zero-based `tick`, positive duration `ticks` and an `input` like `{"x":1,"z":0,"button":"use"}`. Both axes range from −1 to 1. Buttons are `wait`, `use`, `eat`, `light`, `heavy`, `dodge` and `jump`. Movement applies in both modes. Use and eat apply outdoors. Attack, dodge and jump apply in combat. Inputs replace the entire seat command. Returning to automation resumes the current route and can require steering back to the next waypoint.
- Each valley tick moves all travelers, updates wildlife, applies any chill, then handles actions in slot order. A resource provides two units and regrows after 600 valley ticks. The pack holds 99 per material. Capacity and costs are checked before the transfer. Costs list timber then stone. The party pays once for gear at the forge and once for the fire at the hearth. A simultaneous visitor can complete a route step at an already finished station.
- Every `chill_ticks` valley ticks, warmth drops by one on land or four in water. Within 10 m of a lit hearth it rises by six instead. Eating spends one berry for up to 35 warmth. Bots try to eat at 52 or below. Zero warmth ends the expedition before the action phase. Start the hunt by using the den with gear, fire and all travelers within 1.75 m. The first successful entry ends that action phase.
- During the fight the valley clock stops. The encounter has its own tick, four participant rewards and one shared seal on defeat. After 100 further ticks the party returns to its previous positions. The first successful delivery at the beacon consumes the seal and ends the expedition.

## Local evidence

Under rules 2 the normal mission defeats the guardian on input 3,151,
returns on 3,251 and delivers on 3,517. The following measurements use
rules 1. Select that version to reproduce the older outcomes.

| Input | Result |
| --- | --- |
| Sample | Gear 377, hearth 465, entered 900, defeated 3,424, returned 3,524 and delivered 3,790. One reward per traveler. |
| First wind-up from 66 to 84 | Delivered at 3,844. |
| Same timing plus the high-water edits | Delivered at 4,327. |
| Fire cost changed to five timber and two stone | Missing three timber. First freeze at 4,799. |
| Same shortfall with 400 ticks | Incomplete after crafting gear. |
| Prop on the first resource | Rejected with `site_overlap`. |
| One moving seat over 36,000 ticks, maximum radius and nine animals per region | 70 region crossings, 228 loads, 210 sleeps and 5,832,000 animal steps. No delivery expected. |

Windows x64 and Linux x64 under WSL produced the same release results for all seven cases and the contact at 963. Both platforms and both debug and release builds agreed on the sample, tick 962 and checkpoints at boundaries 0, 465, 901, 1,263, 3,425, 3,525 and 3,791. Each checkpoint crossed in both directions with all four build pairings per direction. All 56 continuations matched the uninterrupted report after removing the restored boundary field. The tests cover local control and replay. The [local party tests](emberford-party.md) cover synchronization and rejoin. The [local storage tests](emberford-recovery.md) cover host process interruption. Formal proofs for these combined rules remain open.
