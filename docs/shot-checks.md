# Check a sequence of shots

Use `taktvale-bellback` to check a short list of subjects before
rendering a gallery or recording a clip. The check runs on the CPU.
Each requested shot keeps one camera for every sample. A moving party
can leave the frame even when it looks good at the chosen event.

## Reproduce the blocked mill

In a fresh [Copper Wake kit](passage-kit.md) with `Source/kiln-sight.json`,
complete the first voyage and prepare the second port. The following
PowerShell 7 session uses a separate guided save. To use it from a source
build, substitute the player path, a first-chapter save and the
[scene](../viewer/bellback/examples/kiln-tide.json) and
[check](../viewer/bellback/examples/kiln-sight.json) paths.

```powershell
$exe = '.\taktvale-bellback.exe'
$check = 'Source/kiln-sight.json'
$id = (Get-Content -Raw TidePort/game.id).Trim()
& $exe --game TidePort/game.tvg $id --route kiln sight-check $check
& $exe road passage --port TidePort PhotoTrip --guide kiln,scree
$save = 'PhotoTrip/Trips/Trip-0001/attempt-01-kiln/save.json'
$scene = Get-Content -Raw Source/kiln-scene.json | ConvertFrom-Json
$mill = ($scene.shots | Where-Object id -eq 'bend').camera
$mill.azimuth = 18
$mill.elevation = 9
$mill.distance = 22.3
$mill.height = 3.6
$mill.fov = 47
$data = $scene | ConvertTo-Json -Compress -Depth 64
$data | Out-File -LiteralPath Blocked.json -Encoding utf8NoBOM -NoClobber
$view = @('--save', $save, '--scene', 'Blocked.json')
$report = & $exe @view sight-check $check | ConvertFrom-Json -Depth 64
$report.shots[0].frames[1].failures[0].missed[0]
$report.shots[0].proposal.camera
```

The second check exits with 3. The tower at `[7,15]` blocks all five
probes for the mill. Check the same camera around the event and save
a new scene only if all shots can pass. Use fresh names.

```powershell
& $exe @view sight-check $check --fit Framed.json
if ($LASTEXITCODE) { throw 'Review the failed shots' }
& $exe --save $save --scene Framed.json sight-check $check
& $exe @view shot bend Before.png
& $exe --save $save --scene Framed.json shot bend After.png
```

The last two commands require Windows x64 with Direct3D 12. Keep the
same save, output size and wind. Inspect the images before accepting
the proposed edits. For the Bent Hook example, changing elevation from
9 to 17 degrees cleared all five probes at boundaries 320, 326 and 332
in the test run.

## Write a check

```json
{
  "version": 1,
  "shots": [
    {
      "id": "bend",
      "offsets": [-6, 0, 6],
      "subjects": [{"id": "mark:hook-mill", "min_clear": 5}]
    },
    {
      "id": "current",
      "offsets": [0, 175],
      "subjects": [
        {"id": "p1", "min_clear": 4},
        {"id": "p2", "min_clear": 4}
      ]
    }
  ]
}
```

- Choose 1 to 16 unique shot names from `plan`. Each has 1 to 8 unique
  subjects. Choose `p1` through `p4`, `guardian` or `mark:<landmark-id>`.
  Set each minimum to 1 through 5. Each subject must pass independently.
- Use 1 to 5 increasing integer offsets from −300 to 300 including zero.
  Omission selects only zero. Count 60 Hz boundaries relative to the
  resolved shot, including its authored shift. The camera tracks the
  same focus through this window. The check samples a fixed orbit and
  does not simulate a clip's arc or zoom.
- Keep the request within 16 KiB and the total at most 48 frames. Each
  window must fit the recording and stay on one side of each court
  transition. A shot on another map or an absent subject fails the
  check. Give each map its own request.
- The [single-frame sight report](expedition-sightlines.md) defines the
  probes, margins and omissions. The method can miss occlusion by a
  character or moving foliage. It cannot judge lighting, acting, wind
  or composition between samples.

## Consume the result

| Exit | Meaning |
| --- | --- |
| 0 | The check passed, or the requested new scene was written after verification. |
| 3 | At least one requested check failed. Read the JSON on stdout. No file was written. |
| 2 | The invocation, input or output failed. Read the diagnostic on stderr. |

`before_ok` describes the original scene. `can_fit` means every shot
already passes or has a verified proposal. Use `--fit NEW_SCENE` to write a copy. It also works when the original
passes unchanged. This exports the full
normalized scene to an unused file, including when the source is a
cooked game. It leaves the game and save intact. Recook the game with
the new scene to use it as its built-in view.

The report follows request order. `shots[].ok` and `frames` describe
the original. Each frame's `clear` counts follow the requested subject
order. Inspect `failures` for the missed probe names and nearby blockers.
Unresolvable shots have a `reason` instead of sampled frames.
`input_scene_blake3_256` identifies the compact serialization of the
validated scene. The request and output hashes cover the exact bytes.

To make a small source edit, match the shot ID, follow its `pointer`
and copy only `proposal.camera`. Check the edited file again. A
proposal contains the results for every offset. A failed check can
still offer individual edits even when the full scene cannot be fitted.

The check builds the static scene once and processes the visits in
boundary order. At the first failure in each shot it tries the bounded
orbit neighborhood from `sight`, keeping focus and favoring small
changes. Projection and static occlusion reduce the shortlist to at
most four choices. A second replay tests those choices against actual
frame geometry at all requested offsets, including earlier ones. A
single miss removes that choice. The search may miss a valid view.
The report counts shortlisted orbits and extra frame rebuilds.
