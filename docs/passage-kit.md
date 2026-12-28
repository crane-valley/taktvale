# From a village to a hunt and back

Unzip the entire Windows x64 kit into a new writable folder. Start
with `Start.cmd`. At the chapter board, use the left and right arrows
to pick a destination, **G** to follow the guide or **Enter** to play.
Use Escape to save and leave. Run Start again to continue.

After a victory, return to the board. Sail again if there is another
chapter. Once the route ends, leave the board with Escape. The game
checks your deliveries, moves the final supplies into storage and
opens your village. Start now opens that same village, including any
construction since the return.

In **Copper Wake**, the first leg repairs a ferry. The grove pays in
timber and the cliff pays in stone. To see a finished route right away,
open a numbered guide map in a browser, then run the matching
`Guide 1.cmd` or `Guide 2.cmd`. Each guide has its own save and jumps
straight to the returned village. The kit includes up to four guides
in the order of the routes in the plan.

## Sail together

Use the same folder on **one trusted PC**. The expedition and village
each use IPv4 loopback. Keep the ports local. There is no remote sign-in
or ownership protection.

1. Run `Crew 1.cmd` for the grove or `Crew 2.cmd` for the cliff. Each
   number matches a guide map. Choose the total crew size, including
   the host. The host plays the first traveler.
2. Once the host is listening, run `Sailor 2.cmd` on the same machine.
   For a larger group open the other invited seats in order. Each seat
   gets a window. Only one has keyboard focus. Use **G** to let the
   guide take over. The network keeps ticking in the background.
3. The trip starts when all invited seats arrive. A session covers
   one chapter. Start the same Crew launcher and guests again to sail
   the next leg or resume a held chapter. You can change the number
   of seats or continue alone with Start. All three entry points use
   `Voyage`. A different route must agree with the completed chapters
   and any active leg.
4. At the end of the route, the host checks the return and opens the
   shared village. Once it opens, start the Sailor launchers again to
   join as builders. Return later through Host or the Crew launcher.

The host waits up to two minutes for the initial party. The guide fills
unassigned seats and covers a disconnected guest. Reopen the same Sailor
after the host detects the departure. It verifies the missing inputs.
Do not close the host to restart a guest.

### Headless crew

The commands below need no window. A drill starts four local participants
with independent records. It checks their inputs, saves and final
receipts. The same route can be reused for each leg.

```powershell
$game = '.\taktvale-bellback.exe'
& $game road passage --port Port Convoy --status
& $game road passage --port Port Convoy --drill ferry,cliff --until 59
& $game road passage --port Port Convoy --drill ferry,cliff
& $game road passage --port Port Convoy --drill ferry,cliff
```

For independent processes, start the host in one terminal and run the
other two commands in a second terminal. Wait for the host's
`listening` event before starting the guest. `--status` reads the last
closed campaign and current invitation. It also works on a fresh path
without creating a save.

```powershell
.\taktvale-bellback.exe road passage --port Port Pair --host ferry 2 --guide --until 59 --fast
.\taktvale-bellback.exe road passage --port Port Pair --status
.\taktvale-bellback.exe road passage --port Port Pair --join 1 --guide
```

- The CLI counts the host as seat 0. Guest slots start at 1. Each side
  can use a window, `--guide` or `--orders FILE` with that seat's inputs.
  A drill accepts up to four distinct `--orders FILE` pairs. A seat
  plan ends with `"finish": "party"`.
- Give `--host` or `--drill` the next chapter or a comma-separated
  route from the first chapter. Both run one leg per invocation.
  A host needs a seat count from 2 to 4. Put an optional `--until N`
  after the controls. Guests inherit the host's stop unless they choose
  an earlier one. Only a headless host takes the final `--fast` flag.
- The host opens a temporary local port. The invitation binds the
  exact game file, last campaign head and held checkpoint. The host
  keeps a file lock while serving. A stale invitation alone cannot
  admit a guest. A lobby describes the starting point, even for a late
  guest. Check `party.joined` for the actual boundary.
- Each guest writes a separate `Guest-*` folder in the current trip.
  Its `home` stays null. Only the host closes the shared trip and can
  publish cargo. Check `party.traffic` for dropped seats, replacement
  inputs and final receipts. A guide or an absent seat can still earn
  rewards. Use a drill when all four must confirm the run.

## Build at home

