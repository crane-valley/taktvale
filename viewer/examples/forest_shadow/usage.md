# Fir Creek shadow probe

From the viewer directory, run all three paths on one Windows x64 adapter.
Use an installed Windows SDK x64 dxcompiler.dll for the wgpu DX12 path.

```powershell
$Sdk = Join-Path ${env:ProgramFiles(x86)} "Windows Kits/10/bin/10.0.26100.0/x64"
$env:TAKTVALE_DXC = Join-Path $Sdk "dxc.exe"
cargo run --locked --release --no-default-features --features native-forest --example forest_shadow -- PACK.tvf --dxc (Join-Path $Sdk "dxcompiler.dll")
```

--backend selects all (default), vulkan, dx12 (wgpu DX12) or native. The Vulkan-only
path can run without native-forest. Add --debug for a separate validation run.
DX12 debug requires the native-forest feature so the native runtime can check
and enable the D3D12 layer before a DX12 device is created. Off is the default.

--describe prints the verified pack inputs, framing and hashes without opening
a device. --output NEW_DIR saves a completed JSON report and raw 1024 × 1024
little-endian D32 files in top-to-bottom image row order. Use an existing
parent outside the checkout. The output directory must be new.

Every path draws the same indexed fir-0 mesh page, level 1, cutout sprays group,
using instance 1 and the same sun projection. Full uses the 2048 BC3 sRGB chain
and 8× anisotropy. Lean uses that chain starting at 1024 and 2× anisotropy.
Each case uses the same calm and gust wind volumes on every renderer. SHA-256
values identify the mesh, packed instances, material, camera, wind and shader.

A hit is depth below the clear value of 1. A run fails on an empty image,
invalid depth, native validation warnings, no measured GPU time, no wind
response, or a reported adapter
mismatch between paths. The report records coverage differences and maximum
and mean depth error where both images hit. The GPU timestamps describe one
shadow draw per case. This probe sets no parity threshold and provides no
steady-state forest performance estimate.
