# Cinder Bend

Four travelers split up at the river. Red gathers wood and forges
the gear. Blue brings stone and scouts the lookout. Green approaches
by the ferry. Violet gathers stone and berries, lights the camp and
carries the seal home. The guardian opens with a wave across the court.

Keep this folder next to `taktvale-bellback.exe`. **Source** is the
editable expedition. **Reference** preserves the original project,
the guided run and its route map in `Reference/index.html`. The map
needs no server. Select a numbered stop, a seat or a camera shot.
Drag the timeline to see where the party was at any boundary.

## Play from your files

- **Watch.cmd** opens the guide. Press Space to pause or resume.
- **Play.cmd** gives you the red seat. Press G to follow the guide,
  then G again to take over. Move with WASD and drag to turn. Use E
  near a site, Q to eat and J or K to attack. Shift dodges. Escape
  writes your own `Run-*.json` next to the launcher.
- **Build.cmd** runs the four roles without graphics. Open the new
  `Build-…/index.html` to check the outcome and routes.
- **Album.cmd** writes pictures from the current cameras to a new
  `Album-…` folder. Open its index for the annotated shots.

The original guide enters the court at boundary 853, lands the first
hit at 917 and delivers at 1663. Other choices change those numbers.
See `../START-HERE.md` for travel, combat and co-op controls.

## Give an agent a task

> Take red past the lookout after forging and before crossing the
> bridge. Keep the current party, cue timings, weapons and goals.
> Rehearse the guide. Return a route map and a shot of the new first
> hit with the original and edited boundaries.

In `Source/mission.json`, change the first list in `routes` to
`["red-oak","anvil","lookout","bridge","hollow","lantern"]`. This one
change moves first contact to 955 and delivery to 1706. No timestamp
edit is needed. Use PowerShell 7 from this folder with fresh names.

```powershell
$player = "..\taktvale-bellback.exe"
& $player project check Source
& $player project build Source Detour
& $player project verify Detour
& $player --project Detour shot first-hit Detour.png
& $player --project Detour clip ..\strike.json CloseUp
```

To try a harder fight, start with a fresh `project new Hard` and
raise `boss.health` in its mission from 640 to 1000. The guide still
wins but misses the 1800 tick deadline by 167. A missed goal returns
exit code 3 with details and a build still writes its replay.
An invalid project returns 2. Use `project new` to create another
copy with the original settings.

## Change the expedition

| File | What to edit |
| --- | --- |
| `project.json` | Title, origin, starting clock, deadline, minimum final HP per hero and required shots |
| `mission.json` | Land, named sites, obstacles, routes, camp costs, guardian attacks and weapons |
| `cues.json` | Commands relative to the actual encounter or return |
| `scene.json` | Lighting, shot list, camera, resolution and frame limit |
| `wind.json` | Horizontal wind, gusts, turbulence and response to attacks |

For a guided local session, start these commands in separate terminals.
Wait for the host to listen before joining. Use a free port. Omit
`--guide` on either seat to play it in a window.

```powershell
..\taktvale-bellback.exe --project Source host 4267 2 Leader.json --guide
..\taktvale-bellback.exe --project Source join 4267 1 Partner.json --guide
```

To reopen your own unfinished run, replace the first filename with
the one you saved. Keep a matching copy of the scene and wind settings.

```powershell
..\taktvale-bellback.exe --save Run-1-2.json --scene Source/scene.json --wind Source/wind.json play Continued.json
```
