# Native stage for procedural scenes

The Windows x64 [D3D12 crate](../rhi/d3d12/Cargo.toml) exposes a
small renderer under the `stage` feature. It uses the same adapter,
direct queue, fences, swap chain, timestamp queries, descriptor and
readback helpers as the [forest player](direct-forest.md). It has no
forest pack or editor requirement. Keep the gameplay state and the
world origin in the simulation. Build the local triangles after taking
an integer difference from that origin.

[Timber Crossing](timber-crossing.md#play-and-photograph-a-take)
uses this path for an interactive window, a bounded hidden window
check and single-frame captures from the same accepted actions.

## Inputs

1. Open `Stage::window` with an owned window handle or
   `Stage::offscreen` with a fixed image size. Supply a `World` with
   immutable triangles, linear background colour and a square shadow
   side of 512, 1024 or 2048. Create the window at 1–8192 pixels per
   axis. Resizing to zero suspends the surface until a nonzero resize.
   Captures allow 1–4096 pixels on each axis.
2. Supply `Frame` with the visible actors, overlay and `Lighting`.
   Each list is independent and may be empty. Each triangle has three
   consecutive 40-byte vertices. A vertex uses ten little-endian
   floats for position, normal, linear RGB and material. Use 2 for
   water, 3 for unlit, 4 for foliage and 6 for metal. Other values
   receive diffuse light. Overlay positions are in output pixels
   from the upper left. The last component gives straight opacity.
3. Supply four world-to-clip rows and three orthographic sun rows
   with depth in [0, 1]. Use a unit vector pointing toward the sun,
   metre-scale normal bias, normalized depth bias, two ambient colours
   and one optional lamp. Use a positive radius for an active lamp.
   Zero emission disables it. See
   [the shader](../rhi/d3d12/src/stage/stage.hlsl) for the falloff.
4. Call `present` to display a frame or `capture` to receive tightly
   packed top-to-bottom RGBA8 sRGB. Call `finish` to drain submitted
   work and collect validation warnings. Errors from the validation
   layer fail the check.

The first upload moves at most 128 MiB to a resident default buffer.
Each retired slot can [share a single upload](https://learn.microsoft.com/en-us/windows/win32/direct3d12/uploading-resources)
between an aligned 256-byte [root constant buffer](https://learn.microsoft.com/en-us/windows/win32/direct3d12/using-descriptors-directly-in-the-root-signature),
actor triangles and the overlay, up to 32 MiB total. One map writes
the used prefix. Each of the three slots owns its buffer until the
corresponding fence completes. A presentation failure ends the session.
The window path waits for slot reuse, resize and shutdown. Offscreen
readback also waits for its own submission.

The three GPU intervals cover sun depth, the lit scene and the overlay
including the return of the shadow map to depth-write state. The
overlay interval can contain just this transition. Query `timings()`
after capture or on retirement in a window. The submission number
includes any initial geometry copy. These timestamps exclude display
and image readback. Check wall time separately.

## Build and check

Set up [the Windows SDK](direct-forest.md) and run from the project
root. These commands use the local Cargo cache after the initial fetch.

```powershell
$Rhi = 'rhi/d3d12/Cargo.toml'
cargo fetch --locked --manifest-path $Rhi
cargo tree --frozen --manifest-path $Rhi --features stage
cargo test --frozen --release --manifest-path $Rhi --features stage -- stage:: --include-ignored --test-threads=1
```

The build compiles five HLSL entry points with the selected
[DXC](https://github.com/microsoft/DirectXShaderCompiler) before
launch. `stage::SHADER_MANIFEST` identifies the SDK, flags, build
inputs, source and DXIL. It carries a BLAKE3-256 identity for the
set. The source is self-contained. The feature excludes the WGSL
translator from its build tree when used alone. The forest and
compatibility checks retain their translation path so their shader
inputs remain comparable with wgpu.

The Windows Graphics Tools test renders a 65 × 65 scene on WARP.
It moves an occluder into and out of the light, checks a backlit
leaf with and without that occluder and tests sRGB conversion,
depth and straight-alpha overlay composition, and reads the frame again
after all slots have been reused. It also rejects a partial triangle.
In the backlighting test the initial receiver offset followed the
normal on the dark side, shadowing the leaf itself. A sun-facing
offset on either side gave green codes 149 in open light and 63
behind the blocker. The test checks these against the linear shading
formula and sRGB transfer within one code.

A software adapter test does not measure hardware performance. This
path uses one directional shadow map, a single sample per pixel and
an opaque mesh pass. Temporal reconstruction, textures, material
graphs and migration of the existing samples remain separate work.
