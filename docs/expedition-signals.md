# Film a signal in Lanterns at Low Tide

Relight the lighthouse across the river by building the first campfire.
Forge equipment to set the windmill turning. Both actions come from the
actual party history. Rewind to watch the same change, or adjust the
delay and replay an existing save. No extra command is sent to the host.

## Check the first chapter

Build or extract the [campaign kit](expedition-landmarks.md). Run these
commands in the extracted Taktvale folder. Use a new folder for the run.

```powershell
$player = '.\taktvale-bellback.exe'
& $player road practice Campaign wharf SignalRun --scene trail.json
$save = 'SignalRun/attempt-01-wharf/save.json'
& $player --save $save --scene trail.json plan
& $player --save $save --scene trail.json inspect first-flame
& $player --save $save --scene trail.json sight first-flame mark:east-bank
```

Read `expedition.landmarks[].signal` from the frame. The named shot
uses the boundary 23 ticks after the fire appears. In the supplied
guide, the forge is input 353 and the fire is input 473. Inspect
boundaries 473, 474, 483 and 493 to see the lamp before the action, at
the start, partway up and at full strength. In a different playthrough
use the actual input and start boundary in the report.

Use the [clip request](../viewer/bellback/examples/low-tide/first-flame.json)
as `first-flame.json` in the working folder. The [draft starter](campaign-drafts.md)
also includes this request. It anchors the move to the
event. The still uses the shot's shift. Change `anchor` to `shot` to
move the clip anchor to the still. Check the camera sequence on a CPU
before rendering on Windows x64. Use a fresh output path.

```powershell
& $player --save $save --scene trail.json clip-plan first-flame.json
& $player --save $save --scene trail.json shot first-flame Light.png
& $player --save $save --scene trail.json clip first-flame.json Light
& $player clip-check Light
```

## Change a response

Edit the [scene](../viewer/bellback/examples/low-tide/scene.json) or a
copy of `trail.json`. Set a landmark's optional `signal` field, for
example to wait half a second after forging and accelerate for a second.

```json
{
  "on": "forge",
  "delay_ticks": 30,
  "rise_ticks": 60
}
```

- Choose a single progress event from `forge`, `fire`, `entry`, `defeat`,
  `return`, `delivery` or `freeze`. An action that never succeeded leaves
  the signal pending. The clock counts local expedition ticks at 60 Hz
  through travel and combat. The local hunt clock and display rate do
  not control the signal.
- Both durations default to zero. Use at most 3,600 ticks of delay and
  600 ticks of rise. The first eligible boundary is the recorded input
  plus one plus the delay. A short history may end before that point.
  The report gives the phase (`pending`, `waiting`, `rising`, `active`),
  input, start boundary, age in ticks and `amount` from zero to one.
- The amount controls lamp output or rotor speed. A mill reports
  `angle_deg` from its resting pose. Integrating the smooth speed curve
  directly from elapsed ticks lets a seek reproduce the blade angle. A
  mill takes 552 ticks per revolution at speed. The spark burst follows
  the scene wind, lasts at most 96 ticks and uses up to 36 sparks per
  responding structure. Set scene `sparks` to zero to suppress it.
- Omit `signal` for steady beacons and continuously turning sails.
  The gate affects the lamp chamber and leaves the stair lights on.
  A lit surface is visible even if its local light is outside the
  renderer's light budget. Signals do not change the underlying rock,
  navigation, progress, the generated map or save formats.

## Point a shot at a tower

Use a named shot with a camera like this one. `height` is measured above
the base. The camera follows the orbit around the structure even when
the player walks away. Manual control releases the mount.

```json
{
  "focus": {"landmark": "east-bank"},
  "azimuth": -36,
  "elevation": 10,
  "distance": 21,
  "height": 6.4,
  "fov": 45
}
```

The ID must occur in the scene. The bound map seed must match the save.
On another map, `plan` reports `other_map`, albums skip the shot and
requested shots and clips fail even if the same event happened.
Only a named shot can carry this focus. Its eye must stay at least
4.5 m horizontally from the base or 13.5 m above it. This conservative
test leaves room for the structure and moving blades. It cannot rule
out a hillside or tree between the eye and the tower. Check the
[sight report](expedition-sightlines.md) and render the final view.

To switch the cut to the mill, set its event to `forge` and the focus ID
to `windward`. Try azimuth −64, elevation 13, distance 18, height 5.7
and field of view 42. Check `mark:windward` in the sight report. Save
changes in a working copy to keep the original kit inventory intact.
