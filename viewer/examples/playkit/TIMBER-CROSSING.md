# Timber Crossing

Help four foresters guide a fox across a clearing. This portable Windows x64
demo uses Direct3D 12. Extract the whole archive to a writable folder.
Keep an untouched copy if you plan to edit the JSON files.

- **Start.cmd** opens the guided crossing on pause. Press Space to play.
  Press P to see the last planned route. A local player host checks three
  simulated guests on loopback. No other computer joins this session.
- **Hearth.cmd** starts a second guide at dusk. Keep all four foresters
  warm until the fox gets home and the last cold pulse passes. Press P
  for the warmth radius. Press T near the pit after construction to
  spend one spare timber when the fire is out. The guide lights it
  twice. Exit with Esc to write a new `Hearth-*.json` here.
- **Frostbank.cmd** opens a new project at the river bend. Pass the
  work from one seat to the next. Fell on turn 8, build on 24 and
  keep everyone warm by lighting the fire on 30 and 106. Exit with
  Esc to save a new `Relay-*.json` in this folder.
- **Frostbank.svg** shows the original routes and the final camp.
  Open it in a browser without starting a game. Regenerate a new
  map after editing the project with the command below.
- **Cedar Run.cmd** opens a new hauling mission. After felling,
  pick up a bundle with G at the log. Use G again at the teal
  depot. Watch the two carriers deliver eight units in time to
  build and light the fire. Press Esc to save a new `Cedar-*.json`.
- **Resume Cedar.cmd** starts at turn 58 with both bundles in transit.
  You control the first carrier. To follow the guide while paused,
  tap W eight times, A twenty times, then G to deliver at the teal
  depot. Press 0 to return control to the guide. Esc saves a new
  `Delivery-*.json` and leaves `Cedar58` intact.
- **Team Photo.cmd** photographs all four foresters at that save.
  Change `TeamCamera.json` to reframe the picture.
- **Cedar.svg** shows the guide with both bundles in transit.
  **Carry Photo.cmd** takes a close-up of that moment with 4× MSAA
  and writes a new `Timber-*.png`.
- **Handoff.svg** shows the same two foresters crossing into the
  depot cell. The highlighted rows show the previous and new cell
  coordinates, generations and timber IDs.
- **Watch Team.cmd** plays a guide generated from seven assignments
  in `Tasks.json`. To change the jobs, follow the instructions below.
- **Hollow Watch.cmd** opens a campfire scene on pause at turn 110.
  Press Space and watch the red forester wave and the blue one cheer.
  Use Esc to save a new `Watch-*.json` with the accepted turns.
  **Wave Photo.cmd** writes a close-up to a new `Wave-*.png`.
  To direct a retake, follow `Watch/README.md`. Edit the four movement
  targets in `Watch/tasks.json` or change the expressions in
  `Watch/acting.json`. Use `Watch.svg` to see the original positions.
- **Storyboard.cmd** captures six scenes from Hollow Watch. Open
  `index.html` in the new `Storyboard-*` folder to see all six
  and select a frame. Share `overview.png` or the full-size pictures.
  `board.json` records the state and camera for each shot.
- **Practice.cmd** gives you the red forester and no scripted orders.
  Try F to fell the fir, 4 to select the purple forester, then B to build.
  Press Space to watch the fox detour. Exit with Esc to write a new
  `Take-*.json` here. This exercise uses the built-in clearing.
- **Photo.cmd** captures the route at tick 74 in a new `Route-*.png`.
- **Hearth Photo.cmd** writes a new `Glow-*.png` with 4× MSAA.
  Leave `samples` at 1 in the scene files for lighter interactive play.
  Set it to 4 to smooth outlines in play on compatible hardware.
  The fire and door lantern cast shadows at dusk. Set
  `lamp_shadow_size` to 0 in a copy of `dusk.json` for a lighter view.
  Use 128, 256 or 512 to select the resolution of each face.

All Hearth shortcuts use `hearth.json` and `dusk.json`. Start and Photo
use `crossing.json` and `scene.json`. Practice uses `scene.json`.

