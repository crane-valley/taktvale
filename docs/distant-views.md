# Compare two distant Fir Creek cameras

Use the [dedicated Windows player](direct-forest.md#dedicated-player)
to render a forest walk and a camp at two independent world placements.
Change the observer origins while the cameras hold still. Rewind the
walk and leave the camp running. Compare each frame with a fresh player
rendering only that camera in the original site coordinates.

## Run the example

Use PowerShell 7, a matching [forest pack](forest-pack.md) and a fresh
output directory. These examples assume the executable is on the path.
The two planning commands need neither the pack nor a graphics device.
Run the capture on Windows x64 with a hardware D3D12 adapter.

```powershell
$lab = Join-Path ([IO.Path]::GetTempPath()) ("taktvale-views-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $lab | Out-Null
$plan = Join-Path $lab 'plan.json'
$out = Join-Path $lab 'pair'
taktvale-fir-creek creek view-plan | Set-Content -Encoding utf8NoBOM -LiteralPath $plan
if ($LASTEXITCODE) { throw 'Plan failed' }
$checked = taktvale-fir-creek creek view-check $plan | ConvertFrom-Json -Depth 32
if ($LASTEXITCODE) { throw 'Invalid plan' }
$checked.frames[0] | Select-Object tick, cut, eye_region
taktvale-fir-creek creek --size hd --draws indirect --particle-blend split views fir-creek.tvf $plan $out
if ($LASTEXITCODE) { throw 'Inspect the capture and views.json' }
taktvale-fir-creek creek verify-views $out
if ($LASTEXITCODE) { throw 'Evidence check failed' }
```

Open `index.html` in the new folder. The slider scrubs both views.
Select **Show isolated renders** to switch both pictures to the local
controls. Click either picture to open the full PNG. The JSON files
contain the plan, scene, lighting, effects and measurements.

To replay a saved look, pass `--look DIR` before `creek` and
`--scene DIR/scene.json` after it. Pass the saved `plan.json` and
choose a new output folder. Use the same quality, drawing and particle
options for an exact comparison. The command stores the renderer and
build identity, including the hash of the forest directory. Keep the
original pack available.

## Author the two tracks

A version 1 plan contains exactly two entries in `views`. A view
has a fixed `anchor`, a `camera` name and 1–16 `frames`. Use the
same number of frames for both views. Use named JSON fields in a
regular file no larger than 32 KiB. Each frame specifies four fields.

| Field | Meaning |
| --- | --- |
| `tick` | Local 60 Hz sample. Use 0 through the route end for `walk` or up to 1,000,000 for a named camera. Repeated ticks and seeks are permitted. |
| `origin` | Choose `region` for the lower corner of the eye's 64 m region, `eye` for the nearest eye lattice point or `site` for the forest anchor. |
| `offset` | Signed XYZ translation in units of 1/4096 m applied to both eye and aim. Stay inside the existing local camera bounds. |
| `cut` | Clear only this view's previous camera before recording it. Backward time and incompatible poses also reject old images. |

The anchor is an absolute XYZ integer triple in the [world convention](world-conventions.md).
Keep two full regions clear at each end of the coordinate range. The
forest geometry remains in the local coordinate system of that site.
Each snapshot splits eye and target into an integer offset from the
observer origin and a signed sub-grid residual in grid units. Calculate
the region with floor semantics, including a negative residual at zero.
Subtract the site from the observer origin and add the integer offset
before converting the bounded result to meters. This preserves local
detail even near the extremes of the global coordinate range.

A separate local control applies the requested offset to the authored
camera without using any world coordinates. Both paths must produce
identical local eye and aim values before drawing. A change of observer
origin never shifts the forest meshes, shadow maps or particle sources
in GPU space. The local clock, procedural seed and wind stay fixed to
each scene. No command moves an authoritative object.

## Read the comparison

The player takes an isolated sequence for each camera, then keeps
two native clients alive and alternates which draws first. The two
clients share source data. Each owns its GPU textures, geometry stream,
wind, particle data and temporal targets. Submissions are serialized
for readback. The default is 1280 × 720. The only larger option is
`--size 1080`. History is enabled throughout.

* Require at most one code value of RGB error per channel, in at most
  one pixel per thousand, in each frame. Require opaque PNGs. Record
  counts, maximum channel error and mean absolute RGB error separately.
* Require identical wind and particle **records** and previous-camera
  decisions. A first frame, explicit cut or rewind must start fresh.
  At the same pose and tick, switching only the origin must preserve
  history. Individual pixels can still reject old color at a depth edge.
* Inspect `motion.aim_previous_minus_current_uv` for the previous and
  current unjittered projections of the same aim point. A pure origin
  change gives zero. An absent projection yields null. This checks a
  single stationary point. It leaves per-pixel velocity testing open.
* `draw_and_readback_us` includes CPU preparation, rendering, the
  completion wait and readback. It excludes PNG processing, device
  startup and presentation. Allocation counters describe specific
  resources. They overlap and cannot be summed to obtain peak VRAM.

`creek verify-views DIR` reads saved files without drawing or opening
the source pack. It checks the camera schedule, scene, look, image
names, dimensions, pixel digests, comparison, summary and embedded
gallery. Keep the tool and gallery template from the same revision.
The check detects accidental changes. It cannot authenticate a
recording or independently measure a reported time.

## Local results

The measurement build used forest startup changes through `fdac213`
and the paired recorder before adding offline verification. Its
executable SHA-256 was
`d9d97f4d29312e2696533434f42a57dacad6b5e5eb6c354b50cd19c8689b56ea`.
On the forest pack with directory digest
`4fce786aff66d095733217b34d2cae0d31702a9bac5e4049441bfd8f4364befe`,
the default two observers crossed different seams. The walk entered Z
region −2147483644. The camp entered X region 2147483644. Switching
to the eye and then to the site at the same tick left the measured
aim displacement at zero on both cameras. On the fifth pair the walk
rewound, dropping its history. The camp retained its own. The next
pair accepted both previous cameras.

Each row below compares 12 frames against isolated controls on the
same RTX 4070 Ti, driver 32.0.16.2147, at 1280 × 720 with 4× MSAA.
These are two separate configurations. They do not isolate the effects
of any one option.

| Configuration | Exact frames | Changed pixels across 11,059,200 | Maximum RGB difference | Matching camera decisions and effect records |
| --- | ---: | ---: | ---: | ---: |
| Full, indirect draws, split particles | 12 | 0 | 0 | 12 |
| Lean, direct draws, standard particles, debug layer | 1 | 24 | 1 | 12 |

A second Full run using the offline verifier build (executable SHA-256
`f0e61761280fc9418cd53d54181f692474a1b729d274868e514ae7f42db3ca5d`)
reproduced all 24 image digests from the Full run above. The recorded
camera decisions matched all 12 isolated controls again. A retake with
the saved look, scene and plan produced 24 byte-identical PNG files.

The reported history allocation was 29,523,968 bytes per client.
The Full indirect log recorded 86–87 indexed water reflection draws
for the walk and none at camp. Both observer tracks submitted near
and far shadows.

## Limits

This is a two-camera capture test for small, independently placed sites.
It covers the observer-to-site conversion and independent history.
It does not stream one continuous forest across the gap or move
geometry between GPU origins. Each renderer retains its own working set.
Full actor motion, listener-relative sound, moving GI volumes, per-pixel
disocclusion counts, live split-screen performance and server capacity
remain separate [acceptance cases](world-audit.md#acceptance-cases).
