# Fir Creek on two wgpu backends

Use this development build to compare the existing Vulkan renderer to
wgpu DX12 on Windows x64. Keep the SDK under the installed Windows Kits
directory on a trusted local disk. The [normal kit](fir-creek.md#windows-field-kit)
continues to use Vulkan and ships no compiler DLL. The comparison build
uses the same wgpu, WGSL, mesh selection, live controls and capture commands
on both APIs. See the [Windows renderer plan](windows-renderer.md) for
the [separate direct D3D12 path](direct-forest.md).

From the repository root, in PowerShell, select an installed x64 SDK.
Substitute its version for the example below. Use fresh output paths.
`$Pack` points to the [reference forest](forest-pack.md#local-checks).

```powershell
$Pack = Join-Path $HOME 'fir-creek.tvf'
$Dxc = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits/10/bin/10.0.26100.0/x64/dxcompiler.dll'
Set-Location viewer
cargo build --locked --release --no-default-features --features dx12-reference --bin taktvale-3d
$Target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
$App = Join-Path $Target 'release/taktvale-3d.exe'
$VK = @('--backend','vulkan')
$DX = @('--backend','dx12','--dxc',$Dxc)
& $App creek @VK --size 1080 trace $Pack queued 360 walk > vk.json
& $App creek @DX --size 1080 trace $Pack queued 360 walk > dx.json
& $App creek @VK --size 1080 album $Pack vk-day
& $App creek @DX retake $Pack vk-day dx-day
& $App creek check dx-day
& $App creek @DX --size 1080 --fps 60 --profile 300 tour $Pack > dx-window.json
```

Omitting the backend selects Vulkan even in this build. A DX12 request
requires an absolute path to the installed x64 SDK's `dxcompiler.dll`
and a sibling `dxil.dll`. Use only trusted SDK installs. Scene and look
files cannot choose a DLL. DX12 uses
[dynamic DXC](https://docs.rs/wgpu/26.0.1/wgpu/enum.Dx12Compiler.html)
with a shader model ceiling of 6.0. Reject a missing compiler or
mismatched API. The two CLI options apply to rendering commands only.
Global settings such as `--quality lean` still precede `creek`.

In a trace, benchmark or `creek.json`, inspect `renderer` for the selected
adapter, backend, software versions, compiler, device features, instance
flags, target format, sRGB transfer and sample counts. The SDK hashes
identify the requested compiler and its adjacent validation library.
They do not attest every module the OS loaded. Match the PCI vendor and
device IDs and verify the physical GPU separately. Backend driver strings
can differ for the same install. Check `look`, effects, shader, scene,
pack directory, views, tick sequence and [per-frame counters](forest-timing.md)
before comparing times. New binaries can read existing captures missing
`renderer`. Their retake comparison reports `same_renderer: null`.

## Windows reference run

One i5-13500, one RTX 4070 Ti, driver 621.47 (32.0.16.2147), Windows
x64 release, wgpu 26.0.1, wgpu-hal 26.0.6, Naga 26.0.0 and SDK
10.0.26100.0. Both paths used the same executable, default scene,
effects and pack, four scene samples, and single-sample 1920 × 1080
sRGB RGBA output. The binary SHA-256 was
`5397320cf4dc7e69fa45f63470e8929084a8698720ad07b95b8321649de20f88`
and the shared WGSL SHA-256 was
`d35ea449b67f0234cb7a5916aa3dee5d26c75a2adcecc336173e7e65f69c07ee`.

Run Full and Lean on the walking route and fixed crossing in queued
mode for 360 frames after warmup. Then repeat Full walk in serial mode
with 240 measured frames. Alternate Vulkan/DX12, DX12/Vulkan,
Vulkan/DX12. Repeat the queued Full walk with reversed order for
three more pairs after a CPU outlier. All 18 pairs matched in tick
sequence, submitted triangles by pass and sampled mesh residency.
Keep all rows, including the outlier. The table gives individual GPU
medians, pooled nearest-rank times in ms and counts over 16.67 ms.
`V` means Vulkan and `D` means wgpu DX12.

| Path | Rows | GPU p50 for each run | GPU p50 / p95 / p99 / max | CPU frame p50 / p95 / p99 / max | Over budget GPU / CPU |
| --- | ---: | --- | --- | --- | ---: |
| Full walk V | 2160 | 8.304, 8.240, 8.232, 8.192, 8.205, 8.207 | 8.226 / 8.945 / 9.619 / 11.188 | 8.332 / 9.242 / 10.066 / 15.472 | 0 / 0 |
| Full walk D | 2160 | 8.095, 8.017, 8.087, 8.070, 8.034, 7.986 | 8.047 / 8.610 / 9.213 / 10.092 | 8.085 / 9.414 / 12.578 / 46.256 | 0 / 11 |
| Full crossing V | 1080 | 9.642, 9.628, 9.634 | 9.636 / 10.058 / 10.810 / 11.207 | 9.704 / 10.618 / 11.346 / 18.727 | 0 / 1 |
| Full crossing D | 1080 | 8.932, 8.983, 8.976 | 8.967 / 9.844 / 10.661 / 12.161 | 9.065 / 10.280 / 11.567 / 14.660 | 0 / 0 |
| Lean walk V | 1080 | 3.760, 3.747, 3.787 | 3.769 / 4.312 / 4.426 / 4.907 | 3.822 / 4.570 / 5.215 / 9.905 | 0 / 0 |
| Lean walk D | 1080 | 3.735, 3.806, 3.721 | 3.752 / 4.323 / 4.559 / 4.832 | 3.779 / 4.571 / 5.253 / 6.271 | 0 / 0 |
| Lean crossing V | 1080 | 3.945, 3.944, 3.954 | 3.949 / 4.106 / 4.528 / 6.156 | 4.005 / 4.549 / 5.156 / 7.077 | 0 / 0 |
| Lean crossing D | 1080 | 3.889, 3.893, 3.909 | 3.902 / 4.105 / 4.359 / 4.677 | 3.965 / 4.322 / 4.703 / 6.469 | 0 / 0 |
| Serial walk V | 720 | 8.134, 8.130, 8.105 | 8.126 / 9.021 / 9.984 / 10.601 | 10.254 / 11.639 / 12.785 / 16.430 | 0 / 0 |
| Serial walk D | 720 | 7.899, 8.315, 7.907 | 7.997 / 9.268 / 9.722 / 20.039 | 10.470 / 12.328 / 13.813 / 22.602 | 1 / 2 |

DX12 used less median GPU time on this run. CPU encoding in queued
Full walk increased from 1.520 to 1.786 ms at p50. The 11 CPU budget
misses all occurred in the first DX12 Full walk. Its CPU p99 was
28.320 ms, with later run p99 values from 9.104 to 10.357 ms. The
trace includes both encode and queue-slot stalls. The cause remains
open. Keep the raw JSON for further checks. These observations on a
shared desktop cannot establish a general speed advantage.

### Images

The 12-view daylight album had mean absolute RGB difference 2.69 in
8-bit units. 2.17% of pixels differed by more than 24 in at least one
channel. The largest single-channel change was 214. The canopy had the
highest mean difference (5.25), concentrated in fine foliage. A
60-frame HD gale clip from tick 300 with stride two had mean 2.81,
the HD Lean album 1.98 and the 1080p night camp 1.51. Repeating the
daylight album on DX12 from an older Vulkan report reproduced the
12 DX12 PNGs byte for byte. Neither identical shader input nor this
repeat means cross-API pixel equivalence. Investigate cutout coverage,
sample positions, filtering and wind before changing the default.

### Window observations

Full `tour` used a 1920 × 1080 window on the 240 Hz display. Both
APIs selected sRGB BGRA and AutoVsync. With the 60 fps cap, the first
300 measured frame starts ran at 59.93/s on Vulkan and 59.29/s on DX12.
Three uncapped trials (300, 420 and 420 frames per API) recorded
62.49, 64.37, 65.37/s on Vulkan and 119.93, 119.94, 119.35/s on DX12.
Median Vulkan present calls took 13.00, 12.48 and 11.80 ms compared
with 0.169, 0.247 and 0.471 ms on DX12. Waits can move to another
stage. Measured frame starts exclude display scanout.

An [earlier Vulkan run](forest-timing.md#displayed-workload) reached
110/s. Treat the spread as an unresolved presentation difference.
Repeat with controlled foreground activity and display composition
before attributing it to a renderer. Use the offscreen traces for
fixed-work comparisons.
