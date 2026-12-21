# Measured renderer controls

These measurements use the local probe with Taktvale
`b20cd5a83457c879139863391815507e0ba64243`. The initial shadow run used
the `forest_shadow` example from the direct queue work. A fresh build at
the merge revision with the debug layer reproduced all 36 D32 hashes
without native warnings. The shader and input identities below identify
the tested workload.

- Windows x64, GeForce RTX 4070 Ti, driver 621.47, Windows SDK 10.0.26100.0.
- wgpu 26.0.1, wgpu-hal 26.0.6, Naga 26.0.0, DXC shader model 6.0.
- Original TVFIR001 directory SHA-256
  `b237561523f721c710bda2a4491b82d4dacde587ceb08708d4a78d0f98e175cf`.
- Initial shadow executable SHA-256
  `d67efc87fabf6c043f5ccb394666dce3af814b4bede3db52531abcf937b1448b`.
- Rebuilt shadow executable SHA-256
  `577a909c19d5d5f371dd53704378403bb91b7e09cfe6ccb5a97ce7459b467330`.
- Shared shadow WGSL SHA-256
  `d35ea449b67f0234cb7a5916aa3dee5d26c75a2adcecc336173e7e65f69c07ee`.

A second validation used the [whole-scene build](https://github.com/crane-valley/taktvale/pull/79)
at `04443c660f152816a642040cfb3ae0f24b7516a7`. The compiler settings
and shader source had changed. All twelve native depth hashes and all
Vulkan delta summaries matched the first comparison. Every native depth
buffer again matched wgpu DX12. We also reran the resource, filtering
and coverage checks. The Windows and Linux CPU reports agreed.

| Whole-scene validation input | Digest |
| --- | --- |
| Shadow executable SHA-256 | `6064653b8af80b5a3f2b2af09f7812b388afd96b51c83f077f582dcd5a1aaef0` |
| Shared WGSL SHA-256 | `83e550ade82d927b0874bf53ba2ae73989a2cc489780520a80953f8cd82c1b08` |
| Native shaders BLAKE3-256 | `2a8b769bbb65b06139a413431ba0d466302451817c4515e274b524583b1fc007` |
| CPU report SHA-256, UTF-8 with a final LF | `076ff569bb2f09c29bfcf3dfecb0115bb16ef036cbcc1555c026b3b101b49618` |

## Packed data and views

The CPU reports matched on Windows and Linux. On Windows the Vulkan and
wgpu DX12 controls each transferred 127,227,064 bytes across 14 textures,
309 subresources and 4,944 float4 reads. All packed bytes matched. The typed
read hashes matched between these GPU paths. The largest BC error against the
CPU decoder was 1.796 or less in 8-bit code units. Both RGB9E5 skies matched
exactly at the tested texels. A software Vulkan run on Linux with llvmpipe
LLVM 20.1.2 passed the same CPU tolerances.

The indexed draw used 13,728 vertices and 20,592 indices from the medium
fir page. The 256 × 162 RGBA32 uint target matched the CPU result on all
three controls. Its SHA-256 was
`759a8b0de98288b6ac6e2273cdc105f6b5b6b2e27822f831a8f7a98fb78509ef`.

The native shader bridge compiled all eight entries of the four standalone
WGSL files. Their source digests matched the runtime inputs. The resource,
gradient and MSAA draws here used wgpu. Native execution in this experiment
covers the separate shadow draw below.

## Single-sample shadow

Each row used the same 1024 × 1024 shadow view, a 0.48 alpha threshold,
the same medium sprays geometry and the same camera, instances and wind
across all three paths. The rows count pixels where exactly one of Vulkan
and native D3D12 wrote depth below 1.

| Sprays alpha | Full calm | Full gust | Lean calm | Lean gust |
| --- | ---: | ---: | ---: | ---: |
| Original | 5,062 | 4,901 | 4,085 | 3,922 |
| Opaque at every mip | 0 | 0 | 0 | 0 |
| Alternating opaque and transparent mips | 9,602 | 15,578 | 6,241 | 7,870 |

Native D3D12 and wgpu DX12 returned identical D32 hashes in all twelve
cases. Opaque coverage matched Vulkan, while overlapping depths still had
mean absolute differences of about 5.17e-9 in calm and 4.67e-8 in gust.
The alternating case reproduced disagreement with constant alpha inside
each mip. This makes filtered mip selection relevant to the cutout test.
It does not attribute every original pixel difference to a single cause.

## Explicit filter inputs

Each mode returned 3,072 values. Both paths returned the same prescribed
derivatives. The fractional modes tested 256 levels repeated across the
twelve rows. The last column scales the maximum alpha difference by 255/24
on this synthetic ramp.

| Sampling mode | Unequal Vulkan and wgpu DX12 results | Maximum mip equivalent |
| --- | ---: | ---: |
| Integer level | 0 | 0 |
| Two integer levels with shader interpolation | 0 | 0 |
| Fractional level, linear | 2,400 | 0.371 |
| Fractional level, 2× anisotropic | 2,208 | 0.500 |
| Fractional level, 8× anisotropic | 2,016 | 0.965 |
| Explicit gradients, linear | 2,304 | 0.371 |
| Explicit gradients, 2× anisotropic | 1,943 | 0.500 |
| Explicit gradients, 8× anisotropic | 1,404 | 0.973 |

The fractional level test reproduced a difference without mesh interpolation,
derivative estimation or alpha rejection. Check other GPUs and driver
settings before generalizing. Two integer reads with manual interpolation
are a diagnostic option. Evaluate aliasing, anisotropy and GPU time in the
real scene before changing shading.

## Four-sample coverage

For each 32,768-pixel panel, the hardware coverage masks differed at
8,192 pixels on the exact ramp, 243 at fixed level 3, 243 with trilinear
filtering and 203 with 8× anisotropy. The two ramp totals were both 65,536
covered samples. A total alone would miss the disagreement. All four
explicit-mask controls matched on this GPU. The single-sample shadow
experiment does not use alpha-to-coverage.

## Native resource checks

A later run on the same Windows GPU used the direct queue for the
resource checks as well as the shadow draw. Build the
[probe](README.md#run) with `native-probe` alone. Run `native` with
and without `--debug` in separate processes. Then enable all features
and run `compare-all`. The direct queue returned zero debug warnings.
The two native runs agreed with the native leg of the combined run on
the packed inputs and both filtering and coverage summaries.

Each of the three paths matched the indexed fetch target, all 309
subresources (127,227,064 bytes) and the CPU tolerances on the 4,944
typed reads. The per-texture typed-read hashes matched across paths.
The D3D12 runs also agreed on all 3,072 gradient cases in each test
and all 32,768 masks in each of the eight panels.

| Measured control | wgpu DX12 vs native | Vulkan vs native |
| --- | ---: | ---: |
| Integer level | 0 | 0 |
| Integer levels with shader interpolation | 0 | 0 |
| Fractional level, linear | 0 | 2,400 |
| Fractional level, 2× anisotropic | 0 | 2,208 |
| Fractional level, 8× anisotropic | 0 | 2,016 |
| Explicit gradients, linear | 0 | 2,304 |
| Explicit gradients, 2× anisotropic | 0 | 1,943 |
| Explicit gradients, 8× anisotropic | 0 | 1,404 |
| Hardware coverage on the exact ramp | 0 | 8,192 |
| Hardware coverage at level 3 | 0 | 243 |
| Hardware coverage with trilinear filtering | 0 | 243 |
| Hardware coverage with 8× anisotropy | 0 | 203 |
| Explicit masks in each panel | 0 | 0 |

The two DX12 paths shared the Naga version and SDK compiler DLL hashes.
These are counts of unequal outputs in isolated tests. They do not
assign a cause to a driver, predict the visible area of a scene
difference or justify changing the production sampler. The separate
[shadow controls](#single-sample-shadow) use a single depth sample.

| Native probe build | Digest |
| --- | --- |
| Combined probe executable SHA-256 | `eb731be80f6b91005b0f5c5bf0278e9d9f1211310ea5eb3f325b96afd4a0ef46` |
| Fetch artifact BLAKE3-256 | `426b856fb5befa13ab769214f4ea3dd88e328b1cecb7d32974457fb520c5cfa7` |
| Typed read artifact BLAKE3-256 | `0709ea67e4cd374c2e974c09a15d4546ba38d4ee57c3fb5549df4e64b427909f` |
| Gradients artifact BLAKE3-256 | `874f7a46ddb1229743c7cc0d639264d21b5a023efe5fa95064315a605b93b6ae` |
| Coverage artifact BLAKE3-256 | `f7e3ff0f70bedf52080d50123e966271eace956ec263ab084344772852585331` |
