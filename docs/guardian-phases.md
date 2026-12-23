# Give a guardian a second attack cycle

Set `rules` to 3 on an encounter or expedition mission. Keep the moves
and add a `phases` object to `boss`. The same combat code runs in
[the CLI](bellback.md), [MCP](mcp.md), a player host and a dedicated
server. To try it in a game first, use the High Water variation below.

## Film the change

In a Windows x64 [campaign kit](campaign-kits.md), start in the folder
containing the player. Use a new location for each output.

```powershell
$p = '.\taktvale-bellback.exe'
& $p road new '../High Water' --phases
& $p road check '../High Water'
$last = @('--campaign', '../High Water', '--route', 'wharf,cedars,lighthouse')
& $p @last plan
& $p @last inspect rising-water
& $p @last shot breakwater '../Breakwater.png'
& $p @last clip-plan '../High Water/rising-water.json'
& $p @last clip '../High Water/rising-water.json' '../Waves'
& $p clip-check '../Waves'
```

This creates the [Low Tide starter](campaign-drafts.md) with the
[High Water changes](../viewer/bellback/examples/low-tide/high-water.json)
already applied. The lighthouse mission is the only chapter with new
combat rules. The new scene enables attack indicators. Its two new shots
replace `signal` and `gate`. The draft's three files are yours to edit. To take over a seat, use the
[playable handoff](campaign-drafts.md#hand-off-for-play) with the
High Water paths.

In `campaign.json`, find the mission for `lighthouse`. Its guardian has
1,620 HP. The opening alternates a sweep and a crash. A ripple becomes
available at 1,160 HP. A second change at 540 HP leads with a crash.

| Shot | Event | First visible boundary | HP on selection | Camera boundary |
| --- | --- | ---: | ---: | ---: |
| rising-water | phase_one | 1,607 | 960 | 1,703 |
| breakwater | phase_two | 2,217 | 284 | 2,296 |

These numbers describe the included guide on all three paths to the
lighthouse. The party can reduce HP further between crossing a threshold
and the next selection. Try changing the second threshold to 1,159. The
guide crosses both before the next attack. Inspect `plan` again.
`rising-water` now reports `missing_event` and `breakwater` moves to 1,686.
Choose a new camera offset in `scene.json` if you retime a move.

## Try the standalone encounter

The CLI's Bellback sample has 2,600 HP. With a built `taktvale` on PATH,
prepare the following change in PowerShell and pipe it to the CLI. You
can also pass the resulting encounter object to `taktvale_hunt_run` and
`taktvale_hunt_inspect`.

```powershell
$hunt = (taktvale hunt sample | ConvertFrom-Json).encounter
$hunt.rules = 3
$plan = @'
{
  "opening": [0, 1],
  "shifts": [
    {"at_hp": 1800, "cycle": [2, 0, 1]},
    {"at_hp": 800, "cycle": [1, 2, 1]}
  ]
}
'@ | ConvertFrom-Json
$hunt.boss | Add-Member -NotePropertyName phases -NotePropertyValue $plan
$edited = $hunt | ConvertTo-Json -Depth 32 -Compress
$edited | taktvale hunt run
$edited | taktvale hunt inspect 657
$edited | taktvale hunt profile
```

Look at `summary.phases`. Each reached phase has its first input,
round, entry HP, opening move slot and counts per move slot across all
rounds. Slots in the eight-element count array start at zero. Inspect an
input to see the active `move` and `after.boss.rotation`. In the example
the first ripple begins on input 657 with 1,719 HP. The final cycle
begins on input 1,550 with 741 HP. Defeat is recorded on input 2,216.

## Contract

- Use one opening cycle and one to four shifts. Each cycle contains 1–16
  zero-based indices into the existing `moves` array. Repeating an index
  repeats the move. Each cycle wraps independently.
- Use strictly decreasing whole HP values from 1 to `health - 1`.
  A missing plan under rules 3 or a plan under rules 1 or 2 returns
  `hunt_phase_rules`. Check `invalid_phase_thresholds` for lengths and
  ordering, and `invalid_move_cycle` for empty, oversized or out-of-range
  slot lists. JSON decoding rejects null plans and unknown fields.
- At the start of a cast, check HP **before** that input's contacts.
  Choose the last shift whose threshold is at least the remaining HP.
  Use the opening if no threshold matches. Go straight to the first
  move of the selected cycle on entry. Reset on the next round.
- The committed move determines direction, mark, wind-up, contact
  geometry and recovery. Even a hit on the selection input cannot
  retarget the cast. Defeat still ends combat. The next selection waits
  for recovery, the usual approach interval and a standing target.
- `boss.pattern` counts started casts. Under rules 3 `cast.index` is the
  selected move slot. Under rules 1 and 2 it is the original cast
  ordinal, reduced modulo the move count on lookup. `boss.rotation`
  appears after the first rules 3 selection. It records the phase
  (zero for the opening), its first encounter input `since`, HP at that
  point and the zero-based turn within that phase.
- The player exposes local expedition boundaries in
  `take.boundaries.phases`. The four event names are `phase_one`,
  `phase_two`, `phase_three` and `phase_four`. A shot anchors to the
  boundary **after** the first input of the new wind-up. It follows the
  phase even if an edit changes the selected move. A glow or a camera
  cut cannot advance the simulation.
- Rules 3 use the [compound movement](bellback-collision.md) of rules 2.
  Existing scripts, saves and recordings keep their rules and canonical
  bytes. The phase plan participates in the mission identity. A changed
  plan needs a new recording. The new rules are covered by replay tests
  and have no associated formal proof.

## Reproduce the host and save checks

Start with [Emberford](../action/examples/emberford.json), set `rules`
to 3 and paste the standalone plan above into `boss.phases`. Keep the
rest of the mission unchanged. Save the result as `mission.json` and
choose unused output directories.

```sh
taktvale-party frontier lab player 4 hosted --mission mission.json
taktvale-party frontier lab dedicated 4 server --mission mission.json
taktvale-party frontier lab dedicated 4 gap --gap 3 1520 2510 --mission mission.json
taktvale frontier inspect 1558 < mission.json
taktvale frontier inspect 2451 < mission.json
```

Compare the `save.json` files. In the accelerated loopback lab on Windows
x64 and Linux x64 the two host modes and the disconnect trial all ended
on boundary 3,522 with the same file. Guest 3 caught up on 990 inputs.
For the saved-game check, [take and resume checkpoints](emberford.md#check-a-contact-and-resume-in-another-process)
at 1,558, 1,559, 1,628, 2,451, 2,452 and 2,527. The CLI responses matched
byte for byte across both builds. Each of the six saves from each OS
reproduced the uninterrupted result on the other OS. These tests used
one physical machine. Timing and transport reports vary across runs.
