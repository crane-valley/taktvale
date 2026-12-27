# Cold Signal on Windows x64

Check the ZIP against the digest provided by the publisher and extract the
whole folder to a writable location. Playing or filming needs Direct3D 12.
The player and expedition tool can also inspect the files without a GPU.

Open settings with **F4**, Xbox **Menu** or DualSense **Options**.
Use Tab or a shoulder button for Preferences. Choose one of ten menu
languages, windowed or borderless display, a frame limit and what happens
when you switch away. Local time pauses by default. A remote host keeps
running. Choose **DualSense / Steam Input** for PlayStation labels on a
translated pad. Save with S, Y or Triangle to keep changes on this PC.
To quit with a controller, confirm Exit twice in Preferences.

## Watch or play

- **Start.cmd** opens the Bellback fight. **First Contact.cmd** jumps
  to the first hit. **Guardian.cmd** follows the guardian's windup.
- **Journey.cmd** follows all four travelers through Emberford. Use Space
  to pause, the arrows to step and the mouse to orbit.
- **Play.cmd** gives you one fighter. **Hike.cmd** starts at departure.
  Move with WASD and drag to aim. Hold E near a site to gather, craft,
  light the fire or deliver. Q eats a berry. Use J or K to attack,
  Shift to dodge and Space to jump. G toggles the guide and Tab pauses.
  Exit with Escape to write a new recording.
- Start **Host.cmd** and then **Partner.cmd** to try a guided second seat
  on this PC. Use **Join.cmd** for a second local window. The **Hike**
  versions include the journey.
- **Album.cmd** and **Field Album.cmd** capture the court and journey.
  **Attack.cmd**, **Recoil.cmd**, **Sweep.cmd** and **Slam.cmd** record
  short clips. The small JSON files describe optional capture and branch
  requests. Watching and playing use only the trip and the chosen view.

## Inspect or change a view

The launchers pin a recording in `journey.tvx` and one of `dusk.tvv`,
`fighters.tvv`, `guardian.tvv` or `trail.tvv`. Use PowerShell in the extracted
folder to check the original and create an editable copy. Choose unused
output names. The exported scene contains resolved defaults.

```powershell
$kit = (Get-Content -Raw kit.json | ConvertFrom-Json).bellback
$p = '.\taktvale-bellback.exe'
$trip = @('--cooked', 'journey.tvx', $kit.file_blake3_256)
$id = $kit.views.trail.file_blake3_256
& $p @trip --view trail.tvv $id inspect hearth
& $p scene export trail.tvv $id MyTrail.json
# Edit the camera or lighting in MyTrail.json.
& $p @trip --scene MyTrail.json plan
$view = & $p scene cook MyTrail.json MyTrail.tvv | ConvertFrom-Json
if ($LASTEXITCODE) { throw "Check the scene and choose a new output file" }
& $p @trip --view MyTrail.tvv $view.file_blake3_256 watch
```

To play your own hike again, replace `@trip` with `--save YourHike.json`.
An edited view does not replace the files used by the original launchers.
