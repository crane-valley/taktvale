# Fir Creek renderer compatibility checks

This standalone Rust tool checks the packed inputs to the [Windows renderer](../../docs/windows-renderer.md).
It reuses the viewer's archive reader and backend selection. The default build
uses the CPU only. Neither the viewer nor a server depends on this package.

To produce a [binary directory](../../docs/forest-cook.md) for a raw
or compressed library, use `reindex PACK NEW_PACK`. It verifies the new
pack before publishing it and leaves the source untouched.

## Run

Use a verified [Fir Creek pack](../../docs/forest-pack.md) outside the checkout.
Run these commands from the repository root. On Windows x64 point `$Dxc` at
a trusted installed Windows SDK containing both DXC and its matching DXIL DLL.
Set `TAKTVALE_DXC` before building the optional native backend.

```powershell
$Manifest = 'tools/forest-compat/Cargo.toml'
$Pack = Join-Path $HOME 'fir-creek.tvf'
$Sdk = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits/10/bin/10.0.26100.0/x64'
$Dxc = Join-Path $Sdk 'dxcompiler.dll'
$env:TAKTVALE_DXC = Join-Path $Sdk 'dxc.exe'
cargo test --locked --manifest-path $Manifest --all-features
cargo run --locked --release --manifest-path $Manifest -- cpu $Pack
cargo run --locked --release --manifest-path $Manifest --features fir-creek -- vulkan $Pack
cargo run --locked --release --manifest-path $Manifest --features dx12-reference -- dx12 $Pack $Dxc
cargo run --locked --release --manifest-path $Manifest --features dx12-reference -- compare $Pack $Dxc
cargo run --locked --release --manifest-path $Manifest --features native-probe -- native $Pack --debug
cargo run --locked --release --manifest-path $Manifest --all-features -- compare-all $Pack $Dxc
```

