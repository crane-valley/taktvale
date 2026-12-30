# First graphics pipelines on a new path

A new install and a relocated executable exercise different paths in
the [native stage](native-stage.md). On a first install the driver can
build the graphics pipeline state objects (PSOs) from smaller pixel
shaders. A second copy or a new build with compatible bytecode
can also load a library written by the first process. This works
across directories, executable names and, for the same variant, games.
The server, save files and distributable kits never need that library.
See [first use without a library](stage-materials.md) for the current
material choices and comparisons with an empty application cache.

## Which wait grew?

With the same binary on [unused paths](first-device.md#unused-paths),
moving direct queue creation off the caller shortened the queue wait by
38.7 ms in the median pair. In the same 20 pairs the caller spent
35.0 ms less on resources, the final scene worker join grew by 34.1 ms
and the whole pipeline interval grew by only 1.0 ms (10 longer, 10
shorter). The caller arrived at the join earlier. Optimizing the join
alone could move work back onto the critical path.

Read these fields together in the `startup` report. All intervals are
in microseconds. Overlapping intervals must not be added.

- `render.pipeline_cache.open_us` covers the supported library lookup,
  file check and any D3D12 library open. It precedes pipeline setup.
- `render.us.scene_pipeline` measures the main scene PSO call including
  any load attempt and ordinary creation on fallback.
- `pipeline_owner` runs from root signature setup through the calling
  thread's PSOs. With two threads the caller then prepares resources
  while the scene worker may still be running.
- `pipelines` ends at the later of the caller's and the worker's PSO
  completion. `pipeline_wait` is the caller's join after preparing
  resources. With one thread both the owner and wait intervals equal
  the full pipeline interval.
- `through_first_frame` includes loading and device setup. See the
  [endpoint definitions](stage-startup.md#compare-schedules) before
  comparing a readback with a hidden Present.

## Isolate the executable path

The control used a single 4x Painted graphics PSO from `c91c028`
(30,584-byte pixel shader) in a hardware process without a window,
command queue, game, application library or runtime HLSL compiler.
Each of three sets began by running a new copy. All copies had the same
file digest. Each process opened its own device and root signature,
then requested the same PSO twice while holding the first reference.

| Condition | First PSO, ms across three processes |
| --- | ---: |
| First run of the set | 105.05–120.09 |
| Same executable path again | 1.40–1.55 |
| Only the working directory changed | 1.52–1.85 |
| Only the child local application directory changed | 1.61–2.70 |
| Same name in a new directory | 107.08–121.18 |
| New name in the same directory | 102.86–111.18 |

The second call took 17–32 µs across all 18 processes. At a new
location or name the calling thread consumed roughly 94–109 ms of CPU
time, measured with coarse thread counters. There is substantial CPU
work inside the native call even with DXIL in the executable. The
result is consistent with path-sensitive reuse below the application.
[Microsoft's shader cache design](https://microsoft.github.io/DirectX-Specs/d3d/ShaderCache.html)
describes executable-specific storage and also allows vendors to use
their own cache. These controls cannot identify a private lookup key
or assign the observed behavior to either layer.
[NVIDIA's PSO guidance](https://developer.nvidia.com/blog/advanced-api-performance-pipeline-state-objects/)
explains how creation can involve additional compilation.

To repeat with the general Painted shader, build the ignored native test on
Windows x64 with the [stage prerequisites](native-stage.md#build-and-check).
Use the test executable printed by Cargo. Run one test per process,
then copy exactly that executable to an unused directory and repeat.
Keep the same working directory, adapter and arguments. Change just
the filename for another control.

```powershell
cargo test --locked --release --manifest-path rhi/d3d12/Cargo.toml --features stage --lib --no-run
# Set $testExe to the path printed above.
& $testExe --exact stage::pipeline::tests::first_scene_pipeline --ignored --nocapture --test-threads=1
```

Compare `first` with `while_held`. Check the adapter, driver, DXIL size
and opening times separately. Thread CPU readings can round to zero.
Process read counts include other threads and do not identify files.

On the host below, the test from `05f2d0b` reported
[shader cache flags](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/ne-d3d12-d3d12_shader_cache_support_flags)
`0x7f`. Support describes available mechanisms. The flags cannot tell
which cache served an individual call. The revised 26,108-byte Painted
shader took 87.43 ms on first use, 1.48 ms on replay, 84.90 ms after
a directory change, 91.12 ms after a rename and 2.31 ms back at the
original path. This single sequence is a reproduction check.

## Reduce work without a saved library

The first revision in `05f2d0b` used the following changes.
See [material selection](stage-materials.md) for its successor.

The pixel shader computes the shared stone function once in source for
slabs, trails and weathered masonry, selecting the tint and post-process
by material. The local shadow uses the same 12 comparisons in the same
order. The [loop attributes](https://learn.microsoft.com/en-us/windows/win32/direct3dhlsl/dx-graphics-hlsl-for)
keep the taps in a loop except on Settlement, where all 12 stay
unrolled. No pass, sample or material was removed.

| Pixel shader | Previous DXIL, bytes | Revised DXIL, bytes |
| --- | ---: | ---: |
| Linear | 17,176 | 15,336 |
| Painted | 30,584 | 26,108 |
| Settlement | 35,772 | 33,032 |
| Valley | 39,856 | 32,788 |

An exploratory build that rolled every variant shortened the PSO span
in 17/20 pairs at new paths. That alone was a poor acceptance test.
A separate GPU control held all three versions in one process and
rotated the original, shared stone alone and shared stone with a loop
through all six orders twice at 720p. In six Alder Reach runs, the
loop cost an extra 40–50 µs in median scene GPU time relative to
shared stone alone. We retained the unrolled Settlement variant.
Across 18 opening-view trials with the five scenes, the three versions
returned identical pixels. These short GPU checks do not cover a
whole play session or every light and camera.

## Reuse a compatible library

A serial prototype compared [per-state blobs](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/ns-d3d12-d3d12_cached_pipeline_state)
and one library per variant on separate unused paths. Both beat ordinary
creation in all eight comparisons across four styles, with no consistent
winner between the two. For 19 graphics states in four 4x variants the
libraries occupied 201,260 bytes against 216,630 bytes in individual blobs.
The stage shares the [forest](direct-forest.md#pipeline-library)
implementation. It keeps a separate namespace and an independent recipe.

- The per-user location is
  `%LOCALAPPDATA%\Taktvale\PipelineCache\Stage\00.bin` through
  `3e.bin` with gaps. In the 52 reachable slots, bits 0–1 select
  the style, bit 2 selects 4x sampling, bit 3 records a lamp shadow,
  bit 4 selects BGRA and bit 5 selects a reduced material
  set. Changing the Valley origin does not change the PSOs.
- The key covers the recipe revision, the ordered names and bytes of
  the 21 cached stage DXIL entries, slot, target format, adapter identifiers
  and driver version. A change to one of those entries invalidates the
  set. Bump the recipe when changing pass numbers, root layout or state
  defaults. The [optional textured pass](animated-assets.md) creates its
  own pipeline outside the library. Its `textured_ps` is recorded in
  the shader manifest and excluded from the library key.
  The rig compute pipeline is outside the graphics library.
  The second recipe rejects older keys on the next access to a slot.
- Each file holds a 72-byte header and up to 16 MiB of local driver
  data. The length, key and BLAKE3 digest detect stale or damaged
  files. Treat the directory as trusted local storage. A checksum
  cannot authenticate an external library. Never ship or import one.
- The [native library](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-id3d12device1-createpipelinelibrary)
  borrows the input bytes until release. Concurrent loads use distinct
  pass names. [D3D12 checks the live description](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-id3d12pipelinelibrary-loadgraphicspipeline)
  on each load. The stage creates a missing or rejected state directly.
  If the set is incomplete, the replacement includes every live state,
  including earlier hits. A failed resource setup callback publishes nothing.
- A completed set replaces its slot through a temporary file. With
  two pipeline threads, a writer can overlap subsequent setup and
  drawing. The owner joins it at destruction. A single pipeline
  thread publishes inline. A failed save does not prevent rendering.

Check `render.pipeline_cache.source` for `hit`, `miss`, `invalid`,
`rejected`, `disabled`, `unsupported` or `unavailable`. Inspect `hits`
even after a partial load. `slot` is the decimal file index, even
when caching is disabled. `scene_dxil_bytes` measures the selected
scene pixel shader. Library byte counts exclude the header. A `pending`
save is a snapshot, so confirm publication with a subsequent process.
Set `TAKTVALE_PIPELINE_CACHE=off` in the child to bypass reads and writes.
Validation and software devices bypass this stage cache as well.

To opt out for just one stage in an existing process, create
`let request = DeviceRequest::from(options).without_pipeline_cache();`
and open it with `request.window(handle, size, world, settings)?` or
`request.offscreen(size, world, settings)?`. A request from
`DeviceStart::finish` has the same methods. To also get startup timings,
pass the request to `ScopedStage::prepare_with_device` or
`ScopedStage::prepare_with_materials`. For a borrowed window,
`ScopedStage` infers the lifetime from `Some(Box::new(handle))`.
The `Stage` alias fixes it to `'static`.

With caching off, `stage.pipeline_cache()` reports `source` as `disabled`
and `save` as `none`. This only controls the application's pipeline
library. Use a separate request for each stage.

WARP always bypasses the library. To check the per-stage opt-out on
Windows x64, use a hardware adapter and the [SDK setup](direct-queue.md#run-on-windows-x64).
Start a fresh PowerShell session at the repository root and clear the
process override so it cannot disable the cache for the whole test.

```powershell
$env:TAKTVALE_PIPELINE_CACHE = $null
cargo test --locked --manifest-path rhi/d3d12/Cargo.toml --features stage --lib -- --ignored --exact stage::tests::hardware_stage_can_decline_the_pipeline_library
```

Check for one passing test. It asserts a hardware device, `source` set
to `disabled`, `save` set to `none` and zero bytes read or written.

## Repeat the comparison

Use the [player build settings](warm-startup.md#reproduce-the-warm-comparison)
and the normal hardware adapter with validation off. Test
[Timber Crossing, Alder Reach and Ridgewater](stage-startup.md#compare-schedules)
with Cedar at 4x, Hearthstead and River Bank. For [cooked
trips](replay-startup.md), use Bellback at dusk and the long Emberford
recording. Keep the input bytes and quality settings fixed. Use the
default scheduling policy. Give the child process a private absolute
`LOCALAPPDATA` directory. Keep the shader compiler, OS and driver
configuration unchanged.

1. Run `startup frame` from a clean location. Compare `state`,
   `trace` where available, dimensions, adapter and
   `render.rgba_sha256` with the reference. Repeat with a compatible
   library. Require one device attempt and zero warnings.
2. Prime `startup present` separately. A window and a capture use
   different output formats. Start one process per trial. Check
   `render.present == "submitted"`. The timer ends when Present returns.
   Process launch, reporting, shutdown and monitor scanout are outside
   that interval.
3. Use a new executable path for every measurement. Verify the file
   digest. Rotate the reference, a new empty local directory and a
   primed local directory through the six possible orders per scene.
   Confirm `miss` or `hit` as appropriate. To isolate the shader at an
   unused path, run both executables with the application cache off.
4. For an established-path control, use one fixed executable path and
   prime both conditions. Alternate the updated player with and without
   library reads. Check timings even on a hit. The driver's own warm
   path can already be fast.

Run the partial-library recovery test separately on hardware supporting
D3D12 pipeline libraries.

```powershell
cargo test --locked --release --manifest-path rhi/d3d12/Cargo.toml --features stage --lib -- --ignored stage_recovers_missing_passes
```

## Local results

These measurements use the original library recipe. See the
[follow-up](stage-materials.md) for the current shader set.

The Windows x64 host used a Core i5-13500 and a GeForce RTX 4070 Ti
with driver 32.0.16.2147. All five opening scenes ran at 1280 × 720
with 4x MSAA and two pipeline threads. The reference was built at
`c91c028`. Changes through `9e7f44e` outside this work affected tests
and documentation only. Neither the system file cache nor the driver
cache was flushed. New paths approximate a change of install location.

### Same device, different bytecode

To separate PSO work from device and window startup, a diagnostic
executable embedded the reference and revised DXIL. We verified all 14
graphics entry points against each pair of release binaries. Each of
four new processes built both scene PSOs for all four styles on one
device. We rotated style order and reversed the version order twice.
The test used 4x sampling, the RGBA target, the same root signature
for each pair and no application library or draws.

| Style | Median PSO call, ms | Faster with revised shader |
| --- | ---: | ---: |
| Linear | 55.06 → 45.60 | 3/4 |
| Settlement | 137.69 → 119.03 | 4/4 |
| Painted | 108.63 → 90.06 | 3/4 |
| Valley | 164.59 → 141.04 | 4/4 |

This isolates creation in a shared process. The second call can still
reuse driver work from the first. Use the process launches below to
evaluate startup.

### New executable paths

Each cell shows medians in ms for **reference / empty / reuse**.
Empty uses the new shaders and starts building a fresh local library.
Reuse reads a compatible library from another path. The first column
adds library open time to the pipeline span. The worker join is a
separate observation within the frame. A displayed 0.0 is rounded.

| Scene | PSO span plus open | Final join | First Present |
| --- | ---: | ---: | ---: |
| Timber Crossing | 74.3 / 75.0 / 9.0 | 25.2 / 16.4 / 0.0 | 372.5 / 410.3 / 330.5 |
| Alder Reach | 188.3 / 213.6 / 14.4 | 116.5 / 113.8 / 0.0 | 504.6 / 601.5 / 414.9 |
| Ridgewater | 263.6 / 177.0 / 12.4 | 206.8 / 120.0 / 0.0 | 664.1 / 512.3 / 368.2 |
| Bellback | 196.0 / 129.9 / 21.2 | 105.4 / 54.3 / 0.0 | 528.7 / 427.7 / 345.1 |
| Emberford | 155.7 / 138.6 / 15.5 | 70.2 / 52.2 / 0.0 | 448.6 / 471.2 / 340.4 |
| All launches | 177.1 / 150.0 / 14.7 | 98.0 / 70.1 / 0.0 | 481.5 / 478.9 / 352.0 |

For each row below, the saving is the median of the 30 paired
differences in ms unless labeled otherwise. Parentheses count trials
with a smaller value.
A positive value means a saving. The median of the differences can
differ from the difference of medians. Peak working set comes from
sampling the process high-water mark every 40 ms until exit.

| Compared with reference | Empty | Reuse |
| --- | ---: | ---: |
| PSO span plus open | +19.6 (22/30) | +165.0 (30/30) |
| Final join | +26.7 (23/30) | +97.9 (30/30) |
| After device open | +19.1 (21/30) | +128.7 (30/30) |
| First Present | +13.6 (16/30) | +122.2 (29/30) |
| Process CPU time | −15.6 (14/30) | +179.7 (28/30) |
| Peak working set (MiB) | +1.8 (26/30) | +13.8 (30/30) |

All 144 graphics states loaded on the reuse path. The final join
took 7–31 µs. Comparing only the two revised arms with identical
executable bytes, the library saved 135.8 ms in median paired PSO
time (30/30 shorter) and 111.5 ms to first Present (29/30 shorter).
Median library open time was 0.56 ms empty and 1.18 ms on a hit.

Median device creation
was 231.3 / 240.0 / 237.8 ms. We admitted runs at up to 34.0% total CPU
use. CPU use during a run reached 86.8%, with medians of
32.2 / 39.6 / 31.4%. Results are specific to this shared machine.
Recheck after a driver change and before setting installation time
budgets.

### Empty directory under lighter host load

Timber Crossing and Alder Reach had slower median first frames with
empty directories in the three-way comparison. We ran a separate
two-way check at new paths, four pairs per scene in alternating order.
A run could start at up to 24% system CPU use. Median CPU use during
the runs was 17.0 / 17.4%, with a maximum of 61.8%. The small sample
and variable load limit conclusions about individual titles.

| Scene | PSO span plus open, ms | Final join, ms | First Present, ms | Faster Presents |
| --- | ---: | ---: | ---: | ---: |
| Timber Crossing | 49.7 → 45.1 | 15.1 → 9.9 | 300.5 → 301.5 | 2/4 |
| Alder Reach | 144.7 → 126.6 | 85.9 → 72.2 | 407.3 → 393.0 | 4/4 |
| Ridgewater | 165.8 → 119.7 | 126.5 → 83.7 | 428.6 → 378.0 | 4/4 |
| Bellback | 107.4 → 86.3 | 52.4 → 35.9 | 354.0 → 342.4 | 2/4 |
| Emberford | 116.2 → 87.4 | 55.7 → 34.0 | 377.7 → 346.9 | 3/4 |
| All launches | 119.2 → 93.9 | 57.2 → 36.7 | 377.7 → 359.8 | 15/20 |

The PSO span including open fell in 18/20 pairs and the join in
19/20. Median paired savings were 22.0, 16.3 and 18.6 ms for the
three columns. Median device creation was 203.3 ms in both arms.
These runs support reduced PSO work on first use. Launch latency
still depends on scheduling, the scene and work outside the PSO call.

### Previously used path

With the same revised executable and primed paths, alternating
between bypass and reuse gave a PSO span plus open of 2.76 → 3.08 ms
and first Present of 259.5 → 254.7 ms across 20 pairs.
First Present was faster with the library in 11/20. The main reason
to persist a library is the ability to move a compatible build.

### Images and recovery

On the five opening frames, reference, empty and reuse gave identical
RGBA digests per game. All 24 requested graphics states loaded in the
five offscreen reuse processes. The recorded state and inputs matched.
Seven additional views matched as PNG files. They covered the night
and lean dusk tours in Alder Reach, a resumed Ridgewater preview,
a cooked Bellback shot and the journey at boundary 301 in Emberford.

Two further Timber Crossing comparisons used the hearth at turn 70,
the dusk scene and a clean view at distance 4.8. With both one and
four samples, one pixel at (786, 564) of 1280 × 720 changed from blue
50 to 51. The other channels matched. The difference also appeared
in the intermediate loop shader build. For each build and sample
count, a repeat and a cache-disabled run reproduced the exact first
PNG. Session, camera and geometry counts agreed throughout.

The hardware recovery test starts with an incomplete library and
checks that the next open can load all six graphics states. It also
exercises file corruption and a resource failure. Keep the first-run, warm and partial
recovery conditions separate when checking future revisions.
