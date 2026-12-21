# Direct3D 12 device and forest checks

The [Windows renderer trial](windows-renderer.md) uses the system runtime,
the official Rust [Windows bindings](https://github.com/microsoft/windows-rs)
and a [dedicated platform crate](../rhi/d3d12/src/lib.rs). Application code
uses a safe interface. The platform records commands directly. The server,
normal viewer build and default play kit do not require the native renderer
or an offline shader compiler. For a walking tour, captures, pass
timings and the kit, see [the native forest](direct-forest.md).

## Run on Windows x64

From the repository root, select a trusted x64 Windows SDK installation.
Adjust the version for the local installation. Use a full path to the
[forest pack](forest-pack.md#local-checks). For debug and GPU validation
install Graphics Tools first. Run each validation mode in its own process
so that the debug layer is configured before device creation.

```powershell
$Sdk = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits/10/bin/10.0.26100.0/x64'
$env:TAKTVALE_DXC = Join-Path $Sdk 'dxc.exe'
$Pack = Join-Path $HOME 'fir-creek.tvf'
$Platform = 'rhi/d3d12/Cargo.toml'
cargo run --locked --release --manifest-path $Platform --example probe -- --test
cargo run --locked --release --manifest-path $Platform --features forest --example probe -- --gpu-validation --test
cargo run --locked --release --manifest-path $Platform --example probe -- --warp --debug --test
cargo test --locked --release --manifest-path $Platform --lib -- --ignored --exact queue::tests::removed_software_device_never_retires_a_slot --test-threads=1
Set-Location viewer
cargo run --locked --release --no-default-features --features native-forest --example direct_window -- --debug --show
cargo run --locked --release --no-default-features --features native-forest --example forest_shadow -- $Pack --dxc (Join-Path $Sdk 'dxcompiler.dll')
```

- `probe` without arguments emits adapter identity, driver, capabilities,
  local and nonlocal video memory information and the direct queue clock.
  Inspect the query ceilings and unavailable properties before interpreting
  a reported shader model or feature. Hardware selection never falls back to WARP.
- `--test` exercises three allocator slots twice. Check clear and byte
  round trips for odd-sized targets, the signed wind volume, ten BC3 levels
  down to 4 × 4, two BC5 layers and half-float HDR. The copy code separates
  [row bytes and placement pitch](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-id3d12device-getcopyablefootprints).
  It resolves [timestamps](https://learn.microsoft.com/en-us/windows/win32/direct3d12/timing)
  into a slot-local readback. The allocator, uploads and timestamps stay
  alive through the slot's fence. A [lost fence](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-id3d12fence-getcompletedvalue)
  must never retire a slot. The isolated removal test explicitly targets
  [one software device](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-id3d12device5-removedevice).
- Enabling `forest` also builds and creates the render and compute pipelines.
  The [offline bridge](../tools/forest-shaders/README.md) compiles the
  reference WGSL through pinned Naga and an installed DXC to embedded DXIL.
  This keeps the shader source fixed for this comparison. Check the combined
  source hash and artifact manifest. Do not ship the SDK binaries.
- `direct_window` exercises a three-buffer flip chain, sRGB BGRA render views,
  presentation, odd extents, zero-size suspension and restoration. Remove
  `--show` for a hidden check. Use `--gpu-validation` in a separate run.
- [forest_shadow](../viewer/examples/forest_shadow/usage.md) checks one
  indexed cutout mesh with nonzero start instance. Use `--describe` for
  input identities, `--debug` for validation or `--output NEW_DIR` for
  raw depth and JSON. The [comparison tool](../viewer/examples/forest_compare/usage.md)
  checks the image and timing reports from whole-scene captures separately.

## First common pass

Windows x64, RTX 4070 Ti, driver 621.47, Windows SDK 10.0.26100.0, wgpu
26.0.1, DXC shader model 6.0. All runs used the same fir-0 medium sprays
group, 13,728 vertices, 6,864 triangles, a fixed oblique transform,
1024 × 1024 D32, a single sample, and alpha cutout. Full used 8× anisotropy,
Lean 2× and one fewer mip. The three consecutive invocations ran native
first, then Vulkan and wgpu DX12. Every path repeated its depth bytes on
all three runs and in a separate debug run.

| Condition | Vulkan hits | wgpu DX12 hits | Native hits | Vulkan / native hit disagreement | DX12 / native unequal D32 pixels |
| --- | ---: | ---: | ---: | ---: | ---: |
| Full calm | 205,598 | 205,660 | 205,660 | 5,062 | 0 |
| Full gust | 202,774 | 202,957 | 202,957 | 4,901 | 0 |
| Lean calm | 205,625 | 205,732 | 205,732 | 4,085 | 0 |
| Lean gust | 202,898 | 203,028 | 203,028 | 3,922 | 0 |

Hit disagreement counts pixels covered by exactly one path. For Full calm
the two hit sets have 208,160 pixels in their union. Mean absolute depth
difference on their overlap was 0.000352. This pass excludes multisample
alpha-to-coverage. The result leaves Vulkan sampling and rasterization
differences open. A single draw with fresh resources does not establish
steady-state performance or parity for a moving forest.

The [resource checks](../tools/forest-compat/README.md) independently
exercise vertex fetch, texture transfers, packed views, filtering and
four-sample coverage on the direct queue. The optional `native-probe`
feature works without wgpu. Use `compare-all` with both reference
backends for a [paired check](../tools/forest-compat/observations.md#native-resource-checks).
The same tool can also build opaque and
alternating-mip controls for this draw and [check all 36 depth images](../tools/forest-compat/observations.md#single-sample-shadow).

The hardware debug layer and GPU validation reported zero warnings for
the transfer, pipeline and flip-chain checks. Each window check had 32
submissions and eight suspended frames. The WARP checks covered transfers,
pipelines and the explicit device-loss path. Full hardware reset, runtime
recovery, exclusive fullscreen and other GPUs remain untested.

| Input or output | Identity |
| --- | --- |
| Pack directory SHA-256 | `b237561523f721c710bda2a4491b82d4dacde587ceb08708d4a78d0f98e175cf` |
| WGSL SHA-256 | `d35ea449b67f0234cb7a5916aa3dee5d26c75a2adcecc336173e7e65f69c07ee` |
| Native shader set BLAKE3-256 | `ee6b8907aadf52c3caaecb24d97f14b24eff1a9a325a7912aee28118cc1a4adb` |
| Shadow probe executable SHA-256 | `d67efc87fabf6c043f5ccb394666dce3af814b4bede3db52531abcf937b1448b` |
