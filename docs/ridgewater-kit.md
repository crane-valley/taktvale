# Ridgewater field kit

Ask for an animal and a sequence of actions. The [field camera](ridgewater-camera.md)
finds one subject, suggests viewpoints and makes an editable photo album.
This is a small exercise for a player or a coding agent. It runs on a saved
observation with no editor or server.

## Try it

Extract the whole Windows x64 archive into a fresh private folder with
write access. The included [guide](../viewer/examples/playkit/RIDGEWATER.md)
covers the first shot and a retake. Play the [viewfinder assignment](ridgewater-viewfinder.md)
or make an automatic album. Launchers check each new album before opening
its local `index.html`. Set `TAKTVALE_NO_OPEN=1` in a test harness to skip
opening the album and pausing. Play still opens its game window unless
running a hidden test. Inspect the exit status.

| Launcher | Input | Task |
| --- | --- | --- |
| Play | `three-moments.json` | Pick your own shots and save a journal. |
| Start | `river-bank.json` | Follow a hart through six moments on the bank. |
| Short Trail | `three-moments.json` | Find the first rest, walk and flight of one hart. |
| Retake | `camera.json` | Apply your lens or lighting changes to the initial six shots. |

The camera exits after capture. The contact sheet uses local images, plain
HTML and CSS. The full album also contains the routes of every traveler.
Share just the photographs when others should not receive those plans.

## Give an agent a brief

Save this as `first.json`. The earliest complete sequence on `dusk.rwv`
belongs to hart 2148008960 at ticks 0, 6 and 84. No subject or time is
specified in the brief.

```json
{
  "version": 1,
  "kind": "hart",
  "radius_m": 37,
  "min_gap_ticks": 1,
  "shots": [
    { "motion": "rest" },
    { "motion": "walk" },
    { "motion": "flee" }
  ]
}
```

Use PowerShell 7 in the extracted folder. Use fresh names for every output.

```powershell
$Camera = '.\taktvale-ridgewater.exe'
& $Camera --help
& $Camera compose dusk.rwv first.json |
    Out-File -Encoding utf8NoBOM -NoClobber first-camera.json
& $Camera check dusk.rwv first-camera.json first.json
& $Camera shoot dusk.rwv first.json Original
& $Camera audit Original
```

`compose` emits only the editable camera JSON on success. `check` inspects
it without rendering. `shoot` does both selection and rendering and keeps
the brief in the album. On command failure, read the JSON error and stop.
Do not pass an error response on as a new camera.

A brief is at most 4 KiB of UTF-8 JSON. Use version 1 and named fields.

| Field | Rule |
| --- | --- |
| `kind`, optional `subject` | `hart`, `hare`, `boar` or `traveller`. An ID pins the same subject across every shot. |
| `radius_m` | Integer 1–37, inclusive horizontal range from the observer at each selected moment. |
| `min_gap_ticks` | Integer 1–36,000 between consecutive matches. One second spans 60 ticks. Only delivered observations are eligible. |
| `shots` | One to eight objects in order. Each requires a `motion` of `rest`, `walk` or `flee`. Optional integer `from` and `through` set inclusive tick bounds in 0–36,000. |

Each subject takes its earliest eligible moment per shot. An earlier
match can only leave more time for later shots under the minimum gap rule.
Rank complete sequences by earliest finish, earliest start, smallest
initial squared distance and smallest ID. No result means one subject
could not complete the sequence. Read the longest matching prefix and next
shot in the error. A gap in the observations says nothing about what
happened between them.

## Keep one moment and widen the view

```powershell
$Shot = Get-Content Original/camera.json -Raw | ConvertFrom-Json
$Shot.cues = @($Shot.cues[2])
$Shot.cues[0].fov_y = 48
$Shot | ConvertTo-Json -Depth 12 | Out-File -Encoding utf8NoBOM -NoClobber wide.json
& $Camera photo Original/route.rwv wide.json Wide
& $Camera compare Original Wide
& $Camera photo Original/route.rwv Original/camera.json Restored
& $Camera compare Original Restored
```

Expect one match from view 3 to view 1, one changed image at tick 84 and
`fov_y` as the only camera edit. On restoration, look for three matching
shots and no camera edits. Review any pixel changes on the same machine
before comparing devices.

## Read the evidence

- `audit ALBUM [BRIEF]` verifies the recorded views by replay, recomputes
  the actor and lens data, checks the district sizes and pass order, and
  validates the PNG files, dimensions and decoded RGBA digests. It rebuilds
  the Markdown report and, for format 2, the local contact sheet. Legacy
  format 1 albums contain the Markdown report alone. Every frame uses a
  name derived from its index and tick. Keep the original inputs and
  reports together in a trusted directory.
- Stored briefs are checked automatically. An additional brief supplied
  on the command line must also match. The test requires one subject,
  all actions in order and each projected body center inside the frame.
  It does not grade composition, occlusion, sharpness or silhouettes.
- `compare ORIGINAL RETAKE` audits both albums and requires a common
  observer and view history. It pairs the first, second and subsequent
  appearances of a subject at the same tick in shot order. Indices are
  one-based. Read `matching_shots`, `added`, `removed` and the individual
  pairs before interpreting `changed_images`, which counts only matched
  shots. Equal histories may come from different files, for example
  from a repaired observer stream and a reference.
- Simulation integers are exact. Authored floating values are checked
  at camera precision. Reconstructed float measurements allow an absolute
  difference of 0.00002. Device identifiers and timings are reported by
  the capture process. The audit checks their expected structure where
  needed and cannot reproduce the hardware, prove a render took place or
  authenticate a file. Both digests and images can be replaced together.

## Build and exercise the archive

Use the pinned Windows Rust toolchain and [native prerequisites](direct-forest.md).
Set `TAKTVALE_DXC` to the x64 SDK compiler. From the repository root with a
populated Cargo cache, prepare the
[artifact launcher](artifact-retention.md#project-commands).

```powershell
$Manifest = 'viewer/ridgewater/Cargo.toml'
& $Artifacts run $Scratch cargo ridgewater-tests local -- cargo test --frozen --manifest-path $Manifest --all-targets
& $Artifacts project $Scratch . playkit ridgewater --ridgewater
```

The [packager](../viewer/examples/playkit/ridgewater.rs) builds the standalone
executable with a static runtime, collects notices, creates a recording from
the [shared route](../action/examples/ridgewater.json) and prepares the initial
camera. It extracts and verifies the contents, runs the installed camera with
the compiler variable removed, rehearses the field assignment, captures
three frames, retakes one and checks
the difference. The reported directory holds the ZIP and its SHA-256 file under `dist`.
This exercises a local installation on the build machine. A fresh OS and
other GPUs require separate testing.

The Windows player needs D3D12 for capture. The source CLI can also
practice, compose, inspect, check, audit and compare on Linux without a GPU.
The PNG reader is confined to the field tool and adds no server requirement.
