# Fir Creek with a cooked site

Unpack the whole folder on a Windows x64 PC with a Direct3D 12 GPU, BC
texture support and a current driver. Keep the two forest files together.
The player includes its shaders and needs no network connection or SDK.

**Preview.cmd** opens a 1280 × 720 window at 30 FPS on Lean. **Full
Preview.cmd** switches to Full at the same limit. **Temporal Preview.cmd**
adds wind history on Lean. **Start.cmd** lets you explore the camp.
**Tour.cmd** follows the creek. **Night.cmd** follows it after dark.
**Lean.cmd** uses less GPU time. **Temporal.cmd** enables wind history.
These five shortcuts use the FPS limit in `display.json`, initially 60.
Set `fps` to an integer from 1 through 1000 or to `"unlimited"`. F11
changes the limit for this session.

Move with WASD. Hold the right mouse button and drag to look around.
Hold Left Shift to move faster and C to crouch. The mouse wheel changes
the focal length. Use T for the tour, R to return to the start, F5 for
time of day and the bracket keys to cycle through the cameras. Press
Space to pause, N to step and Escape to quit.

**Shoot.cmd** and **Shoot-4K.cmd** write an album in a new folder beside
the player. Open its REPORT.md after the check finishes.

## Check the data

The launchers pin the site manifest to the pack directory. From this
folder, run the following in PowerShell to verify all terrain and model
pages without opening a window.

    $id = (Get-Content -Raw kit.json | ConvertFrom-Json).fir_creek.product.manifest_blake3_256
    .\taktvale-3d.exe creek --cooked fir-creek.tvfc $id validate fir-creek.tvf

To change the scene or the fire, edit the authoring files in the source
tree and cook a new kit. This edition keeps the static tables in
`fir-creek.tvfc` and the model and texture pages in `fir-creek.tvf`.
