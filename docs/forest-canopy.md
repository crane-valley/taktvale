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
