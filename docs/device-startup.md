# Opening the stage device before the window

[Player commands and counters](replay-startup.md) · [Native stage](../rhi/d3d12/src/stage.rs) · [Other 3D players](stage-startup.md)

## Decision

For a single Bellback or Emberford trip, a worker selects the adapter
and opens a D3D12 device while the caller verifies the trip and builds
the opening landscape. The player joins the worker before creating the
event loop and consumes its result once. This order avoids racing window
creation against device creation.
A [single launch](first-device.md#a-single-launch) can now prepare the
first command queue during window creation. This keeps the
[DXGI message pump and swap chain](https://learn.microsoft.com/en-us/windows/win32/direct3ddxgi/d3d10-graphics-programming-guide-dxgi#multithread-considerations)
on their original thread.

The [selection loop](../rhi/d3d12/src/platform.rs) still requests
[high-performance ordering](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_6/nf-dxgi1_6-idxgifactory6-enumadapterbygpupreference)
and skips software adapters. Passing a null adapter to
[D3D12CreateDevice](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-d3d12createdevice)
would request the default adapter. A saved adapter index could outlive a
change in GPU configuration. Neither shortcut addresses the measured cost.

A speculative device open can run for a recording that ultimately fails
validation. The player returns that error without creating a window,
save, command queue or upload. The worker joins on early return. If an
early device open fails for a valid trip, the player reports the error
before reserving a save path for live play. On-demand setup can still
fail after the player reserves the file. The original on-demand
path covers a single available processor, a failed thread launch and
commands outside the direct trip path. CPU inspection and headless party
commands never request a device.
See [device lifetime](device-lifetime.md) for grouping captures across inputs.

## Local investigation

The test machine ran Windows x64 build 26300 on a Core i5-13500 with a
GeForce RTX 4070 Ti and driver 32.0.16.2147. Use a fresh process for
every launch. Repeating device creation inside a process can return the
same device while a reference is still alive.

- The first instrumented player ran both trips with the two endpoints
  below in rotation. After one warm-up per condition, all 12 opens used a
  single creation attempt. The creation call accounted for 91.1–94.3%
  of platform time. Across the four conditions, median adapter selection
  took 0.32–0.54 ms, the DXGI factory 31–37 ms and device creation
  412–580 ms.
- A separate Rust probe used the same adapter and feature level. It
  compared direct creation with requesting the
  [device factory](https://microsoft.github.io/DirectX-Specs/d3d/IndependentDevices.html)
  using `D3D12GetInterface(CLSID_D3D12DeviceFactory)` after enumeration
  or on a thread concurrent with DXGI initialization. The probe checked
  the device LUID against the adapter. The run order rotated over three
  rounds after one warm-up per method. Median times from entry through
  creation were 428, 446 and 424 ms respectively. Getting the factory
  took 2.3–5.3 ms.
  This small trial gives little reason to add an API dependency.
- A second probe created an inactive hidden window and device in either
  order or concurrently. Starting both at once had inconsistent results.
  On the busy test host, finishing device creation before the event loop
  reduced the combined time in three of four measured rounds compared
  with opening the window first. The cause of the variability within the
  driver call is unknown.

## Repeat the comparison

Build one Windows x64 release player with the pinned toolchain,
[kit flags](cooked-views.md) and eight release codegen units. Set up
`$inputs` as in [the replay guide](replay-startup.md). For each of the two
cooked kits compare these probes using the same executable at the same path.

```powershell
.\taktvale-bellback.exe @inputs startup present --late-device
.\taktvale-bellback.exe @inputs startup present
.\taktvale-bellback.exe @inputs startup frame --late-device
.\taktvale-bellback.exe @inputs startup frame
```

For a device-only comparison use `TAKTVALE_PIPELINE_THREADS=3` in both
runs. This permits a scene pipeline and a large landscape copy while
keeping the queue on the caller. With the default budget an early open
can also start a queue worker. See the [queue counters](stage-startup.md#compare-schedules).
Use `--serial` separately for a correctness check. Require a matching adapter
LUID, renderer settings, recording identity, opening boundary, state,
trace, world size and posed vertex count. Compare the RGBA SHA-256 for
`frame`. Check `present` for a submitted frame and record any occlusion.
For either endpoint, use `render.us.through_first_frame` for the elapsed
time. These timers exclude OS process launch and reporting. A hidden
Present measures the return from submission. A synchronous readback
includes waiting for GPU completion.

Compare `platform` and `platform_wait` to see how much of device setup
the caller waited for. The join can include thread scheduling and exit.
The creation call includes driver work. Its duration can change between
runs even with the same inputs. Recheck the decision on other GPU and
driver combinations, particularly hybrid graphics and constrained CPUs.

## Player results

The player used the cooked 1,624-input Bellback trip with the Dusk view
(boundary 901) and the 3,518-input Emberford expedition (boundary 0).
Both ran at 1280 × 720 with 4× MSAA, hardware selection, validation off
and two pipeline threads. These measurements used the changes here on
`edef1cd`. OS and driver caches were left intact.

Each of two trials warmed both schedules once per endpoint and trip.
Each trial then measured eight pairs per condition, alternating the first
schedule and rotating the conditions between rounds. The second trial
reversed the starting order. One child ran at a time. Each row
includes all 16 measured pairs. Columns two and three give the medians
for each schedule in milliseconds. Compute savings within each pair as
`late - early` and `100 × (late - early) / late`, then take the median
of each quantity.

| Trip and endpoint | Late | Early | Saved (ms) | Saved (%) | Faster pairs |
| --- | ---: | ---: | ---: | ---: | ---: |
| Bellback Dusk, hidden Present | 604.1 | 440.0 | 153.1 | 23.75 | 16/16 |
| Emberford, hidden Present | 609.1 | 450.1 | 174.2 | 26.55 | 16/16 |
| Bellback Dusk, readback | 413.1 | 411.3 | 6.8 | 1.71 | 11/16 |
| Emberford, readback | 428.6 | 403.5 | 16.4 | 3.81 | 12/16 |

Each launch took one device creation attempt. No adapter, replay state
or trace changed. All 32 readback pairs matched pixel for pixel and all
64 presentations were submitted. Every report showed zero warnings.

| Trip and endpoint | Creation call, late → early (ms) | Caller wait, late → early (ms) | CPU change (ms) | Peak working set change (MiB) |
| --- | ---: | ---: | ---: | ---: |
| Bellback Dusk, hidden Present | 434.4 → 299.3 | 462.3 → 293.3 | −101.6 | +0.53 |
| Emberford, hidden Present | 431.4 → 305.5 | 457.4 → 234.2 | −156.3 | +0.58 |
| Bellback Dusk, readback | 303.3 → 317.0 | 327.9 → 309.1 | 0.0 | +0.46 |
| Emberford, readback | 301.8 → 296.1 | 325.9 → 224.2 | 0.0 | +0.61 |

The first two timing columns are per-schedule medians. The last two
columns report the median paired change from late to early. CPU time
covers the whole child process including reporting and teardown. The
host sampled the process peak working set every 40 ms. This includes
resident shared pages. Executable path and machine affect memory usage.

For hidden Present, the time inside the creation call itself fell in
both trials. This is larger than can be explained by hiding replay work
alone. Window order and execution thread both changed, so these numbers
do not isolate a driver mechanism. With no window, the caller waits less
but the previous schedule already hid terrain generation. The Dusk
readback had a 4.72% median paired gain in one trial and a 2.24% loss in
the other. Treat small readback differences as uncertain.

Other work was running on this machine. Total host CPU utilization over
the child launches ranged from 32% to 95%, including the measured player.
Median utilization was 57% in the first trial and 49% in the second.
There was no cache flush, visible play latency measurement or power
measurement. Repeat on the target machine before projecting these times.

### First launch from a new directory

As a separate check, copy the same executable to 16 new directories
using the same filename. Run hidden Present once per copy. Alternate
the order as above, keeping all four pairs per trip. The OS and driver
caches remained enabled. This tests a new executable path on a used PC.

Median time was 958.4 → 824.6 ms for Dusk (4/4 faster) and
1,005.6 → 933.6 ms for Emberford (3/4 faster). In the slower pair,
total time rose by 102.7 ms and pipeline creation rose from 243.8 to
388.5 ms. Host CPU utilization also rose from 63% to 96%. All 16
launches returned a submitted frame with matching game results within
each pair. These small samples cannot predict a fresh driver install.

### Integration check

After integrating the region changes in `2033044`, the executable had
different code bytes. The next base, `37ca273`, changed one screenshot.
Repeat both endpoints twice per trip with the measured and rebuilt
players, limited to two logical CPUs. State, trace and adapter matched
in all eight pairs. All four readbacks had identical pixel digests.

For a separate timing check on this base, use the rebuilt player at a
single path with normal affinity and two pipeline threads. Warm both
schedules once per trip and alternate them over four pairs per trip.
All eight hidden presentations returned sooner with the early device.
Median time was 498.1 → 398.7 ms for Dusk and 515.8 → 420.9 ms for
Emberford. The median paired reductions were 22.32% and 12.54%.
Keep this smaller run separate from the two trials above because the
executable changed and host load was uncontrolled.

## Compatibility checks

- Use the cooked Dusk and Emberford inputs with the player process
  restricted to one, two and three logical CPUs. At each limit run
  `startup frame` with automatic scheduling, `--late-device` and
  `--serial`. All 18 launches returned the expected scheduling flags
  and the same adapter, state, trace and pixel digest per trip.
  One processor kept setup serial. Two allowed early creation. Three
  also allowed the second pipeline thread.
- With the pre-change player built from the inputs of `fa6a191`,
  compare `startup cpu` for all five kit views. All non-timing fields
  matched. Compare Dusk, Trail and Emberford readbacks and the two
  Present probes twice. The images, opening state and replay data
  matched. All presentations were submitted.
- Compare `smoke` and `play-smoke` for Dusk and Emberford on both
  players. These tests use the existing debug path. All eight hidden
  window sessions ran six frames each with zero warnings. The saved
  bytes from live control matched. A wrong cooked trip ID returned the
  original input error on both graphics probes and during takeover,
  with no save created. An unknown watch marker also kept its error.
- Run the [stage tests](../rhi/d3d12/src/stage/tests.rs) on WARP and
  the [hardware comparison](../viewer/bellback/src/tests/cooked.rs) on
  a real adapter. The stage propagates a simulated worker error without
  retrying. The shared [worker tests](../rhi/d3d12/src/startup.rs) also
  check the panic and early-drop paths.
