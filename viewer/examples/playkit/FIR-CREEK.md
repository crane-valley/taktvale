# Fir Creek

Unpack the whole folder somewhere writable. Open **Tour.cmd** to
follow the stream and enter camp. **Night.cmd** takes the same path
by firelight. **Start.cmd** starts on foot. **Lean.cmd** reduces the
memory and shading cost. The Windows x64 player needs a Vulkan device
with BC texture support and a current driver. No editor, account or
network connection is required.

Hold the right mouse button and drag to look. Walk with WASD, use
Left Shift for speed and C to crouch. Use the mouse wheel to change
the focal length. Press T to restart the tour, R to return to the
start, Space to pause and N for one tick. Press F5 to change time
of day. Cycle through the twelve fixed views with the bracket keys.
P prints the camera to the terminal. Press Escape to quit.

## Frame rate

The four player shortcuts read `display.json`. They start with a
60 FPS limit. Change `fps` to any integer from 1 through 1000 or
the string `"unlimited"`. Keep `version` at 1. Press F11 to switch
between 30, 60, 90, 120, 144 and unlimited for this session. The
title shows the new limit. The display and driver can still limit
throughput. Pausing holds the frame until the view changes.

To measure a short tour using the current settings, run this in
PowerShell. Leave the window active until it closes. Use a new
output name for each run.

```powershell
.\taktvale-3d.exe --effects fire.json creek --scene scene.json --display display.json --size 1080 --profile 300 tour fir-creek.tvf > timing.json
Get-Content -Raw timing.json | ConvertFrom-Json | Select-Object fps, timestamps, gpu_ns
```

## Make a photograph

**Shoot.cmd** creates a new album of twelve 1080p images in this
folder. Wait for the check to finish, then open the indicated
`REPORT.md` or the PNGs. Keep at least 120 MiB free for each album.
The folder includes a copy of the settings. No picture is uploaded.

For one shot, open a PowerShell terminal in this directory. Use
a different destination for each new file or folder. These commands
change the sun in a copy of the scene and compare the result at
the same camera and tick.

```powershell
.\taktvale-3d.exe --effects fire.json creek --scene scene.json --size 1440 shot fir-creek.tvf crossing original
.\taktvale-3d.exe creek --scene scene.json set /sky/sun_degrees/0 24 afternoon.json
.\taktvale-3d.exe creek --scene afternoon.json retake fir-creek.tvf original later
.\taktvale-3d.exe creek check later
Get-Content -Raw later\retake.json
```

## Edit the forest

The shortcuts use `scene.json` for the route, lenses, sun, ground
cover, water, shelter and props. The flame, sparks and smoke live in
`fire.json`. Keep the ZIP as a clean original. Reopen the player
to see a change. Check the two files and inspect the route without a
window or GPU.

```powershell
.\taktvale-3d.exe --effects fire.json effects validate
.\taktvale-3d.exe creek --scene scene.json validate fir-creek.tvf
.\taktvale-3d.exe creek --scene scene.json inspect fir-creek.tvf
```

The [guide](https://github.com/crane-valley/taktvale/blob/main/docs/fir-creek.md)
covers all operations, including clips, retakes and frame timing.
`ART.md` lists the Poly Haven sources. Read `LICENSE`,
`NOTICE`, `THIRD_PARTY_NOTICES.md`, `CC0-1.0.txt` and `licenses`
for terms and notices. `kit.json` records the original files and
dependencies. Only use trusted files and compare archive checksums
over an independent channel.
