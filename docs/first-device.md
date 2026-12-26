# The first hardware device in a fresh process

[Stage measurements](stage-startup.md) · [Repeated captures](device-lifetime.md)

Each launch in this investigation opened its own D3D12 device. No
other process held the player's device for it. The test PC ran
Windows x64 build 26300 on a Core i5-13500 and a GeForce RTX 4070 Ti
with driver 32.0.16.2147. OS and driver caches stayed intact.
[Earlier warm launches](warm-startup.md#where-the-time-went) spent
184–190 ms inside `D3D12CreateDevice` at the median across five stage
workloads. The duration depends on host load.

We did not find a reliable way to make that API return sooner. We
could overlap creation of the **first direct queue** with work needed
for a window, using one new device per process. On previously used
paths, [time from device open to first Present](#previously-used-paths)
fell in all 30 pairs. [Unused paths](#unused-paths) gave mixed results.

## Inside the first call

The [lifetime probe](device-lifetime.md#reproduce-the-lifetime-probe)
reproduces the delay without a window, command queue, pipeline or game
content. For more detail we sampled a separate local Rust probe.
Use the same high-performance hardware adapter and feature level 11.0.
Time one [creation call](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-d3d12createdevice)
and check that the returned device has the selected adapter LUID.

1. Sample the opening thread in the current process at a requested
   interval of 1.7 ms plus collection time. Take
   [thread context snapshots](https://learn.microsoft.com/en-us/windows/win32/api/processsnapshot/nf-processsnapshot-psscapturesnapshot)
   and record the process I/O counters just before each snapshot.
   Keep samples whose collection began and ended inside the call.
2. Resolve the saved user stacks after timing with
   [StackWalk64](https://learn.microsoft.com/en-us/windows/win32/api/dbghelp/nf-dbghelp-stackwalk64)
   and local module exports. The stack copy follows the snapshot, so
   callers can be missing or stale. Of 855 samples in six launches,
   509 recovered a frame for `D3D12CreateDevice` and 252 showed only
   the leaf. Use the timings without profiling for comparisons.
3. As a separate diagnostic, immediately after each snapshot list
   committed mapped regions of at least 1 MiB in the probe using
   [VirtualQuery](https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-virtualquery)
   and [GetMappedFileNameW](https://learn.microsoft.com/en-us/windows/win32/api/psapi/nf-psapi-getmappedfilenamew).
   Compare DLL basenames with the stack sample. The mapping and
   stack observations are adjacent in time and can race.

| Leaf during creation | Samples | Other frames on those stacks |
| --- | ---: | --- |
| `imagehlp.dll` | 217 | 215 contained both `ImageGetCertificateDataEx` and `CryptQueryObject`. Of these, 206 also showed `nvldumdx.dll` and 9 showed a later call via `nvwgf2umx.dll`. |
| `NtDeviceIoControlFile` | 123 | 89 included SetupAPI, 69 included `SetupDiGetDeviceRegistryPropertyW` and 16 included `SetupDiGetClassDevsExW`. |
| `NtGdiDdDDICreateHwQueue` | 29 | 28 included `nvwgf2umx.dll`. This occurs before the application requests a direct queue. |
| `NtGdiDdDDIWaitForSynchronizationObjectFromCpu` | 28 | 18 included `nvwgf2umx.dll`. |

The 206 early object queries coincided with at most three process reads.
The 89 control requests with SetupAPI on the stack came after 8,354
or more reads. This places work involving
[certificate data](https://learn.microsoft.com/en-us/windows/win32/api/wincrypt/nf-wincrypt-cryptqueryobject)
and [device properties](https://learn.microsoft.com/en-us/windows/win32/api/setupapi/nf-setupapi-setupdigetdeviceregistrypropertyw)
on opposite sides of the burst reported in the lifetime investigation.
In each trace, the interval from the last sample with at most five
reads through the first with at least 8,354 lasted only 20.9–29.0 ms,
including collection. These are
[process-wide I/O counters](https://learn.microsoft.com/en-us/windows/desktop/api/winbase/nf-winbase-getprocessiocounters).
They cannot identify files, physical disk operations or a stall on the opening thread.

In two further launches, 61 samples in `imagehlp.dll` coincided with
large mappings of `nvgpucomp64.dll` (39), `nvwgf2umx.dll` (20) and
`nvppex.dll` (2). The same diagnostic on WARP had no such samples.

Sample counts cannot establish exclusive CPU costs, the purpose of
every query or a driver fault. For example, the six profiled calls
took 300–417 ms, while five interleaved unprofiled calls after the
primer took 253–373 ms. Taktvale leaves Windows trust checks, driver
settings and adapter validation intact.

### Recheck near 200 ms

We repeated the first probe when the machine was quieter. We waited
for a system CPU reading of 35% or less across 810 ms before each
launch and interleaved three ordinary and three sampled calls. All six
made 8,394 process reads totalling 610,561 bytes. Ordinary calls took
219–258 ms. The three traces took 208–247 ms. Of 282 samples, 75
showed the same pair of certificate calls, including 71 early ones.
All 24 control requests with SetupAPI on the stack followed the burst.

In the 207.9 ms trace, opening thread CPU time was about 203.1 ms.
Of 90 samples, 24 early certificate observations started between
12 and 92 ms. The interval bracketing the reads ran from 101.5 to
115.6 ms. Ten observations of control calls with SetupAPI started from
about 128 to 168 ms. This is evidence of several phases even near the
earlier 184–190 ms range. The ranges include other work between samples.

## Adapter and runtime controls

In a separate experiment, prime each route once and time six fresh
processes per route, rotating the order by one place on each round.
Leave stack sampling off. The current DXGI preference and an explicit
device LUID comparison remained the reference. The DXCore cases sorted
the [D3D12 graphics adapters](https://learn.microsoft.com/en-us/windows/win32/dxcore/dxcore-enum-adapters)
by hardware and high performance. After picking the first one, also
obtain the DXGI factory and preferred adapter needed by the player.
Check both identities before ending the measurement. All launches
selected the same device here. This does not establish identical ordering
on laptops or on a system with multiple hardware adapters.

Repeat the sequence in reverse order as the host becomes quieter.
Medians in ms follow. Selection includes setup before device creation.
The factory variant times acquisition and configuration with default flags
as part of creation. Open ends at the identity check. Wins count faster
opens in the same round. Each cell shows busy / quieter runs.

| Route | Selection | Create | Open | Wins out of six |
| --- | ---: | ---: | ---: | ---: |
| DXGI high performance, feature level 11.0 | 31.0 / 20.5 | 425.5 / 267.5 | 457.0 / 288.0 | — |
| DXCore, DXGI after creation | 3.5 / 2.4 | 421.3 / 272.8 | 447.5 / 288.8 | 4 / 3 |
| DXCore, concurrent DXGI | 3.5 / 2.6 | 537.5 / 276.4 | 540.6 / 279.4 | 3 / 4 |
| DXGI and [independent factory](https://microsoft.github.io/DirectX-Specs/d3d/IndependentDevices.html) | 30.3 / 18.6 | 434.9 / 247.5 | 465.1 / 264.3 | 3 / 4 |
| DXGI, feature level 12.2 | 31.4 / 19.9 | 410.6 / 285.7 | 440.4 / 307.0 | 4 / 2 |
| DXGI and [Windows 10/11 manifest](https://learn.microsoft.com/en-us/windows/win32/sbscs/application-manifests#supportedos) | 30.6 / 23.4 | 430.4 / 259.6 | 460.0 / 282.6 | 2 / 3 |

Median system CPU use by route ranged from 87–97% in the first run
and 46–67% in the second. Across those twelve reference calls, each
process recorded 8,403 reads totalling 611,129 bytes during creation.
The calling thread accrued a median 390.6 / 242.2 ms of
[CPU time](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-getthreadtimes)
during the 425.5 / 267.5 ms calls. These are coarse, independently
rounded measurements. There is substantial CPU work on that thread.

DXCore saved time on enumeration. Creating
the DXGI objects afterwards consumed much of that difference. No
alternative consistently reduced the device call enough to justify a
change in requirements or selection logic. Two more traces per executable
still showed certificate and device property queries with the manifest.

From the identity check through creation of the first direct queue,
the reference probe took another 47.5 / 34.9 ms, including a system
load reading and one log line. A windowed player can overlap queue
creation on its first run.

## The device and its queue are separate costs

A minimal control opened the device, created two default direct
queues in a row and held both until the end. It checked their identity
and timestamp frequency without drawing or submitting a list.
Four unprofiled hardware launches gave median creation times of
27.5 and 26.7 ms for the two queues. Neither call added a process
read on any of those launches. A single WARP control took less than
0.5 ms for each.

In four separate hardware launches, the thread sampler ran only
around queue creation, with a requested 1.1 ms delay between snapshots.
The first queue yielded 61 samples. We observed 24 in
`NtGdiDdDDICreateHwQueue`, 15 in
`NtGdiDdDDIWaitForSynchronizationObjectFromCpu` and nine in
`NtGdiDdDDICreateAllocation`. The second yielded 56, with 24, 12 and
ten in those calls respectively. These are observations of driver and
OS work. No disposable warm-up queue is needed. The player creates
one direct queue and uses it for the stage.

To measure the production device and queue without a scene, run this
test alone in a fresh process for each launch.

```powershell
cargo test --frozen --release --manifest-path rhi/d3d12/Cargo.toml --features stage --lib stage::lifetime::first_queue -- --exact --ignored --nocapture --test-threads=1
```

Check that `first.attempts` is 1 and that the adapter LUID matches
the player. Compare `first.create_us`, `create_command_queue_us` and
`attach_us` separately. The first measures the device creation call.
The second measures the raw queue. The last covers the owner creating
its fence, event, command slots and timestamp state. The test never
submits a command list.

Four fresh hardware launches of that test used the same adapter as
the players, with one attempt each. Device creation took 221.8, 191.5,
192.8 and 195.0 ms in run order (median 193.9 ms). Median queue
creation took 21.7 ms, with zero process reads throughout that call
in every run. Attaching owner state took a further 3.0 ms at the median.
The test reports CPU time for the whole platform open. The separate
stack probe above also has a counter around just the device call.

## A single launch

The [native stage](../rhi/d3d12/src/stage.rs) now overlaps the first
[direct queue creation](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-id3d12device-createcommandqueue)
with window setup. This shortens the work **after** the device opens.
The player joins its device worker after checking the recording and
preparing the scene. A second, short-lived worker uses a reference to
that device to create exactly one direct queue while the owner builds
the event loop and window. The call can also overlap pipeline creation
and initial landscape preparation. The queue worker returns the raw
COM queue and call duration. The owner joins before attaching fence
and timestamp state, creating a swap chain, recording commands or
submitting work.
[DXGI](https://learn.microsoft.com/en-us/windows/win32/direct3ddxgi/d3d10-graphics-programming-guide-dxgi#multithread-considerations)
and message handling remain on their original paths.

The early queue needs an early hardware device, validation off, a window
and a startup budget of at least four. This leaves room for the owner,
scene pipeline and large landscape copy. The existing budget reserves
one logical processor, so this needs at least five available. A failed
thread launch leaves creation on the caller. A failed D3D12 call reaches
the owner once without a second attempt. Dropping the request joins any
worker, including on a window error. No command list or fence is in
flight at that point.

Single offscreen captures and batches keep their original schedule.
With the window absent, a trial across Timber Crossing and Alder Reach
found little room to hide the queue. Creating targets earlier too
helped the smaller landscape but slowed some settlement launches.
Fir Creek uses a separate uploader and reuses its queue. The Vulkan
reference path has no D3D12 queue.

## Reproduce on a stage

Use the [kit build settings](warm-startup.md#reproduce-the-warm-comparison)
and the [stage](stage-startup.md#compare-schedules) and
[cooked trip](device-startup.md#repeat-the-comparison) commands. Use
`startup present` without `--late-device`. Start one process per frame
with the same hardware adapter and driver, four samples, 1280 × 720,
normal affinity and validation off. Leave at least two seconds between
starts. Use a separate local application directory per condition.
Reverse order in each successive pair and rotate between scenes.

1. Compare release builds of `95a2709` and this change on that same
   base, with the thread cap unset. Use one path per executable, run
   once per scene and path to prime it, then measure six pairs.
2. Copy the same binaries to a previously unused path per launch,
   verify the executable hashes and run four pairs without priming.
   This changes executable paths. It does not flush the OS cache or
   establish a pristine driver cache.
3. Isolate the queue on one already used executable path from the
   new build. Alternate `TAKTVALE_PIPELINE_THREADS=3` and `4` **on the
   child only** for four pairs. Verify `render.queue_worker` switches
   from false to true, and that `render.pipeline_threads` and
   `render.landscape_worker` match.
4. Repeat the cap comparison on unused paths. In the first three
   comparisons, check system CPU use before each pair (up to 66%
   for the first, 68% for the next two). In the fourth, check before
   each launch and wait for a 740 ms sample at or below 51%.
   Record system load during execution too. A quiet start does not
   guarantee a quiet run. The launches within a pair started 2.4–4.1 s
   apart in the first three series and 3.6–90.6 s apart in the fourth.

Check the first image separately with `startup frame`. Require matching
state, renderer settings, shader identity where reported, input identity,
size and RGBA digest. A window and a readback have different endpoints.
`render.us.through_first_frame` for a window ends at the first return from
Present. It excludes OS process launch, physical display and shutdown.
Require one device attempt, the same hardware LUID and a submitted frame.
For Bellback compare the opening boundary, take and trace too.

Use the paired difference of `through_first_frame` as the primary metric.
Subtract `platform_start` and `platform` from this total to isolate time
after the early device open, including any scheduling delay. Compare
`create_command_queue` with `queue_wait` for the driver call and the
owner's wait. The wait includes thread scheduling and exit. A worker
may finish before the owner needs the queue. The wait can also exceed
the driver call. Never add these overlapping intervals.

## Local results

The comparison used the same PC as the device probe. These measurements
used release builds on `95a2709`, before final integration. Times in ms
show medians for the old and new schedules. **After open** starts
at the end of platform creation. **Device** is the time in
`D3D12CreateDevice`. **Pipelines** covers the stage pipeline interval.
The paired saving is the median of the old total minus the new total
for each pair. Its sign can differ from the difference of medians.
Wins count shorter total times through the first return from Present.

### Previously used paths

| Scene | First Present | After open | Device | Pipelines | Paired saving | Wins |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Timber Crossing | 470.0 → 453.5 | 121.1 → 85.7 | 320.2 → 338.5 | 5.9 → 5.2 | 30.7 | 4/6 |
| Alder Reach | 490.8 → 449.5 | 142.3 → 117.8 | 327.5 → 309.6 | 5.4 → 5.5 | 39.5 | 5/6 |
| Ridgewater | 441.2 → 384.6 | 117.6 → 82.4 | 285.9 → 274.2 | 8.3 → 4.8 | 46.3 | 5/6 |
| Bellback | 414.2 → 369.2 | 107.8 → 75.2 | 284.8 → 271.1 | 5.8 → 6.4 | 16.5 | 4/6 |
| Emberford | 444.3 → 443.1 | 119.4 → 98.9 | 302.7 → 320.5 | 6.5 → 5.7 | 14.2 | 4/6 |

Across 30 pairs, time after open fell in all 30, with a paired median
saving of 28.2 ms. The new raw queue call took a median 43.2 ms. The
owner waited 4.2 ms. First Present improved in 22 pairs. Time inside
the device call was 303.7 → 304.8 ms, consistent with the unchanged
opening sequence. Process CPU time through exit was 570.3 → 570.3 ms.
Median peak working set sampled every 40 ms was 174.3 → 174.9 MiB.
Median system CPU use was 52.6 → 54.1%.

### Same executable, different worker cap

| Scene | After open | Queue call | Owner wait | Shorter after open |
| --- | ---: | ---: | ---: | ---: |
| Timber Crossing | 136.0 → 97.4 | 46.1 → 48.5 | 46.1 → 11.4 | 3/4 |
| Alder Reach | 153.5 → 137.8 | 43.6 → 57.9 | 43.6 → 5.7 | 4/4 |
| Ridgewater | 156.7 → 94.8 | 41.7 → 44.1 | 41.7 → 5.2 | 4/4 |
| Bellback | 126.0 → 93.3 | 42.3 → 46.3 | 42.3 → 6.6 | 4/4 |
| Emberford | 129.8 → 86.8 | 41.1 → 39.6 | 41.1 → 8.8 | 4/4 |

The owner waited less in all 20 pairs (43.0 → 6.7 ms across the set).
After-open time improved in 19/20, with a paired saving of 34.4 ms.
The queue itself took 43.0 → 47.3 ms. First Present improved in 16/20.
Device creation and host load moved between runs, including a longer
device call for Timber Crossing. The matched binary isolates the
scheduling change but cannot control desktop activity.

### Quieter launches

We repeated the same-executable comparison on previously used paths,
waiting for system CPU use of at most 32% over 740 ms before **each**
launch. Across 20 pairs, device creation took 227.3 → 229.9 ms.
The queue call took 35.3 → 35.5 ms, while the owner waited
35.3 → 1.3 ms. Time after open fell from 107.3 to 75.0 ms, with a
paired saving of 31.6 ms and 20/20 wins. First Present improved
in 16/20 (355.91 → 324.55 ms, paired saving 38.0 ms).

Median system CPU use during the runs was 35.2 → 38.4%. Median
process CPU time through exit rose from 453.1 to 476.6 ms, and
sampled peak working set from 174.3 to 175.0 MiB. This comparison
does not establish an energy saving. The CPU gate left two pairs
with long gaps (270 and 322 seconds). Keeping only pairs with
starts at most 45 seconds apart still gave 18/18 wins after open
and 15/18 through Present.

### Unused paths

| Scene | First Present | After open | Device | Pipelines | Paired saving | Wins |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Timber Crossing | 631.1 → 545.4 | 188.0 → 167.6 | 406.5 → 338.2 | 114.1 → 103.0 | 24.9 | 4/4 |
| Alder Reach | 888.6 → 962.6 | 433.0 → 498.2 | 420.0 → 444.2 | 339.7 → 394.7 | -84.0 | 0/4 |
| Ridgewater | 1024.8 → 920.8 | 532.8 → 469.6 | 458.2 → 416.3 | 439.6 → 387.2 | 49.9 | 4/4 |
| Bellback | 870.6 → 703.2 | 369.0 → 320.0 | 419.6 → 353.7 | 283.4 → 246.5 | 92.3 | 3/4 |
| Emberford | 830.2 → 802.2 | 370.4 → 337.3 | 418.7 → 422.5 | 283.1 → 258.4 | -16.9 | 1/4 |

With new paths the worker often finished before the owner needed the
queue. Time after open improved in 14/20 and first Present in 12/20.
Alder Reach was slower in all four pairs. The median pipeline span
across the set was 296.4 → 284.6 ms, with a 119.3 → 146.1 ms final
join. System CPU use was 81.9 → 72.3%. Both resource contention and
pipeline creation can obscure the saving. Run on the target hardware
before predicting a first install time.

In the same-binary check at unused paths, the queue wait fell in
20/20 pairs (38.7 → 0.01 ms) but the final pipeline wait rose
from 77.5 to 120.9 ms. After-open time improved in 10/20, with
a paired median loss of 1.9 ms. First Present improved in 8/20
(611.3 → 618.9 ms, paired loss 15.3 ms). Device creation alone
had a paired loss of 16.6 ms before the scheduling change could
take effect. System CPU use was 46.3 → 48.9%, reaching 92.3%
during one Bellback run. Alder Reach improved after open in 3/4
and Bellback in 0/4. This control found **no reliable reduction**
in total launch time on new paths. When pipeline creation dominates,
the shorter queue wait can simply expose more of the pipeline wait.
See [first graphics pipelines](stage-pipelines.md) for an isolated
path experiment and a follow-up with smaller shaders and a local
pipeline library.

### Other schedules

Two more prototypes also moved pipeline work into window setup.
On Timber Crossing and Alder Reach we compared each with queue
overlap alone in the same executable, four pairs per scene and path
condition. Moving both pipeline tasks earlier improved first Present
in 4/8 pairs in each condition. Starting just the scene worker earlier
improved 6/8 on unused paths but only 3/8 on reused paths. After-open
time had a paired median saving of 47.4 ms on unused paths and a loss
of 9.9 ms on reused paths. The production change keeps the existing
pipeline schedule.

### Image and state checks

For all five scenes, one offscreen frame from each release matched
in RGBA digest, opening state, adapter and render settings. Offscreen
frames leave the queue on the caller. To exercise the worker, a separate
diagnostic build copied the resolved window buffer just before Present.
We compared caps 3 and 4 in that build and waited for completion before
mapping each copy. All 4,608,000 pixels matched byte for byte across
the five pairs. The readback and wait are absent from the player and
the timing runs.
