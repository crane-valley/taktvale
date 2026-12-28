# Comparing shots around the fire

For an exact image check, pass `--exact` to both the native Fir Creek
capture (`shot`, `album` or `clip`) and its `retake`. This selects split
particle blending on both sides. Play, timing and ordinary captures
still default to `standard`.

From the [dedicated player setup](direct-forest.md#dedicated-player),
choose fresh output directories. Use the same binary, pack and driver.

```powershell
$View = @('--quality','lean','--light','night','--wind','gale','creek')
& $Fir @View --size hd --validation debug --exact clip $Pack walk 752 12 4 first
if ($LASTEXITCODE) { throw 'Reference capture failed' }
& $Fir creek check first
if ($LASTEXITCODE) { throw 'Invalid reference' }
& $Fir creek --validation debug --exact retake $Pack first repeat
if ($LASTEXITCODE) { throw 'Exact retake failed' }
```

A combined viewer also needs `--backend native` on both commands.
The exact retake requires native 4× MSAA and
`renderer.particle_blend = "split-4x-v1"` on both sides. Existing native
split references work. Recapture a standard or unmarked reference in a
new directory. Changing its metadata cannot change the original pixels.

A single changed RGBA byte fails the exact retake after writing the
images, `creek.json` and `retake.json`. Inspect `changed_frames` and the
per-frame records. For two saved directories, use
[`forest_compare --exact images`](../viewer/examples/forest_compare/usage.md#exact-image-checks).
For cache behavior, run the [restart check](direct-forest.md#check-pixels-after-a-restart).

Without `--exact`, retakes inherit the recorded blend mode and report
differences without failing. An absent mode means standard. To measure
the cost or visual effect of switching modes, use an explicit
`--particle-blend standard` or `--particle-blend split` in an ordinary run.

## What changes

The particle pass uses two graphics pipeline states with the same shaders
and root signature. Their [sample masks](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/ns-d3d12-d3d12_graphics_pipeline_state_desc)
select samples 0 and 1, then 2 and 3, of the four-sample HDR target.
Each covered sample receives the same sprites in the same order with
the same depth test. The pass resolves color once, after both draws.
The particle shader must remain independent of the selected coverage
mask. Recheck this assumption if adding centroid interpolation, coverage
inputs or shader side effects. See the
[output merger rules](https://learn.microsoft.com/en-us/windows/win32/direct3d11/d3d10-graphics-programming-guide-output-merger-stage).

For the Lean walk above at tick 752, `graph` reported 774 to 775 draws
cold and 246 to 247 warm with the debug layer. Resources, pass counts
and dependency edges stayed fixed. Use direct geometry draws for
`graph`. The split is independent of indirect mesh submission in clips.
The software adapter regression test checks overlapping sprites, the
extra draw and resolved pixels.

## Evidence and limits

Windows x64, RTX 4070 Ti, driver 621.47. Local probes at 1280 by 720
on the night walk above found matching sprite buffers and matching
resolved HDR color before particles. After blending and resolving with
all emitters, two repeats differed from the first at 225 and 196 pixels,
by at most two half-float codes per channel. A constant color fragment
shader still showed variation. Disabling blending in that control
removed it. Splitting the pipeline masks gave matching resolved HDR
in the repeated control. These probes do not identify a particular
rounding instruction or driver defect.

The player then compared 12-frame clips against the same clips from
the [compressed mesh pack](mesh-compression.md). Both used split blending,
gale wind, 720p, the debug layer and `walk 752 12 4`. Each row covers
11,059,200 pixels per comparison. The last column counts pixels that
changed when forcing standard blending on a compressed-pack retake.
The largest RGB difference in those two controls was one 8-bit code.

| Settings | Raw vs compressed | Compressed vs retake | Standard control |
| --- | ---: | ---: | ---: |
| Lean, night, direct, temporal off | 0 | 0 | 27,621 |
| Full, dusk, indirect, wind history | 0 | 0 | 41,573 |

To check for a perfect match, use `forest_compare --exact pack-images`
across pack identities and `forest_compare --exact images` within one
pack. Omit `--exact` for the standard control. The directory SHA-256 digests were
`b237561523f721c710bda2a4491b82d4dacde587ceb08708d4a78d0f98e175cf`
and `33e0e6f8e50e5e49eb3700369c9a9b7344b9958a8e69719fae0f57ab4c622a45`.
Three fresh processes per view also repeated the same pixel hash for
`crossing` and `embers` at tick 146 with the compressed pack, Lean,
dusk, gale, 720p and a warm graph. These checks cover one device.
Use simulation state and input history for gameplay determinism.

## Restart investigation

At `07c29da`, a Full daytime crossing at tick 148 differed by one green
and one blue code when replacing an older pipeline library. The old
file failed the recipe check before the payload was read. The rebuilt
library matched one created from an empty cache byte for byte.

On the same RTX 4070 Ti, instrumented runs reproduced the two changes
with the application cache disabled. In a 64 × 64 readback around the
smoke, the camera, sprite data, background and depth matched. Four-sample
color differed at 53 pixels before resolve, at 48 after resolve and at
two in the final image. Disabling blending removed the difference in the
controlled comparison. A constant nonzero color retained it. These
observations do not identify a driver mechanism.

Eight additional unmodified player runs without the application cache
matched the reference at tick 148. One differed at a separate pixel at
tick 146. Split blending matched across cache bypass, creation and reuse
at all three ticks. Switching the same shot from standard to split changed
42 pixels at tick 148, so always generate both sides in the same mode.

## Cost

An earlier local probe on `4df1541` switched the same masks in one
executable on the same GPU and an i5-13500. Use a queued 64-frame
`trace` at 1080p with direct geometry draws, night, gale, validation off
and the original pack. Alternate the order of standard and split over
four pairs. The table pools frames with matching submitted triangle
counts, excluding three walk pairs of frames. Times are GPU milliseconds
at p50 / p95 / p99. The particle interval includes the color resolve.

| View | Pairs | Particle standard | Particle split | Total standard | Total split |
| --- | ---: | --- | --- | --- | --- |
| Full embers | 256 | 0.292 / 0.659 / 0.835 | 0.540 / 1.286 / 1.640 | 7.195 / 7.541 / 7.752 | 7.470 / 8.188 / 8.475 |
| Lean embers | 256 | 0.293 / 0.663 / 0.855 | 0.543 / 1.295 / 1.663 | 3.770 / 4.220 / 4.335 | 4.007 / 4.745 / 5.128 |
| Full walk | 253 | 0.243 / 0.662 / 0.879 | 0.415 / 1.306 / 1.719 | 6.976 / 7.344 / 7.697 | 7.102 / 7.939 / 8.431 |

These short comparisons measure the extra blending work. They predate
the compressed reader and say nothing about cold storage or startup.
