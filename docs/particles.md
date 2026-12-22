# Particle recipes and motion capture

A fire or an accepted weapon contact places an effect source in the
3D scene. A named emitter decides what to spawn there. The GPU
reconstructs particles at the requested tick from their birth numbers,
the recipe and the [local wind](wind.md). The same recipe works during
play, in a still image and in a clip. It has no authority over hit
detection, damage, warmth, save files or network messages.

Use [editable looks](looks.md) to change a single property in a
captured clip and retake the same frames with the edited effect.

## Change one property

Build [the 3D client](lantern-player.md#play-and-record). The default
[recipe](../viewer/effects/expedition.json) ships inside the executable.
The commands below use a shell that writes UTF-8 and fresh output paths.
All editing commands print their result. Keep the source file separate
from redirected output.

```sh
taktvale-3d effects profile > original.json
taktvale-3d effects set cinders rate_hz 77 > bright.json
taktvale-3d --effects bright.json effects validate
taktvale-3d effects diff bright.json
taktvale-3d --effects bright.json effects sample hearth 100
taktvale-3d --effects bright.json effects set cinders rate_hz 27 > restored.json
taktvale-3d effects diff restored.json
```

The first comparison gives one change.

```json
{"changes":[{"after":77,"before":27,"emitter":"cinders","field":"rate_hz"}]}
```

The second gives an empty list. `set` accepts an existing name,
an existing property and one JSON value. To edit colours from a
shell, quote the array as a single argument, for example
`'["#fff4a1","#de4614"]'`. To add a layer, copy an emitter in the
file and give it a new name. Duplicate names, unexpected properties
and out-of-range values fail validation. Use `--effects FILE` before
the command to load a recipe and `--effects FILE effects profile` to
print its canonical form. `default` and `off` are reserved presets.
The latter hides the particles. Lamps, blade trails and contact rings
still have their own render paths.

Recipe version 1 uses a 32-bit unsigned seed and an object of up to
16 emitters. The UTF-8 input limit is 64 KiB. Names start with a
lowercase ASCII letter and can include lowercase letters, digits and
underscores up to 32 characters. The canonical form sorts names,
keeps a fixed field order and ends with a newline. Seeds use the
source key and emitter name. Adding a layer keeps existing random
sequences stable within the rendering budget. Renaming one changes
its sequence. Track the recipes as text. Keep images, movies and
driver data outside the source tree.

| Property | Meaning and limits |
| --- | --- |
| `event` | `fire` covers `forge`, `hearth` and `brazier`. Use `steam` for the kettle. `contact` covers `crown`, `shell` and `body`. Use one specific event to narrow the effect. |
| `shape` | `flame`, `smoke`, `spark` or `glow`. Smoke and flames use coverage. Sparks and glows add light to the image. |
| `rate_hz`, `burst` | 0 to 256 births per second and 0 to 128 births at activation. Contacts require a zero rate. |
| `lifetime_ticks` | Ordered inclusive range in 60 Hz ticks. Use 1 to 35 for contacts or 1 to 240 for a continuous source. |
| `radius_m`, `speed_mps`, `cone_deg` | Radius 0 to 3 m, ordered launch speeds 0 to 32 m/s and a cone half-angle of 0 to 180 degrees. Source scale applies to size, displacement and launch velocity. |
| `lift_mps2`, `drag_per_s`, `wind` | Vertical acceleration from −48 to 48, drag coefficient from 0 to 16 and wind response from 0 to 2. Use positive drag to exchange momentum with wind. |
| `swirl_m`, `size_m`, `stretch_s` | Swirl up to 1 m, starting and ending half-widths from 0 to 2 m and streak length in seconds of motion from 0 to 0.15. |
| `colours`, `gain`, `opacity` | Two `#rrggbb` endpoints, gain from 0 to 16 and opacity from 0 to 1. |

The forge starts warm. The hearth starts on the first boundary after
a successful build. Steam starts 39 ticks later. The guardian court
lights at encounter entry. Weapon bursts use recorded contact positions
and the surface normal from the two checked volumes. Missing the target
can disturb air without spawning contact particles.

## Photograph and replay

```sh
taktvale-3d --light night frontier clip 470 120 2 hearth campfire
taktvale-3d --light dusk frontier clip 935 180 1 contact strike
taktvale-3d frontier clip-check strike
taktvale-3d --light dusk --effects strike/effects.json --wind strike/wind.json \
    frontier clip-save strike/save.json 965 1 1 strike/shot.json one-frame
taktvale-3d --light night --effects bright.json \
    frontier clip-save campfire/save.json 560 1 1 campfire/shot.json more-cinders
```

`clip START COUNT STEP CAMERA DIR [MISSION]` follows the scripted
expedition. `clip-save SAVE START COUNT STEP CAMERA DIR` follows the
verified recording. Choose 1 to 360 images and a stride of 1 to 6
ticks. The playback rate is 60 divided by the stride. A camera can be
`hearth`, `forge`, `contact`, `duel`, `player` or a shot JSON file.
The player camera holds the initial offset relative to the traveler.
The contact camera follows the crown and needs an active encounter.
Use [named anchors](emberford-player.md#choose-an-angle-or-a-moment)
to adjust a shot. Every boundary and camera is checked before
creating the destination directory. For another traveler, put
`--slot 1`, `--slot 2` or `--slot 3` immediately after `frontier`.

Open `REPORT.md` for a short sequence of stills. The directory
also holds the recording, camera, recipes, numbered 1280 × 720 PNGs
and a `clip.json` manifest with the cadence, renderer settings, game
state, trace and pixel digests. The single frame above corresponds
to `strike/frame-0029.png`. `clip-check` replays the game and checks
the camera, cadence, recipe identity and decoded pixel digests against
the manifest. It does not render again or authenticate the source of
a manifest. To compare a fresh render, reuse the same build, adapter,
lighting, slot, wind, effects and shot and compare pixel digests.
Copy the PNGs into a video tool at the recorded frame rate if needed.

## Implementation limits

Rust schedules bounded ranges of birth numbers using integer ticks
and emitter rates. One compute workgroup per active source and
emitter evaluates an analytic trajectory with drag, vertical
acceleration and a sample of the current wind at the launch point.
A free particle follows a ballistic trajectory with zero drag.
This approximation has no particle history, obstacle collisions,
inter-particle interaction or fluid feedback. A camera jump needs
no warm-up. The entire game still replays to the requested tick.

A renderer allocates the particle buffers on first use. There are
256 source jobs of 144 bytes and 4,096 slots of 64 bytes for
299,008 bytes total, excluding driver allocations. The schedule
admits sources in scene order and emitters in name order. It caps
bursts first and fills remaining room with continuous births.
Expired random lifetimes leave invisible slots. Omitted slots and
peak occupancy appear in the particle counters. The live path
uploads the jobs, runs compute, then draws depth-tested quads in
the main view before post-processing and the HUD. It sorts smoke
by emitter depth. Individual particles do not cast shadows, appear
in the planar reflection or inject light into the diffuse grids.
The existing local lamps still light the scene.

`effects sample EVENT AGE` shows the CPU schedule for one isolated
source. `effects check` exercises GPU readback, lifetime expiry,
ballistic motion, wind response and a seek back to the first sample.
Different adapters can give different floating-point trajectories.
Use the same adapter for byte comparisons of particle state.

## Local checks

On Windows Vulkan and Linux software Vulkan, changing the cinder rate
from 27 to 77 changed one line. Resetting it reproduced the original
recipe byte for byte. On Windows, the edited hearth at boundary 560 had
a different pixel digest with the same state and trace. Restoring
the recipe recovered those exact pixels.

A 120-frame hearth clip and a 180-frame strike clip passed verification.
The separately rendered boundary 964 matched frame 29 of the strike
sequence on the same adapter. The clips peaked at 343 and 1,856
scheduled slots respectively with no omissions. The scheduler sent
152,928 and 1,173,888 bytes over those runs. The software adapter
checked a shorter Windows capture against its recording. Changing
a shot, frame rate, pixel file, wind profile or effect recipe was
detected in five separate negative cases. The two adapters passed 32
portable field comparisons and 13 exact local repeats each.
