# Fir Creek canopy materials

## Constant normal maps

The [native player](direct-forest.md) can draw a whole atlas from one
normal value when every texel in every mip encodes that value.
The input pack stays intact. Loading still includes the complete material
read and digest check. This optimization affects the D3D12 upload, the
resident textures and the [command graph](direct-forest.md#inspect-a-command-graph).

The [loader](../rhi/d3d12/src/forest/scene/data.rs) checks the number of
layers, the exact length of the mip chain and every 16-byte block.
[BC5 UNORM](https://learn.microsoft.com/en-us/windows/win32/direct3d10/d3d10-graphics-programming-guide-resources-block-compression#bc5)
encodes two channels. The accepted block repeats
`80 80 00 00 00 00 00 00` twice. It selects 128/255 throughout.
Keep this value through sampling and remapping. Substituting zero for the
tangent-space XY components would change the decoded normal.

The first matching material owns one 4 × 4, one-mip texture. Every
matching table uses its normal plane. Each material keeps its own
colour, packed properties and flags. The graph records the physical
owner for all those reads. Array layers, alternate encodings, mixed
blocks and detailed mips use the normal upload path. A repeated block
alone could carry a pattern whose frequency would change under scaling.
The [shader](../viewer/src/expedition/gpu/woodland/layers.wgsl)
samples the channels with wrapping and never queries the normal map
dimensions. Recheck this assumption if the sampler or shader changes.

### Check a local pack

Use a dedicated Windows x64 release build and the same pack for all
runs. In PowerShell, set `$Fir` and `$Pack` as in the
[build instructions](direct-forest.md#dedicated-player).

```powershell
& $Fir --quality full creek --size 1080 trace $Pack queued 80 crossing > run.json
$run = Get-Content -Raw run.json | ConvertFrom-Json -Depth 80
$run.direct.meshes | Select-Object image_bytes, image_upload_bytes, flat_normal_maps
$run.dxgi_after_drain.local.current_usage_bytes
& $Fir --quality full --light dusk --wind gale creek --size hd --validation debug --tick 146 --temporal wind graph $Pack crossing warm > graph.json
```

`image_bytes` includes material planes selected for this preset, sky
and the ambient field. `image_upload_bytes` counts that payload after
sharing, excluding row padding and allocation overhead. `flat_normal_maps`
counts the source planes, including the owner. A single 4 × 4 match
saves zero bytes. Compare [DXGI CurrentUsage](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_4/ns-dxgi1_4-dxgi_query_video_memory_info)
only on the matched adapter. It covers the application's local memory
at the end of the run and can include other allocations.

With Windows Graphics Tools, run the [two software adapter tests](../rhi/d3d12/src/forest/scene/normal_tests.rs)
using `cargo test --release --locked --manifest-path rhi/d3d12/Cargo.toml --features forest --lib normal_tests -- --ignored --test-threads=1`.
The render test samples an equivalent full chain with selector one.
Changing just the last mip or redirecting the colour to the owner
must change the image. Debug-layer warnings fail the test.

### Results on one desktop

The control was `dd1ecf1` on an i5-13500 with an RTX 4070 Ti, driver
621.47. The original TVF directory SHA-256 was
`b237561523f721c710bda2a4491b82d4dacde587ceb08708d4a78d0f98e175cf`.
Nine distant crown maps qualified in each preset. Full used 1,024²
maps, Lean 512². Repeating the command above in fresh processes with
alternating order gave these readings, control → shared.

| Preset and camera | Pairs | Payload bytes | Local usage after drain (MiB) |
| --- | ---: | ---: | ---: |
| Full crossing | 4 | 381,331,500 → 368,748,652 | 642.29 → 629.97 |
| Full walk | 4 | 381,331,500 → 368,748,652 | 646.66 → 634.35 |
| Lean crossing | 2 | 104,507,436 → 101,361,772 | 312.20 → 308.89 |

All pairs ended with matching mesh page counts and uploaded mesh bytes.
The warm graph at the crossing lost eight texture resources in each
preset. Both retained their pass counts and dependencies. Daylight
shots and warm dusk graphs at tick 146 matched pixel hashes at 720p.

In a separate debug-layer check, use `--wind gale` and
`creek --size hd --validation debug --draws indirect` with
`clip PACK walk 752 12 4 OUTPUT`. Use dusk and `--temporal wind` for
Full, night and `--temporal off` for Lean. In two comparisons per preset,
12 to 14 pixels in Full and 23 in Lean differed out of 11,059,200.
Repeat runs of the same executable also differed by 12 to 25 pixels.
The largest channel delta was one code in each comparison. The repeat
differences clustered around the fire. The [earlier fire test](direct-forest.md#inspect-a-command-graph)
also saw small differences. A [follow-up test](particle-blending.md)
found a way to repeat the fire shots on this adapter. It did not
establish the underlying hardware or driver behavior.

### Timing limits

The same 1080p queued traces used direct draws with validation off.
Check camera, tick, shader identity, preset, effects and light. Exclude
pairs of rows if either uploaded meshes or used fallback instances, or
if any of the four submitted triangle counts differed. Two walk pairs
differed in the main view at row 8. The trace cannot establish identical
draw order or page identities from counts alone.

Pool the remaining rows by preset and camera. The values below are
nearest-rank p50 / p95 / p99 in milliseconds. GPU total excludes mesh
and wind transfers. CPU frame time includes queue pressure.

| Preset and camera | Rows per build | GPU total | CPU frame |
| --- | ---: | --- | --- |
| Full crossing | 320 | 7.794 / 8.300 / 8.379 → 7.705 / 7.781 / 7.915 | 7.786 / 8.357 / 8.581 → 7.689 / 8.114 / 8.449 |
| Full walk | 257 | 6.885 / 7.236 / 7.337 → 6.852 / 7.205 / 7.315 | 6.895 / 7.647 / 8.120 → 6.847 / 7.418 / 7.871 |
| Lean crossing | 160 | 3.422 / 3.460 / 3.628 → 3.404 / 3.434 / 3.585 | 3.423 / 3.611 / 3.777 → 3.390 / 3.646 / 3.883 |

Choose sharing for the reproducible memory reduction. These short
runs show mixed CPU results. Full crossing encode p50 rose from 1.222
to 1.299 ms and Lean frame p99 rose slightly. Full renderer setup p50
was 743 → 765 ms at the crossing and 746 → 789 ms in the walk.
There is no general speed or startup claim.

## Far shadow filtering experiment

A separate local diagnostic varied the far sun sampler on the three
mature fir crown atlases. It left the near cascade, wind, geometry
and camera alone. At 720p Full, crossing tick 146, compare each far
D32 depth at 2,048² to the corresponding four samples of a 4,096² map
with the same projection and the original sampler. The mean absolute
difference is a depth consistency check. The higher resolution control
can also have aliasing and mip bias.

| Far sampler | Mean absolute depth difference | Far GPU p50 in two runs (ms) |
| --- | ---: | ---: |
| 2× anisotropic, current | 0.006867 | 0.670 / 0.664 |
| Point | 0.008509 | — |
| Trilinear | 0.007754 | — |
| Trilinear with −1 mip bias | 0.007102 | 0.597 / 0.598 |
| 8× anisotropic | 0.006716 | 0.898 / 0.897 |

The timing probe rotated the order of three variants over two
80-frame queued crossing runs per variant. Submitted triangle counts
agreed at each tick. Point sampling changed 615,226 far depth texels
and 50,873 final pixels. Higher anisotropy had a small depth advantage
at a substantial GPU cost. Keep the current filter. The experimental
sampler switches and depth dumps were local probes only.

## Near sun cutouts

The native Full player uses 2× anisotropy with a −0.125 mip bias
for the alpha test in the near sun map. The slight bias favors a
finer mip to keep more of the branch silhouettes. It is independent
of rasterizer depth bias. The far sun still uses unbiased 2× sampling.
Local lights and color draws keep their 8× setting. Lean keeps its
original 2× sampling throughout. Geometry, the shared wind field,
shadow resolution and receiver filtering are unchanged.

Only the cutout tile at sampler register 2 gets the bias. The
[program selection](../rhi/d3d12/src/forest.rs) uses the two sun
views in camera order. The extra root signature and pipeline are
created at setup. Full without history now creates 22 pipelines.
There is no additional per-frame allocation or texture. The isolated
[branch test](direct-queue.md) still accepts the reference anisotropy
without the bias.

### Cutout filter controls

A local trial kept the depth projection and changed the near sun
[static sampler](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/ns-d3d12-d3d12_static_sampler_desc)
on Full. The material alpha cutoff stayed at 0.48. The maximum
[anisotropy](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/ne-d3d12-d3d12_filter)
does not specify the actual number of samples taken.

At the crossing on tick 146, compare each 2,048² near D32 value
with its four corresponding samples from an 8× anisotropic 4,096²
render. Mean absolute normalized depth error was 0.005028 with the
original 8× sampler, 0.005026 with 4× and 0.005047 with 2×. A −0.125
mip bias at 2× reduced it to 0.004991. Trilinear filtering with
a −0.75 bias reached 0.004983, but changed many more final pixels.

For a second check, capture ten 720p frames each at the crossing
from tick 140 and on the walk from 460, and twelve in the canopy
from 290. Use stride 1, gale, no history. Compare each frame with
a 1440p capture at the same tick using the original filter and larger
shadow maps. See the [stability metrics](../viewer/examples/forest_compare/usage.md#compare-temporal-stability-against-a-spatial-reference).
The reference can itself alias. The larger maps also change other
shadows. Neither check establishes ground truth.

| Filter | Crossing temporal error | Walk temporal error | Canopy temporal error | Crossing pixels over 24 |
| --- | ---: | ---: | ---: | ---: |
| 8× | 0.009085 | 0.017251 | 0.032250 | 0 |
| 2× with −0.125 | 0.009092 | 0.017237 | 0.032250 | 4,812 |
| Trilinear with −0.75 | 0.009138 | 0.017231 | 0.032302 | 23,497 |

Temporal error is the mean absolute first difference of signed
linear luminance error. The final column compares the 9,216,000
crossing pixels directly to the original 720p frames. A pixel
counts if any RGB channel differs by more than 24 codes.

### Release check

Compare `c4be1a1` and this change on an RTX 4070 Ti (621.47)
and i5-13500 with the same uncompressed pack. From the
[native player](direct-forest.md) run these commands for the two
builds, reversing the starting order for each successive pair.
Leave validation, history, indirect draws and capture instrumentation
off during timing.

```powershell
& $App --quality full creek --size 1080 trace $Pack queued 150 crossing
& $App --quality full creek --size 1080 trace $Pack queued 180 walk
```

Four pairs per camera. Check tick, camera, pack, shaders and look.
Exclude both rows when either side uploaded meshes or used fallback
instances, or any submitted triangle count differed. No crossing
rows were excluded. Of 720 walk pairs, 46 had uploads, 18 used
fallback instances and 2 had different counts, for 62 excluded pairs
after overlap. Counts do not prove identical page or draw order.
The table gives nearest-rank p50 / p95 / p99 in milliseconds.

| Camera | Rows per build | Near sun | GPU total | CPU frame |
| --- | ---: | --- | --- | --- |
| Crossing | 600 | 1.070 / 1.135 / 1.293 → 1.038 / 1.095 / 1.262 | 7.672 / 8.135 / 8.338 → 7.679 / 8.098 / 8.339 | 7.683 / 8.290 / 8.772 → 7.679 / 8.535 / 11.602 |
| Walk | 658 | 1.007 / 1.019 / 1.178 → 0.975 / 1.013 / 1.197 | 6.831 / 7.235 / 7.610 → 6.836 / 7.242 / 7.498 | 6.813 / 8.037 / 13.588 → 6.818 / 7.601 / 8.135 |

Near medians fell in each of the eight pairs. Total GPU medians
were essentially flat. Frame tails were variable, with a regression
at the crossing. The first pipeline setup took 546 → 569 ms, then
8.8–13.8 ms across both builds. Driver cache state was uncontrolled.
Recheck full frame cost and setup on other adapters. A separate trial
sending only clip position and UV to the shadow pixel stage showed
mixed results across the two views, so the player keeps the original
vertex program.

The release builds also captured 720p gale clips with stride 1.
During the ten-frame daytime walk from 460, mean absolute RGB change
was 0.154 codes. From crossing tick 300 at dusk over eight frames,
the mean was 0.040 with 677 of 7,372,800 pixels over 24 and a peak of
142. Local shadow boundaries can move despite the small mean. All
5,529,600 pixels matched in the six-frame Lean canopy clip from
290 with split particle blending. The optional filter settings and
depth readback used to select the bias stayed in the local probe.

## Distant fir outlines

Use the [optional cook modes](forest-pack.md#compare-distant-fir-shapes)
to change the last of three mesh levels for the three mature firs.
The default reproduces the original pack byte for byte on the test PC.
`outline` trades vertices for fewer pixel shader invocations in the main
view, reflection and far shadow. Keep it optional while evaluating wind
motion, other GPUs and more varied lighting.

Each of four projected sheets has 12 horizontal bands. Each edge includes
the widest footprint of the two adjacent bands with a 12-texel guard in
both axes. Limit coverage to the original projection. Empty edges take
the full width. Neighboring bands share two vertices. This encloses the
nontransparent base texels before motion. Coarse mip levels, anisotropic
filtering, block compression and the deformed shape can change coverage.

The outline grows each mature distant fir from 16 to 104 vertices and 8 to
96 triangles. The complete raw archive grows by 12,681 bytes. Comparing
region digests confirmed that only the three last mesh pages changed
among 141 pages, 40 materials and two skies across all four modes.

### Matched work and time

Use the Windows x64 native player built from `217e9a8`, Full, default
scene and wind, 1920 × 1080, validation off, RTX 4070 Ti, driver 621.47.
For each pack run `creek --size 1080 --tick TICK workload PACK VIEW`.
Sum `ps_invocations` over the `fir-far-*` draws by view. These
[pipeline counters](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/ns-d3d12-d3d12_query_data_pipeline_statistics)
measure shader invocations. Measure elapsed time separately without
the draw counters.

| Camera and tick | Far shadow, millions | Main, millions | Reflection, millions |
| --- | ---: | ---: | ---: |
| walk 466 | 54.71 → 38.09 | 5.68 → 2.07 | 1.69 → 0.92 |
| crossing 146 | 55.52 → 38.50 | 15.24 → 9.33 | 2.47 → 1.63 |
| canopy 146 | 54.43 → 37.91 | 8.46 → 6.62 | No such draws |

At the crossing the far shadow submitted 5,704 → 68,448 triangles for
these materials. With `creek --size 1080 trace PACK queued 144 VIEW`,
alternate three pairs per view and reverse the first pack between views.
Check each pair with `forest_compare pack-timing`. Pool all 432 samples
per side per view including streaming. Times below are milliseconds
for sheets → outline, nearest rank. Offscreen timings exclude presentation.

| View and scope | p50 | p95 | p99 |
| --- | ---: | ---: | ---: |
| walk, far shadow | 0.675 → 0.627 | 0.730 → 0.643 | 0.739 → 0.653 |
| walk, GPU total | 6.877 → 6.690 | 7.257 → 6.998 | 7.440 → 7.095 |
| crossing, far shadow | 0.678 → 0.628 | 0.691 → 0.645 | 0.699 → 0.656 |
| crossing, GPU total | 7.704 → 7.574 | 7.832 → 7.740 | 7.937 → 7.803 |

Excluding pairs with uploads or fallback instances leaves 384 walk
samples per side. GPU p50 then goes from 6.877 to 6.717 ms. All six
steady-state pairs had lower GPU medians. In an earlier two-pair,
76-frame probe the walk medians were close and one pair regressed.
These short runs do not establish a frame rate or power saving in play.

### Motion and coverage

Use `--quality full --wind gale creek --size hd clip PACK VIEW FIRST COUNT 1 OUT`.
Run `forest_compare pack-images` on the matching clips. The wind shader
samples the height and horizontal distance of each vertex. The original
sheet interpolates motion from the corners. Both the additional vertices
and the change in width affect the result. Values are mean absolute RGB
errors in 8-bit codes relative to sheets. The last column counts outline
pixels changed by more than 24 codes on any channel.

| View, first tick and count | Bands | Outline | Outline outliers |
| --- | ---: | ---: | ---: |
| walk 460 × 8 | 0.1145 | 0.1166 | 6,270 / 7,372,800 |
| crossing 140 × 8 | 0.3077 | 0.2987 | 11,800 / 7,372,800 |
| canopy 140 × 6 | 0.1462 | 0.1638 | 8,600 / 5,529,600 |

With `--wind calm` on ticks 140 and 141 the crossing and canopy clips
had 6 and 10 outline outliers respectively out of 1,843,200 pixels each.

For a separate comparison, capture `branches` at `--size 1440` on the
same gale schedules. Compare both HD candidates to that one reference
with [pack-stability](../viewer/examples/forest_compare/usage.md#compare-temporal-stability-against-a-spatial-reference).
Use full frames, spatial rendering and a linear-light 2 × 2 box filter.

| View | Mean absolute luma error | Mean absolute second difference of signed error |
| --- | ---: | ---: |
| walk | 0.011570 → 0.011571 | 0.028466 → 0.028473 |
| crossing | 0.018310 → 0.018296 | 0.012281 → 0.012254 |
| canopy | 0.032290 → 0.032292 | 0.049037 → 0.049036 |

The signs vary across views. The reference still uses clustered trunks
and fitted sprays, and includes the effects of higher sampling density.
These comparisons cannot establish a general visual improvement.

| Evidence | SHA-256 |
| --- | --- |
| Native executable | `85454ca02c8fb5f8c81dcdd1ad1843cd5ef0527981ba45273c05655de149ed3e` |
| Sheets directory | `b237561523f721c710bda2a4491b82d4dacde587ceb08708d4a78d0f98e175cf` |
| Bands directory | `f4c568083008998f920c3fafbfe25e283ed451732e044740ff51821aba4553f5` |
| Outline directory | `59214a117aa5bd96322cc635e12affdf1a5a0ca9f3949b43f2afb9e0f8fea241` |
| Branches directory | `3dfa4497cad0d5c1191a5e44a0cc3a7e8a9c4536bd1573f1f2b45774046563db` |

## Subpixel detail

Full with standard post processing checks a pixel against its
four immediate neighbours after tone mapping, before UI composition.
This addresses thin moving needles against bright sky. The same
[shader](../viewer/src/expedition/gpu/woodland/finish.wgsl) also sees
other high-contrast detail. Each tap uses the centre's occlusion,
vignette, bloom and shafts. Compare luminance with the local mean,
normalizing by the local range. Reduce the weight on low contrast
or a smooth slope. The base weight moves the centre at most
32% toward the four-tap mean. Bright
[cutout edges](#needle-highlights-and-cutout-edges) can receive
more smoothing. The pass adds four scene reads where enabled
and no render target or history allocation.

[Local contrast and subpixel filtering](https://developer.download.nvidia.com/assets/gamedev/files/sdk/11/FXAA_WhitePaper.pdf)
informed this choice. We can reuse the resolved HDR scene in the
existing pass. A separate [edge and blend weight pass](https://www.iryoku.com/smaa/)
would require more intermediate data and synchronization. Its actual
cost and quality here remain unmeasured.

Skip Lean, debug views, active lens blur and water pixels that go
through the stream shader. Keep the history path separate. In a
trial with both filters at 720p in a dusk gale, the edge gradient
ratio fell from 0.976 to 0.883 in the canopy (six frames from 301).
The second difference fell from 0.03520 to 0.03335, but that loss of
fine detail argued against combining them. With the bypass, these
six frames and seven on the walk from 358 matched the original RGB
values. The same held for three frames each of Lean canopy from
130 and Full with optical blur on sprig and embers from 167 and 140
by day. All used stride one.

### Needle highlights and cutout edges

[Needle shading](../viewer/src/expedition/gpu/woodland/layers.wgsl) uses
the two-sided normal for sun and sky reflections on sprays, twigs and
distant crowns. The upward wrap still lights the diffuse surface. Viewed
from below, the wrapped normal could point away from the eye and maximize
the grazing reflection across a whole card. For sky Fresnel, move the
view cosine toward one by 0.35 times roughness squared. This limits the
peak for a rough bundle of needles and preserves normal incidence. A
factor of 0.65 muted more highlights for little further improvement in
the two daylight views.

The [spatial filter](../viewer/src/expedition/gpu/woodland/finish.wgsl)
uses the lowest resolved alpha among the centre and its four neighbours
as a hint that a cutout edge is present. Local outliers near bright edges
can receive up to 22 additional percentage points of smoothing. This can
affect other cutouts such as ferns. Opaque neighbourhoods keep the original
filter. The change reuses the same samples and targets. The mapping of
alpha to coverage can [vary by hardware](https://learn.microsoft.com/en-us/windows/win32/direct3d11/d3d10-graphics-programming-guide-blend-state#alpha-to-coverage).
Keep the shadow cutoff and the pack's mip coverage. Widening the opacity
ramp increased temporal error on both views.

#### Still frames

Compare the Windows x64 native player at `fa6a191` with the same revision
plus the two shader changes. Capture `canopy` and `crossing` at tick 146
in Full daylight with the default wind, reflections on and history off.
The test used the following cooked inputs for both stills and clips.

| Input | Digest |
| --- | --- |
| Pack directory, SHA-256 | `9c756808b6befaa1218ead228f92a5d364704aca2cfcf8765b8b7d8fe0c9b8bd` |
| Site manifest, BLAKE3-256 | `2d3af0e4823335082bdafc52c2b84461f61fed83d8dc155e181b7def742c20d7` |

Count pixels with all three 8-bit sRGB channels above 125 and green
more than 32 above the mean green of the four immediate neighbours.
Regions use a top-left origin and list x, y, width and height in 720p
pixels. Triple all four values at 2160p. The middle column isolates
the reflection change. Bright sky and natural highlights can also
pass this test, so the counts describe these regions only.

| View and region | 720p original | 720p lighting only | 720p both | 2160p original → both |
| --- | ---: | ---: | ---: | ---: |
| Canopy (942, 149, 327, 492) | 7,856 | 2,345 | 1,372 | 71,532 → 8,717 |
| Crossing (2, 57, 259, 328) | 493 | 104 | 71 | 5,262 → 690 |

#### Moving branches

To isolate the spatial change, build the player with the needle lighting
change alone and again with both shaders. Use the lighting-only build for
the 1440p reference. Follow the [clip comparison](#reproduce-the-filter-comparison)
with Full daylight, gale wind, 720p, ticks 140 through 147 at stride one
and history off. On a GeForce RTX 4070 Ti with driver 621.47, the same
cooked site and mesh pack produced these full-frame measurements.

| View | Mean luma error | Mean second difference | Gradient ratio | New edges weak |
| --- | ---: | ---: | ---: | ---: |
| Canopy | .01727 → .01681 | .02835 → .02741 | 1.068 → 1.006 | 14.86% → 14.71% |
| Crossing | .01069 → .01063 | .00838 → .00834 | .991 → .978 | 11.85% → 12.00% |

The crossing loses a little contrast on newly visible edges. A stronger
filter in dark regions reduced temporal error further but softened
more detail there. These short clips do not establish frame time or
quality on other GPUs.

### Reproduce the filter comparison

The measurements below describe the original spatial filter before the
needle lighting and cutout adjustments.

Build the Windows x64 [native player](direct-forest.md) at `8f8d0cb`
and with the spatial filter. Use the same uncompressed outline pack
from the table above. On a GeForce RTX 4070 Ti with driver 621.47,
capture three clips per view, then run
[build-stability](../viewer/examples/forest_compare/usage.md#compare-builds-against-one-reference).
For example, in the viewer directory with the pinned toolchain and
fresh output paths, run the following.

```powershell
& $Base  --quality full --wind gale creek --size 1080 clip $Pack canopy 293 8 1 old
& $Other --quality full --wind gale creek --size 1080 clip $Pack canopy 293 8 1 new
& $Base  --quality full --wind gale creek --size 2160 clip $Pack canopy 293 8 1 reference
cargo run --frozen --release --no-default-features --example forest_compare -- build-stability old new reference
cargo run --frozen --release --no-default-features --example forest_compare -- gallery old new review
```

A CPU trial on saved 720p frames guided the strength. These 1080p
views use different ticks or subjects. Compare the entire image to
the same 2×2 linear-light box average of the original 2160p frames.
The reference can itself alias. Each cell gives original → filtered.

| View, first tick, frames | Mean luma error | Mean second difference | Gradient ratio | Old edges retained | New edges weak |
| --- | ---: | ---: | ---: | ---: | ---: |
| Walk, 295, 9 | .01113 → .01058 | .02770 → .02615 | 1.073 → .992 | 10.88% → 9.55% | 6.46% → 6.69% |
| Canopy, 293, 8 | .02995 → .02765 | .05788 → .05296 | 1.110 → 1.002 | 32.09% → 29.40% | 20.97% → 21.46% |
| Moss, 180, 6 | .01039 → .00997 | .00876 → .00840 | 1.031 → .974 | 18.28% → 16.24% | 14.39% → 14.81% |

All three short clips have smaller spatial and temporal errors.
Newly visible edges more often remain weak. The filter can soften
a bright fleck or a dark gap. These measures depend on the scene
and the reference. Inspect motion and the original-size crops in
the gallery when changing the filter.

### Cost on the same desktop

Alternate three pairs per camera, reversing the order for the middle
pair. Run `creek --size 1080 trace PACK queued 144 CAMERA` with default
daytime wind. Pool 432 measured frames per build and camera, including
streaming. Use nearest ranks in milliseconds. Ticks and lenses
matched. Three of 864 walk frames differed in submitted triangle counts
from the corresponding tick of the first walk. All canopy counts
matched.

| Camera | Post p50 / p95 / p99 | Whole GPU p50 / p95 / p99 | CPU frame p99 |
| --- | --- | --- | ---: |
| Canopy | .255 / .264 / .267 → .274 / .282 / .284 | 6.655 / 6.880 / 6.912 → 6.676 / 6.816 / 6.848 | 7.354 → 7.311 |
| Walk | .348 / .398 / .409 → .379 / .425 / .428 | 6.741 / 7.031 / 7.111 → 6.767 / 7.055 / 7.124 | 7.661 → 7.608 |

The post median rose in all six pairs. The whole GPU median rose by
0.3–0.4% in the pooled results, with variation between runs. These
offscreen samples support the cost decision for this GPU only.

| SHA-256 | Base | With spatial filtering |
| --- | --- | --- |
| Native executable | `b58d3e24a8cae8cebc9b58da81af6a24689651e9102d3c7f0d97127083fbaeb3` | `8c22ed2e88f0ac986d3b6ad50b20ca3f91c4b63b902021239c833f6509450cc9` |
| Shader | `cffcbce9f799e6f7deab6284118bd78e704d08c88aefa812ddfdfe6ba3524686` | `77c940f898d8a575d67a57ed6e5b059f104194e55b2a557661ffb0ddd2e4f7a5` |

### Alternatives tested locally

- Rebuild only the BC3 alpha blocks for `sprays` below the top mip.
  After the existing coverage gain, scale the distance from byte 122
  by 0.6, 0.8 or 1.4 and round and clamp to a byte. A slope of 0.8
  reduced the mean second difference on the 720p gale walk from
  tick 460 over eight frames (.02600 → .02579) but raised it on the
  canopy from tick 140 over six frames (.04903 → .04998). Neither
  those slopes nor three curves preserving both endpoints reduced
  the error on both clips. Keep the existing pack.
- Extract the first eight bytes of every `sprays` colour block into
  an extra [BC4 UNORM texture](https://learn.microsoft.com/en-us/windows/win32/direct3d10/d3d10-graphics-programming-guide-resources-block-compression#bc4).
  [Map red to alpha](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/ne-d3d12-d3d12_shader_component_mapping)
  for cutout shadow draws. The near shadow median fell by about
  .008 ms on the walk and .009 ms at the crossing over two
  100-frame pairs each at 1080p. The trial needed 2,796,200 extra
  payload bytes. In 720p gale clips of five frames each from walk
  460, crossing 140 and canopy 140, 534 of 13,824,000 pixels changed
  by more than 24 codes in at least one channel. Matching compressed
  alpha bits did not guarantee identical final RGB values. Keep the
  shared colour texture.