With either Copper Wake ending, try building a cabin from the pier's
stock. Walk close to the storehouse with WASD. Use **Q** to target it,
**Tab** to choose boards and **R** twice to take two. Take two stone
the same way. Find an open patch, rotate the camera with right drag to
aim and press **N**. Use **H** to check recipes and Escape to close.

| Keys | Village action |
| --- | --- |
| 1 through 4 | Choose a local builder in solo play |
| Q, E, F | Switch target, harvest, eat fruit |
| Tab, T, R | Switch item, give one, take one |
| B, X | Make a board or an axe |
| G, V, N | Build a hearth, storehouse or cabin |
| C, mouse wheel | Switch view, change distance |

For a shared village on one PC, exit Start and use `Host.cmd`. It
shares the main voyage. Once the village opens, run `Builder 2.cmd`,
`Builder 3.cmd` and `Builder 4.cmd` for local clients as needed.
The host owns storage. Start and Host use one traveler and three
scripted allies for any remaining chapters. Choose a Crew launcher
for a shared departure. The village listens on `127.0.0.1:42730`.

### Rebuild the pier from a saved ending

The standard Copper Wake kit includes two more projects and a camera
plan. Close the village player first. After Guide 2 has returned,
the following PowerShell commands build a lodge and three fires in
new folders, then photograph the result. Use fresh output names.

```powershell
function Add-VillageProject($world, $file, $destination) {
    $plan = .\taktvale-camp.exe extend $world $file | ConvertFrom-Json
    if ($LASTEXITCODE) { throw "Review $file against $world" }
    .\taktvale-camp.exe extend $world $file --publish $plan.preview_id $destination
    if ($LASTEXITCODE) { throw 'Check the preview and choose a new destination' }
}
Add-VillageProject 'Guide 2/Home/Village' Source/quay-lodge.json Lodge
Add-VillageProject Lodge Source/quay-fires.json Feast
.\taktvale-alder.exe --fps 30 --light dusk --clean saved Feast Album Source/quay.json
.\taktvale-alder.exe --fps 30 --light dusk resume Feast
```

Try the same lodge on Guide 1. Its pier runs out of stone before the
first extra fire. Inspect the shortage on stderr. The preview leaves
the original stock unchanged. Custom kits can supply their own
extension files and use the same commands.

## Leave again from your own village

Finish Copper Wake through Start or Crew. Close the village and run
`Second voyage.cmd`. **The Kiln Tide** starts at the pier in your
current save. Keep at least three timber and two fruit in storage.
Cross Bent Hook to fire a kiln, then choose an orchard or the salt pan.
The orchard brings fruit home sooner. The salt pan has stone for more
hearths.

The first launch makes `TidePort`. Continue through the same launcher.
The new voyage uses `Tide` and eventually opens `Tide/Home/Village`.
Start still opens the first village. These copies can change independently.
The numbered guides use their own saves. They do not unlock a second
departure from Start.

