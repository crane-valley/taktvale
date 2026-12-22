# Comparing shots around the fire

Use `--particle-blend split` to reduce variation between native Fir Creek
captures. Try it if repeating an unchanged shot gives slightly different
pixels near the fire. Leave the default `standard` for play and for
timing the usual player.

From the [dedicated player setup](direct-forest.md#dedicated-player),
choose fresh output directories. Use the same binary, pack and driver.

```powershell
$View = @('--quality','lean','--light','night','--wind','gale','creek')
& $Fir @View --size hd --validation debug --particle-blend split clip $Pack walk 752 12 4 first
& $Fir creek check first
& $Fir creek --validation debug retake $Pack first repeat
& $Fir creek --validation debug --particle-blend standard retake $Pack first control
```

Inspect `changed_frames` and `creek.json`. The first retake inherits
`renderer.particle_blend = "split-4x-v1"`. The second overrides it.
Recordings without this field use standard blending by default.
A combined viewer must select `--backend native` for split blending.
The renderer rejects unknown mode records, including split recordings
attributed to a different implementation.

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

Use `forest_compare pack-images` across pack identities and `images`
within one pack. The directory SHA-256 digests were
`b237561523f721c710bda2a4491b82d4dacde587ceb08708d4a78d0f98e175cf`
and `33e0e6f8e50e5e49eb3700369c9a9b7344b9958a8e69719fae0f57ab4c622a45`.
Three fresh processes per view also repeated the same pixel hash for
`crossing` and `embers` at tick 146 with the compressed pack, Lean,
dusk, gale, 720p and a warm graph. These checks cover one device.
Use simulation state and input history for gameplay determinism.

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
