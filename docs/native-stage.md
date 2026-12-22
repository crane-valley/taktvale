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
check, single-frame captures and short pass profiles from the same
accepted actions.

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

## Coverage and GPU intervals

Use `Stage::window_sampled` or `Stage::offscreen_sampled` with
`Sampling::Four` for 4× MSAA. The original constructors and
`Sampling::Single` draw straight into the output. Four samples require
[quality support](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/ns-d3d12-d3d12_feature_data_multisample_quality_levels)
for the sRGB colour and D32 depth targets and support for multisample
loads. An unsupported request fails before the first frame.

The world and overlay share a four-sample colour target. The sunlight
map stays at one sample. [Centroid interpolation](https://learn.microsoft.com/en-us/windows/win32/direct3d11/d3d10-graphics-programming-guide-rasterizer-stage-rules)
keeps shading inputs on covered geometry at silhouettes. The final
pass loads four linear values from a [multisampled sRGB view](https://learn.microsoft.com/en-us/windows/win32/direct3dhlsl/sm5-object-texture2dms)
and writes their mean through the output sRGB view. This handles both
RGBA captures and BGRA presentation with one shader. The two typed
formats need to [match for a direct resolve](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-id3d12graphicscommandlist-resolvesubresource).
Budget an additional 28 bytes per pixel for the colour surface and
three extra depth samples, about 24.6 MiB at 720p or 221.5 MiB at
3840 × 2160 before allocation overhead.

The first three GPU intervals cover sun depth, the lit scene and the overlay
including the return of the shadow map to depth-write state. The
overlay interval can contain just this transition. Query `timings()`
after capture or on retirement in a window. The fourth interval
`resolve_ns` includes the colour transitions and average, and is zero
for one sample. `Stage::measure` submits a synchronous offscreen frame
and returns these intervals without reading back colour. It waits for
one fence per frame. Keep these results separate from queued play.
The submission number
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

The build compiles seven HLSL entry points with the selected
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

A second WARP test covers a red surface and a green overlay edge.
Two bright samples out of four give an sRGB code near 188. A strip
a quarter of a pixel wide spans a full colour gradient. On WARP it
covers one sample at the midpoint. Centre extrapolation gave 137 in
one direction. The test now expects about 99 in both directions for
the world and overlay and alternates measurement and capture across
slot reuse.

This path uses one directional shadow map and an opaque mesh pass. Temporal reconstruction, textures, material
graphs and migration of the existing samples remain separate work.
