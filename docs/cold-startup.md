# First launches of the 3D samples

Measure the first frame with a new executable path and application cache,
then start a second process at that same path. A new path can expose
expensive pipeline creation on this machine. A second process still has
to create its graphics device. A new path alone tells us nothing about
the state of the system file cache or a driver's private cache.

## Shared stage

Ridgewater and Alder Reach spent much of the first launch creating
graphics pipelines. Timber Crossing also built those pipelines in order.
Bellback and Emberford already compiled the painted scene on a worker.
All five waited for compilation before preparing targets and the first
landscape upload. In an instrumented two-round pilot with fresh paths,
the main pipeline took 319 ms in Ridgewater, 247 ms in Alder Reach,
212 ms in Emberford, 206 ms in Bellback and 92 ms in Timber Crossing
(medians). Creating the presentation surface alone took 44–53 ms.
Other passes took at most 34 ms by the same measure. Those timings
motivated moving independent preparation under the main compile.

On hardware with validation off and at least three logical processors
available, the [stage](../rhi/d3d12/src/stage.rs) can compile the main
scene on one [worker](../rhi/d3d12/src/stage/pipeline.rs). The caller
builds the other pipelines and prepares queue state, the surface or
capture, targets and resident meshes. For a window the
[raw queue](first-device.md#a-single-launch) can already be in progress.
This uses independent
[pipeline creation](https://developer.nvidia.com/blog/advanced-api-performance-pipeline-state-objects/)
on the same device. The worker never owns a window or records commands.
A prototype using another worker for the smaller passes gave mixed
results across the five scenes. We kept one pipeline helper. Large
landscapes can now use a separate [copy worker](warm-startup.md).

The first direct command list can record both landscape pages of a
large settlement. Hearthstead exercised this path with 172,734,720 bytes
of landscape geometry. Splits stay on triangle boundaries. Submission waits
for successful pipeline creation and transfer of every resource into the
[queue lifetime](../rhi/d3d12/src/queue.rs). A failed signal retains the
existing device-loss and shutdown behavior. Later scenery changes keep
their existing upload path. These rules follow the distinction between
[recording and execution](https://learn.microsoft.com/en-us/windows/win32/direct3d12/design-philosophy-of-command-queues-and-command-lists).

Use the [cooked recording probes](replay-startup.md) for the Bellback
Dusk view and the long Emberford trip. Use the
[stage commands](stage-startup.md#compare-schedules) for Ridgewater's
river bank, Alder Reach's Hearthstead and Timber Crossing's Cedar run.
Choose `startup present` for a hidden window and `startup frame` for
pixel checks. Set `TAKTVALE_PIPELINE_THREADS=1` on the child to keep
pipeline creation and landscape upload preparation serial. This leaves
the separate early device policy in place. Use the previous binary to
measure the complete change.

## Traversal

Lantern Tor and Lotus Crossing use the Vulkan player. In isolated
preliminary calls the instance took 138–156 ms, adapter selection about
2 ms. Parallelizing later pipeline construction saved little in a
separate experiment. On Windows x64 the player starts the
[instance](https://github.com/gfx-rs/wgpu/blob/v26.0.1/wgpu/src/api/instance.rs)
alongside building the level. The caller creates the surface and
selects a compatible adapter after it has a window. The worker never
chooses the adapter. A failed thread launch, an estimated single CPU
or a non-Windows target leaves instance creation on the caller.

Use the [player build](lantern-player.md#play-and-record) and run from
the repository root. These probes render the opening orbit view and
read the pixels back without advancing a tick or creating files.

```powershell
taktvale-3d startup --late-instance
taktvale-3d startup
taktvale-3d --light dusk startup --late-instance viewer/scenes/lotus.json
taktvale-3d --light dusk startup viewer/scenes/lotus.json
```

Compare `state`, `layout`, `tick`, `presentation`, `adapter`, `driver`,
`backend`, `size` and `rgba_sha256`. Check `early_instance`. The
`through_first_frame_us` clock starts before reading the room and stops
after readback. `geometry_us` covers CPU game and stage preparation.
`instance_us` can overlap it. `instance_wait_us` measures the join or
serial creation. `renderer_us` covers the remaining renderer setup. The
same startup policy runs for play, recording and the hidden smoke test.
Standalone captures, route benchmarking and CPU-only editing retain
their own timing boundaries. The [warm startup probes](warm-startup.md)
also report `mesh_worker`. Add `--serial-upload` after `startup` or
`--late-instance` and before the optional scene path to isolate the
cost of filling the world buffer on the caller.

## Fir Creek

Use a [cooked site and matching pack](forest-cook.md), the dedicated
Direct3D 12 executable and the same 720p view for both builds. Run once
with `full` and once with `lean` for each cache condition.

```powershell
& $Fir --quality full @Ready --size hd startup $Library
& $Fir --quality lean @Ready --size hd startup $Library
```

In this probe `elapsed_ns.through_first_frame` ends after the first
offscreen frame completes. Check `end.pipeline_cache` for the actual
number of misses and hits. The material upload loop and pipeline creation
overlap, so the full `material_load.pipeline_build_us` cannot be added
to the loading time. Inspect the caller's `pipeline_join_us` and
[material counters](forest-timing.md) as well.

The old upload created a resource for each 16-byte material constant.
One immutable buffer now stores the values in final descriptor order.
The [256-byte stride](https://learn.microsoft.com/en-us/windows/win32/direct3d12/constants)
gives every [root constant buffer](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-id3d12graphicscommandlist-setgraphicsrootconstantbufferview)
an aligned address. The material index still selects the same data
after the early ground upload. No shader or asset conversion is needed.

We also changed the submission threshold from 48 to 16 MiB of input
planes. Finishing a whole material can cross that threshold. Each
successful fence wait makes more exact-size staging buffers available.
In the trial pack, 103 copies required 58 new buffers in Full and 85 in
Lean at 48 MiB, versus 28 and 52 at 16 MiB.

At a fixed 16 MiB, packing the constants shortened all five first-launch
pairs per preset. Median paired savings were 47 ms in Full and 40 ms in
Lean. With packed constants, 8 MiB reduced the sampled peak working set
further but lost to 16 MiB in four of five pairs per preset. These
exploratory runs mixed existing and freshly copied packs and overlapped
other CPU work. We picked 16 MiB for latency and retested the complete
change separately.

## Measurement method

Use release builds from `c767711` and the change under test. On Windows
x64 we used the pinned Rust toolchain, static CRT, eight release codegen
units and the same shader compiler. The test PC ran Windows build 26300
on a Core i5-13500 with 20 logical processors and a GeForce RTX 4070 Ti,
driver 32.0.16.2147. Validation was off for the D3D12 timings. We used
1280 × 720, the normal particle blend, the documented lighting and four
samples for the native stages. Keep the same controls in both arms.

1. Make a fresh private directory for each executable and pair. Use
   [unbuffered copies](https://learn.microsoft.com/en-us/windows-server/administration/windows-commands/robocopy)
   (`robocopy /J`) and an empty child-process `LOCALAPPDATA`. On Fir Creek
   copy the pack and site this way as well. Keep the other small scene
   inputs at their usual paths. Check copied file hashes after timing.
2. Launch one process at a time, let it exit and repeat at the same path.
   Leave at least 480 ms between processes. Reverse the order of builds
   and games in alternate rounds. Use the same traversal executable with
   and without the serial control. Do not flush OS or driver caches.
3. Compare only within a row and endpoint. Use each player's internal
   elapsed time. These probes exclude process creation, shutdown and
   report serialization. Hidden Present measures the call returning,
   without observing scan-out. The measurements cover fresh application
   state on one PC. A machine restart, an empty driver cache, other
   hardware, energy use and steady-state frame rate remain unmeasured.

## Paired results

Each row has six pairs of first launches and six pairs of immediate
restarts. Values are medians per schedule. “Faster” counts pairs in
which the new schedule finished earlier. The first five rows end on
return from hidden Present. Lantern Tor and Lotus Crossing include
a readback. Fir Creek ends at offscreen GPU completion. Background
tasks remained enabled, including occasional low-priority builds.
These small samples show the spread in outcomes on this machine.

| Sample | First (ms) | Faster | Repeat (ms) | Faster |
|---|---:|---:|---:|---:|
| Alder Reach | 522.8 → 476.8 | 6/6 | 316.9 → 335.6 | 2/6 |
| Ridgewater | 515.2 → 450.2 | 5/6 | 300.5 → 284.0 | 4/6 |
| Timber Crossing | 394.8 → 333.3 | 6/6 | 268.1 → 299.5 | 3/6 |
| Bellback | 423.9 → 387.2 | 5/6 | 279.0 → 264.1 | 3/6 |
| Emberford | 438.4 → 376.8 | 6/6 | 306.6 → 295.8 | 5/6 |
| Lantern Tor | 312.5 → 255.9 | 6/6 | 321.6 → 246.9 | 6/6 |
| Lotus Crossing | 362.0 → 310.7 | 5/6 | 368.0 → 282.9 | 6/6 |
| Fir Creek Full | 664.4 → 642.9 | 4/6 | 536.2 → 515.6 | 6/6 |
| Fir Creek Lean | 618.0 → 582.3 | 6/6 | 459.6 → 471.4 | 2/6 |

- On the new stage schedule, the median wait for the device was
  105–217 ms across scenes. The median final wait for the pipeline
  worker ranged from under 1 ms in Timber Crossing to 106 ms in
  Ridgewater. Compiling the pipeline itself can still cost more.
  Alder Reach spent 161 → 185 ms on pipelines while its median time
  to Present fell by 46 ms.
- In Lantern Tor the caller's median wait for instance creation went
  from 108 to 34 ms. In Lotus Crossing it went from 106 to 30 ms.
  In both scenes instance creation took longer when running alongside
  geometry. The overlap reduced the time until the first image.
- Fir Creek missed every application pipeline on the first process
  and reused all 22 Full or 20 Lean pipelines on the second. The new
  Full path spent 266 ms building pipelines, with a median join under
  1 ms. It spent 268 ms in material loading including 208 ms submitting
  materials. Full had the smallest and least consistent first-launch
  improvement. Individual pairs ranged from 32 ms slower to 168 ms
  faster. The drive's median read counter delta was about 386 MiB
  for Full and 384 MiB for Lean on first use, near zero on restart.
  This counter includes all activity on the volume.

We also recorded process CPU time through exit and sampled the process
peak working set every 40 ms while it was running. These first-launch
medians include costs outside the frame timer. Memory values can miss
the end of a run. They describe CPU memory, with no VRAM measurement.
Lotus Crossing used more CPU time. Fir Creek reduced both measures.

| Sample | Process CPU (ms) | Peak working set (MiB) |
|---|---:|---:|
| Alder Reach | 726.6 → 734.4 | 452.9 → 457.7 |
| Ridgewater | 609.4 → 617.2 | 262.4 → 263.6 |
| Timber Crossing | 445.3 → 445.3 | 143.9 → 144.4 |
| Bellback | 531.3 → 531.3 | 154.6 → 153.6 |
| Emberford | 617.2 → 578.1 | 203.5 → 202.3 |
| Lantern Tor | 382.8 → 367.2 | 304.7 → 306.2 |
| Lotus Crossing | 398.4 → 437.5 | 495.9 → 496.2 |
| Fir Creek Full | 2031.3 → 1851.6 | 454.1 → 402.4 |
| Fir Creek Lean | 1984.4 → 1710.9 | 347.8 → 325.5 |

### Recheck slower restarts

For the three slower restart medians we kept one path per build and
warmed each before collecting another six pairs. For the stages we
cycled through the six permutations of the old build, new build and
new build with one pipeline thread. For Lean we alternated the two
builds with all pipelines loaded from their libraries.

- Alder Reach took 355.4 → 327.0 ms (5/6 faster). The single-thread
  control took 346.2 ms.
- Timber Crossing took 290.7 → 296.0 ms (2/6 faster). The control
  took 281.7 ms. A further 12 alternating pairs at another fixed path
  took 283.9 → 286.9 ms (7/12 faster). Time after window creation
  was 57.6 → 58.2 ms there. There is no reliable restart gain here.
- Fir Creek Lean took 489.7 → 485.8 ms (5/6 faster). The material
  interval was 153.4 → 137.3 ms.

Keep these controls separate from the fresh-path experiment. Device
creation and window timing varied even before the changed stage code
ran. The data cannot rule out a restart regression on other machines.

## Integration check

After integrating `e8a87b6`, we also changed how the Rust constant packer
iterates over 256-byte slots. Five of the six release executables had
identical machine code in their PE `.text` sections to the measured
candidates. We compared the nine openings again. The five native stages
and both traversal rooms matched the earlier state and image digests.
Both forest presets matched the placement and resource counters, and
the two ordinary opening images and ten split-blend images matched the
original PNGs byte for byte.

The Fir Creek executable had different machine code. We repeated six
pairs per preset against `c767711` with the same protocol. Keep these
rounds separate from the earlier measurements.

| Preset | First (ms) | Faster | Repeat (ms) | Faster | First peak working set (MiB) |
|---|---:|---:|---:|---:|---:|
| Full | 636.9 → 597.0 | 5/6 | 507.8 → 484.4 | 5/6 | 457.7 → 404.7 |
| Lean | 550.3 → 548.5 | 2/6 | 456.4 → 433.6 | 5/6 | 346.3 → 322.6 |

Full took 261.9 → 223.0 ms for materials and improved in that interval
in all six pairs. Lean took 186.1 → 179.6 ms. Its median paired first
launch was 4.6 ms slower despite the slightly lower median per build.
First-launch process CPU time went from 1,914 to 1,820 ms in Full and
1,727 to 1,750 ms in Lean. Peak working set fell in all twelve pairs.

We followed up with twelve more Lean pairs, measuring only the first
launch at each new path. The median moved from 547.5 to 537.2 ms, with
nine faster launches and a median paired saving of 12.5 ms. Results
ranged from 62.7 ms slower to 54.2 ms faster. The material interval
improved in eleven pairs (189.6 → 180.3 ms) and peak working set fell in
all twelve (345.6 → 324.3 MiB). The memory saving was more consistent
than the first-frame improvement.

## Check the opening frame

Use the [hardware checks](stage-startup.md#verification) and the
[Bellback image check](replay-startup.md). The traversal test below
requires Vulkan. The native checks require Windows Graphics Tools, WARP
and an adapter with pipeline library support. Run each filter in a
fresh test process. Changing the D3D12 validation mode in a process
that already created a device fails, even with one test thread.

```powershell
cargo test --frozen --release --manifest-path viewer/Cargo.toml --no-default-features --bin taktvale-3d -- --ignored both_schedules_render
foreach ($Group in 'forest::scene::', 'queue::tests::', 'stage::', 'forest::library::') {
    cargo test --frozen --release --manifest-path rhi/d3d12/Cargo.toml --features stage,forest --lib -- --ignored --test-threads=1 $Group
    if ($LASTEXITCODE) { throw "Failed $Group" }
}
```

### Image and state checks on the measurement PC

The five native stages had matching state and opening RGBA digests on
both builds, at both launches and with the new build under the thread
cap or two-CPU affinity. The latter two controls selected one pipeline
thread. We checked eight openings per scene. Vulkan's 48 probe outputs
matched within each room, including the state, layout and RGBA digest.
Separate captures across the two builds matched in all 18 PNG files.

The smoke test presented nine hidden frames and advanced 54 ticks
in each Vulkan room. The first Lotus Crossing smoke test of the old binary on two
logical processors did not finish and was stopped after 97 seconds.
With a 12-second timeout, both builds then completed three runs each on
two processors and one each on eight. The cause of the original stall
is unknown. These window checks are separate from the offscreen timings.

For Fir Creek we compared the same cooked site, cameras and render
settings. Placement, mesh and texture bytes, passes, wind and particle
counters matched at the opening. The ordinary walk shot matched at tick
0 in both presets. With [split particle blending](particle-blending.md)
selected by `--exact`, the camp at 146, the walk at 466 and three
consecutive walk frames starting at 465 with `--temporal wind` all
matched (10 pairs).

With ordinary blending at walk tick 466 we captured four images per
build and preset. Across all 16 old/new combinations per preset,
Full differed at 1–8 pixels and Lean at 0–9 out of 921,600. Each
channel differed by at most one code and alpha matched. Every affected
location also varied between repeats of the same binary. This does
not establish exact reproducibility for the ordinary blend.