## Play together on this PC

Open **Host Hearth.cmd** and **Join Hearth.cmd** within 30 seconds.
These are two local processes on loopback port 37831. The host owns
the red forester (1) and the guest owns the purple forester (4).
The guide supplies seats 2 and 3. Resize or tile the windows to
watch both views. Each camera and overlay is independent.

Play starts when both processes are ready. Both start with assistance.
An idle assisted seat follows its orders. Press Space to switch your
seat to manual control. Now an idle seat waits. Try switching the
guest to manual after tick 60 and pressing T when the fire goes out.
Restore the fire before the cold timer runs out.

The background window releases held controls and follows live turns
at up to 5 FPS. Minimize it to stop drawing. Network turns continue.
You cannot pause, step, restart or switch seats in a party. After the final turn, close each window with Esc
to save a separate recording. Leaving early can end both sessions.
Use the `Host-*.json` take for a restart. Both shortcuts require the
same computer, a free port and a trusted local environment.

## Single-window controls

| Key | Effect |
| --- | --- |
| Space, N | Play or pause, step one turn |
| 1–4, 0 | Control one seat, return to the guide or recording |
| W A S D | Go north, west, south, east in world space |
| F, B | Fell the tree, build the shelter with shared timber |
| G | Pick up or deliver timber in a hauling mission |
| T | Tend a cold fire in a plan with survival rules |
| V, Home | Cycle focus, restore the initial camera |
| Drag left button, wheel | Orbit, zoom |
| H, P | Toggle the overlay, toggle the route and warmth radius |
| R, Esc | Discard this attempt and restart, exit |

An action key advances one turn while paused. During play, hold a
direction to keep moving. An idle selected seat waits. Other seats
follow their orders. The default display cap is 30 FPS. Playback runs
at 15 turns per second for the original clearing, 10 for Hearth and
8 for Frostbank and Cedar Run. Playback pauses when the window loses focus.

## Start your own mission

In PowerShell, open the extracted Taktvale folder. Choose a directory
that does not exist. These commands require no build or editor.

```powershell
.\taktvale-crossing.exe init Outpost
.\taktvale-crossing.exe audit --project Outpost
.\taktvale-crossing.exe survey 186 --project Outpost --svg route.svg
.\taktvale-crossing.exe play --project Outpost --save trial.json
.\taktvale-crossing.exe audit --take trial.json
```

Open `Outpost\README.md` for an editing exercise. The same guide
ships in `Frostbank`. Change `plan.json` for rules and orders,
`scene.json` for the view and name. Audit checks a whole guide or
only the recorded turns of a take. Exit code 5 means the recording
is incomplete or the team missed a goal. Read `complete` and
`audit.exposures` for details. Use a fresh output name each time.

To start from Cedar Run, use `init Camp --cedar` and open
`Camp\README.md`. Run `survey 58 --project Camp --svg loads.svg`
to see who carries the timber. The Pick and Drop columns show range.
Load is the amount in each forester's hands. Select the depot for
a close-up with `shot 79 yard.png --project Camp --focus depot --distance 3.6`.

Open `route.svg` in a browser for a map of the guide, including
the fox, the four seats and the range of each interaction. For a
recording use `survey N --take trial.json --scene Outpost/scene.json`
with N at or before the end of the take. Add `--svg NEW.svg` to save
a new map. The JSON and map require no window or GPU.

## Follow the timber

```powershell
$Player = '.\taktvale-crossing.exe'
$Index = (& $Player handoff 0 --project Cedar --placement Placement.json | ConvertFrom-Json).index
if ($null -ne $Index.first_loaded) {
    & $Player handoff $Index.first_loaded --project Cedar --placement Placement.json --svg transfer.svg
}
```

The guide has two loaded crossings at input 57. Open `transfer.svg`
and check that the two highlighted rows retain all eight units of
timber. Try a copy of `Placement.json` with `cell_metres` set to 2.
The grid determines which transfers the map shows. It has no effect on
gameplay. Use `--take FILE --scene Cedar/scene.json` in place of
`--project Cedar` to inspect a saved game. Only recorded inputs count.

