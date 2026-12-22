# Ridgewater · The river bank

Follow one hart from stillness to flight. Extract this whole folder to a new
private, writable directory. On Windows x64 with D3D12, double-click
**Play.cmd**. Keep three shots of one hart. Look for rest, walk, then
flight. Press Space to take a shot and F for a change of motion. Left and
Right step through the observations. Press H to see all controls.

Use A and D to orbit, W and S for height, Q and E to zoom, and C to
reset the lens. Tab cycles subjects. T returns to the animal you picked.
Backspace lets you reframe the last shot. Press Enter after the final
shot to print the album. The viewfinder guides disappear in the photos.

Escape saves a journal. The launcher prints the command to resume. Each
run leaves earlier work intact. The game follows a recorded journey.
You control the photographer, while the original traveler follows the path.

## Automatic albums

- **Short Trail.cmd** finds the first rest, walk and flight of a single hart.
  Edit `three-moments.json` to ask for another species or action.
- **Start.cmd** follows `river-bank.json`. Loosen the timing or change
  the distance to discover other matches.
- **Retake.cmd** reads `camera.json`. Set the fourth cue's `fov_y` to 48
  for a wider view. Restore 36 for the original lens. This script uses
  the initial shot list even if you later edit a brief.

If the location is read-only or a subject cannot be found, the launcher
shows the error. Choose a new folder for each command-line capture.
Set `TAKTVALE_NO_OPEN=1` when automating the launchers to skip opening
the album or pausing on failure. Play still opens its game window.

## Work with an agent

Run these commands in this directory in PowerShell 7.

```powershell
$Camera = '.\taktvale-ridgewater.exe'
& $Camera --help
& $Camera practice dusk.rwv three-moments.json field-trip.json MyJournal
& $Camera preview dusk.rwv three-moments.json MyJournal/inputs.json LastFrame.png
& $Camera inspect dusk.rwv
& $Camera scout dusk.rwv 108
& $Camera compose dusk.rwv three-moments.json | Out-File -Encoding utf8NoBOM -NoClobber test.json
& $Camera check dusk.rwv test.json three-moments.json
& $Camera shoot dusk.rwv three-moments.json Before
& $Camera audit Before
```

Change the third cue of `test.json` to a 48-degree vertical field of view.

```powershell
& $Camera photo dusk.rwv test.json After
& $Camera compare Before After
```

Look for three matches and one changed image at tick 84. A match checks
the subject and moment. Review the actual image for foreground cover.
For another trip, edit a copy of `ridgewater.json` and run
`& $Camera reference copy.json 0 0 205 next.rwv`.
Each brief uses a single kind and optional subject ID. Choose a radius
of 1–37 metres, at least one tick between shots, and one to eight motions.
Each shot may have inclusive `from` and `through` limits in ticks.

The album includes the complete observation with the party's route plan.
Share only the images if the routes are private. Use trusted local files.
The audit checks consistency. It cannot establish the origin of the images.
