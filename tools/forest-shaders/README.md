# Fir Creek offline shader bridge

Compile the reference renderer's shared WGSL module with Naga 26 and
DirectX Shader Compiler. The tool builds all vertex, fragment and compute
entry points in that module, including the particle simulation and the
generic particle fragment. The renderer updates the wind volume on the CPU.
Use HLSL 2018 and strict mode for this bridge to match the
[pinned wgpu DX12 compiler path](https://docs.rs/crate/wgpu-hal/26.0.6/source/src/dx12/shader_compilation.rs).
See the [forest comparison](../../docs/direct-forest.md) for the image
and timing checks behind that choice.

Run from the repository root with Rust and a trusted Windows x64 DXC
installation. Set `$Dxc` to the absolute executable path and `$Out` to a
new directory outside the repository whose parent already exists.

```powershell
cargo run --locked --manifest-path tools/forest-shaders/Cargo.toml -- $Dxc $Out
```

Append `--wgsl <file>` to compile a single standalone WGSL module such as a
benchmark shader using the same pipeline. Use a new output directory for each
run. The manifest is written after every entry is compiled. An incomplete run
can leave diagnostics and intermediate files.

Use the x64 `dxc.exe` from the installed Windows SDK bin directory with its
matching `dxcompiler.dll` and `dxil.dll`. The tool records their SHA-256
identities and the SDK and compiler versions without storing local paths.

## Procedural stage

The [native stage](../../docs/native-stage.md) uses the same SDK checks
and compiles self-contained HLSL 2021 directly. Its build dependency
disables the default `wgsl` feature. This leaves Naga and the forest
source bundle out of stage-only builds. The command-line bridge below
continues to use the default translation feature.

## Native build

Set `TAKTVALE_DXC` to the same absolute SDK executable path. Enable `forest`
when building the Windows RHI.

```powershell
$env:TAKTVALE_DXC = $Dxc
cargo build --locked --manifest-path rhi/d3d12/Cargo.toml --features forest
```

Cargo watches the shader sources, the compiler and its companion DLLs. Each
build writes into a fresh directory inside `OUT_DIR` and publishes the include
file after completing every shader. The regular build leaves the shader
toolchain disabled. Retain the generated files in the local build output.

## Manifest

The manifest records ordered WGSL dependencies, the SHA-256 of the combined
WGSL used by earlier captures, the DXC flags, both entry names, and WGSL
resource use before DXC optimization. It also records the bridge sources and
both the standalone crate lock and the viewer lock. HLSL and each DXIL file
carry a BLAKE3-256 identity
alongside their SHA-256. The set's BLAKE3-256 identity hashes the compact JSON
manifest before the identity field is added. Naga and DXC run during builds.

## Direct3D 12 layout

- Bind each resource class at the WGSL group's register space and the WGSL
  binding's register index. Use CBV for uniform buffers, SRV for read-only
  buffers and sampled images, UAV for writable storage and a sampler or
  matching static sampler for each WGSL sampler. The bridge lowers scalar
  samplers directly to their own registers. It adds no sampler index buffer,
  direct heap indexing, or root constants.
- Vertex input locations use semantic name `LOC` and the location number as
  the semantic index. The model vertex layout uses locations 0–4 per vertex
  and 5–8 per instance. Enable input assembler input layout for that PSO.
  Fullscreen and sprite draws use system-generated indices. The bridge
  assumes a zero start vertex and start instance for draws whose shaders read
  these indices. WGSL `num_workgroups` and push constants are outside this
  layout. Dynamic offsets are resolved by the host when binding buffer
  ranges.
- The particle compute shader writes a raw UAV at `u28`. The sprite vertex
  shader reads the same data through a raw SRV at `t29`. Transition resource
  state before drawing. The shader groups contain 64 threads in X.
- Use DXC's `-dumpbin` locally to inspect optimized resources and signatures.
  Depth-only `occlude` has no color output. The post-processing and ember
  shaders that read multisampled depth expect the SRV at `t5, space1`.
  Resource, view and sampler settings still follow the reference passes.

See Microsoft's [HLSL resource binding](https://learn.microsoft.com/en-us/windows/win32/direct3d12/resource-binding-in-hlsl)
and [shader semantics](https://learn.microsoft.com/en-us/windows/win32/direct3dhlsl/dx-graphics-hlsl-semantics).