## Keep a second route

Choose **Resume Cedar.cmd**. Take at least one turn, then press Esc.
In PowerShell, replace `Delivery-123-456.json` with the actual file
name. Pick a new destination for each branch.

```powershell
$Player = '.\taktvale-crossing.exe'
$Camp = & $Player world inspect Cedar58 | ConvertFrom-Json
& $Player world watch Cedar58 $Camp.storage.index_sha256 1 2 0
& $Player world fork $Camp.state.tip Cedar58 Delivery-123-456.json MyCamp
& $Player play --world MyCamp
```

Only the inputs after turn 58 may differ. A change to the mission
or to earlier inputs needs a separate `world save`. Use
`play --world MyCamp --resume --save More.json` to keep going if
there are turns left. To move a save, close it first and copy its
whole folder. Keep `Cedar58` unchanged as the starting point.

## Direct a team

Open PowerShell in the extracted Taktvale folder. Choose fresh names.

```powershell
$Player = '.\taktvale-crossing.exe'
& $Player brief tasks-copy.json
$result = & $Player compose tasks-copy.json --out route.json | ConvertFrom-Json
$result.composition.stages | Select-Object name, start, end, timber
$result.composition.problem
& $Player survey 15 --plan route.json --scene Cedar/scene.json --svg pickup.svg
& $Player play --plan route.json --scene Cedar/scene.json
```

Edit `tasks-copy.json`. Make seat 4 take over both the pickup and
deposit jobs of seat 3. Compose to a new name. Workers find their
own paths. Give each seat at most one job per stage. The team
finishes each stage before the next can begin. For a waypoint use
`{"seat":1,"job":"move","xz":[6400,21952],"radius":520}`.

If only the pickup changes, seat 3 has nothing to deliver.
Exit code 5 still writes the attempted route. Inspect the problem
boundary with `survey` or `shot`. Also check `$result.audit.unmet`
for goals missed during replay. Assigning every job does not guarantee
that the fox arrives or that the team stays warm.

## Edit, record and inspect

Run these commands in the extracted Taktvale folder. Choose new output
names each time. Change `cost` in a copy of the plan from 3 to 6
to see why the shelter cannot be built with five timber.

```powershell
.\taktvale-crossing.exe probe 35 --plan crossing.json --save search.json
.\taktvale-crossing.exe play --take search.json --resume --save continued.json
.\taktvale-crossing.exe shot 35 search.png --take search.json --scene scene.json --path
.\taktvale-crossing.exe shot 154 fox.png --plan crossing.json --focus fox --distance 3.2 --size 1080 --clean
.\taktvale-crossing.exe probe 180 --plan crossing.json
```

To try the second lighting use
`shot 70 glow.png --plan hearth.json --scene dusk.json --focus hearth --distance 4.8`.
Add `--samples 4` for smoother edges or `--samples 1` on devices
without four-sample support. To measure the edges in the same view, use
`coverage 70 --plan hearth.json --scene dusk.json --focus hearth --distance 4.8`.
This one-off check renders two 720p views and a 4K reference.
Try changing `survival.fuel_ticks` from 60 to 30 in a copy of `hearth.json`.
Use `probe 180 --plan FILE.json` to inspect `session.replay.state.fire`.
The four warmth bars recover near a lit fire. A first fall to zero
leaves a permanent tick in `exposed_at` and fails the team goal.

Normal exit saves the current attempt if requested. After a display
error, check the error message for a recovered take. A take includes the
plan and all accepted actions. Replay it from the beginning with
`play --take FILE.json`. Use `--resume` for the remaining authored
turns, or `--start N --seat 2` to take over a recorded turn.

This is a small replay and editing exercise. The path overlay can
include previously visited waypoints. The scenery and animated poses
illustrate the rules. Use the integer state and solids in the JSON
report to check positions, decisions and collisions.
