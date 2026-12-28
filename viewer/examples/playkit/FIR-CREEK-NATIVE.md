# Fir Creek – Native Direct3D 12

Unpack the whole folder somewhere writable on a Windows x64 PC with
a Direct3D 12 GPU, BC texture support and a current driver. The kit
includes the compiled shaders. It runs locally without an SDK,
editor, account or network connection. Keep the files together.

Use **Preview.cmd** for light editing checks. It starts a 1280 × 720
window with Lean quality and a 30 FPS limit. **Temporal Preview.cmd**
uses the same settings with wind motion tracking. **Full Preview.cmd**
keeps the size and frame limit and switches to Full quality. Use it
to check the spatial filter on sunlit needles. All three previews
leave display.json untouched. Cycle to the same treetop view with
the bracket keys or press T for the walk.

Open **Start.cmd** to walk around camp, **Tour.cmd** to follow the
stream, or **Night.cmd** for the same tour by firelight. **Lean.cmd**
reduces rendering cost. **Temporal.cmd** starts the same walkable scene
with optional wind motion tracking. Press T to follow the tour in this
mode. Compare the treetops while moving. Look for any lingering
outlines near fast needles or the fire. This mode uses additional
GPU time and about 63 MiB of extra image memory at 1080p.
All shortcuts select the native Direct3D 12 renderer.

Hold the right mouse button and drag to look. Walk with WASD, use
Left Shift for speed and C to crouch. Use the mouse wheel to change
the focal length. Press T to restart the tour, R to return to the
start, Space to pause and N for one tick. Press F5 to change the
time of day. Cycle through the fixed views with the bracket keys.
P prints the camera to the terminal. Press Escape to quit.

## Frame rate

Start, Tour, Night, Lean and Temporal use display.json and start at
60 FPS. Both previews use their own 30 FPS limit.
Keep version at 1. Change fps to an integer from 1 through 1000
or the string "unlimited". F11 cycles the limit for this session.
The display and driver can also limit throughput.

To record a short native tour in a PowerShell terminal, keep the
window active until it closes. Use a new output name for each run.

    .\taktvale-3d.exe --effects fire.json creek --backend native --scene scene.json --display display.json --size 1080 --profile 300 tour fir-creek.tvf > timing.json

## Inspect the renderer

From this folder the following command renders one Lean frame without
opening a window. The JSON includes the pixel digest, passes, dependencies
and resource lifetimes. Replace cold with warm to render the previous
tick first and inspect cache reuse. Use a fresh PNG filename or omit
the filename to skip saving the picture.

    .\taktvale-3d.exe --quality lean --effects fire.json creek --backend native --scene scene.json --size hd graph fir-creek.tvf crossing cold preview.png > graph.json

## Photographs and local settings

**Shoot.cmd** writes a new album of twelve 1080p PNGs and a local
copy of its settings. **Shoot-4K.cmd** captures at 3840 × 2160. Allow
120 MiB for 1080p or 480 MiB for 4K. These stills use independent frames.
Wait for the
check to finish and open the indicated REPORT.md or the PNGs.
For a single native shot, give the command a fresh destination.

    .\taktvale-3d.exe --effects fire.json creek --backend native --scene scene.json --size 2160 shot fir-creek.tvf crossing new-shot

For an exact pixel check, record and repeat a short sequence with wind
tracking in PowerShell. Both commands use split particle blending.
Recapture older standard references. Any changed pixel fails the retake
and leaves the comparison in walk-repeat/retake.json.

    .\taktvale-3d.exe --effects fire.json creek --exact --scene scene.json --temporal wind --size 1080 clip fir-creek.tvf walk 295 24 1 walk-detail
    if ($LASTEXITCODE) { throw 'Reference capture failed' }
    .\taktvale-3d.exe creek --exact retake fir-creek.tvf walk-detail walk-repeat
    if ($LASTEXITCODE) { throw 'Exact retake failed' }

Edit scene.json for the forest, cameras and lighting, fire.json
for the campfire effects, and display.json for the FPS limit.
Reopen the player after editing. Keep the ZIP as a clean original.
You can also validate and inspect the local files offline.

    .\taktvale-3d.exe --effects fire.json effects validate
    .\taktvale-3d.exe creek --scene scene.json validate fir-creek.tvf
    .\taktvale-3d.exe creek --scene scene.json inspect fir-creek.tvf

## Build from source

The packaging tool uses the pinned native Windows x64 Rust toolchain
and the local Cargo cache. Set TAKTVALE_DXC to the absolute path of
the installed Windows SDK x64 dxc.exe. From the repository root,
prepare $Artifacts and $Scratch in PowerShell as described in
docs/artifact-retention.md. Pass the pinned pack to the launcher.
It prints the retained directory containing the kit and its dist folder.

    & $Artifacts project $Scratch . playkit fir-creek --fir-creek-native PACK.tvf

The kit builds the dedicated Fir Creek player without a wgpu runtime
dependency. The SDK compiler and its DLLs stay on the build machine.
The archive is taktvale-fir-creek-native-x86_64-pc-windows-msvc.zip.

ART.md lists the Poly Haven sources. See LICENSE, NOTICE,
THIRD_PARTY_NOTICES.md, CC0-1.0.txt and licenses for terms.
kit.json records the renderer, packaged dependencies and file hashes.
