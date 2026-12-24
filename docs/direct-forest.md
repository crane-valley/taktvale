# Fir Creek on the Taktvale Direct3D 12 renderer

Use the Windows x64 player to walk through the [forest](fir-creek.md),
edit the scene and retake shots. It runs the complete scene on Taktvale's
Direct3D 12 queue. This migration covers Fir Creek only.

## Dedicated player

For a ready-to-run copy, extract the [native kit](#offline-kit) and open
`Taktvale/Start.cmd`. To build locally, use the [pinned toolchain](development.md),
a trusted Windows x64 SDK and the [CC0 library](forest-pack.md#local-checks).
Run from the repository root in PowerShell.

```powershell
$Pack = Join-Path $HOME 'fir-creek.tvf'
$Sdk = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits/10/bin/10.0.26100.0/x64'
$env:TAKTVALE_DXC = Join-Path $Sdk 'dxc.exe'
$Player = 'viewer/fir-creek/Cargo.toml'
cargo build --locked --release --manifest-path $Player
$Output = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'viewer/fir-creek/target' }
$Fir = Join-Path $Output 'release/taktvale-fir-creek.exe'
& $Fir creek validate $Pack
& $Fir creek --size 1080 --fps 60 play $Pack
& $Fir creek --size 1080 --tick 146 shot $Pack crossing stream-day
& $Fir creek --size 1080 trace $Pack queued 360 walk > walk.json
```

Use fresh output paths. The dedicated executable defaults to native D3D12.
An explicit `--backend native` works too. It rejects other backends and
runtime `--dxc` overrides. It supports `creek`, `look`, `trees`, `cover`,
`effects` and `wind`. Use the [capture workflow](fir-creek.md#photograph-retake-and-check)
with the same JSON files for offline changes, albums and clips.
Use [`--exact`](particle-blending.md) when taking a reference and checking
a repeat. Both use split particle blending, which costs an extra draw
when particles are present. Play and ordinary captures retain the single draw.

For a quick edit, start with `creek validate`. To check framing, take a
single `--size hd` shot. For interactive debugging, use
`& $Fir --quality lean creek --size hd --fps 30 play $Pack`.
The cap affects presentation. The simulation still advances at 60 Hz.
Lean changes detail and lighting, so review the final shot at the intended
quality. Offscreen traces run unpaced. Keep those short when checking
the [per-page upload fields](forest-timing.md#mesh-transfer-and-slot-reuse).
A moving view can also [reserve GPU mesh memory](forest-timing.md#default-storage-for-moving-cameras)
during setup. Use `direct.meshes.default_pool` to check its usage.

## Pipeline library

Fir Creek can reuse native graphics and compute pipeline states (PSOs) on the
same PC. When a supported library slot is absent, the renderer groups passes
with the same vertex shader, pixel shader and tile sampler. Each group runs
on one thread, so a reflection and its matching main pass can reuse driver
work. Other groups can run at the same time. Every pass still creates its own
root signature and PSO. Wind history selects its shaders before grouping.

When native rendering is requested with validation off and at least 12
logical CPUs available, hardware selection and device creation can start
during site layout. The first upload takes that device. Queue creation,
window resources and command recording stay on the owner. Other renderers,
validation runs and pack inspection skip the early open. The threshold is
a conservative choice pending measurements on smaller systems.

After reserving the owner, geometry, environment and up to three material
readers, the renderer can start a pipeline job with two or more spare
threads. A miss uses up to three builders for Full or four for Lean,
including the dispatcher. A hit moves the library and its backing allocation
to **one** reader. It builds root signatures and loads states in the same
order as the serial path while the owner transfers materials. A failed name
lookup keeps the rest of that repair serial. The owner alone can publish
a complete set after joining the job for the final variant.

With a lower budget or a failed thread start, the owner handles pipelines
after upload. An empty slot can then use up to six builders under the
existing process and user limits. Disabled, unavailable, unsupported,
invalid and driver-rejected libraries stay on the owner.

The owner caps [Rust's parallelism estimate](https://doc.rust-lang.org/std/thread/fn.available_parallelism.html#limitations)
at the number of set bits in the [Windows process affinity mask](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-getprocessaffinitymask).
A missing or empty mask leaves one thread. This limits both asset workers
and PSO creation. It does not measure other applications' load, job object
CPU quotas or capacity across processor groups.

The caller waits for all groups, restores the original pass order and retains
the creation order within each pass, including both particle sample masks.
Only a complete set goes to the background writer. It stores the states with
[`ID3D12PipelineLibrary`](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-id3d12device1-createpipelinelibrary)
while the renderer can submit the first frame. Shutdown waits for a pending
save, including after a single shot. Saving can fail without preventing
playback. Abandoning an upload or changing the hinted variant signals
workers to stop between slots. The owner joins any work already in flight
and discards the result without publishing it. Only the final output,
quality, history and particle mode select the set to use.

Use the same scene, quality and rendering options twice in separate processes.
The offscreen and windowed outputs have separate libraries.

```powershell
1..2 | ForEach-Object {
    $run = & $Fir --quality full creek --size hd trace $Pack queued 16 walk | ConvertFrom-Json
    $run.direct.setup | Select-Object pipeline_us, pipeline_build_us, pipeline_join_us, pipelines
    $run.direct.end.pipeline_cache
}
```

- `source` reports `miss`, `hit`, `invalid` (file or key), `rejected` (driver
  or state descriptor), `unsupported`, `unavailable` or `disabled`. Compare
  `hits` with `pipelines`. Full normally loads 22 states and Lean loads 20.
  Split particle blending and wind history each add one.
- `threads` counts the threads that built the pipelines, including the
  thread that dispatched the groups. It excludes the background writer.
  If a helper cannot start, the existing threads finish the queue. Reading
  a library, repairing one or bypassing the cache stays serial. On a hit,
  a non-null `pipeline_join_us` indicates the single reader ran in parallel
  with the owner.
- Set `TAKTVALE_PIPELINE_THREADS=1` in the player process to compare serial
  creation and loading on the owner with caching still enabled. A positive
  integer can lower the budget. Zero or unrecognized values leave the
  automatic budget in place.
- `pipeline_us` measures time spent on pipelines by the device owner,
  including library open, launch, any wait or local creation, and indirect
  command setup. `open_us` measures the library open. `pipeline_build_us`
  measures elapsed time to create or load the pipeline set across all
  builders. `pipeline_join_us` is the owner's wait for early work after
  uploads, or `null` for a build on the owner. The owner total includes
  discarding any mismatched hint. Build and join counters describe only
  the final variant. These intervals overlap.
  Use `setup_ns.before_warmup` plus `warmup.cpu_ns.frame` for first-frame
  latency.
  `read_bytes` and `written_bytes` count native payload bytes.
  `save` can change from `pending` to `stored` or `failed` between
  `direct.setup.pipeline_cache` and `direct.end.pipeline_cache`.
  A complete hit needs no rewrite and reports `none`.
- Set `TAKTVALE_PIPELINE_CACHE=off` in the player process to bypass both
  reading and writing. Validation layers and standalone pipeline checks
  also use ordinary creation. Driver-managed caching remains active.

The local directory is `%LOCALAPPDATA%\Taktvale\PipelineCache\FirCreek`.
The 16 slots separate quality, output, history and particle blending. Each
slot accepts at most 16 MiB of driver data. The compatibility key covers the
adapter, driver, named DXIL, rendering variant and pipeline recipe. BLAKE3
checks the stored bytes for accidental damage. Use only files created locally by
the player. Keep them out of packs, downloads and shared asset stores. Close
players before clearing the directory. An unusable file or a missing PSO
falls back to ordinary creation. A replacement library includes any earlier
hits and the newly created states.

### Check pixels after a restart

On one GeForce RTX 4070 Ti (32.0.16.2147), a file created while shader
groups raced to make their own root signatures could change the ground and
shadows on the next launch. Every state could still load. In a controlled
probe with the earlier player, six same-order comparisons matched and
twelve reordered comparisons differed. The cause inside the driver is
unknown. A successful [pipeline lookup](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-id3d12pipelinelibrary-loadgraphicspipeline)
checks a descriptor. We also check the resulting image.

Recipe 2 creates one [root signature](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-id3d12device-createrootsignature)
per slot in plan order before building or loading any state. This includes
the sun filters and optional history. It preserves parallel compilation on a
miss. A recipe 1 file triggers `invalid` before the library reaches the
driver. The first successful replacement uses the normal serial repair
path. No user action is needed. Alternating old and new players on the
same slot can force repeated repairs.

Build the player and run this check from the source tree with a local
pack, the Windows SDK and the DXC configuration used for the native build.
Choose a trusted player and a new output directory in an existing parent.

```powershell
$manifest = 'viewer/fir-creek/Cargo.toml'
cargo build --release --locked --manifest-path $manifest --bin taktvale-fir-creek
cargo run --quiet --locked --release --manifest-path $manifest --example pipeline_replay -- $Fir $Pack .\restart-full full split 2
```

The arguments after the folder select `full` or `lean`, `split` or
`history-split` (wind history), and a thread limit from 1 to 6.
Every process uses [split blending](particle-blending.md), including
the cache-disabled reference. Older invocations using `standard` or
`history` emit a warning and select `split` or `history-split` respectively.
These runs exercise the split library slots. Expect 23 states for Full
or 21 for Lean, plus one for history. Use ordinary play or traces to
inspect the separate standard slots.
The tool launches three short offscreen processes. Each records the same
1280 × 720 crossing at ticks 146–148, with the checked-in scene and effects.
A private `LOCALAPPDATA` isolates their application cache. The OS and
driver caches stay in place. Keep the private folder local.

The clip command exposes the source, worker count, hits and total in
`last_frame.pipeline_cache` on stdout. These counters stay outside
`creek.json`. The check requires a bypass, a miss and a complete hit in
that order. It matches capture metadata, decodes the PNGs and verifies
their RGBA digests. Inspect `report.json` for the three pairwise pixel
counts and peak channel differences per tick. Even one differing code
value fails the check. A missing mode, unsupported cache or partial hit
fails before comparison. The per-process logs and captures remain for
inspection.

Before the check required split blending, the release build on that
adapter with pack directory digest
`4fce786aff66…` passed all eight combinations of quality, history and
particle blending with two builders. Full also passed three more standard
runs with one, two and three builders and one split-history run with one
builder. All 12 sets matched exactly across the three processes. In a
separate profile, a Full file from the recipe 1 player triggered zero
hits and a rewrite. The next process loaded all 22 states, with the same
three images as the cache-disabled player. The two dedicated hardware
library tests also passed. This check covers one driver, a short camera
path and offscreen output. It does not measure startup speed.

### Startup measurements

#### Reusing a library before parallel creation

The same 22 Full states took a median 49.5 ms from individual cached blobs
and 49.9 ms from a pipeline library in a six-round prototype. The library
used 234,544 bytes including the prototype header, compared with 424,376
bytes for the individual blobs. One library also avoids maintaining our own
index of per-state payloads.

The dedicated release player used the same 24 DXIL binaries as `2682648`,
the same pack (directory digest starting with `33e0e6f8e50e`) and the
1280 × 720 queued walk above on a Core i5-13500 and GeForce RTX 4070 Ti
(driver 32.0.16.2147). After seeding the local library,
we compared four pairs of new executable paths. Each build ran first twice.
The table gives the medians.

| Measurement | `2682648` | With library |
| --- | ---: | ---: |
| Pipeline setup | 516.4 ms | 50.6 ms |
| Scene load through the first completed offscreen frame | 1,164.8 ms | 703.0 ms |

The second row adds `setup_ns.before_warmup` and `warmup.cpu_ns.frame`.
It excludes process launch and presentation. Changing the executable path
exercised expensive pipeline creation on this driver. OS and driver caches
were left intact. The first run with an empty library still took 532.0 ms
for pipeline setup. At one already-used path, six interleaved pairs of the
same binary took 9.5 ms with the library disabled and 9.6 ms enabled.
Expect little benefit on an already warm driver. Other adapters and driver
versions need separate measurements.

#### Building an empty library

[NVIDIA](https://developer.nvidia.com/blog/advanced-api-performance-pipeline-state-objects/)
recommends building PSOs on worker threads.
[AMD](https://gpuopen.com/learn/rdna-performance-guide/) describes contention
when those threads compile the same shaders. On the PC above, a prototype
based on `99e793c` measured the following median setup times over six rounds
per schedule. Four threads took 224.8 ms with one queue item per pass and
153.4 ms with shader groups. Six grouped threads took 139.0 ms. Starting
selected expensive passes first took 143.4 ms, so the queue keeps the original
group order and needs no per-pass priority table.

We tested the release player against `53c1e31` on the same CPU and GPU.
The one-thread and automatic columns use the same new executable.
Each of six rounds ran all three configurations in a different order.
Every process used a new executable path, an empty app cache, the same
24 DXIL binaries and the same pack (directory digest starting with
`4fce786aff66`). We ran the 1280 × 720 Full walk above and left OS and
driver caches intact. The table gives medians.

| Measurement | `53c1e31` | One thread | Automatic (six) |
| --- | ---: | ---: | ---: |
| Pipeline setup (ms) | 593.4 | 596.2 | 154.1 |
| Scene load through first completed offscreen frame (ms) | 1,376.2 | 1,316.1 | 875.4 |
| Process CPU time (ms) | 1,968.8 | 1,953.1 | 2,125.0 |
| Sampled peak working set (MiB) | 467.5 | 474.2 | 512.4 |

CPU time and memory cover all 16 frames. The first-frame measure uses
the same two counters as the library test above. Automatic creation won
all six rounds on both setup and first-frame time at the cost of more
CPU time and a larger peak working set.

At one previously used executable path with a fresh app cache each time,
four interleaved pairs took 10.5 ms for serial setup and 5.5 ms for
automatic setup. First-frame time varied more than that saving. Its median
rose from 662.3 to 740.6 ms. Material preparation and upload ran before
PSO creation in that version and took 35–69 ms longer in the three slower runs.
Do not assume an overall startup gain on a warm driver.

To repeat the comparison, set `LOCALAPPDATA` to a fresh directory in each
test process. Compare the default with `TAKTVALE_PIPELINE_THREADS=1`.
Check for a `miss` and the expected `threads` count. Recheck the budget
on other adapters and CPUs.

#### Overlapping cold builds with material uploads

We compared the release player at `a1b7389` with the overlapping
schedule at `1596ab1` on the same i5-13500 and RTX 4070 Ti. Both used
a budget of 20 logical CPUs, six PSO builders,
the same compiled shaders and the same pack (directory digest starting
with `4fce786aff66`). Each process ran the 16-frame HD walk above, using
the same executable name in a new directory, an empty app cache and a new
unbuffered copy of the pack on the same drive. We left OS and driver caches
intact. Both builds ran first twice in four pairs per quality.

| Quality and schedule | First completed frame (ms) | Owner PSO time (ms) | Process CPU (ms) | Sampled peak working set (MiB) |
| --- | ---: | ---: | ---: | ---: |
| Full after upload | 686.8 | 141.14 | 1,969 | 474 |
| Full overlapped | 619.0 | 0.43 | 2,406 | 476 |
| Lean after upload | 661.2 | 146.10 | 1,664 | 331 |
| Lean overlapped | 544.3 | 0.39 | 1,930 | 332 |

The table gives medians. Timing starts at scene load and ends when the
GPU completes the first offscreen frame. CPU and memory cover the process
through all 16 frames. The overlapping build took 191.5 ms for Full and
180.4 ms for Lean. The owner waited 7.0 and 5.5 microseconds respectively
at the join. Starting earlier hid most of that work on this machine.

First-frame latency fell in all eight pairs. Median paired reductions were
10.6% for Full and 20.6% for Lean. The corresponding increases in process
CPU time were 18.4% and 14.9%. Other builds were visible in four pairs.
In the four pairs without an observed build, both orders still favored
overlap for each quality. Recheck contention and memory on CPUs with
fewer spare threads. A library miss can also be cheap on a warm driver.

With a shared library and one priming run per build, four alternating
Full pairs split evenly. First-frame medians were 511.5 and 515.4 ms.
All 22 states loaded on the owner. We saw no consistent warm-start gain.
Keep executable names identical when comparing builds. An earlier run
with different names showed a large working set difference that did not
recur under matched names.

The runs above used the unrestricted process mask. Restricting `1596ab1`
to 4, 9 or 10 logical CPUs still left six builders and five material readers
running together. We therefore capped the budget with the process mask.
In separate 16-frame checks after the fix, 1, 4 and 9 logical CPUs deferred
pipeline creation until after upload. At 10 CPUs the player overlapped two
builders. At 12 CPUs with a noncontiguous mask (`0xf0f0f`) it overlapped
four. All five runs stored a complete library. These checks exercise the
scheduler on one PC. They do not predict latency on smaller machines.

Full and Lean at tick 146 and three consecutive wind-history frames with
split particle blending matched the prior build pixel for pixel. A complete
library from either build also loaded in the other without a rewrite.

#### Reducing startup CPU time and the cost of a hit

We compared `11b21db` with `b5e4bd1` on the same i5-13500 (20 logical
CPUs) and RTX 4070 Ti (32.0.16.2147). Both revisions already use the
ordered root signatures from `14bcfe8`. The earlier schedule used six
builders and five material readers on a miss and loaded a hit on the
owner after upload. We reduced the number of competing workers, overlapped
one ordered reader with uploads and reused CPU buffers. Keeping one reader
avoids coordinating slot order and partial repairs across threads.
The comparison includes opening the device early and merging adjacent
upload rows within one subresource.

Use the [source and cooked startup commands](forest-cook.md#reproduce-the-comparison)
with the Windows x64 release player, native backend, default worker limits
and validation off. Both builds ran the same shaders and assets. The source
and reindexed pack directory hashes start with `4fce786aff66` and
`9c756808b6be`. The cooked site ID starts with `2d3af0e48233`.

- Give each build a new directory, the same executable name, an empty
  private `LOCALAPPDATA` and a fresh [unbuffered copy](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-copyfileexw)
  of the pack on one drive. Run both builds, then repeat in the same order
  and locations in new processes. Leave OS and driver caches intact.
- Confirm a miss followed by 22 Full or 20 Lean hits on one reader.
  Verify the file hash and write time stay unchanged. Match the scene,
  placements, stream and upload counts. Alternate the starting build.
- Measure `elapsed_ns.through_first_frame` for the 1280 × 720 walk
  at tick 0. This ends at GPU completion. It excludes process launch,
  window presentation and report output. Process CPU covers the entire
  launch through exit, including any remaining work to save the library.

We used six matched pairs per quality and input for unmodified release
timings and four more for CPU probes in separate release builds.
The probes read [process user and kernel time](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-getprocesstimes)
and [process cycles](https://learn.microsoft.com/en-us/windows/win32/api/realtimeapiset/nf-realtimeapiset-queryprocesscycletime)
at command entry and just after the first draw completed. Startup CPU
sums all threads. The probes do not ship. All CPU time observations
were multiples of 15.625 ms, so we also report cycles independently.

Times show the baseline median followed by the updated median. Each
percentage is the median of the paired percentage changes. Startup CPU
and process CPU use different launches and cannot be subtracted.

| Input and quality | Run | First frame (ms) | Startup CPU (ms) | Process CPU (ms) | Startup cycles |
| --- | --- | ---: | ---: | ---: | ---: |
| Source Full | first | 559.0 → 512.7 (-8.5%) | 1969 → 1625 (-16.5%) | 2039 → 1750 (-15.0%) | -15.7% |
| Source Full | reuse | 490.5 → 442.1 (-10.4%) | 969 → 875 (-8.1%) | 969 → 922 (-8.9%) | -6.1% |
| Source Lean | first | 520.6 → 476.6 (-7.4%) | 1734 → 1469 (-17.0%) | 1766 → 1641 (-12.5%) | -17.0% |
| Source Lean | reuse | 430.1 → 393.1 (-8.1%) | 820 → 766 (-11.5%) | 852 → 820 (-4.6%) | -9.9% |
| Cooked Full | first | 524.3 → 514.9 (-2.9%) | 1828 → 1492 (-15.0%) | 1820 → 1563 (-15.7%) | -16.0% |
| Cooked Full | reuse | 453.4 → 432.8 (-4.3%) | 797 → 750 (-7.7%) | 867 → 766 (-14.0%) | -10.8% |
| Cooked Lean | first | 490.3 → 474.7 (-3.5%) | 1656 → 1344 (-18.4%) | 1781 → 1453 (-19.1%) | -12.8% |
| Cooked Lean | reuse | 399.8 → 390.5 (-3.7%) | 727 → 719 (-4.0%) | 828 → 703 (-17.8%) | -10.7% |

The first frame finished sooner in 45 of 48 pairs. Startup CPU fell in
27 of 32 pairs and startup cycles fell in all 32. On cooked Lean repeats,
startup CPU fell in just two of four pairs. The difference between the
two medians was smaller than one step of the CPU time counter.

Sampled peak working set medians fell by 6–14 MiB on first runs and
rose by 8–12 MiB on repeats. Polling every 65 ms can miss a late peak.

We repeated three blocks of four launches in their original order.
A block failed the load check if a build or other player was observed,
estimated non-player CPU load reached 25%, or drive reads fell outside
300–560 MiB for first runs or reached 64 MiB for repeats. Using the
original attempts, 43 of 48 pairs favored the change and median paired
first-frame reductions ranged from 2.9% to 10.4%.

In four separate 16-frame hit traces the owner waited 5–10 microseconds
at the pipeline join. Each trace reused about 224 MiB of material input
allocations cumulatively. The peak reservation was 80 MiB for Full and
64 MiB for Lean. The idle staging pool stayed below 32 MiB. These
[material counters](forest-timing.md#material-preparation-before-the-first-frame) cover different allocations.

In Lean traces, limiting the process to 1, 4 or 7 logical CPUs deferred
pipeline setup until after upload. At 8 and 10 it overlapped two and four
builders respectively. At 12 with the mask `0xf0f0f`, it also opened the
device early. Debug validation used neither early job. These affinity tests
check scheduling on one PC. They do not measure smaller CPUs.

The [restart check](#check-pixels-after-a-restart) at `b5e4bd1` matched
all 30 frames across bypass, miss and hit. We ran both qualities with
all four modes at a cap of six, plus Full standard at one and Lean
history-split at two. The Full walk and Lean split crossing at tick 146
also matched when each pack loaded the other's library. The walk matched
in both directions between revisions and after replacing a recipe 1 file.

In a separate Full crossing with that old file, two pixels on the serial
rebuild differed from bypass by one code at tick 148. The next process
loaded all 22 states and matched all three bypass frames. The rebuild
image also matched a prior cache-disabled capture. In an earlier trial,
the Lean miss at tick 146 reproduced the [three blue channel differences](#inspect-a-command-graph).
Both observations used standard particle blending. A
[follow-up on the Full crossing](particle-blending.md#restart-investigation)
localized the difference to smoke blending. The precise driver behavior
and the cause of the earlier Lean difference remain open.

## Inspect a command graph

Use the dedicated player to inspect a single offscreen submission.
Start with a cold Lean capture. A warm capture renders the preceding
tick first, which lets you see the cached lights and wind history.
At tick zero the warm-up also uses tick zero. Supply a fresh PNG
path to inspect the same readback without a second render.

```powershell
& $Fir --quality lean creek --size hd --tick 146 graph $Pack crossing cold crossing.png > cold.json
& $Fir --quality full creek --size hd --tick 146 --temporal wind graph $Pack crossing warm > warm.json
$run = Get-Content -Raw warm.json | ConvertFrom-Json
$run.graph.passes | Select-Object id, name
$run.graph.dependencies | Where-Object kind -eq Raw | Select-Object -First 10
```

With the combined viewer add `--backend native` after `creek`. The
[diagnostic omissions](forest-timing.md) also work with `graph`.
A graph validation failure sets `graph.valid` to false, includes
`graph.error` and exits with a failure code. Input, device and
submission errors may stop the command before it prints a graph.
Check the exit code and the JSON. For a camera with no temporal
history, compare `pixels_sha256` with the `pixels` value of an
equivalent [shot](fir-creek.md#photograph-retake-and-check). For
warm history, use the second frame of a two-frame clip at stride 1.

The [recorder](../rhi/d3d12/src/forest/scene/draw.rs) emits declarations
at the selected clears, transfers, dispatches, draws and resolve. The
[observer](../rhi/d3d12/src/forest/scene/trace.rs) follows the same
register mapping as descriptor creation and reads the slot, material
and history index of the bound table. Its graph covers one direct
command list. Pass and resource IDs are zero-based and local to the
report. Use resource names and pass order for comparisons.

* `graph.passes[].accesses` records the resource, usage scope, access,
  layout, mode and range. Reads require defined contents. Initialize
  replaces a range. Preserve reads and updates it. Compatible reads
  include read-only depth testing with simultaneous depth sampling.
* `graph.resources` records logical shapes, imports and initial layouts.
  Lifetimes give the first and last pass IDs for each accessed interval.
  Both pass IDs are inclusive. Byte and subresource ranges use an
  exclusive end. For textures the index is `layer × mip_count + mip`.
* `graph.dependencies` reports read-after-write (`Raw`), write-after-read
  (`War`), write-after-write (`Waw`) and layout dependencies. One pair of
  passes can have several dependencies on different intervals. The
  [validator](../rhi/d3d12/src/forest/scene/graph.rs) rejects invalid
  ranges, missing inputs, reads before initialization, incompatible
  uses within one pass and incompatible resolve pairs.

Mesh page keys survive batching. Newly resident pages appear in
`upload_mesh_pages`, with count and byte totals checked against the
page manager. Materials, environment data, previously uploaded pages
and validated per-frame uniforms enter as imports. Cached targets rely
on the previous successful submission. Graphics SRVs use a conservative
shader scope. A bound descriptor can be reported even if a branch
skips the sample.

Copy payloads exclude physical row padding. The graph cannot prove
descriptor validity, GPU completion, physical alias safety or shader
behavior. See [target transitions](#verify-target-transitions) for the
scope of command checks.
Keep the debug layer and fence checks. Diagnostics perform a readback
and build JSON on demand. Use [frame timing](forest-timing.md) in
separate runs for performance measurements.

On an RTX 4070 Ti with driver 621.47 and the D3D12 debug layer, the
720p crossing at tick 146 gave the following observations. The warm
tests started at tick 145. Each warm graph read the local shadow
cache and omitted its twelve face draws.

| Quality and history | Frame | Passes | Logical page copies | Page bytes |
| --- | --- | ---: | ---: | ---: |
| Lean, off | Cold | 23 | 111 | 33,240,756 |
| Lean, off | Warm | 9 | 0 | 0 |
| Full, wind | Cold | 30 | 120 | 65,668,884 |
| Full, wind | Warm | 16 | 0 | 0 |

All four crossing digests matched the corresponding uninstrumented
captures from the preceding renderer. A separate Lean test used
`--omit near-casters` and the warm walk at tick 550. Two runs had
identical graphs but differed at three fire pixels out of 921,600,
by one 8-bit step in one channel at each pixel. Routing the four
emitters to the unused forge event kept the light in place. Both
repeats without particles matched, and neither particle pass was
present. The cause of the small differences remains open. Compare
actual captures when hashes differ. See [image checks](#image-checks).

### Verify target transitions

`graph.barriers` compares the mutable targets in the graph with
[observed commands](../rhi/d3d12/src/forest/scene/audit/commands.rs).
The command recorder keeps control of execution. The
[checker](../rhi/d3d12/src/forest/scene/audit.rs) reads the actual
[legacy transition](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/ns-d3d12-d3d12_resource_transition_barrier)
fields at recording time. It follows resource identities and CPU target
descriptors for this submission only. Neither addresses nor handles
appear in the report.

```powershell
$g = (Get-Content -Raw warm.json | ConvertFrom-Json).graph
if (!$g.valid) { throw $g.error }
$b = $g.barriers
$b | Select-Object seed, commands, draws, checks, covered
$b.recorded | Select-Object id, @{N='target';E={$g.resources[$_.resource].name}}, before, after, after_commands
$b.intervals | Where-Object { $_.via.Count -gt 1 }
$b.states | Where-Object { $_.trailing.Count -gt 0 }
```

* `seed` is `creation` for cold captures. A warm capture also audits
  the preceding submission and requires `previous_submission` for
  the selected frame. If the earlier graph fails, the command reports
  `graph.phase = "warmup"`, skips the requested capture and exits
  with an error. An RHI client tracing a single frame after untraced
  work can get `unverified_entry`. This checks the supplied start states
  without claiming continuity.
* `recorded` assigns a zero-based ID to every observed transition.
  `after_commands` counts checked clears, transfers, dispatches, draws,
  resolves and returns to present recorded so far. `before` and `after`
  use [D3D12 state bits](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/ne-d3d12-d3d12_resource_states).
  The role distinguishes zero for a presentable buffer from zero for
  the sprite buffer.
* `intervals` links the next checked use of a resource to all transitions
  since its previous use or entry. Command numbers start at one.
  An eager transition can be followed by another before the next use.
  `states` gives entry, exit and next-submission states, plus any
  `trailing` transitions after the last use. A back buffer has no
  promised next slot. The sprite buffer decays to COMMON between
  separate direct submissions.
* `checks` counts repeated checks, including unchanged bindings on
  successive draws. `covered` counts distinct declarations by pass,
  resource, range and usage. A draw without a recorded shader table
  after a pipeline change, a before-state mismatch, an unknown target,
  a skipped declaration or an undeclared target use fails the audit.
  The wind history copy must follow the first upload and precede
  subsequent uploads.

On failure check `graph.error` first. A partial barrier report keeps
the observed transitions and the last known states. Pass and resource
labels remain available even if the logical graph itself fails.
Shader reads use the binding metadata that travels with a table.
The sprite UAV is identified by the simulation's output resource.
The checker cannot inspect descriptor heap contents.

This is a check of the renderer's explicit state choices. The scope
is the current render and depth targets, wind, history, sprite buffer
and output. The graph still tracks logical mesh ranges and other
imports separately. The audit assumes whole-resource transitions,
one direct list per submission and at most one sprite dispatch. It
does not model implicit mesh promotion, general UAV ordering, split
barriers or multiple queues. A new raw command path must have an
observation point. Keep descriptor and shader validation enabled in
separate debug runs.

On the same 720p crossing, a debug-layer run with this observer gave
the following counts. All four logical graphs matched the archived
reference after removing the new field.

| Quality and history | Frame | Targets | Transitions | Draws | Checks | Covered |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Lean, off | Cold | 15 | 12 | 804 | 2,132 | 53 |
| Lean, off | Warm | 15 | 13 | 276 | 1,061 | 26 |
| Full, wind | Cold | 19 | 25 | 939 | 3,177 | 80 |
| Full, wind | Warm | 19 | 30 | 411 | 2,105 | 52 |

Three frame hashes matched the archive directly. In the first cold
Lean run, only the blue values at (782, 272), (782, 275) and (742, 294)
changed by one code. A prior kit capture also had that hash. Applying
those three changes to the retained reference RGBA bytes reproduced
the complete digest. Six more cold captures per build, interleaved
with the player from `24caa40`, all matched the original reference.
The same three-pixel variant appeared in a warm Lean frame after
adding the shader table reset and partial diagnostic output. The
final cold Lean and both Full wind frames matched the reference.
The small variation occurred within one executable in the first
set. Its origin is unresolved. Separate checks of the sprig focus
pass and a warm walk with particles and near casters disabled matched
their reference images without the debug layer. No timing comparison
uses these diagnostic captures.

## Build and run

To compare three renderers, build the combined viewer. It still defaults
to Vulkan and can run [both wgpu paths](forest-backends.md).
Use a local copy of the [CC0 pack](forest-pack.md#local-checks) and a trusted
x64 Windows SDK installation. Start from the repository root in PowerShell.
The shader compiler runs during the build. The wgpu DX12 control also needs
the matching compiler DLL at runtime.

```powershell
$Pack = Join-Path $HOME 'fir-creek.tvf'
$Sdk = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits/10/bin/10.0.26100.0/x64'
$env:TAKTVALE_DXC = Join-Path $Sdk 'dxc.exe'
$DX = @('--backend','dx12','--dxc',(Join-Path $Sdk 'dxcompiler.dll'))
$VK = @('--backend','vulkan')
$Direct = @('--backend','native')
Set-Location viewer
cargo build --locked --release --no-default-features --features native-forest --bin taktvale-3d --example forest_compare
$Target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
$App = Join-Path $Target 'release/taktvale-3d.exe'
$Compare = Join-Path $Target 'release/examples/forest_compare.exe'
& $App creek @Direct --size 1080 --fps 60 play $Pack
& $App creek @Direct --size 1080 --profile 360 tour $Pack > window.json
& $App creek @Direct --size 1080 trace $Pack queued 360 walk > native.json
& $App creek @DX --size 1080 trace $Pack queued 360 walk > dx.json
& $App creek @VK --size 1080 trace $Pack queued 360 walk > vk.json
& $Compare timing dx.json native.json
& $Compare timing vk.json native.json
& $App creek @DX --size 1080 --tick 146 album $Pack dx-day
& $App creek @Direct retake $Pack dx-day native-day
& $App creek check native-day
& $Compare images dx-day native-day
```

Use fresh directories. Change `queued` to `serial` for a completion wait
after every frame. Change `walk` to `crossing` to keep the camera fixed as
time advances. Put `--quality lean` before `creek` to reduce detail.
The [timing options](forest-timing.md) and [capture commands](fir-creek.md#photograph-retake-and-check)
work on each path. A failed native request returns an error. The player
never silently changes to another renderer.

Use separate processes for validation. Install Windows Graphics Tools first.
Keep the instrumentation out of performance and image comparisons.

```powershell
& $App creek @Direct --validation debug --size 1080 trace $Pack queued 96 walk
& $App creek @Direct --validation gpu trace $Pack queued 16 walk
& $App creek @Direct --validation debug smoke $Pack
```

## Offline kit

From the repository root with the compiler variable set, fetch the
dependencies once, then package from the local Cargo cache. Pass a new
destination and the pinned pack. The [field kit checks](fir-creek.md#windows-field-kit)
also apply here.

```powershell
$Player = 'viewer/fir-creek/Cargo.toml'
cargo fetch --locked --manifest-path $Player --target x86_64-pc-windows-msvc
cargo run --frozen --release --manifest-path $Player --no-default-features --example playkit -- --fir-creek-native $Pack "$HOME/woodland-native"
```

The ZIP is `dist/taktvale-fir-creek-native-x86_64-pc-windows-msvc.zip`.
Check its adjacent SHA-256 file. Extract it and run `Taktvale/Start.cmd`.
The [kit guide](../viewer/examples/playkit/FIR-CREEK-NATIVE.md) covers
walking, retaking photographs and editing the JSON. All ten graphics
shortcuts request native D3D12. `Temporal.cmd` enables [wind history](#wind-history).
`Shoot-4K.cmd` takes independent 3840 × 2160 photographs.
`Preview.cmd` uses a 1280 × 720 Lean window and a 30 FPS cap for short
checks. `Temporal Preview.cmd` adds wind tracking to that preview.
`Full Preview.cmd` retains the size and cap and uses Full quality.
The other five interactive shortcuts read `display.json`,
initially 60 FPS. The kit includes embedded DXIL and
needs no compiler installation. Packaging installs the dedicated binary
as `taktvale-3d.exe` to keep the existing shortcuts and capture commands.
The previous packaging entry in `viewer` builds the same dedicated
payload when given `--fir-creek-native`.

## What changes with the dedicated build

The [dedicated manifest](../viewer/fir-creek/Cargo.toml) compiles its own
entry point against the shared scene, controls, renderer, timing and
capture code. It keeps shader translation on the build machine. The SDK
compiler and Naga do not ship as runtime libraries. The shader manifest
also tracks the dedicated lockfile. The gameplay crate is a development
dependency for tests and the packager. The regular viewer keeps its
existing default and feature combinations.

A separate manifest lets a contributor build this player without enabling
the comparison backends or changing what a featureless build of the
regular viewer means. The trade-off is one more lockfile and a build
configuration to exercise. Run the CLI and dependency checks with
`cargo test --locked --release --manifest-path viewer/fir-creek/Cargo.toml`
on Windows x64. They cover JSON editing, unavailable commands, the native
default and the absence of comparison and gameplay crates in the player's
normal dependency tree.

### Build comparison

Use the same Windows x64 machine, pinned Rust compiler, SDK, cached sources,
six build jobs and release settings. For each sample choose a fresh
`CARGO_TARGET_DIR`, then repeat the command immediately without changes.
Use `viewer/Cargo.toml` with `--bin taktvale-3d` or `viewer/fir-creek/Cargo.toml`
with `--bin taktvale-fir-creek`. Both commands use
`cargo build --frozen --release --no-default-features --features fir-creek,native-forest`.
Alternate which build goes first over three pairs.

Count unique package names and versions, including each root, from
[Cargo's normal dependency edges](https://doc.rust-lang.org/cargo/commands/cargo-tree.html)
with the same feature flags, `--target x86_64-pc-windows-msvc`,
`--prefix none` and `--edges normal`. This count excludes build and
development dependencies. It does not predict package size or runtime cost.

| Windows x64 build | Packages | Empty target (seconds) | Median repeat (seconds) | Executable (bytes) |
| --- | ---: | --- | ---: | ---: |
| Combined | 106 | 70.605, 62.997, 63.722 | 0.287 | 15,042,048 |
| Dedicated | 50 | 25.730, 24.821, 25.569 | 0.278 | 3,031,040 |

The median build from an empty target fell from 63.722 to 25.569 seconds
on this host. The immediate repeat is an up-to-date check. The samples
do not measure incremental recompilation after an edit, a cold OS file
cache or dependency downloads. The executables below come from separate
trace builds. Outputs in different target directories had the same sizes
but different digests.

### Direct queue comparison

For each row, alternate three pairs of 360-frame native queued traces
at 1920 × 1080 on the same RTX 4070 Ti and driver 621.47. Use the same
commands, scene, effects, quality and tick range as the [placement
comparison](forest-timing.md#reusing-static-placement-data). Check the
camera and submitted triangle counts at every tick. The pairs agreed.
Pool 1,080 samples per executable per row. All times below are in
milliseconds, combined viewer → dedicated player.

| Preset and view | GPU p50 | GPU p95 | GPU p99 | CPU frame p99 |
| --- | ---: | ---: | ---: | ---: |
| Full walk | 7.370 → 7.370 | 7.800 → 7.782 | 7.949 → 7.967 | 8.818 → 8.856 |
| Full crossing | 8.160 → 8.197 | 8.256 → 8.278 | 8.349 → 8.459 | 8.808 → 9.261 |
| Lean walk | 3.370 → 3.378 | 4.021 → 4.031 | 4.084 → 4.090 | 4.665 → 4.728 |
| Lean crossing | 3.549 → 3.549 | 3.619 → 3.612 | 3.646 → 3.648 | 4.424 → 4.410 |

GPU medians stayed within 0.04 ms. CPU frame p99 increased most at Full
crossing. The longest CPU frame was 23.207 ms in the combined Lean walk
and 10.093 ms in the dedicated Full walk. The main benefits here are a
smaller executable and a shorter build. Keep profiling long frames
independently of the packaging change.

| Input or output | Digest |
| --- | --- |
| Combined trace executable SHA-256 | `5737876b5898e6f3a618ae2c71e0d7f9c8c06fd0c5817f00f4c3f3e52ce27d2e` |
| Dedicated trace executable SHA-256 | `a5a1142e820538e2103d1a8f91a619d3062d754990a207c5c1052928cb6b0726` |
| Shader set for both builds, BLAKE3-256 | `fa434f1d9d2d822dad606e24b1fcfe2469ec5eb8b01c9d3b63438b4606dbce92` |

The offline kit uses a separate static-CRT build. One local archive was
289,939,781 bytes. After extraction all 199 listed file hashes matched.
The player presented nine smoke-test frames, completed both benchmark
laps and recorded 180 valid GPU samples on a 1080p tour at a 60 FPS limit.
The observed average was 59.79 frame starts per second. Editing
`/sky/haze` to `0.019`, shooting `crossing` at tick 146 and retaking from
that directory reproduced all 2,073,600 pixels. These checks used the
development machine. An independent driver and clean-machine run remain
open.

## What runs on each frame

The [viewer](../viewer/src/expedition/gpu/woodland/direct.rs) supplies camera
constants, selected mesh ranges, instances, wind and particle jobs.
The renderer shares scene loading, JSON, the camera path, tick clock,
page selection and shader sources with the controls. Rendering does not
feed back into simulation state. The [platform boundary](../rhi/d3d12/src/forest/scene.rs)
records direct command lists. It keeps three frame slots and an
independent flip-chain buffer index. It checks byte ranges, index
bounds, instance spans, resident page identity and particle jobs before
submitting a list. Slots retain upload and readback resources through
their completion fences. An evicted page stays alive until a later
fence on the same queue covers its last use.

The device uploads BC3 and BC5 surfaces, sky mips and the ambient map.
It [shares one immutable BC5 block](forest-canopy.md) for verified
single-layer normal maps with the same constant encoding at every mip.
Pipelines and descriptor tables are built outside the steady draw loop.
Each material binds a table for its pass and bounce level. The main and
reflected views select specialized terrain, plant or general material
shaders. They share a lighting function with the reference shader.
Whole batches qualify for specialization. The plant shader retains the
original material kind and the fractional LOD crossfade.

An explicit zero cutout flag selects a depth-only pipeline for shadow
draws. Cutouts retain the original alpha test. For the near sun map
only, the player can read an extra index range for pinned branch cards.
It leaves the pack and the other views in the original triangle order.
See [native shadow measurements](forest-timing.md#native-shadow-casters)
for the memory budget and image checks. The Full player uses a
[dedicated near sun filter](forest-canopy.md#near-sun-cutouts) for
cutouts. The far cascade and local lights keep their own settings.

The native player can skip the planar reflection when no water surface
can reach the final image. Use the [visibility checks and traces](forest-timing.md#native-reflection-visibility)
to distinguish the requested look from the passes submitted on a frame.

On native D3D12, add `--draws indirect` for a
[command batching experiment](forest-timing.md#ordered-indirect-draws).
Normal runs still use direct draws. The experiment needs the same
shaders and pack and does not change the culling rules.

The trace covers particle simulation, near and far sun shadows, local
shadows, ground bounce, reflection, main HDR color, particles, scattering
and post-processing. Local shadow maps are cached. Color resolves after
the last multisampled draw. Frame slots return GPU timestamps by sample
index after completion. The [direct queue checks](direct-queue.md) cover
the smaller shadow and transfer controls.

Offscreen traces add `setup_ns` for scene loading and opening the
renderer. Warmup includes the first mesh uploads. The native trace
adds pipeline creation time, page statistics and
[per-frame upload timings](forest-timing.md#streaming-on-the-direct-queue). In a Windows comparison
build, `dxgi_after_drain` samples the calling process on node zero via
[DXGI](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_4/nf-dxgi1_4-idxgiadapter3-queryvideomemoryinfo).
The lookup uses the adapter LUID when available and refuses ambiguous
vendor/device pairs. Local and non-local usage are end snapshots.
They reflect the whole process at that moment. Logical texture and mesh byte counts have a different
scope. None is a measurement of peak residency.

## Wind history

On native D3D12, select `--temporal wind` for `play`, `tour`, `trace`
or a clip. The default is off. A clip needs at least two frames and a
stride of one to four ticks. Use `retake` with the native backend to
restore the mode, or set it explicitly to run a control. A temporal
report has `renderer.temporal = "wind-v1"`. Stills and albums remain
independent. Traces and ordinary image comparisons reject a mismatch
in temporal mode. The dedicated [stability comparison](../viewer/examples/forest_compare/usage.md#compare-temporal-stability-against-a-spatial-reference)
allows this specific difference.

```powershell
& $App --wind gale creek @Direct --temporal wind --size 1080 clip $Pack canopy 140 24 1 tracked
& $App creek @Direct retake $Pack tracked repeat
& $App creek @Direct --temporal off retake $Pack tracked baseline
& $App --wind gale creek @Direct --size 2160 clip $Pack canopy 140 24 1 reference
& $Compare stability tracked reference
& $Compare stability baseline reference
```

For walking footage, substitute `walk 295 24 1` and fresh directories,
then add `0,0,1920,490` to the comparison commands to isolate the upper
canopy. `$Compare` is the release `forest_compare` example. It checks
the clip schedules and input identities before decoding and validating
the PNGs. It averages 2 × 2 reference pixels in linear light. Higher
resolution gives a spatial control with its own sampling and LOD
choices. It cannot supply ground truth for moving needles.

To inspect geometry at a single tick, use [indexed draw diagnostics](forest-timing.md#indexed-draw-diagnostics)
with the same camera and optional wind mode.

### How it works

The [shader](../viewer/src/expedition/gpu/woodland/history.wgsl) uses
the previous rendered camera, wind origin, time and signed wind volume.
The vertex shader evaluates the old position of flexible geometry and
stores its additional displacement in normalized screen coordinates.
The filter reconstructs camera motion from depth and adds this wind
residual. The offset points from the current pixel to the previous
frame, with positive Y downward. The direct queue preserves the old
wind before changing the shared field. The simulation never reads this
render-only copy.

The filter runs at native resolution on resolved HDR before scattering
and final composition. It checks depth for each of four bilinear taps,
clips history to the current cross-shaped neighborhood, and reduces
its weight on bright or inconsistent samples. It reuses those four
neighbors to [stabilize changing detail](#moving-needle-detail).
The two history images
alternate on the direct queue independently of the three CPU slots.
The filter ignores history on the first frame, a restart, a camera
shortcut, a resize, a time reversal, a gap over 75 ms, a camera jump
over 0.75 m, a forward-vector dot product below 0.98 or incompatible
view settings. Multiple presents may share a tick. A short trace across the whole
route can skip enough ticks to invalidate history on most frames. Use
at least 234 samples over the default 930-tick walk to keep adjacent
samples at most four ticks apart.

The additional images cost 32 bytes per pixel for two RGBA16F buffers
and four RG16F motion samples, plus 32 KiB of prior wind. That is about
63.3 MiB at 1080p before allocation overhead. See `direct.end.history_bytes`
and the [timing columns](forest-timing.md#streaming-on-the-direct-queue).
The ordinary path allocates none of these images. No jitter or
upscaling is applied. Depth and motion use sample zero, so partial
coverage can pick the wrong surface. Fire has no separate motion
vector. Inspect newly visible edges and fast camera motion.

Separating accumulation from history validation follows the
[temporal antialiasing survey](https://research.nvidia.com/labs/rtr/publication/yang2020survey/).
The current-to-previous convention also leaves room for
[external reconstruction](windows-renderer.md#hdr-and-temporal-history).
This trial uses engine shaders and requires no upscaling SDK.

### Image comparison

Use [one fixed reference across builds](../viewer/examples/forest_compare/usage.md#compare-builds-against-one-reference)
to compare changes to the spatial filter. See the
[Full spatial results](forest-canopy.md#subpixel-detail). The following
measurements predate both that change and the moving-needle filter below.
On a GeForce RTX 4070 Ti with driver 621.47, use the same executable
for all twelve clips, the [pinned pack](forest-pack.md#local-checks),
Full at 1080p against 2160p, the schedules and crops above, and both
calm and gale wind. Each cell lists off / wind. The first two columns
use mean absolute errors in linear sRGB luminance. The second is the
magnitude of the second time difference of the signed error, in
screen coordinates. Smaller is closer to the reference.

| View and wind | Same frame | Second difference | Old edges retained | New edges weak |
| --- | ---: | ---: | ---: | ---: |
| Canopy, calm | .03019 / .03019 | .00000 / .00000 | — | — |
| Canopy, gale | .02969 / .02775 | .05081 / .04554 | 35.05% / 31.10% | 22.44% / 25.07% |
| Walk, calm | .01542 / .01457 | .03787 / .03553 | 14.33% / 11.76% | 7.24% / 8.37% |
| Walk, gale | .01555 / .01483 | .03816 / .03607 | 13.90% / 11.49% | 7.25% / 8.51% |

An edge appears when reference gradient magnitude rises from at most
0.02 to at least 0.04. It is weak if the subject still reads at most
0.02. The reverse transition tests lingering edges. The fixed calm
clip had no such transitions. These are sensitivity checks. Spatial
sampling alone can move an edge. The filter reduced the second
difference by 10.4% in the fixed gale and 5.5% in the moving gale.
It also weakened some new edges. This tradeoff is why the mode is
optional.

### Cost of wind history

For the original filter, run `creek --temporal wind --size 1080 trace PACK queued 360 walk` in
the dedicated player. Alternate the order with `--temporal off` over
four pairs per condition. Use `crossing` for the stationary view and
put `--quality lean` before `creek` for Lean. The same adapter, driver
and inputs as the image check were used. Each row contains 1,440
samples per mode, with identical ticks, lenses and submitted triangle
counts. The values are milliseconds, off / wind. GPU time covers the
ten stages. CPU frame time includes waits. The last column measures
only the isolated filter when enabled.

| Preset and camera | GPU p50 | GPU p95 | GPU p99 | CPU frame p99 | Filter p50 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Full walk | 7.239 / 7.556 | 7.746 / 8.066 | 7.890 / 8.206 | 8.691 / 8.802 | .184 |
| Full crossing | 7.956 / 8.266 | 8.043 / 8.367 | 8.123 / 8.460 | 8.548 / 8.913 | .206 |
| Lean walk | 3.291 / 3.554 | 3.986 / 4.233 | 4.032 / 4.279 | 4.284 / 4.838 | .176 |
| Lean crossing | 3.459 / 3.729 | 3.510 / 3.791 | 3.548 / 3.810 | 3.881 / 4.422 | .191 |

The extra main-pass work and memory traffic matter alongside the
filter. In separate 180-frame Full tours in a 1920 × 1080 window with
the kit's 60 FPS limit, frame starts averaged 59.79 / 59.88 FPS.
GPU p50 was 7.10 / 7.39 ms. These short runs check pacing on one GPU.

### Moving needle detail

To compare wind tracking before and after this change, build the
dedicated player from `a11a8eb` and from this revision. Keep each
executable with its own captures. The `wind-v1` mode still uses the
same inputs and history resets. The shader hash identifies the filter.
Run the [image comparison](#image-comparison) schedules above with
16 frames for gale and 10 for calm, using a fresh 2160p reference per
build and schedule. The 1080p full-frame canopy view starts at tick
140. The walk starts at 295 and uses the upper 490 rows. The four
pairs of reference clips had identical PNGs. The subject filter runs
after resolving 4× MSAA.

In the initial 720p gale trial, discounting history at mixed-depth
pixels reduced the weak-edge rate from 24.18% to 23.52% in the canopy,
but increased the second difference from .04124 to .04226. Adding
local sharpening increased both the gradient ratio and the time error.
The selected filter keeps the original depth tests. It reduces history
weight on small changes, increases it for moderate variations and fades
it out for large changes. At a changing local peak or trough it moves
the result up to 24% toward the mean of the four current cross taps.
The correction fades away near highlights. It adds no texture loads,
passes or history storage.

On the same Windows x64 RTX 4070 Ti and driver 621.47, the new filter
improved both the second difference and the weak-edge rate over the
earlier filter in these three moving cases. Each cell gives earlier /
new. The gradient ratio compares the subject with the reference where
the reference has a strong edge. A value near one means similar average
gradient strength.

| Full, 1080p | Same frame | Second difference | Old edges retained | New edges weak | Gradient ratio |
| --- | ---: | ---: | ---: | ---: | ---: |
| Canopy, calm | .03019 / .03019 | .00000 / .00000 | — | — | 1.113 / 1.113 |
| Canopy, gale | .02804 / .02735 | .04582 / .04336 | 30.96% / 30.75% | 25.28% / 24.24% | 1.038 / .975 |
| Walk, calm | .01495 / .01474 | .03666 / .03606 | 12.02% / 11.93% | 8.04% / 7.77% | 1.042 / 1.022 |
| Walk, gale | .01504 / .01477 | .03673 / .03607 | 11.56% / 11.52% | 8.40% / 8.04% | 1.037 / 1.016 |

Wind tracking remains optional. With tracking off, the same gale
canopy sequence had fewer weak edges (22.73%) and higher time error
(.05115). The new filter can soften a fine highlight or a fast-moving
edge. The cross also covers non-vegetation pixels. Check other
materials and longer sequences before changing the default.

For timing, use `--quality full --wind gale creek --backend native
--size 1080 --temporal wind trace PACK queued 240 CAMERA` for each
build. Alternate the order over four pairs per camera. Pool the 960
frames per cell and take nearest-rank percentiles in milliseconds.
Ticks, camera transforms, scene inputs and triangle counts matched.
The two builds reported 66,387,968 bytes of history apiece.

| Camera | Filter p50 | Filter p95 | GPU p50 | GPU p95 | GPU p99 | CPU frame p99 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| canopy | .224 / .224 | .231 / .232 | 7.179 / 7.149 | 7.759 / 7.725 | 8.092 / 7.955 | 8.332 / 8.771 |
| walk | .190 / .191 | .210 / .210 | 7.313 / 7.320 | 7.744 / 7.808 | 8.107 / 8.220 | 8.494 / 8.426 |

The filter median moved by about a microsecond or less. Whole-frame
tails moved in both directions. The image results motivate the change.
These short offscreen runs do not establish a frame-rate gain.

## Trial design

The starting point was the [direct queue change](https://github.com/crane-valley/taktvale/pull/78)
plus the whole-scene implementation in this change. The development runs
used one Core i5-13500 and one RTX 4070 Ti, driver 621.47 (32.0.16.2147),
Windows x64, release builds, wgpu 26.0.1, Naga 26.0.0 and the Windows SDK
10.0.26100.0. The three comparison paths share the same executable, pack,
scene, default look and effects for timing. Use the hashes below to identify
the exact outputs. No other GPU was used for the performance results.

### Why split the material shaders

With a single combined terrain and prop fragment program, the first
native implementation was slower. In three rotating runs of 360 Full
walk frames per path the median GPU time was 8.763 ms on native, 8.040 ms
on wgpu DX12 and 8.196 ms on Vulkan. The main pass alone took 5.412,
4.756 and 5.083 ms respectively. Brief trials of compiler settings,
device-local frame data and drawing terrain last did not close that gap
across both views. A depth-only variant for opaque shadow casters had
little effect on shadow time. Those variants would have added copies,
ordering changes or extra pipeline switches. A later
[shadow trial](forest-timing.md#native-shadow-casters) measured a
small, repeatable gain from depth-only draws in the newer player.

Separating four-layer terrain from ordinary props brought a 300-frame
walk trial to 7.531 ms. The shared WGSL refactor changed the controls'
compiled code too. We reran all three paths. Adding a plant variant
reduced the two subsequent walk medians from 7.474 and 7.528 to 7.348
and 7.390 ms. These are development observations, with other stages
and compiler settings held constant within each pair. They do not
predict a gain on a different driver.

### Fire control

A separate 1080p check used `--light dusk --wind gale`, camera `walk`
and tick 760. In the early build the two DX12 paths differed by up to
18 in an 8-bit RGB channel. The two pixels over one code reproduced at
the same locations before and after specialization. Redirecting all
emitters from fire to the unused forge event gave identical images.
Enabling only the hearth emitter reproduced the large difference at
(917, 901). This isolates a particle case. It does not identify a faulty
API or a particular floating-point instruction.

The original offline compiler used HLSL 2021. Matching the pinned
[wgpu-hal arguments](https://docs.rs/crate/wgpu-hal/26.0.6/source/src/dx12/shader_compilation.rs)
for language and strictness (`-HV 2018 -Ges`) removed the large
difference. Keep that setting for this generated code. Handwritten
shaders can be evaluated independently. The [migration guide](https://devblogs.microsoft.com/directx/hlsl-2021-migration-guide/)
describes differences between the language modes.

### Reusing upload memory

One ordered 32 × 8 × 32 signed RGBA wind texture serves all passes.
Each retired frame slot reuses its own staging buffer and copy layout.
This keeps a pending GPU copy from racing the next CPU update. The field
contains 32 KiB of packed values. Staging also accounts for row padding.

We compared this with allocating a committed staging buffer for each
update. Three alternating pairs of 360 Full queued frames per view used
the same inputs. Every triangle count agreed. In the walk, median CPU
encode time fell from 1.396 to 1.161 ms and p99 CPU frame time from
11.250 to 8.656 ms. At the crossing, they fell from 1.586 to 1.346 ms
and 10.550 to 8.610 ms. Over the two views the number of CPU frames
over 16.67 ms fell from seven to zero out of 2,160. The traces cannot
attribute every individual stall to an allocation.

## Three-way results

Each path ran three times per row at 1920 × 1080. We rotated the starting
order across runs (Vulkan, wgpu DX12, native). Each launch loaded the site
and renderer, then ran one uncounted synchronous warmup frame and a
fixed schedule from tick 0 through 930. Full and Lean used four scene
samples and a single-sample sRGB RGBA output. The queued path reused
frame slots after completion. Serial waited every frame. The controls
and native path used identical ordered ticks, camera samples, content
and triangle counts for matched rows. Results exclude display and encoding
a capture. All durations below are milliseconds.

The three run medians appear in execution order. Each distribution
uses pooled nearest-rank **p50 / p95 / p99 / maximum**. CPU frame
includes waiting for a free slot. CPU encode includes scene preparation,
page handling and command recording. Over-budget counts are GPU / CPU
above 16.67 ms.

| View and renderer | Frames | GPU p50 per run | GPU total | CPU frame | CPU encode | Over budget |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Full walk · Vulkan | 1080 | 7.250 / 7.307 / 7.323 | 7.296 / 7.718 / 7.902 / 10.139 | 7.354 / 7.826 / 8.068 / 10.124 | 1.306 / 1.582 / 1.797 / 2.659 | 0 / 0 |
| Full walk · wgpu DX12 | 1080 | 7.871 / 7.844 / 7.855 | 7.866 / 8.328 / 8.431 / 8.588 | 7.900 / 8.477 / 8.763 / 9.171 | 1.452 / 1.797 / 2.111 / 4.055 | 0 / 0 |
| Full walk · Native | 1080 | 7.390 / 7.359 / 7.355 | 7.365 / 7.808 / 7.935 / 8.030 | 7.381 / 7.952 / 8.762 / 11.088 | 1.123 / 1.433 / 2.402 / 3.383 | 0 / 0 |
| Full crossing · Vulkan | 1080 | 8.144 / 8.176 / 8.190 | 8.165 / 8.278 / 8.317 / 8.489 | 8.235 / 8.467 / 8.677 / 9.555 | 1.521 / 1.766 / 1.889 / 2.170 | 0 / 0 |
| Full crossing · wgpu DX12 | 1080 | 8.839 / 8.868 / 8.814 | 8.842 / 9.239 / 9.367 / 9.580 | 8.899 / 9.367 / 9.684 / 10.933 | 1.714 / 2.087 / 2.443 / 4.968 | 0 / 0 |
| Full crossing · Native | 1080 | 8.220 / 8.180 / 8.240 | 8.216 / 8.310 / 8.419 / 8.741 | 8.218 / 8.524 / 8.804 / 10.371 | 1.351 / 1.588 / 1.806 / 2.603 | 0 / 0 |
| Lean walk · Vulkan | 1080 | 3.423 / 3.414 / 3.419 | 3.418 / 4.052 / 4.104 / 4.243 | 3.452 / 4.135 / 4.298 / 6.235 | 0.838 / 0.976 / 1.165 / 2.028 | 0 / 0 |
| Lean walk · wgpu DX12 | 1080 | 3.706 / 3.704 / 3.703 | 3.706 / 4.272 / 4.324 / 4.509 | 3.737 / 4.333 / 4.520 / 5.938 | 1.002 / 1.243 / 1.917 / 3.092 | 0 / 0 |
| Lean walk · Native | 1080 | 3.365 / 3.369 / 3.373 | 3.369 / 4.004 / 4.056 / 4.110 | 3.382 / 4.073 / 4.770 / 14.030 | 0.744 / 0.944 / 1.689 / 2.253 | 0 / 0 |
| Lean crossing · Vulkan | 1080 | 3.597 / 3.607 / 3.610 | 3.606 / 3.658 / 3.675 / 3.833 | 3.654 / 3.867 / 4.046 / 4.614 | 1.095 / 1.303 / 1.448 / 1.858 | 0 / 0 |
| Lean crossing · wgpu DX12 | 1080 | 3.870 / 3.877 / 3.880 | 3.876 / 4.052 / 4.085 / 4.282 | 3.936 / 4.149 / 4.324 / 5.085 | 1.227 / 1.457 / 1.780 / 3.296 | 0 / 0 |
| Lean crossing · Native | 1080 | 3.542 / 3.556 / 3.567 | 3.557 / 3.614 / 3.634 / 3.797 | 3.567 / 3.742 / 4.008 / 4.531 | 0.973 / 1.127 / 1.351 / 1.941 | 0 / 0 |
| Full walk, serial · Vulkan | 720 | 7.202 / 7.202 / 7.197 | 7.200 / 7.588 / 7.736 / 7.928 | 8.755 / 9.328 / 9.617 / 9.835 | 1.273 / 1.572 / 1.672 / 2.084 | 0 / 0 |
| Full walk, serial · wgpu DX12 | 720 | 7.776 / 7.729 / 7.771 | 7.758 / 8.349 / 8.436 / 8.541 | 9.637 / 10.368 / 10.632 / 11.245 | 1.453 / 1.833 / 2.018 / 2.657 | 0 / 0 |
| Full walk, serial · Native | 720 | 7.302 / 7.186 / 7.190 | 7.227 / 7.639 / 7.779 / 7.896 | 8.684 / 9.355 / 10.605 / 11.909 | 1.142 / 1.590 / 2.803 / 3.530 | 0 / 0 |

The Full walk used 22.7% less median CPU encode time on native than
wgpu DX12 and 14.0% less than Vulkan. This metric includes more than
command recording. Median native GPU time was 6.4% below wgpu DX12
and 0.9% above Vulkan. The native main pass was the fastest of the
three here. Its two sun passes cost more than Vulkan's. At 8.762 ms
the native CPU frame p99 was effectively level with wgpu DX12 and
above Vulkan. The [provisional p99 objective](windows-renderer.md#gpu-driven-drawing-and-migration)
is still open. These offscreen results say little about display latency.

| Full walk GPU p50, ms | Near sun | Far sun | Reflection | Main | Particle draw | Scattering | Post |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Vulkan | 1.027 | 0.622 | 0.564 | 4.303 | 0.165 | 0.133 | 0.363 |
| wgpu DX12 | 1.185 | 0.709 | 0.619 | 4.620 | 0.142 | 0.147 | 0.326 |
| Native | 1.154 | 0.683 | 0.565 | 4.211 | 0.141 | 0.153 | 0.363 |

### Startup and memory

Times below pool 15 process launches per path across both presets.
Setup measures from scene loading to the start of warmup. First frame
includes synchronous completion. Memory is a separate measurement at
the end of the **three Full queued walks** per path. Each snapshot used
the same DXGI adapter. The values within each path repeated across
those three runs.

| Path | Setup, median / maximum ms | First frame, median / maximum ms | Local / non-local MiB |
| --- | ---: | ---: | ---: |
| Vulkan | 728 / 2,576 | 32.3 / 71.7 | 943.7 / 141.9 |
| wgpu DX12 | 2,123 / 3,275 | 42.1 / 76.3 | 813.9 / 176.1 |
| Native | 1,014 / 1,085 | 74.5 / 112.8 | 645.4 / 32.6 |

Native pipeline creation took 7.8–9.5 ms per launch in this set. All
20 Full pipelines in that build were created before the first draw. An earlier build with
the same shaders took up to 483 ms for creation. Driver and OS caches
were left intact. These figures cannot establish cold-start cost.
Native first-frame upload and pipeline preparation remain useful
optimization targets. The first native Full walk ended with 122 mesh
pages (68,319,564 bytes) and 381,331,500 bytes of image payload.

| Comparison input | Digest |
| --- | --- |
| Executable SHA-256 | `023ab6055f668d94a09b9e1702a707d48ade893f0f744a45deb8ff36e2ff136a` |
| Pack directory SHA-256 | `b237561523f721c710bda2a4491b82d4dacde587ceb08708d4a78d0f98e175cf` |
| Shared WGSL SHA-256 | `83e550ade82d927b0874bf53ba2ae73989a2cc489780520a80953f8cd82c1b08` |
| Native shader set BLAKE3-256 | `2a8b769bbb65b06139a413431ba0d466302451817c4515e274b524583b1fc007` |

### Displayed runs

The 1920 × 1080 window reported a 240 Hz monitor at exit. We recorded
one short windowed session per condition and checked the render size
and GPU sample count. `play` left the camera still. `tour` used the
moving route. Each capped run used 360 frames. Full used 540 frames
uncapped and Lean 900. The application counts frame starts. It does not
count displayed scanouts. The board samples below use `nvidia-smi`
every 200 ms from one second after the first measured frame through
the last frame start. They include other GPU users.

| Native | FPS limit | Frame starts/s | GPU p50 ms | Present p50 ms | Board samples | Mean use | Mean W |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Full tour | 60 | 59.72 | 7.313 | 0.226 | 25 | 44.4% | 169.8 |
| Full tour | Off | 134.24 | 7.429 | 0.125 | 15 | 99.1% | 277.5 |
| Full still | 60 | 59.84 | 6.950 | 0.170 | 24 | 42.0% | 164.9 |
| Full still | Off | 141.65 | 7.023 | 0.120 | 14 | 100.0% | 282.5 |
| Lean tour | 60 | 59.91 | 3.471 | 0.220 | 24 | 21.3% | 78.5 |
| Lean tour | Off | 314.14 | 3.121 | 0.112 | 9 | 100.0% | 281.0 |
| Lean still | 60 | 59.85 | 3.430 | 0.184 | 24 | 21.1% | 77.6 |
| Lean still | Off | 324.15 | 3.021 | 0.230 | 9 | 100.0% | 276.6 |

Keep the 60 FPS default. The cap reduced the number of frames
submitted per second. Full tour GPU time per frame remained similar.
Disabling the application cap leaves DXGI sync interval 1 on native
and AutoVsync on the controls. Both reference paths achieved
59.87–59.96 frame starts/s on the capped tour. With the cap removed the
wgpu DX12 Full and Lean tours produced 123.4 and 267.6 frame starts/s.
Vulkan produced 60.1 and 61.7 with 13.1 and 13.9 ms median time in
Present. The windows followed different tick schedules. Use the
matched offscreen trials to compare work per frame.

A separate debug-layer run recorded all 300 GPU samples. We sent
pause, single-step, resume and F11 to the test window, resized twice
and minimized it for about 780 ms. The three client sizes were
1280 × 720, 1037 × 684 and 1175 × 703. Paused frames recorded ticks
112 and 113. The longest interval was 1.22 s. The limit changed from
60 to 90. A hidden smoke run presented nine frames. Offscreen
validation completed 96 frames with the debug layer and 16 with GPU
validation. Disabling timestamps kept the CPU trace available.

### Image checks

We ran `creek check` on the captures and used `forest_compare images`
on matching inputs. The first four rows use the
[reference cases](forest-backends.md). Changes count pixels with any
difference in 8-bit RGB. The two DX12 paths used the same driver and
shader compiler. The Vulkan columns compare Vulkan against native and
give the mean absolute channel difference and the fraction of pixels
differing by more than 24 in any channel.

| Cameras and lighting | Frames | Pixels | DX12 changes | DX12 max | Vulkan mean | Vulkan over 24 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Day album, 1080p, tick 146 | 12 | 24,883,200 | 2 | 1 | 2.690 | 2.167% |
| Night camp, 1080p, tick 146 | 1 | 2,073,600 | 6 | 1 | 1.508 | 0.403% |
| Lean day album, 720p, tick 146 | 12 | 11,059,200 | 9 | 1 | 1.981 | 1.942% |
| Gale walk, 720p, ticks 300–418 | 60 | 55,296,000 | 17 | 1 | 2.807 | 2.053% |
| Dusk gale walk, 1080p, ticks 752–908 | 40 | 82,944,000 | 1,214 | 1 | — | — |
| Lean night gale walk, 720p, ticks 12–81 | 24 | 22,118,400 | 0 | 0 | — | — |
| Five lighting and lens checks | 5 | 13,593,600 | 0 | 0 | — | — |

The last five views used the crossing at 1080p and tick 447 with
GI only, reflection only and all of GI, reflection and post off, then
a 1440p dusk shafts view of the canopy at tick 98 and a 1440p night
sprig at tick 731. The two DX12 paths differed at 1,248 of 211,968,000
pixels across 154 frames. The former outlier at tick 760 matched.
The largest count was 115 pixels at tick 840. The mean absolute
difference of frame-to-frame RGB changes was 0.0000101 in the dusk
clip and 0.00000021 in the daylight gale clip. Four separate D32
captures of the [sprays](direct-queue.md) matched exactly on the two
DX12 paths with the debug layer enabled.

We extracted the native ZIP, verified all 256 entries listed in
`kit.json`, cleared the compiler variable and ran a nine-frame smoke
test, the daylight album and a 180-frame tour. The 1080p tour produced
59.99 frame starts/s with 180 valid GPU samples. The album differed
from the comparison executable on six pixels in the camp view by
one code each.

To check repeatability we ran three separate processes per renderer
at the same 1080p camp view and tick 146. Against the first run,
native differed by one and three pixels, wgpu DX12 by two and four,
Vulkan by zero in both runs. All changes were one code. With the
emitters redirected to the unused event, all three paths reproduced
their own images exactly. Tiny variations can occur even within a
single executable. The observations narrow the search to the fire
case. They do not establish the cause. The image digests remain
exact records of individual captures.

For a smaller reproduction, run the [compatibility tool](../tools/forest-compat/README.md).
Use `compare-all` to check the same packed inputs and typed reads on all
three paths. [Native resource checks](../tools/forest-compat/observations.md#native-resource-checks)
found the same fractional mip and four-sample mask differences against
Vulkan on both D3D12 implementations. The single-sample shadow comparison
covers all three paths separately.
These checks leave the size of each contribution to the full-scene
difference open.

### Migration decision

Use the dedicated build for native forest iteration. Keep the combined
viewer as the control while investigating Vulkan foliage differences,
the CPU tail and first-frame work. The display runs are short and the only
hardware tested for this comparison was a single desktop GPU.
Longer sessions, additional devices, controlled cold starts and the
other 3D worlds remain open. Preserve both controls during the
[next renderer work](windows-renderer.md).
