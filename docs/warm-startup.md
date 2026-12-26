# Warm restarts of the 3D samples

A warm restart here opens a fresh process at an executable path already
used with the same content. There is no resident engine process. Each
launch still opens its own device and loads a playable scene. See
[first launches](cold-startup.md) for the separate fresh-path experiment.
[Device lifetime](device-lifetime.md) investigates the cost inside the
creation call and how to avoid paying it again between captures.

## Where the time went

The local comparison used a Core i5-13500 with 20 logical processors,
Windows x64 build 26300 and an RTX 4070 Ti with driver 32.0.16.2147.
On the five native stages, median `D3D12CreateDevice` calls alone took
184–190 ms on the baseline. Device creation already overlaps CPU work.
The same games spent 29–58 ms setting up the queue, targets and resident
meshes. Warm shader creation left room for a large copy on another core.

The two Vulkan rooms needed 98–118 ms to create an instance on the
baseline. That already overlaps level construction. Their remaining
renderer setup took 101–124 ms. The large world buffer does not need
the scene pipelines, and vice versa.

Fir Creek had the largest warm cost. Even with every graphics pipeline
loaded from disk, Full spent 135 ms in calls to upload materials. The
uploader also opened a direct queue and discarded it before the renderer
created a second one. In a five-pair pilot on Full, reusing the direct
queue and grouping texture allocations reduced median render queue
setup from 28.5 to 3.8 ms and texture allocation time from 79.7 to
40.6 ms. Reusing only the queue took 3.5 and 69.9 ms respectively.
Those measurements used extra local timers. The main comparison
uses the regular startup commands.

## What changed

### Fir Creek

- The [uploader](../rhi/d3d12/src/forest/scene.rs) checks all three
  packed BC chains before recording that material. The existing
  flat-normal optimization still shares one read-only texture.
  Each material requests a single texture-only DEFAULT heap for its
  two or three new planes. The [layout](../rhi/d3d12/src/forest/scene/data/planes.rs)
  uses [allocation sizes from the device](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-id3d12device-getresourceallocationinfo%28uint_uint_constd3d12_resource_desc%29),
  checked offsets and disjoint ranges. An incompatible layout or
  out-of-memory error falls back to committed textures for the group
  before recording any copies. Other errors propagate.
- Each [placed texture](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-id3d12device-createplacedresource)
  retains its [heap](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-id3d12device-createheap)
  and gets an activation barrier before its first copy. The renderer
  still receives the same descriptor order, mip levels and pixels.
  Grouping across unrelated materials would require more planning
  before the first upload and would couple their lifetimes.
- The [queue handoff](../rhi/d3d12/src/queue.rs) requires all upload
  slots to have retired. It rejects open recordings and untracked
  submissions. The same direct queue gets a fresh fence, event,
  allocator ring and timestamp slots. Rendering starts in slot zero.
  The existing failure path still protects resources in flight.
- Using five material workers instead of three with the new upload
  policy increased median peak working set on Full by about 36 MiB.
  First frame time rose from 527 to 552 ms. We kept the existing budget.

### Stages and traversal