To host the second voyage with guests, first prepare the new port with
the launcher and leave the board. Run the [headless crew](#headless-crew)
commands with `TidePort` and `Tide` in place of `Port` and `Pair`. Use
`kiln` for the first chapter, then `orchard` or `scree`. Omit
`--guide`, `--until` and `--fast` for window controls.

### Choose a route for a building project

Run `Guide 1.cmd` once and close the village. Keep the PowerShell
function `Add-VillageProject` from the previous example. The first
command builds the lodge and uses the last two stone. The next steps
test a second expedition against the fires before creating a new port.

```powershell
$game = '.\taktvale-bellback.exe'
Add-VillageProject 'Guide 1/Home/Village' Source/quay-lodge.json Wood
$trip = @('road', 'refit', 'Wood', '10000', 'Source/kiln-tide.json',
          '--scene', 'Source/kiln-scene.json', '--goal', 'Source/quay-fires.json')
$plan = & $game @trip | ConvertFrom-Json
if ($LASTEXITCODE) { throw 'Check the load and the building plan' }
$plan.paths | Select-Object path, world_tick, goal
& $game @trip --publish $plan.preview_id StonePort
if ($LASTEXITCODE) { throw 'Preview again and use a new destination' }
& $game road passage --port StonePort Run --guide $plan.recommended
if ($LASTEXITCODE) { throw 'Check the returned cargo' }
Add-VillageProject Run/Home/Village Source/quay-fires.json Bonfire
.\taktvale-alder.exe --fps 30 --light dusk resume Bonfire
```

After the orchard, the second hearth lacks one stone. After the salt
pan, all three fit. The guided return and the 26 construction inputs
leave six timber, one stone and six fruit in storage. Try changing
the orchard's bounty to four stone and preview again. Both routes
should now work. The earlier arrival wins.

Bent Hook has two beacons of progress. The forge sets the mill turning.
The campfire lights the tower across the river. Capture the guided
chapter from the port you just made, even after the party has returned.
Use a fresh PNG name for each shot.

```powershell
$id = (Get-Content -Raw StonePort/game.id).Trim()
& $game --game StonePort/game.tvg $id --route kiln sight-check Source/kiln-sight.json
if ($LASTEXITCODE) { throw 'Review the shot report' }
& $game --game StonePort/game.tvg $id --route kiln shot current Crossing.png
& $game --game StonePort/game.tvg $id --route kiln shot stones Beacon.png
```

The first command after loading the ID checks the windmill, four
travelers and lighthouse without opening a window. Adjust the offsets
and minimum visible points in `Source/kiln-sight.json`. Use
`sight-check Source/kiln-sight.json --fit Framed.json` to export a
new scene after all requested views pass.

To change the light or the cameras, edit `Source/kiln-scene.json`
and repeat the preview and publish steps with a new port name.
The previous game file keeps the original view.

To resume a guide on the second leg, use the remaining chapters only.
For example, pause in the salt pan in a fresh save. The board reports
`held_at` 2071 and selects `scree`. Passing `kiln,scree` a second time
would ask for a chapter the crew already completed.

```powershell
& $game road passage --port StonePort Rest --guide kiln,scree --stop 2071
$pause = & $game road passage --port StonePort Rest --status | ConvertFrom-Json
$pause.board
& $game road passage --port StonePort Rest --guide $pause.board.selected
```

## Try a change

In `Source`, `settlement.json`, `route.json` and `scene.json` describe
the settlement, the first hunt and its presentation. In Copper Wake change the grove bounty
in `route.json` from eight timber to ten. Run `Try edits.cmd`.
It checks the guided routes and starts a fresh copy. Use the new
`Edit-*/Resume.cmd` to continue that copy. The original Start and
numbered guides keep using the shipped game. Keep the name of the
storehouse in `settlement.json` stable or use the command line to
select another one.

The following commands work from the extracted Copper Wake folder.
Use fresh output names. A custom kit can use another storehouse name
and route. See `passage` in `kit.json`.

```powershell
.\taktvale-bellback.exe road outfit Source/settlement.json pier Source/route.json MyPort --scene Source/scene.json
.\taktvale-bellback.exe road passage --port MyPort MyVoyage --guide ferry --stop 59
.\taktvale-bellback.exe road passage --port MyPort MyVoyage --guide ferry,grove
.\taktvale-camp.exe inspect MyVoyage/Home/Village
.\taktvale-alder.exe --fps 30 --light dusk resume MyVoyage/Home/Village
```

Without control flags, passage opens an interactive expedition on Windows
until you finish. It then returns a JSON receipt. The launchers run the
village player after this step. For a short D3D12 validation, replace
`--guide` with `--tour`. Both flags take a comma-separated route from
the current choice, including a paused chapter. A stop applies to the
last named chapter. A failed guided attempt exits with code 3. Invalid
requests exit with code 2.

## What to keep

- Keep the full save folder. It contains a frozen `Quay`, numbered
  `Trips`, a campaign ID and eventually `Home`. The newest trip with a
  close marker must verify. A partial trip without one is skipped.
- Only one host or solo session can sail from this folder at once. Departure uses a
  private copy of the template. The template and any separately hosted
  copy can continue to exist independently.
- Passage replays the completed route, stages the village with its
  receipt, then renames the folder to `Home`. After an interrupted
  return, reopen the voyage. You can recover the last closed victory
  without playing it again. Unfinished `.voyage-*` folders are ignored.
  Keep backups before moving or repairing a save.
- `Home/cargo.json` records the exchange. Its `next_tip` stays fixed as
  the live village advances. Reopening verifies that receipt against
  the closed journey. Keep `Home/Village` paired with it. The game does
  not authenticate files or prove ancestry after later construction.
- `road outfit` keeps the initial host in `Origin` for inspection.
  A successful port needs only `game.tvg`, `game.id` and `village.tvc`.
  The guide checks capacity for the recorded paths. Manual play can
  return other quantities. A return that does not fit is refused.
- Use only trusted files. For a game ID obtained independently, use
  `road passage GAME.tvg ID SEED.tvc SAVE`. The short `--port` form
  reads the ID beside the game. The template is used on first start.
