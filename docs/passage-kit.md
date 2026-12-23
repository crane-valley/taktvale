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
The host owns storage. The expedition itself uses one local player
and three scripted allies. Only the village uses the local server at
`127.0.0.1:42730`. Use a trusted machine.

## Try a change

The three files in `Source` describe the settlement, the branching
hunt and its presentation. In Copper Wake change the grove bounty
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

Without `--guide`, passage opens an interactive expedition on Windows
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
- Only one session may sail from this folder at once. Departure uses a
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
