# D3D12 device lifetime in local captures

[Warm restarts](warm-startup.md) · [Opening before the window](device-startup.md) · [RHI](../rhi/d3d12/src/stage.rs) · [Lifetime test](../rhi/d3d12/src/stage/lifetime.rs)

## What a player can avoid

A new process still pays for its first hardware device. The stage
comparison on Windows measured 184–190 ms inside `D3D12CreateDevice`
with an already used executable path. This interval starts **after**
factory creation and adapter selection. It ends **before** the queue,
pipelines, scene uploads and the first frame. No replay or shader
optimization by itself makes that call return sooner.
See the [first-device investigation](first-device.md) for the opening
thread's call stacks and the single-launch window optimization.

On the ordinary [D3D12 creation path](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-d3d12createdevice),
devices are singletons per adapter in a process. D3D12 identifies the
adapter by its LUID. A live reference lets subsequent opens on that
adapter return the same device. A removed device can make the call fail.
Each stage still enumerates adapters, checks capabilities and owns its
queue, resources, validation and completion. Each job reloads its inputs.
There is no saved adapter index, background service or graphics state
shared across processes.

- In Timber Crossing, a normal hardware `coverage` command now uses
  the existing startup worker when eligible and retains one reference
  across the single-sample image, four-sample image and
  4K reference. The owner releases it before the CPU image comparison.
  The three views must report the same adapter. Software and debug
  captures retain their on-demand path.
- Single captures keep their existing setup and replay verification.
  The usual device worker for playback and startup comparisons is
  unchanged. See the separate scheduling experiment below.
- For independent trips or camera settings, group commands with
  `captures`. A single existing album or clip already has its own
  stage. Prefer that path for frames of the same take.
- [Alder Reach](alder-direct.md) already uses one stage for the
  views in a camera plan and configures [lighting](../viewer/alder-reach/src/lighting.rs)
  once per process. Keep separate launches when its settings change.
  Fir Creek and the traversal player have different rendering paths.
  Their startup is unchanged.

## Group independent captures

Windows x64 only. Start one of the following players from the repository
root with its release binary on the search path. Use fresh destinations.
For Ridgewater, prepare a [recording and brief](ridgewater-camera.md)
and two [step files](../viewer/ridgewater/examples/field-trip.json) first.

```text
taktvale-bellback captures --scene viewer/bellback/examples/dusk.json zones flare zones.png --next --scene viewer/bellback/examples/trail.json hud 900 road.png
taktvale-ridgewater captures preview dusk.rwv brief.json first.json a.png --next preview dusk.rwv brief.json wider.json b.png
taktvale-crossing captures shot 60 a.png --cedar --focus camp --size hd --next shot 68 b.png --hearth --focus fox --size hd
```

Pass 2–16 complete commands as argument vectors, separated by the exact
argument `--next`. Repeat the input flags on every job. No shell command
is evaluated. The player checks the command forms before opening the
shared device, then runs each command's argument, content, replay and
destination checks in order.

| Player | Supported commands |
| --- | --- |
| Bellback and Emberford | `shot`, `zones`, `hud`, `controls` with the usual trip options |
| Ridgewater | `shoot`, `photo`, `preview` without `--debug` |
| Timber Crossing | `shot` without `--warp`, `--debug` or `--save` |

A successful response has `version: 1`, `ok: true`, `mode: "captures"`,
`open_us` for the shared platform open, its `create_us` subset and
`attempts` count for that initial selection. The count excludes
subsequent opens inside each job. Each `captures` item has
`elapsed_us` and the command's original JSON `report`. These intervals
exclude final output serialization and process exit. A job error stops the remaining work
and identifies the failed job, starting at one. Check the filesystem
before retrying. The set has no rollback. Output from completed jobs
and any files already written by the failing job can remain.

## Reproduce the lifetime probe

From a Windows x64 developer shell, run each test alone in a new
process. The tests use the real [platform open](../rhi/d3d12/src/platform.rs)
without an engine queue, window, scene, replay or pipeline. They check
device identity across two simultaneous references, drop both and check
the adapter LUID after reopening. They assert identity and health, with
no timing threshold.

