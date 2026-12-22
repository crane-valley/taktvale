# Windows renderer development plan

Build the Windows x64 client around a thin Rust rendering hardware
interface (RHI) and Direct3D 12. Keep the [existing renderer](rendering.md)
available until the exit review. The engine owns resource lifetime,
shading, temporal history, streaming, scheduling and measurement.
This direction gives us control over those choices. The benefit over
existing libraries is still an experiment.

## Three paths, one workload

| Path | What it tests |
| --- | --- |
| Existing wgpu 26.0.1 and Vulkan | Reproduce the current results on the same machine and protect existing samples. |
| The **same** wgpu version on DX12 | Estimate the effect of changing the graphics API and the translation and driver paths together. |
| Taktvale RHI with Direct3D 12 | Measure the incremental effect of the engine's command recording, scheduling, memory and shader path against the second run. |

The two differences include implementation details and driver behavior.
They cannot isolate a single cause by themselves. Check a small common
pass before moving a complete scene. A clear, a triangle or an isolated
mesh page cannot establish forest parity. In a separate upgrade trial
check newer wgpu releases. For example,
[wgpu 31.0.1](https://github.com/gfx-rs/wgpu/releases/tag/v31.0.1)
includes [experimental mesh features](https://github.com/gfx-rs/wgpu/blob/v31.0.1/wgpu-types/src/features.rs)
and [work on the DX12 path](https://github.com/gfx-rs/wgpu/pull/8110).
Do not credit a version change to a backend.

The [wgpu comparison](forest-backends.md) exercises the first two paths
on Windows. It records per-pass timings and image differences that a
native renderer trial must account for. The [direct queue checks](direct-queue.md)
exercise the first common mesh pass across all three. The [complete forest
trial](direct-forest.md) adds the walking route, camp and captures.
The [dedicated player](direct-forest.md#dedicated-player) uses the native
renderer for this sample. The comparison viewer still defaults to Vulkan.
Keep both controls for the migration review. Track page arrivals, tail
latency and errors in moving silhouettes across vegetation updates.

The [native stage](native-stage.md) shares the direct queue and
lifetime rules with the forest. Its procedural pass tests HLSL
compilation, resident world geometry and frame-local vertices without
requiring a forest pack. Compare this path against a matching workload
before drawing conclusions about frame cost.

### Capture protocol

- Use [Fir Creek](fir-creek.md#reference-checks) with the same pack,
  scene, lens, sun, wind, particle seed, camera ticks, detail, internal
  and output sizes. Include near needles, a backlit stream, silhouettes,
  fire and deep shade. Compare static and moving views. Add an animated
  character, repeated region crossings and a crowded multiplayer scene.
- Start with 1920 × 1080, full and lean as separate trials. Fix one
  adapter and driver. Record its identity, runtime, device features,
  build options, shader compiler, source revision and all content
  identities. Confirm the *selected* backend. A silent fallback invalidates
  the trial. Equalize page residency for matched captures. Measure real
  streaming separately, including time spent waiting for detail.
- Interleave at least three runs per path, rotating which path starts.
  Reuse the same recorded tick sequence. Report every run and its raw
  samples, median, p95, p99, maximum, denominators, missed budgets and
  run-to-run variation. Pair corresponding tick indices. Repeat apparent
  regressions. Report actual machine, sample counts and limitations.
  Define visual tolerances before comparing. Inspect heat maps and
  sequences for ghosting, shimmer, leaks, trails and unstable silhouettes.
- Reproduce the [forest timing runs](forest-timing.md) first. Record
  active monitor, render size and frame limit for each displayed run.
  Use the same workload for the DX12 and direct command paths.
- Preserve [synchronous profiling](../viewer/src/expedition/gpu.rs).
  It waits for GPU completion every frame and includes CPU work. Also
  bound several in-flight frames with completion fences. Measure command
  generation, submission, CPU backpressure and GPU execution separately.
  Time steady throughput including the final drain. Use
  [queue timestamps](https://learn.microsoft.com/en-us/windows/win32/direct3d12/timing)
  resolved after completion. Report unsupported measurements explicitly.
- Add a displayed run. Record swap-chain settings, presentation mode,
  refresh rate, occlusion and visible stutter. A present call returning
  measures submission to the presentation system. Require display timing
  evidence before claiming scanout or input latency. Exclude image
  encoding from rendering trials and time it separately.
- Record setup and first usable frame, cold and warm build and launch
  times, shader compilation and pipeline state object (PSO) stalls.
  Name which caches were cold. Separate logical allocation counters,
  peak transient bytes and process-local and non-local
  [DXGI usage and budgets](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_4/ns-dxgi1_4-dxgi_query_video_memory_info).
  Never infer total VRAM from a list of textures.
- Produce bounded JSON for capabilities, resource and pass graphs,
  timings, image errors, logical checks and first differing tick. Track
  build steps, source dependencies, time for a shader edit to appear,
  CLI round trips and whether a developer can reproduce the report with
  no editor. Check GPU validation and diagnostics in a separate run.

## Order of implementation

### Measurement and a minimal device

First instrument the reference path. Then create the device, a direct
queue, a window and an offscreen target. Exercise draw, copy, present,
readback, resize and device removal. Compile each comparison path
separately where that keeps unused dependencies out. Record D3D12
commands directly. Start with no generic command bytecode or hot
backend switching.

Use a safe high-level Rust interface and a small platform crate for
COM ownership, pointer lifetimes and unsafe calls. Evaluate the
[official Windows bindings](https://github.com/microsoft/windows-rs).
Check the system runtime first. Compare pinned
[Agility SDK 1.621.0](https://devblogs.microsoft.com/directx/directx12agility/)
and [DXC v1.10.2611](https://github.com/microsoft/DirectXShaderCompiler/releases/tag/v1.10.2611)
as candidates. Record the actual runtime, validator and compiler.
A release announcement does not establish a minimum supported PC.

[Query support](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-id3d12device-checkfeaturesupport)
for feature level, shader model, binding tier, formats, sample counts,
barriers, wave operations, mesh shading, indirect execution, memory
architecture and optional facilities. Distinguish unavailable, unsupported
and unqueried. Set up the debug layer and
[DRED](https://learn.microsoft.com/en-us/windows/win32/direct3d12/use-dred)
before device creation where available. Report a fault without hanging
a server tick or returning a partially written photograph.

### Lifetime, binding and memory

Use typed handles with generation checks. Retain a device identity to
prevent cross-device use. A frame owns a command allocator, upload
ranges, descriptor ranges, queries and temporary strong references.
A submission stamps last use. Recycle only after the
[relevant fences](https://learn.microsoft.com/en-us/windows/win32/direct3d12/fence-based-resource-management)
complete. Check [allocator reset rules](https://learn.microsoft.com/en-us/windows/win32/direct3d12/recording-command-lists-and-bundles).
Never overwrite a shader-visible descriptor still referenced by the
GPU. Allocate a replacement and retire the old slot and resource
together. Test stale handles, overflow, full rings, cancellation before
submission, resize while busy, shutdown and loss of the device.

Evaluate [direct descriptor indexing](https://microsoft.github.io/DirectX-Specs/d3d/HLSL_SM_6_6_DynamicResources.html)
with shader model 6.6 and resource binding tier 3 or higher. Verify the
root flags and indices. Keep an explicit table control. Require newer
models such as 6.10 only for a measured feature that needs them.

Compare committed and placed resources, a bounded engine allocator and
[D3D12MA](https://github.com/GPUOpen-LibrariesAndSDKs/D3D12MemoryAllocator)
on the same allocation trace. Report stalls, internal waste, fragmentation,
concurrency, dependencies and maintenance. Test ordinary uploads to
default memory, [GPU upload heaps](https://microsoft.github.io/DirectX-Specs/d3d/D3D12GPUUploadHeaps.html),
[tight alignment](https://microsoft.github.io/DirectX-Specs/d3d/D3D12TightPlacedResourceAlignment.html)
and supported unified memory paths. Query actual requirements for each
resource. Shared physical memory alone gives no guarantee of coherent
or zero-copy access. Start on one direct queue. Introduce copy or
asynchronous compute only after a trace shows a gain, then require
completion on every relevant queue.

### Render graph and shaders

[Inspect the native forest graph](direct-forest.md#inspect-a-command-graph)
to see range dependencies in a recorded frame. [Target transition
checks](direct-forest.md#verify-target-transitions) compare observed
legacy barriers with the states required at each tracked command.
The recorder still emits its own barriers. Extend coverage to physical
page ranges and compare a generated schedule against the observed
intervals before using it for execution.

Describe passes with explicit reads and writes. Track synchronization
scope, access, layout and subresource range independently. Compute
dependencies, lifetimes and transitions per overlapping range. Reject
cycles, undefined initial states, uninitialized reads, incompatible
overlapping writes, missing imports and undeclared cross-queue access.
Prefer [enhanced barriers](https://microsoft.github.io/DirectX-Specs/d3d/D3D12EnhancedBarriers.html)
on supported hardware. Decide the need for a legacy translation from
the tested hardware matrix. Validate before enabling memory aliasing.

Start with HLSL and [DXC](https://github.com/microsoft/DirectXShaderCompiler).
Compare [Slang](https://shader-slang.org/slang/user-guide/) on a material,
skinning and a compute kernel before fixing the material interface.
Check reflection, resource layout, diagnostics, binary dependencies,
CPU and GPU work, memory and incremental rebuilds. Generate DXIL and
a PSO inventory ahead of play. Track transitive includes and compiler
flags with [cook keys](virtual-assets.md). Prewarm known variants and
build pending variants off the render thread. Keep an explicit fallback
and flag any new steady-state compilation. Invalidate
[driver-specific caches](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/ns-d3d12-d3d12_cached_pipeline_state)
on incompatibility and rebuild from verified inputs. Evaluate
[Advanced Shader Delivery](https://devblogs.microsoft.com/directx/advanced-shader-delivery-whats-new-at-gdc-2026/)
separately from ordinary local caching.

### HDR and temporal history

Separate internal and output dimensions before scaling to 4K. A simple
3840 × 2160 estimate at the reference revision illustrates the cost.
The ordinary RGBA8 4× MSAA color and D32 depth consume 32 bytes per
pixel together. The [post targets](../viewer/src/expedition/post.rs)
add 43.75 bytes per pixel including HDR samples, resolve and lower
resolution surfaces. That totals about 599.2 MiB. The separate
[forest target set](../viewer/src/expedition/gpu/woodland.rs) uses
61 bytes per pixel, or 69 after allocating the focus pass, about
482.5 or 545.8 MiB. These are arithmetic estimates of selected surfaces.
They exclude output, alignment, shadows, material data and driver costs.

The engine owns HDR color, depth convention, exposure, jitter in pixel
units and unjittered motion from the current pixel to its previous
position. Use a defined origin and units, record both sizes and mark
disocclusion, translucent or reactive regions where needed. Keep the
last **rendered** camera, transforms, pose, wind volume and grid origin
per view. Reset on cuts, seeks, invalid input, lost resources and
incompatible changes. Test still views, camera motion, animation,
moving branches, hair and fabric, particles, camera-relative rebasing,
resolution changes and multiple simultaneous cameras.

The [Fir Creek trial](direct-forest.md#wind-history) implements the first
single-view subset on the direct queue. It tracks camera and wind motion
at the output resolution. Coverage changes, animated actors and
translucent motion need further work before sharing that implementation
with other worlds or treating it as a general velocity buffer.

Translate the complete contract at the edge for
optional [DLSS](https://github.com/NVIDIA-RTX/Streamline/blob/main/docs/ProgrammingGuideDLSS.md)
or [FSR](https://gpuopen.com/manuals/fidelityfx_sdk/techniques/super-resolution-temporal/)
after separate capability, license and distribution checks. Composite
the UI at final resolution. Treat frame generation as later work and
count simulation, rendered and generated frames separately.

### GPU-driven drawing and migration

Prepare persistent instance, material, bounds, page and draw records
from the start. Compare the CPU's visible page list with compute
culling and [ExecuteIndirect](https://learn.microsoft.com/en-us/windows/win32/direct3d12/indirect-drawing).
The first [ordered command trial](forest-timing.md#ordered-indirect-draws)
checks page and instance bindings from a CPU-built argument buffer.
It keeps the direct path as the control. Test compute-generated commands
separately using the existing vegetation indirect draw. Log missing
or duplicate draws, residency, overflow and fallback detail. Evaluate
mesh shaders and [work graphs](https://microsoft.github.io/DirectX-Specs/d3d/WorkGraphs.html)
only after that control. Then profile dense geometry and indirect
lighting with the [storage trial](virtual-assets.md#storage-trial).

A provisional objective is 20% less CPU time recording commands and
10% less p99 frame time at comparable image quality. Evaluate the
direct path against both controls. These figures are hypotheses. No
performance advantage or minimum hardware has been established. Before
migration require identical gameplay decisions, passing visual and
temporal tests, no unresolved validation errors and no steady-state PSO
creation. Explain any regression in GPU cost, memory, build, startup or
agent effort. Revisit the choice on new hardware or version changes.
Keep the reference implementation through the decision.
