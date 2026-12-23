# Design a guardian for two roads

In [The Last Bell](../action/examples/the-last-bell.json), the party finds a
broken rope and chooses which bell to ring. The tide bell and the foundry
share a guardian called `bronze-tide`. Its two sweeps look related, but the
long arc warns the player for 72 ticks and the backhand for just 21.
Change either attack in one place to tune both fights.

## Playtest a change

Use a recent campaign book kit in a writable Windows folder. The outline, trial and
atlas commands work headlessly. Choose unused output names.

```powershell
$tool = '.\taktvale-expedition.exe'
& $tool book hunt Bell.json
if ($LASTEXITCODE) { throw "Choose a fresh plan file" }
# Edit encounters[0].moves[2].windup in Bell.json.
$test = & $tool book trial Bell.json Bell.tvb | ConvertFrom-Json
if ($LASTEXITCODE -notin 0,3) { throw "Check the outline and output path" }
$tide = $test.trials | Where-Object id -eq tide
$tide.attacks | Format-Table id, first_cast, first_active, first_hit
& $tool book atlas Bell.tvb $test.file_blake3_256 rope,tide Tide.html
```

The trial keeps a valid book even on a loss. Inspect `paths[].issue` if a
chapter is missing. A party that runs out of supplies or fails an earlier
delivery cannot depart. Use `book compose Bell.json Project.json` to
export the full project only after every path succeeds.

From an [MCP client](mcp.md), request
`taktvale_frontier_campaign_outline` and pass its `hunt_outline` as
`campaign_outline` to `taktvale_frontier_campaign_compose`. Follow the
same steps as for a [valley](campaign-authoring.md#lay-out-a-valley).
Use `"detail":"project"` for the expanded project. You can combine
custom valleys and encounters in one outline.

### Find the right frame

Read `trials[].attacks` for each chapter using a named encounter. The
boundary counts completed local inputs from departure at 60 Hz. Do not
add the preceding chapter, travel time or an extra tick. The three
columns show when a move first starts, first becomes active and first
lands on any player. They may describe different casts. A missing event
is `null`. A miss or dodge does not count as a hit.

With the original outline on the `rope,tide` route, the guide produces
these boundaries in `tide`.

| Attack | Starts | Active | Lands |
| --- | ---: | ---: | ---: |
| toll | 1178 | 1244 | 1246 |
| long-arc | 1343 | 1415 | 1428 |
| echo | 1551 | 1593 | 1606 |
| backhand | 1722 | 1743 | 1749 |

For a D3D12 still, copy the [matching scene](../viewer/bellback/examples/last-bell.json)
to `BellScene.json` or use `trail.json` in The Last Bell kit. Select a new
boundary after an edit. A manual party can take a different path.

```powershell
$player = '.\taktvale-bellback.exe'
$hit = ($tide.attacks | Where-Object id -eq backhand).first_hit
if ($null -ne $hit) {
    & $player --book Bell.tvb $test.file_blake3_256 --scene BellScene.json --route rope,tide shot $hit Hit.png
}
```

`casts_by_phase` counts starts in the opening and the four possible
later phases, in that order. `hits_by_seat` counts accepted strikes
against players one through four. Each row also carries the zero-based
compiled move `slot`. Review long cycles for moves the guide never sees.

### Keep the camera on one move

In the matching scene, replace the numeric boundary with `backhand` or
`reel` to frame the first player struck by the return sweep. The
`reel` camera tracks that same player five ticks after the strike.
Swap `rope,tide` for `rope,kiln` and the same shot follows the foundry
fight. Check `plan` before shooting.

```json
{
  "id": "reel",
  "event": {"guardian": {"slot": 2, "kind": "sweep", "when": "hit"}},
  "shift": 5,
  "camera": {"focus": "event", "azimuth": -18, "elevation": 8, "distance": 5.4, "height": 1.2, "fov": 42}
}
```

Choose `cast`, `active` or `hit` for `when`. Only `hit` supplies a player
for event focus. On simultaneous strikes the first recorded target
wins. The slot is zero-based. Use the compiled move order. The player
checks the kind as well as the slot. A missing match leaves the shot
unavailable. After reordering two moves of the same kind, update these
slots from the new trial. Older scenes with string events still work.
This scene needs a player that understands guardian events.

With [portable games](portable-games.md), build the scene and the
outline together. The result reports the same attack boundaries.

```powershell
$game = & $player road build Bell.json Bell.tvg --scene BellScene.json | ConvertFrom-Json
if ($LASTEXITCODE) { throw "Check the scene, outline and all routes" }
$bundle = @('--game', 'Bell.tvg', $game.game.file_blake3_256)
& $player @bundle --route rope,tide plan
& $player @bundle --route rope,tide shot reel Reaction.png
```

## Edit the encounter

Choose a unique `id` for each entry of `encounters` and use it in at
least one chapter's `encounter`. Use the same short identifiers as for
chapters. Reserve the four catalog names for `base`. The base supplies
attack and weapon defaults, the approach interval and the movement
speed. The chapter chooses the map and can override starting `health`.
All times below are integer simulation ticks.

- Define one to eight `moves` in slot order. Each needs a local `id`
  and a `kind` of `sweep`, `crash` or `ripple` available in the base.
  Each starts from the first matching move in that base. Override
  `windup` and `recovery` (1–600), `active` (2–120), `damage` (1–100),
  `reach_cm` (1–1200) or `radius_cm` (1–300). A crash clamps its mark to
  the reach. A ripple expands to the reach. A sweep arcs at that distance.
- Choose `approach` (1–600) and `pace` (0–384 in 1/4096 metre per tick)
  to tune the interval and movement between casts.
- Omit `phases` to repeat the list in order under rules 2. For rules 3
  supply `phases.opening` and one to four `shifts`, each with `at_hp`
  and a `cycle`. Each cycle contains one to sixteen local move IDs.
  Repeats are allowed. Use every move at least once across the cycles.
  Thresholds must descend from below the starting HP of **each** chapter
  down to at least 1. A threshold takes effect at the next selection.
  The guardian can skip a phase. Leave chapter-level `shift` to catalog
  encounters.
- Use `light` or `heavy` to adjust a player attack. Override `windup` and
  `recovery` (1–180), `damage` and stamina `cost` (1–100), or `radius_cm`
  (1–200). Supply 1–64 samples in `path_cm`, one per active tick. Each
  is `[window, side, up, forward]` in the attacker's aim frame. Side ranges
  from −400 to 400 cm, up and forward from 0 to 600 cm. A window starts
  at 1, holds or advances by one, and cannot exceed 8. One swing can hit
  once per window. The compiler rounds centimetres to the nearest
  simulation unit, with ties away from zero.

The outline compiler resolves names to the existing move slots before
cooking. Keep the outline for further edits and named diagnostics.
Renaming a move and its references preserves the resolved campaign and
its saves. Changing the move's timing changes the campaign ID. Old
projects, saves and combat rules keep their existing formats.
