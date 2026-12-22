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

## Follow a bundle across a cell boundary

```powershell
$Events = (& $Player handoff 0 --project . | ConvertFrom-Json).index
if ($null -ne $Events.first_loaded) {
    & $Player handoff $Events.first_loaded --project . --svg route-transfer.svg
}
& $Player handoff 57 --take in-transit.json --scene scene.json --svg take-transfer.svg
```

Open the maps and compare the green rows. At input 57 the first and
third foresters step north together carrying units 0 to 3 and 4 to 7
of log 111. The guide shows the next transfer at input 67. The take
ends just after input 57, so it has no next transfer. Change the grid
with `--placement FILE` to inspect a different partition of the same
recorded movement. Use `placement` to print the default settings.

## Save the whole camp

Choose a new name and run these from the same project directory.
The camp includes this scene, a frozen guide and a placement. Later
edits to the project leave the save unchanged.

```powershell
$Saved = & $Player world save 58 ../MyCamp --project . | ConvertFrom-Json
& $Player world watch ../MyCamp $Saved.storage.index_sha256 1 2 0
& $Player play --world ../MyCamp --resume --seat 1 --save carry.json
```

Play at least one turn before exiting. Use
`world fork $Saved.state.tip ../MyCamp carry.json ../NewTrail` to
keep both histories. Use `world export ../NewTrail accepted.json` to
give an agent the accepted turns alone.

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
