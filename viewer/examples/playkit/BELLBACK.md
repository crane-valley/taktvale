# Bellback at the lake court

Unzip the entire Taktvale folder on a Windows x64 PC with a Direct3D 12
GPU. Use a folder you can write to. This kit includes the encounter,
compiled shaders, mission and four-seat recording. It works offline.

| Open | What happens |
| --- | --- |
| `Start.cmd` | Compile the local brief and watch the encounter from entry. |
| `First Contact.cmd` | Pause on the first hit against the guardian. |
| `Watch Original.cmd` | Replay the included expedition save. |
| `Contact Zones.cmd` | Write the collision view for the first hit to a new PNG. |
| `Album.cmd` | Photograph the named shots. Open `index.html` in the new Album folder. |

The camera follows the encounter portion of the journey. The trip starts
earlier and continues after the fight. Use a full expedition player to
control the travelers.

## Check a hit

Open First Contact. Press F3 to see the hit volumes and V to toggle combat
markers in the colour view. Use the left and right arrows for single
inputs. The first contact in the original recording takes the guardian
from 470 to 428 HP. The album has a checkbox to view the same pose as
collision geometry. It also lists the outcome and distances for each
candidate the game tested.

Space or Tab pauses and resumes playback. At the end, Space starts over.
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
