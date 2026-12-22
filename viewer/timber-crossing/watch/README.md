# Hollow Watch

Direct a campfire scene after two deliveries. In the extracted kit, run these
commands in PowerShell from the folder containing `taktvale-crossing.exe`.
Substitute the path to this project for `Watch` if you created a new one.

```powershell
$play = ".\taktvale-crossing.exe"
& $play play --project Watch --acting Watch/acting.json --start 110
& $play probe 172 --plan Watch/plan.json --scene Watch/portrait.json --acting Watch/acting.json
& $play shot 172 Hello.png --plan Watch/plan.json --scene Watch/portrait.json --acting Watch/acting.json --samples 4 --clean
```

Press Space to play. The group warms up at boundary 110. At 172 the red
forester waves, the blue forester cheers, the green forester watches the
fox and the purple forester faces the fire. The wide camera and portrait
use different scene files. Both start without the overlay and run at
30 frames per second. Each second advances eight turns.

## Direct a retake

1. Edit `acting.json`. For example change the first forester's second cue to
   `"look": "seat2"` and `"gesture": "cheer"`. The sheet uses inclusive
   turn boundaries. Leave room before and after the peak of a gesture.
2. Run the probe again. Check the four `poses` slots in seat order.
   An inactive slot is null. The field is absent if every slot is inactive.
   Busy hands follow tools and timber. Standing still allows a full turn.
3. Use a fresh filename for each shot. Omit `--acting` to see the guide
   without cues. A take records the game inputs. Pass the sheet again when
   replaying a take. Camera targets follow the selected view.

## Capture all six scenes

```powershell
& $play storyboard --project Watch --acting Watch/acting.json --shots Watch/shots.json --out PhotoBook --samples 4
```

Open `PhotoBook/index.html` to review the pictures or attach
`PhotoBook/overview.png` to a progress report. Omit `--out PhotoBook`
to preview the selection without using a GPU. Omit `--shots Watch/shots.json`
to get the default selection, including any refused action or cold
exposure. Each entry in `shots.json` uses an exact boundary or the
first occurrence of an event with an optional signed turn offset.
Keep each camera close to the action after changing the movement targets.

## Change the blocking

Edit the four move targets in the fifth stage of `tasks.json` and compose a
new guide. The X and Z coordinates use 4,096 units per metre. Recheck stage
times before reusing the acting sheet.

```powershell
& $play compose Watch/tasks.json --out Retake.json
& $play survey 110 --plan Retake.json --scene Watch/scene.json --svg Routes.svg
& $play probe 110 --plan Retake.json --scene Watch/scene.json --acting Watch/acting.json
```

Check `success` and `composition.problem` in the first response. A failed
attempt can still produce a plan for diagnosis. The three local schemas
cover file shapes. Use the commands to check timing, routes and targets.