```text
cargo test --frozen --release --manifest-path rhi/d3d12/Cargo.toml --features stage --lib stage::lifetime::hardware -- --exact --ignored --nocapture --test-threads=1
cargo test --frozen --release --manifest-path rhi/d3d12/Cargo.toml --features stage --lib stage::lifetime::warp -- --exact --ignored --nocapture --test-threads=1
```

Use the same path and adapter throughout. Prime each path once. Keep
`create_us` separate from `open_us`, which also includes a fresh DXGI
factory and adapter selection. The CPU and I/O counters cover **the whole open**.
[Thread CPU time](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-getthreadtimes)
has coarse accounting resolution. [Process I/O](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-getprocessiocounters)
includes operations on devices and cached reads. It cannot establish
physical disk latency. `release_us` covers dropping the first two owners.

## Where the first call spends time

The machine used Windows x64 build 26300, Core i5-13500 and a GeForce
RTX 4070 Ti with driver 32.0.16.2147. OS and driver caches stayed
intact. All hardware opens selected the same adapter in one attempt.

- A separate minimal Rust experiment kept the DXGI factory and explicit
  high-performance adapter alive. In three fresh, previously primed
  launches, the first feature-level 11.0 call took 185.4, 189.7 and
  185.4 ms. The calling thread accrued approximately 172, 188 and 172 ms
  of CPU time across those intervals. This is substantial CPU work
  before the player submits a frame. The second call, including the
  adapter identity check in the timing interval, took 0.25–0.26 ms.
  Two launches also released both device references and opened another
  device on the existing adapter in 155.1 and 154.3 ms.
- The process recorded 8,244 reads (598,021 bytes) for each first
  open in that experiment and none for a live reacquisition. In one
  separate time series, 8,202 reads totaling 527,746 bytes occurred
  within 17.8 ms of a 237.6 ms first call. After release the same
  count fit in a 14.3 ms interval of a 211.1 ms call. The read burst
  alone cannot account for most of either interval.
