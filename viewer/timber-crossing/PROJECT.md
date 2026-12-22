# Frostbank Relay

Guide a fox past a fallen tree. One forester fells the tree on
turn 8. The second builds a shelter on 24. The third lights the
fire on 30. The fourth adds the last piece of wood on 106. Keep
all four warm until the end, even after the fox arrives.

## Try a change

Run the following from this project directory. These examples put
the shared player one directory above it. Use its full path if
the player is elsewhere. Pick new names for output files.

```powershell
$Player = '..\taktvale-crossing.exe'
& $Player audit --project .
& $Player probe 108 --project . --save first.json
& $Player audit --take first.json
& $Player survey 108 --take first.json --scene scene.json --svg tracks.svg
& $Player play --project . --save rehearsal.json
& $Player audit --take rehearsal.json
& $Player shot 70 camp.png --project . --samples 4 --clean
```

The first four commands after setting the player run entirely
on the CPU. A 108-turn recording ends before the guide does.
Its audit returns exit code 5 and `complete: false`. Check
`audit.unmet` for goals still open at that boundary. A completed
run with a missed goal also returns 5. A successful full run
returns 0. Invalid requests return 2.

Press Space to play the guide. Use P to show the path and warmth
radius, V to cycle the camera and Esc to save. Take over with 1–4.
Move with W A S D, fell with F, build with B and tend with T.
An idle manual seat waits. Press 0 to follow the guide again.

Edit the last order in `plan.json`. Move the second `tend` from 106
to 135. Run `audit --project .`. You should get exit code 5 and
`audit.exposures` with the first loss at turn 134. Final warmth
recovers, but the loss still counts. Use `probe 135 --project .`
to inspect the boundary after that pulse. Restore 106 and check
for exit code 0. Never change a checkpoint to force a pass.

Open `tracks.svg` to see where everyone went. The open circles show
starts and the numbers point to current positions. Try
`survey 186 --project . --svg finish.svg` to see the whole plan.
The horizontal and vertical axes measure metres from the minimum
X and Z of the floor. Filled dots indicate range only. Building can
still fail when someone stands in the planned shelter. For a late
arrival or lost warmth, inspect `survey.first_too_late` or each
seat's `first_exposure`. B135 means 135 turns have run. Survey is
a readout, so check success with the audit.

## Lay out the crossing

The initial clearing runs from X = −8 to 8 and Z = 0 to 16 metres.
The overview shows both the standing tree and the later log.
Use the boxes in the plan for exact edges.

```text
                  North (−Z)
                      Fox
          4           3       Fir   1
          2          Fire
           +-------+========= log
           |Cabin  |             detour
           +-------+
                     Goal
   West (−X)                      East (+X)
                  South (+Z)
```

Each `origin` coordinate times 32768 is a floor minimum in plan
units. Add the matching `extent` times 32768 for the exclusive
upper edge. Leave space for the actor's body. One move covers
up to 384 units on one axis. The horizontal reach for a tree,
shelter box or hearth is 8192 units. The warmth radius is separate.
A fire lit on turn T is out at the start of T + `fuel_ticks`.
Actions resolve in seat order before the warmth pulse.

If the fox misses its goal, read `audit.travel`. The signed X
and Z distances use plan units. `minimum_moves` ignores obstacles
and search time. Check `first_too_late_boundary` for the first
state where even that bound exceeds the turns left.

## Make a different mission

- Edit the four spawn positions, the fox's start and goal, boxes,
  timber cost, cold rules and orders in `plan.json`. Coordinates are
  integers in units of 1/4096 metre. X increases east, Y up and Z
  south. Each floor tile is 8 metres square. A turn can carry one
  command per seat. `tick` starts at 0. Omit `count` for one turn.
- Use `plan.schema.json` for field names and basic limits. Always
  audit the plan to check placement, timing and outcomes. No window
  or graphics device is needed. A failed guide only describes the
  tested inputs. A different sequence might succeed.
- Edit `title`, camera, lighting and the forest seed in `scene.json`.
  Use 1–16 ASCII letters, digits, spaces or `-+./` for the title.
  Set `firebreak` to a clearing radius in metres from 0 to 3. Use
  `shot` to check visibility. These choices do not change collision
  or survival. A take embeds its original plan. To photograph it,
  use `shot TICK NEW.png --take FILE.json --scene scene.json`.
- To play two seats on one PC, open two terminals in this folder.
  Start the host first, then join within 30 seconds. Run each command
  with the path to the same player. Press Space to switch between
  guided and manual control. Close after the last turn to save.

```powershell
..\taktvale-crossing.exe host 37831 4 --project . --guide --background-fps 5 --save red.json
..\taktvale-crossing.exe join 37831 4 --project . --guide --background-fps 5 --save purple.json
```

Use only mutually trusted processes. Both commands are local.
The other seats follow the guide. Compare the two saved files with
`audit --take` and check `trace_sha256` before changing the plan.
