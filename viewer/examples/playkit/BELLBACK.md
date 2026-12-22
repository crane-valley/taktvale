# Bellback at the lake court

Unzip the entire Taktvale folder on a Windows x64 PC with a Direct3D 12
GPU. Use a folder you can write to. This kit includes the encounter,
compiled shaders, mission and four-seat recording. It works offline.

| Open | What happens |
| --- | --- |
| `Play.cmd` | Take over one traveler with three autonomous teammates. |
| `Counter.cmd` | Make two runs with different attacks. Open the new Counter folder and compare the results in `index.html`. |
| `Start.cmd` | Compile the local brief and watch the encounter from entry. |
| `First Contact.cmd` | Pause on the first hit against the guardian. |
| `Watch Original.cmd` | Replay the included expedition save. |
| `Contact Zones.cmd` | Write the collision view for the first hit to a new PNG. |
| `Album.cmd` | Photograph the named shots. Open `index.html` in the new Album folder. |

## Play a seat

Play starts paused at the fight. Move with WASD relative to the camera.
Hold J for light attacks or K for heavy attacks. Press Shift to dodge
or Space to jump. A movement or action key starts play. Tab pauses
or resumes. Drag to orbit, scroll to zoom, V toggles combat markers,
F3 toggles contacts and H hides the key guide. Home restores the
scene camera. Choose another traveler with `seat` in `dusk.json`
(0 through 3). The three remaining travelers decide each turn from
the new game state.

Escape or closing the window saves the four actual input streams to
a fresh `MyRun-*.json`. Closing during combat keeps a resumable prefix.
Once the fight switches to the return trip, the party completes that
trip on its own when the window closes. Use the full expedition player
for manual exploration and delivery.

From PowerShell inside the kit, use your file name in place of `MyRun.json`.
Omit a frame to resume at the end of a partial encounter. Supply a named
shot or boundary to take a different action from that point.

```powershell
.\taktvale-bellback.exe --save MyRun.json --scene dusk.json watch
.\taktvale-bellback.exe --save MyRun.json --scene dusk.json play Next.json
.\taktvale-bellback.exe --save original.json --scene dusk.json play draw SecondTry.json
```

## Compare the counterattack

Counter uses the original journal and the two small input plans in this
folder. P4 starts a heavy attack in `commit.json` and a light attack in
`evade.json`. Both plans request a dodge at the same moment. Look at the
weapon recovery, incoming hit and final party result. Open the report or
use the following commands to generate one new replay and inspect it.

```powershell
.\taktvale-bellback.exe --save original.json branch evade.json Quick.json
.\taktvale-bellback.exe --save Quick.json watch 1020
.\taktvale-bellback.exe --save original.json --scene dusk.json compare commit.json evade.json Pair
```

## Check a hit

Open First Contact. Press F3 to see the hit volumes and V to toggle combat
markers in the colour view. Use the left and right arrows for single
inputs. The first contact in the original recording takes the guardian
from 470 to 428 HP. The album has a checkbox to view the same pose as
collision geometry. It also lists the outcome and distances for each
candidate the game tested.

In watch mode, Space or Tab pauses and resumes playback. At the end, Space starts over.
Use 1 through 6 for the included cuts, drag to orbit, scroll to zoom, Home
to restore the default camera and R to replay from entry. Escape closes
the window. Playback defaults to 30 frames per second. The simulation
uses 60 inputs per second.

## Make another take

Keep a copy of the folder. Edit `dusk.json` for camera, light and frame
settings or `cold-signal.json` to direct the party. Changes take effect at
launch. The original journal stays in `original.json`. From PowerShell in
the kit folder, try the following commands.

```powershell
.\taktvale-bellback.exe --brief cold-signal.json --scene dusk.json plan
.\taktvale-bellback.exe --brief cold-signal.json --scene dusk.json inspect flare
.\taktvale-bellback.exe --brief cold-signal.json --scene dusk.json shot flare new.png
.\taktvale-bellback.exe --save original.json --scene dusk.json --wind gale album NewTake
```

A named cut follows its game event if the timing changes. A missing event
is reported in the plan. If a command fails, check the message and use a
fresh file or directory name. The report includes the save, scene and wind
settings needed to retake a shot with this build.