On a native hardware stage with validation off, the
[landscape worker](../rhi/d3d12/src/stage/upload.rs)
can fill upload buffers while the owner sets up queue state, output and
targets. A [separate worker](first-device.md#a-single-launch) can start
the queue earlier for a window. The owner reserves the upload buffers
first. Moving allocation to the worker as well made Alder Reach slower
in four of five pilot pairs.
The owner joins the copy before recording and submitting GPU commands.
The path requires at least 64 MiB of landscape data and a thread budget
of at least three, including the owner and the pipeline helper. The
existing budget leaves one logical processor for other preparation.

Alder Reach (164.7 MiB) and Ridgewater (69.9 MiB) crossed this
threshold in the tested views.
The smaller Timber Crossing, Bellback and Emberford openings kept the
copy on the caller. Trying the worker on those smaller inputs improved
only two, two and three of six pairs respectively. A failed thread launch
also leaves the copy on the caller.

For [traversal](../viewer/src/expedition/gpu.rs) on Windows x64, a
worker can fill the world buffer during shader and pipeline creation.
The lighting grid waits for the buffer. This needs a prepared instance
and at least two available logical processors. The caller handles the
work if thread creation fails. Surface and adapter selection, shader
inputs, gameplay and the fixed tick remain unchanged.

Both paths now use the [same Windows process budget](../rhi/windows/src/lib.rs).
We observed both Vulkan workers starting on a process restricted to one
logical processor. The [standard library estimate](https://doc.rust-lang.org/std/thread/fn.available_parallelism.html)
can overcount on Windows. The shared check caps it by the population of
the [process affinity mask](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-getprocessaffinitymask).
An empty mask or query failure selects one. This is a conservative
startup hint and does not model job quotas or every processor group.

## Reproduce the warm comparison

Use the [release build and input instructions](cold-startup.md)
with the pinned Rust toolchain, static CRT, x86-64 baseline, eight
release code generation units and the same Windows SDK (10.0.26100.0).
The baseline executables used `39a9c1f`. The candidates added the warm
changes to `f109427` before the shared affinity check. The intervening
change covered CI and development notes. Keep two fixed application
paths. Use identical data for both.

1. Run the [native stage probes](stage-startup.md#compare-schedules)
   with `startup frame` for Ridgewater's river bank, Alder Reach's
   Hearthstead and Timber Crossing's Cedar. Run `startup frame` on the
   [cooked views and journeys](replay-startup.md) for Bellback at dusk
   and the long Emberford trip. Use four samples and validation off.
2. Run `taktvale-3d startup` for Lantern Tor and
   `taktvale-3d --light dusk startup viewer/scenes/lotus.json` for
   Lotus Crossing. Use the [Fir Creek startup commands](cold-startup.md#fir-creek)
   with the same cooked site, `TVFIR003` archive and camera on Full
   and Lean. Use 1280 × 720 for every row.
3. Prime each combination once. Preserve OS, driver and per-build
   application caches. Rotate the scenes and alternate which build
   goes first on each of 12 rounds. Run one process at a time with
   at least one second between launches. Keep every measured pair.
   Avoid concurrent GPU workloads. Other desktop activity can affect
   these results.
4. Compare the stage `render.us.through_first_frame` and traversal
   `through_first_frame_us` through readback. Fir Creek uses
   `elapsed_ns.through_first_frame` through the first completed
   offscreen GPU frame. Exclude process creation, final reporting and
   exit from all three. Compare within each row. Hidden presentations
   in three preliminary attempts returned `occluded`, so this test
   makes no claim about time to visible display.

## First frame

All values are milliseconds. Each arrow compares two medians. The
paired saving is the median of the old time minus the new time in each
round. Its sign can differ from the difference of medians. Faster counts
pairs with a shorter time through the first frame. The last two columns
track the measured interval and count pairs where that interval shrank.

| Sample | First frame | Paired saving | Faster | Measured interval | Shorter |
|---|---:|---:|---:|---|---:|
| Fir Creek Full | 503.5 → 476.4 | +30.0 | 11/12 | Material submission 135.0 → 115.0 | 11/12 |
| Fir Creek Lean | 430.6 → 405.6 | +21.2 | 8/12 | Material submission 72.6 → 56.2 | 11/12 |
| Alder Reach | 287.9 → 277.8 | +3.5 | 8/12 | Resources 58.3 → 48.5 | 12/12 |
| Ridgewater | 254.6 → 257.4 | −6.8 | 5/12 | Resources 40.2 → 33.7 | 10/12 |
| Timber Crossing | 249.4 → 235.6 | +6.7 | 10/12 | Resources 30.0 → 29.7 | 9/12 |
| Bellback | 246.4 → 245.5 | −6.5 | 5/12 | Resources 28.9 → 32.7 | 4/12 |
| Emberford | 247.4 → 248.8 | +1.5 | 6/12 | Resources 34.2 → 34.8 | 5/12 |
| Lantern Tor | 216.0 → 231.0 | −8.1 | 2/12 | Renderer 100.8 → 97.6 | 9/12 |
| Lotus Crossing | 271.0 → 236.4 | +30.6 | 9/12 | Renderer 123.5 → 102.8 | 10/12 |

Material submission covers the caller's upload calls including any
intermediate flush. Resources covers queue creation, output, targets
and mesh recording. Renderer includes the remaining Vulkan setup after
instance acquisition. The first-frame column includes other costs.
Timber Crossing, Bellback and Emberford never used a landscape helper
in these views. The data do not establish a speedup for them.

The slower results on two paths with new workers prompted another
control. Before either new worker could start, paired platform time in
Ridgewater increased by 14.0 ms and instance time in Lantern Tor by
13.5 ms. Both shifts exceeded the paired reduction in the targeted
interval. Separating these costs helps diagnose the result, but the
end-to-end slowdown still matters.

## Isolate the two new workers

Use a single fixed path for both schedules of the new executable.
Keep the baseline in the rotation. Run all six permutations twice per
scene and preserve the same priming and cooldown rules.

- For Ridgewater and Alder Reach, set `TAKTVALE_PIPELINE_THREADS=2` on
  the control process. Clear it for the default run. On the measurement
  PC both used two pipeline threads and opened the device early. Only
  the default reported `render.landscape_worker: true`.
- For Lantern Tor and Lotus Crossing, add `--serial-upload` immediately
  after `startup` on the control. Only the default reported
  `mesh_worker: true`. Both opened the instance early. Keep
  `--late-instance` for the separate instance control.

The table separates baseline, new binary with the copy on the caller,
and new binary with the worker. The paired saving and faster count
compare the two schedules of that **same new binary**. The last column
compares the same interval as above on those two schedules.

| Sample | Baseline (ms) | Caller → worker (ms) | Paired saving (ms) | Faster | Interval (ms) |
|---|---:|---:|---:|---:|---:|
| Alder Reach | 305.8 | 311.7 → 287.8 | +17.6 | 8/12 | 58.7 → 50.7 |
| Ridgewater | 263.8 | 261.1 → 269.3 | +0.4 | 6/12 | 41.2 → 34.2 |
| Lantern Tor | 234.5 | 239.5 → 227.7 | +16.4 | 11/12 | 113.0 → 97.4 |
| Lotus Crossing | 251.0 | 265.2 → 242.7 | +29.7 | 10/12 | 131.7 → 108.0 |

On Lantern Tor, the worker also beat the old build in nine of the
twelve repeats. CPU time medians on the two new schedules were
367 → 359 ms. The earlier end-to-end regression did not repeat.

We repeated only Ridgewater with the same new binary, alternating the
two schedules for 24 more pairs after one warm-up of each. Median time
through readback was 266.0 → 262.5 ms (14/24 faster, median paired
saving 2.2 ms). Resources took 38.7 → 36.6 ms (15/24 faster). Wall
time from starting the process through exit was 336.1 → 337.0 ms
(9/24 faster). We kept the large-copy path for its shorter resource
interval. A general restart win for Ridgewater remains unproven.

## Repeat after the affinity check

We also compared the same baseline to the candidate with the shared
affinity check on `545b19c`. This included a separate update to region
handoff. We kept the same inputs and checked scene and shader results
again. Use the previous same-binary controls to isolate the copy work.
The extra series used the unrestricted 20 processors, one priming
launch per condition, 6 alternating pairs per row and at least
1.37 seconds between processes. We kept these results separate from
the first series.

| Sample | First frame (ms) | Paired saving (ms) | Faster | Measured interval (ms) | Shorter |
|---|---:|---:|---:|---|---:|
| Fir Creek Full | 463.3 → 425.4 | +35.6 | 6/6 | Material submission 123.6 → 101.2 | 6/6 |
| Fir Creek Lean | 405.1 → 374.8 | +29.2 | 6/6 | Material submission 59.8 → 47.8 | 6/6 |
| Lotus Crossing | 231.3 → 219.0 | +3.6 | 3/6 | Renderer 105.6 → 94.7 | 6/6 |
| Lantern Tor | 205.3 → 194.2 | +11.7 | 6/6 | Renderer 95.6 → 83.8 | 6/6 |
| Alder Reach | 270.3 → 264.0 | +4.9 | 5/6 | Resources 53.8 → 46.5 | 5/6 |
| Ridgewater | 242.8 → 233.4 | +9.5 | 6/6 | Resources 35.6 → 30.5 | 6/6 |
| Bellback | 230.0 → 235.5 | −9.8 | 1/6 | Resources 27.2 → 29.3 | 2/6 |
| Emberford | 236.2 → 241.1 | −6.6 | 1/6 | Resources 31.1 → 34.3 | 1/6 |
| Timber Crossing | 222.1 → 230.0 | −6.1 | 1/6 | Resources 26.3 → 27.1 | 1/6 |

Both Fir Creek paths reduced first-frame time in every pair. The
three openings with the copy on the caller took longer in five of
six pairs each. Part of the difference preceded resource preparation.
On Bellback, Emberford and Timber Crossing respectively, the paired
median time in platform setup grew by 5.4, 3.7 and 4.0 ms. We tested
these stages again with matching runtime inputs.

## Matched stage builds

We rebuilt the five native stages from the same runtime sources.
The baseline used `545b19c`. The candidate added the warm changes on
`198570c`. The intervening commit changed tooling, documentation and
a test module. The final implementation makes a single thread budget
decision for both pipeline and landscape work. Each executable had its
own fixed path, one prime and 12 alternating pairs per scene, with at
least 1.37 seconds between processes.

The two rightmost columns show **paired savings** in platform setup
and the rest of the first frame. Resource preparation is part of that
remainder. Medians of the parts need not sum to the overall median.
All times are in milliseconds.

| Sample | First frame | Paired saving | Faster | Resources | Shorter | Platform | After platform |
|---|---:|---:|---:|---:|---:|---:|---:|
| Alder Reach | 268.8 → 259.8 | +6.5 | 10/12 | 54.0 → 44.8 | 12/12 | −1.4 | +9.8 |
| Ridgewater | 242.5 → 236.0 | +5.2 | 9/12 | 35.8 → 31.1 | 9/12 | +0.5 | +5.4 |
| Bellback | 227.6 → 225.7 | +3.9 | 9/12 | 26.9 → 27.0 | 6/12 | +4.2 | +0.0 |
| Emberford | 231.5 → 235.5 | −4.8 | 2/12 | 31.7 → 31.4 | 6/12 | −3.7 | +0.5 |
| Timber Crossing | 222.6 → 227.3 | −2.2 | 4/12 | 26.3 → 26.9 | 3/12 | −2.7 | −0.7 |

Alder Reach and Ridgewater finished resource preparation earlier in
12 and 9 pairs respectively. The other three used no landscape helper.
Bellback's earlier slowdown did not repeat. Emberford remained slower
in 10 pairs, even though its median paired change after platform setup
was small. Timber Crossing's paired difference in resource time was
about 1 ms slower. Through process exit the corresponding paired savings
were +9.2, +4.0, +4.0, −5.4 and −1.7 ms in table order.

All five used the same adapter, two pipeline threads and a single
device attempt with zero warnings. The comparisons found no change
in state or pixels. Warm device creation is still the largest interval
for each of these openings. This single-machine study does not isolate
a cause for the variation in that earlier driver work.

## Check CPU restrictions

Start the probe **from a shell already restricted** to a process
affinity mask. Changing the mask after launch can miss early device
creation. We used a dedicated child shell with one, two, three and four
logical processors (masks `0x10`, `0x50`, `0x150` and `0x550` on
this machine). Clear `TAKTVALE_PIPELINE_THREADS` for this test.
Keep the game data, frame settings and adapter fixed.

- Both Vulkan scenes ran the instance creation and mesh copy on the
  caller with one processor. With two, they used one worker for the
  instance and later one for the copy. Their lifetimes do not overlap.
- Both large D3D12 landscapes selected one pipeline thread at one and
  two processors and two pipeline threads at three and four. Device
  preparation started early from two processors. The extra landscape
  copy ran only at four.
- All twelve probes reproduced the unrestricted baseline state and RGBA
  hashes. These runs tested scheduling and correctness. They did not
  contribute to the timings above.

## Build identity and output

The affinity change adds a local Windows package to the Cargo locks.
The shader builder tracks these locks as inputs. Changing them correctly
produced **different artifact IDs** for the stage and forest manifests.
Fir Creek therefore reports `same_renderer: false` across these builds.
A matching adapter or image alone cannot explain that flag.

We checked both versions of each lock against the corresponding manifest,
then compared the remaining manifest fields apart from the artifact ID.
They matched. We also hashed the generated HLSL and the actual DXIL files
in both builds. All 24 forest entries and all 15 stage entries matched.
The 16 Fir Creek retakes with the shared affinity check kept the same
adapter, shader, other renderer fields, RGBA and PNG bytes as the
baseline. The raw reports retain the separate artifact IDs. See the
[build evidence guide](build-evidence.md) for how to inspect these inputs.

## Cost and correctness

The original 12-pair comparison collected process CPU time through exit
(15.625 ms resolution) and peak working set every 40 ms. These include
work outside the frame timer and the last memory spike can be missed.
On Full, process CPU medians were 922 → 867 ms and working set
320 → 299 MiB. On Lean the figures were 828 → 789 ms and 240 → 240 MiB.
Median local DXGI usage after draining was within 0.1 MiB of the previous
result on both settings (553 and 224 MiB). Across the seven other
openings, working set medians moved by less than 1 MiB. The largest
increase in median CPU time was on Lantern Tor, 344 → 391 ms.

- All five native stages had one device attempt, no warnings and
  matching state and RGBA hashes. Both Vulkan rooms matched layout,
  tick, state and RGBA hashes. Each comparison used the same adapter,
  input and presentation settings.
- Fir Creek loaded 22 of 22 Full and 20 of 20 Lean pipelines on every
  timed launch. All 103 physical BC maps were placed in 37 heaps
  (344.3 MiB Full and 89.3 MiB Lean). The first frame had matching
  page counts, upload volumes, scene and shaders at each quality.
- Separately compare Full and Lean normal openings and use
  [exact captures](direct-forest.md) at the stream crossing, camp and
  along the walk. The 16 pairs of 720p PNGs were byte-identical,
  including the night, gale and temporal wind checks.
- For the [queued trace](forest-timing.md#reproduce-a-trace), compare
  16 frames with D3D12 debug validation. Lean with temporal wind and Full at
  the fixed crossing matched camera and submitted triangle counts.
  Across three Full walk pairs, cameras matched but 2, 2 and 0 frames
  differed in triangle count. High-detail pages arrived on different
  frames. Repeating either executable alone reproduced the variation.
  All six walks ended with 118 pages and 59,323,404 mesh upload bytes.
  Exact captures at all affected ticks (124, 248, 434 and 744, including
  the repeats) matched. Real-time streaming does not guarantee identical
  geometry residency at every boundary.

These timings cover one CPU and GPU combination. Retest the threshold,
memory policy and contention on different hardware, under memory
pressure and in a visible window. Keep process restarts separate from
in-process reloads and actual display latency.
