# Cedar Run

Bring timber down the trail before the cold reaches camp. The log
changes the fox's route. Move wood from the log to the blue-green
depot, build the shelter and keep all four foresters warm.

## Try the guide

This directory contains the editable plan, scene, schema and this guide.
Set `$Player` to the installed player. Use a fresh name for each output.

```powershell
$Player = '..\taktvale-crossing.exe'
& $Player audit --project .
& $Player survey 58 --project . --svg loads.svg
& $Player probe 58 --project . --save in-transit.json
& $Player shot 58 trail.png --project . --focus 1 --distance 2.7 --samples 4 --clean
& $Player play --take in-transit.json --resume --scene scene.json --save finish.json
& $Player audit --take finish.json
```

The first three checks use the CPU only. A recording through boundary 58
contains the two bundles. Each carrier holds four units. The depot is empty.
Resume from that point or use `play --project .` to start from the beginning.
Select a seat with 1–4, move with WASD and tap G once near the fallen log
to pick up wood. Tap G while carrying near the depot to unload. The F, B
and T keys fell, build and tend. Press V to cycle camera targets.

## Make a change

In `plan.json`, move seat 2's build one turn earlier, from tick 86
to 85. Check the audit and compare the surveys at boundaries 86 and
87. Only four units have been delivered when seat 2 needs six. The
later delivery cannot retry a build. Restore the build at 86 so seat
1 unloads just in time. A failed or incomplete audit returns exit
code 5 and still includes JSON diagnostics.

Use integer world coordinates in units of 1/4096 metre. Put the depot
on open floor. Only delivered timber can fund construction or fire.
Each turn uses one input per seat and applies them in seat order.
The guide moves each carrier within two metres of its target. In a
manual session the bundled guide continues to drive the other seats.
