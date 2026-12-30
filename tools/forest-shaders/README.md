# Stage shader build

A build-time library that compiles the HLSL of the
[native stage](../../docs/native-stage.md) to DXIL. The name dates from a
retired renderer. The library goes away with the stage once the last
players use the [rendering layers](../../docs/adr/0002-rendering-layers.md),
whose shaders are built by [tools/shaders](../shaders).

Set `TAKTVALE_DXC` to the absolute path of the x64 `dxc.exe` in the installed
Windows SDK, with its matching `dxcompiler.dll` and `dxil.dll` beside it.
Then build the Windows RHI with the `stage` feature.

```powershell
cargo build --locked --manifest-path rhi/d3d12/Cargo.toml --features stage
```

Cargo watches the shader sources, the compiler and its companion DLLs. Each
build writes into a fresh directory inside `OUT_DIR` and publishes the include
file after compiling every shader. The manifest records the SHA-256 identities
of the compiler files, the SDK and compiler versions and the DXC flags. Each
DXIL file also carries a BLAKE3-256 identity. No local path is stored.
