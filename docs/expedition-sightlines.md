# Rehearse expedition shots without a GPU

Use `sight FRAME` anywhere Bellback accepts `inspect FRAME`. It adds a
`sight` object to the same replay report. A frame can be a shot ID or a
recorded boundary. Linux and Windows can both do the geometry checks.
Nothing is written. Add a target to request a camera suggestion.

## Example from Lanterns at Low Tide

Use the [practice save](expedition-landmarks.md#rehearse-inspect-and-capture)
in the cedar chapter. From the extracted kit, run these commands in
PowerShell 7. The first checks every subject. The second optimizes for the
windmill. Other valid targets are `p1` through `p4`, `party` (all four),
`guardian` in the court, `mark:ID` on the current map, and `all`.

```powershell
$save = 'Cut/active.json'
$exe = '.\taktvale-bellback.exe'
& $exe --save $save --scene trail.json sight mill
$r = & $exe --save $save --scene trail.json sight mill mark:cedar-mill | ConvertFrom-Json -Depth 96
$r.sight.subjects | Select-Object id, clear
$r.sight.proposal | Select-Object status, before, after, orbits, traced, rebuilt
```

To try a deliberately tight composition, edit `distance` to 2 and `fov`
to 24 in the camera of shot `mill` in a copy of the scene. Use that
copy for both the report and the edit. Keep the shot and its event in
place so the same subject is tracked.

```powershell
$source = Get-Content -LiteralPath trail.json -Raw | ConvertFrom-Json -Depth 96
$shot = $source.shots | Where-Object id -CEQ 'mill'
$shot.camera.distance = 2
$shot.camera.fov = 24
$source | ConvertTo-Json -Depth 96 | Out-File Tight.json -Encoding utf8NoBOM -NoClobber
$r = & $exe --save $save --scene Tight.json sight mill mark:cedar-mill | ConvertFrom-Json -Depth 96
$p = $r.sight.proposal
if ($p.status -ceq 'improved') {
    $shot.camera = $p.camera
    $source | ConvertTo-Json -Depth 96 | Out-File Framed.json -Encoding utf8NoBOM -NoClobber
    $t = & $exe --save $save --scene Framed.json sight mill | ConvertFrom-Json -Depth 96
    if ($t.state -cne $r.state -or $t.trace -cne $r.trace) { throw 'Replay changed' }
    $t.sight.subjects | Select-Object id, clear
    # Final image check on Windows x64
    & $exe --save $save --scene Framed.json shot mill Framed.png
}
```

For a numeric boundary copy the proposed camera to the scene's top-level
`camera`. Keep the original file, save, weather and output size fixed.
A scene edit can also change the view at other boundaries. Check a few
nearby frames and the other subjects before accepting it.

For several shots or a moving subject use
[`sight-check`](shot-checks.md). It can export a new scene when one
orbit for each shot passes at every requested boundary.

## Interpreting a report

Each subject gets five probes in meters relative to the den. The low,
middle and high samples normally follow the vertical axis. Two more sit on either
side of the middle sample. A windmill uses the swept sail span in its
own plane. The other subjects use a camera-facing width. The four players
use standing references at 0.28, 0.94 and 1.58 m above the feet, moving
with the camera's tracking point during recovery. A fallen guardian uses
the simulated head, shell and bell centers, with the lateral pair on the
shell.
Normalized image coordinates start at the upper left.

- `depth` means the point failed the lens's near or far test. Its UV is null.
- `outside` means the point projects beyond the frame.
- `blocked` gives the nearest tested triangle's layer, position and
  distance from the eye. The final 2.5 cm before the probe are excluded.
- `border` is visible inside the outer 3.5% of either axis.
- `clear` is inside the margin with no detected blocker.

The test uses the undeformed CPU mesh for the court, terrain, props,
groves, ground cover, static landmarks and the current frame's unrigged
activity. It skips a landmark's own structure or the guardian's own
geometry when probing that subject. Rigged actors, wind deformation,
moving sails, flags, camera overlays, final lighting, particles and fog
can all affect the image. Sparse probes cannot guarantee a silhouette
or show what lies between frames. Inspect the final PNG.

## Bounded suggestions

`proposal.before` and `after` count clear probes across selected subjects.
Ties favor more subjects with all five probes clear. The search varies
the orbit, height, distance and field of view around the original
focus. It ranks at most 139 alternatives by projection, tests static
occlusion only for competitive candidates, then rebuilds at most six
frames with view-dependent scenery. Inner framing and projected height help order tied
bounds. `orbits`, `traced` and `rebuilt` count the work at each stage.

An `improved` proposal includes the replacement camera, effective lens
and predicted samples for every subject. Only the requested target
drives the score. `already_clear` skips the search. `unchanged` means the
bounded search found no improvement. Both omit a replacement camera.
These floating-point diagnostics are for authoring. They stay out of
the authoritative state, trace and save format.