On Linux the CPU and Vulkan commands also work with shell paths. The GPU
controls require BC support and four-sample RGBA16 float render targets.
The DX12 reference uses wgpu and the SDK compiler. The Windows x64
`native-probe` feature uses Taktvale's direct queue and compiles the same
four WGSL probes to DXIL offline. It does not enable wgpu. The native
`--debug` switch requests the Windows D3D12 debug layer. Native output
includes adapter and compiler provenance and the validation warning count.
The native queue also has a separate [shadow test](#single-sample-shadow-controls).

A successful command prints a versioned JSON object. Check the exit status
before using it. On a command error, look for the JSON error on stderr.
Inspect `gpu_checked` on each result. The CPU command reads only the selected
pack regions, computes expected bytes and records no GPU measurements.
The `compare` command compares the two wgpu backends. Use `compare-all`
to add the native renderer in one process with validation off on the
native path. It reports `vulkan_to_dx12`, `dx12_to_native` and
`vulkan_to_native` separately. Require matching source hashes, vendor ID,
device ID and adapter name. Those fields cannot distinguish two installed
cards of the same model. The two Direct3D paths must also agree on driver
version, Naga and SDK versions and both compiler DLL hashes.

The command fails for mismatched inputs and failed CPU checks. A successful
run may still report renderer differences. Inspect `typed_differences`,
`gradient_difference` and `coverage_difference` in each pair. Compare
`vertex` and `textures` on the individual reports for the bytes and ranges
tested. The [observations](observations.md) separate these controls from
the single-sample shadow comparison.

## What a passing check covers

- **Vertex fetch.** Bind the nonzero vertex and index ranges of the medium
  `fir-0` sprays. Submit local uint32 indices and instances 1 through 3.
  The unused first slot catches a lost base instance. Compare the entire
  RGBA32 uint point target to the CPU result. The three rows per group of
  256 vertices cover transformed positions, normal and tangent SNORM,
  hinge SNORM, UV and style. Duplicate indices address the same point.
  This checks referenced attributes, leaving triangle order and winding
  to a raster test.
- **Bytes.** Round-trip the Full and Lean sprays and four ground layers
  in BC3 sRGB, BC5 and BC3 UNORM, plus the two RGB9E5 skies. Check every
  row after removing the backend's copy padding. Errors include layer,
  mip, row and byte. Lean skips the largest level on surfaces of at least
  1024 pixels. The total counts bytes transferred, including repeated mips.
- **Typed reads.** Load a 4 × 4 block near the centre of each layer and mip.
  Tiny sky levels clamp the coordinates. Compare the sampled float4 values
  with independent CPU decoders. RGB9E5 must match exactly. For BC allow
  two 8-bit code values of absolute error after mapping sRGB colour back to
  its encoded scale. This tolerance belongs to the probe.
  `typed_differences` also lists differing sample hashes within tolerance.
- **Sampler controls.** [The gradient shader](src/gradient.wgsl) reads a
  synthetic BC3 sRGB chain with alpha code 24 times the mip number.
  It returns the prescribed gradients for independent CPU verification.
  Compare integer levels, fractional levels, explicit gradients and a
  shader blend of two integer levels. The 256 columns sweep eight octaves
  in 32 steps per octave. The twelve rows use aspect ratios 1 through 32
  in powers of two along two axes. Fractional controls repeat across rows.
  `max_mip_equivalent` scales alpha error by 255/24. It estimates the
  difference in filtered output on this ramp. It cannot reveal a driver's
  internal level selection.
- **Multisample coverage.** Compare four 256 × 128 panels at 4× MSAA
  before resolve. Use an exact opacity ramp and the same sprays crop at
  level 3, trilinear and 8× anisotropic filtering. Repeat with explicit
  sample masks. Check ramp endpoints and every explicit ramp mask.
  `coverage_difference` separates changed masks, changed counts and
  differing sample bits. The explicit mask fills low sample indices first
  and is only a diagnostic control.

Exact failures and out-of-tolerance reads fail the command. Differences in
hardware filtering and sample masks are measurements. These offscreen checks
do not measure frame time, temporal stability or whole-scene equality.

## Single-sample shadow controls

The [forest_shadow example](../../viewer/examples/forest_shadow/usage.md) with native support can consume these
two compact diagnostic packs. Use new output paths in an existing directory
outside the checkout. A failed write may leave an incomplete file. Use only
a successful result. Keep the original full pack for the byte and view tests.

```powershell
$Opaque = Join-Path $HOME 'fir-opaque.tvf'
$Bands = Join-Path $HOME 'fir-mip-bands.tvf'
cargo run --locked --release --manifest-path $Manifest -- shadow-control opaque $Pack $Opaque
cargo run --locked --release --manifest-path $Manifest -- shadow-control mip-bands $Pack $Bands
```

Both controls preserve the first two fir mesh pages and their materials,
retain one sky and change only the sprays BC3 alpha within the draw inputs.
The cutout flag stays enabled. Opaque sets every level to 255. Mip bands
alternate 255 and 0, starting at the largest level. Both patterns remove
within-level variation. They isolate a different effect from multisampling.

Run the [native example](../../docs/direct-queue.md) on the same GPU and SDK
for all three captures. Budget 144 MiB for 36 D32 files plus the reports.
Use a fresh output directory per run. The example creates each directory.

```powershell
$env:TAKTVALE_DXC = Join-Path $Sdk 'dxc.exe'
$Reports = @()
foreach ($InputPack in @($Pack, $Opaque, $Bands)) {
    $Out = Join-Path $HOME ([guid]::NewGuid().ToString())
    cargo run --locked --release --manifest-path viewer/Cargo.toml `
      --no-default-features --features native-forest --example forest_shadow `
      -- $InputPack --backend all --dxc $Dxc --output $Out
    if ($LASTEXITCODE) { throw 'Shadow capture failed' }
    $Reports += $Out
}
cargo run --locked --release --manifest-path $Manifest -- shadow-check $Pack @Reports
```

`shadow-check` expects three trusted local capture directories in original,
opaque and mip-band order. It reads each version 1 report and all 36 D32
buffers. It checks depth ranges, hashes, hit counts and bounds, then
recomputes the Vulkan deltas. It verifies mesh and BC3 inputs against the
original pack and both controls. It also checks shader and SDK identities,
matching adapters, four nonempty cases and a wind response per path.
It requires exact native and wgpu DX12 depth agreement for all twelve
draws. Opaque must expand coverage over the original input and have the
same native depth at both quality levels for a given wind field. Inspect
the `vulkan_to_native` deltas independently. Pass `--debug` to the example
with Windows Graphics Tools installed for a separate validation run.

## Connect another backend

Use the [library](src/lib.rs) with default features and implement `Probe`.
Pass a validated `archive::Pack` and `Some(&mut driver)` to `run`.
The caller owns resources, transitions, fences and device loss handling.

1. For `draw`, use [fetch.wgsl](src/fetch.wgsl) with a 36-byte vertex
   stride and 64-byte instance stride. Use the supplied page ranges, a
   256-wide zero-cleared target and its width and height in the first two
   float components of the extent uniform. Return packed rows in image order.
2. For `texture`, iterate `Texture::levels()`. Respect device row pitch
   and subresource offsets. Bind a 2D array view even for a single layer.
   Dispatch [sample.wgsl](src/sample.wgsl) with one workgroup per mip and
   layer. Return packed bytes and float4 values in layer-major order with
   mip changing fastest. See [the reference implementation](src/reference.rs).
3. For the optional diagnostics, feed the storage buffers from
   [coverage.wgsl](src/coverage.wgsl) and [gradient.wgsl](src/gradient.wgsl)
   into `coverage::Masks::from_readback` and `gradient::Samples::decode`.
   The reference dispatches are in [raster.rs](src/raster.rs) and
   [filter.rs](src/filter.rs). Both result types expose summaries and
   differences without a dependency on wgpu.

Use the [offline shader bridge](../forest-shaders/README.md) with its
`--wgsl` flag to check each of the four WGSL files separately. Check the
combined source digest against `probes_sha256` and verify each DXIL entry
against its manifest before using it in a native probe.

See [the measured controls](observations.md) and [dependency inventory](THIRD_PARTY_NOTICES.md).
