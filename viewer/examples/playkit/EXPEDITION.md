# Emberford expedition

Extract the complete folder to a writable location on Windows x64. Use a
Direct3D 12 GPU. Verify the archive against the publisher's digest first.
The player runs offline. The two executables also support headless checks.

## Watch or play

- **Start.cmd** replays the four recorded seats. Press Space to pause,
  use the arrows to step, or drag to orbit. F3 shows collision shapes.
- **Play.cmd** gives you one seat. Press G to follow the guide and G
  again to take over, or start with WASD. Drag to aim the camera. Follow
  the yellow arrow. Press Tab to pause. The other three seats react to
  what you actually do.
- Hold E near a site to gather, craft, light the fire, rally or deliver.
  Press Q to eat berries. In the court, use J or K to attack, Shift to
  dodge and Space to jump.
- Press Escape for a normal exit. Play writes a new `Play-*.json`. A
  partial journey resumes after its last input. A finished one starts
  at departure. To continue your own recording, replace the sample name
  below and pick an unused output path.

```powershell
.\taktvale-bellback.exe --scene scene.json --save Play-123-456.json play Continued.json
```

## Inspect and edit

From PowerShell in this folder, use the ID from the verified kit. The
simulation reads `journey.tvx` and needs no authoring files. The separate
`scene.json` controls presentation. Copy that file before editing it.
Keep `expedition` true to include travel.

```powershell
$id = (Get-Content -Raw kit.json | ConvertFrom-Json).expedition.file_blake3_256
.\taktvale-expedition.exe run journey.tvx $id
.\taktvale-bellback.exe --cooked journey.tvx $id --scene scene.json plan
.\taktvale-bellback.exe --cooked journey.tvx $id --scene scene.json shot 0 Departure.png
.\taktvale-expedition.exe export journey.tvx $id Expedition.json
.\taktvale-expedition.exe check save Expedition.json journey.tvx $id
```

To try different rules, start from the mission emitted by `inspect`.
Use a fresh product and its new ID. This generates a new scripted run.
Use `cook save` with an unedited save to preserve actual commands, world
placement and clock. The original launchers stay pinned to the shipped game.

```powershell
$game = .\taktvale-expedition.exe inspect journey.tvx $id | ConvertFrom-Json
$json = $game.mission_data | ConvertTo-Json -Depth 64 -Compress
[IO.File]::WriteAllText("$PWD\Mission.json", $json)
# Edit Mission.json here.
$new = .\taktvale-expedition.exe cook mission Mission.json Edited.tvx | ConvertFrom-Json
.\taktvale-bellback.exe --cooked Edited.tvx $new.file_blake3_256 --scene scene.json watch
```