- In a separate local diagnostic, a helper sampled its own opening
  thread with [process snapshots](https://learn.microsoft.com/en-us/windows/win32/api/processsnapshot/nf-processsnapshot-psscapturesnapshot)
  at roughly 2 ms intervals. Of 376 instruction pointers sampled
  entirely inside three creation calls, 186 were in `ntdll.dll`, 96
  in `imagehlp.dll`, 43 in `win32u.dll` and 32 in `nvwgf2umx.dll`.
  The instrumented calls took 257–264 ms. Of the 96 samples in
  `imagehlp.dll`, 92 were in the first 109 ms and preceded the read
  burst. Later, 52 samples in `ntdll.dll` resolved locally to
  `NtDeviceIoControlFile` at 142–209 ms, after at least 8,210 reads.
  These observations distinguish several intervals of work. They cannot
  assign exclusive CPU times to modules, identify a specific internal
  check or establish a driver fault.

The [earlier device-factory comparison](device-startup.md#local-investigation)
showed little benefit from moving factory acquisition. Four interleaved
rounds of selecting or hinting a particular logical processor also
gave inconsistent results across runs with competing CPU work. The
player leaves scheduling, validation and adapter choice intact. The
later measurements below use ordinary process scheduling.

After one primer for each adapter, the maintained lifetime test ran
six times per adapter in alternating fresh processes. Medians in ms
follow. Factory, selection, creation and thread CPU are included in or
overlap the same open. CPU time may round to zero for a short call.

| Adapter and state | Factory | Select | Create | Entire open | Opening thread CPU | Process reads |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Hardware first | 26.75 | 0.30 | 365.94 | 391.40 | 343.75 | 8,280 |
| Hardware held | 0.44 | 0.27 | 0.36 | 1.07 | 0.00 | 0 |
| Hardware released | 0.44 | 0.26 | 291.64 | 292.34 | 265.63 | 8,280 |
| WARP first | 25.73 | 0.29 | 20.44 | 46.63 | 46.88 | 8 |
| WARP held | 0.45 | 0.26 | 0.33 | 1.07 | 0.00 | 0 |
| WARP released | 0.49 | 0.25 | 10.73 | 11.45 | 15.63 | 8 |

Releasing the initial owners took another 30.29 ms on hardware and
3.77 ms on WARP. The machine was busy during this series. The first
hardware calls ranged from 315 to 413 ms. Compare lifetimes within
each run. These numbers and the earlier 184–190 ms observation are
from different load conditions. WARP uses a different implementation
and serves only as a diagnostic control.

Two more six-launch hardware runs illustrate host load sensitivity.
Creation took 279.87 → 0.33 → 219.01 ms in the next run. With lighter
competing work the same test executable measured **205.82 → 0.17 →
174.43 ms**. Its first platform open took 223.00 ms, with 15.86 ms in
factory creation, 0.16 ms in selection and about 211 ms of calling
thread CPU time for the whole open. Each hardware opener again saw
8,280 reads on first creation and reopening, with zero while held.

## Repeat on real captures

Use the [stage release settings and source inputs](warm-startup.md#reproduce-the-warm-comparison).
The baseline executables match the archived
[matched warm candidates](warm-startup.md#matched-stage-builds) by SHA-256.
The new builds add the device lifetime changes to `d4f2525`.
Use identical content and a fixed, previously used path for each
executable. Run one offscreen player at a time with normal scheduling.
Prime each condition once, then alternate the order for six pairs.
For `coverage` we also tested retaining the device through CPU comparison and ran
each permutation of the three builds once. Keep all trials. Allow
at least 1.8 seconds between conditions. Use a separate scratch
directory for the cached data of each executable.

Measure the time from process launch through exit, including
verification, file publication and teardown. The local Rust harness
polled for exit roughly every 3 ms. It summed wall and process CPU
time across consecutive individual launches and took the largest
observed process peak working set. For a set, record the same metrics
for one process. Check the PNG bytes or the three RGBA hashes and
compare the JSON reports for the same jobs. Exclude GPU timings and
the changing video memory usage, reservation and budget numbers.
Keep adapter identity, content, camera, simulation, image and warning
checks. In the grouped case compare each inner report.

### Existing coverage command

Use `taktvale-crossing coverage 70 --hearth --focus hearth --distance 4.8`.
It compares 720p at 1× and 4× with a single-sample 4K image.

| Six pairs | Wall ms | CPU ms | Peak MiB | Faster | Paired wall saving |
| --- | ---: | ---: | ---: | ---: | ---: |
| First trial | 1,635 → 885 | 1,422 → 766 | 211.5 → 214.2 | 6/6 | 45.4% |
| Repeat | 1,308 → 755 | 1,188 → 680 | 210.9 → 214.5 | 6/6 | 39.5% |
| Final build | 943 → 528 | 883 → 484 | 211.8 → 214.3 | 6/6 | 43.3% |

During the first trial, keeping the device through the CPU comparison
took 927 ms and peaked at 234.6 MiB. Releasing it after the last
capture saved a paired median 20.8 MiB versus that variant. The final
build has the same coverage code, with a clearer error for unsupported
group options. All measured variants agreed on each view and the
comparison report.

### Grouping four captures

For the following rows use **the same candidate executable** for both
conditions. Supply a new destination for each job.

- Bellback and Emberford use the cooked Dusk and long trip inputs. Request
  `shot flare`, `zones flare`, `hud 900` and `controls 3500` in order.
- Ridgewater uses `preview` on the river bank recording and brief
  with the first 1, 3, 7 and 12 steps from
  [the field trip](../viewer/ridgewater/examples/field-trip.json).
- Timber Crossing uses `shot` with `--size hd --samples 4`. Pass
  Cedar 60, Hearth 68, Cedar 72 and Hearth 74, focusing on the
  camp, fox, depot and camp respectively.

| Four independent inputs or views | Wall ms | CPU ms | Peak MiB | Faster | Paired wall saving |
| --- | ---: | ---: | ---: | ---: | ---: |
| Bellback and Emberford | 2,343 → 1,487 | 2,359 → 1,523 | 168.8 → 264.6 | 6/6 | 36.4% |
| Ridgewater | 2,295 → 1,661 | 2,414 → 1,633 | 223.4 → 248.1 | 6/6 | 25.2% |
| Timber Crossing | 1,849 → 1,148 | 1,828 → 1,070 | 122.7 → 170.2 | 6/6 | 38.8% |

Values are medians. The last column takes the median of the six
fractional savings computed within each pair. All 72 paired images
and their normalized reports agreed. The first `create_us` in each
set still took a median 204.2, 222.9 and 205.7 ms respectively.
Grouping also avoids process startup and exit, so the overall savings
include these costs.
System CPU utilization during the final comparison ranged from
18% to 57%. Repeat on the target machine before projecting savings.
These tests do not measure interactive frame rate, energy use,
a cold driver install or other adapters.

### Working set trade-off

Use separate invocations when peak host memory matters. In two additional
runs we repeated the four Bellback and Emberford jobs four times per
process, stopping at the 16-job limit. The images and stable reports
matched across repetitions. At successive groups of four, the process
peak working set was 260, 356, 356 and 370 MiB in one run and 261,
351, 387 and 412 MiB in the other. We sampled the high-water mark
when each output file appeared. Comparing the fourth and sixteenth
jobs, local video memory usage rose from 123.57 to 123.80 MiB and
124.57 to 124.80 MiB respectively. Memory use depends on the adapter,
scenes and resolutions. The process exits after the last job.

## Single-capture scheduling

Separate prototype builds showed small, variable gains when we started
the device during verification. In two six-pair trials, a Bellback
`shot flare` was faster 4/6 and 3/6 times and Emberford `shot 900` was
faster 5/6 and 3/6 times. Some launches saw over 90% system CPU use.
Admitting each pair only after two consecutive 900 ms samples at or
below 45% improved Bellback's counts to 5/6 and 6/6. Emberford improved
in 4/6 and 3/6. Other work can still start during an admitted trial.

We then switched schedules inside one temporary build at one path.
The player either opened the device after preparing the scene or
started it during replay verification and prepared the terrain before
joining the worker. Use the cooked inputs above except for the default
court. Each condition had one primer. We alternated order in fresh
processes with at least 1.9 seconds between launches.

| Command | Wall ms | CPU ms | Faster | Paired wall saving |
| --- | ---: | ---: | ---: | ---: |
| Bellback | 733.8 → 697.8 | 742.2 → 695.3 | 6/10 | 7.0% |
| Bellback repeat | 547.1 → 517.5 | 531.3 → 531.3 | 5/8 | 5.4% |
| Default Bellback, `zones flare` | 539.3 → 501.6 | 531.3 → 531.3 | 7/8 | 7.9% |
| Emberford | 675.7 → 602.3 | 664.1 → 656.3 | 6/8 | 6.4% |
| Emberford repeat | 775.8 → 856.3 | 804.7 → 890.6 | 3/8 | -11.0% |

The court cases improved in 18 of 26 pairs, so we tested a build
limited to direct court stills. The Emberford repeat regressed. On
the earlier prototype, a `--project` launch saved 0.9 ms at the median
and a new campaign on the `wharf` route improved only three times in
six pairs.

The final check compared two release builds in alternating order.
With the cooked Bellback shot, the earlier open won 4/8 pairs,
with 1.2% median paired wall savings. Median wall time was 608 ms on demand
and 703 ms with the earlier open. Median system CPU utilization differed between
the two conditions (39.5% and 52.5%). With default `zones flare`,
the earlier open won 6/8 pairs, with 13.3% median paired savings,
but both conditions saw 99.5% median system CPU utilization. These
results are too sensitive to contention to justify the extra worker
or opening a device before rejecting an invalid recording. Single
captures retain their original scheduling. No test switch ships.

## Recheck outputs

Run these Windows x64 hardware tests individually. The first two
compare independent commands with a group, including changes of trip
or camera. The third also fails the second job on an existing file,
checks that the first completed and confirms that the old file survived.

```text
cargo test --frozen --release --manifest-path viewer/bellback/Cargo.toml --bin taktvale-bellback tests::cooked::captures_match_independent_trip_views -- --exact --ignored
cargo test --frozen --release --manifest-path viewer/ridgewater/Cargo.toml --test session captures_match_fresh_previews_across_a_camera_change -- --exact --ignored
cargo test --frozen --release --manifest-path viewer/timber-crossing/Cargo.toml --test project captures_reopen_each_guide_and_never_overwrite_a_file -- --exact --ignored
```

The local checks also compared a new project, a campaign, a
three-frame clip and two Ridgewater albums against the baseline.
All PNGs matched, and both albums passed `audit`.
