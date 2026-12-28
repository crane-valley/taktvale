# First frame of a verified expedition

Use the same recording and view that the player opens. The following commands run
inside the Windows [cooked kits](cooked-views.md) with PowerShell. The probes
create no saves. In the Bellback kit, `dusk` starts at the court. Select
`$trip.views.trail` and `trail.tvv` to start the same trip on the road.

```powershell
$kit = Get-Content -Raw kit.json | ConvertFrom-Json
$trip = $kit.bellback
$view = $trip.views.dusk
$inputs = @('--view', 'dusk.tvv', $view.file_blake3_256,
            '--cooked', 'journey.tvx', $trip.file_blake3_256)
.\taktvale-bellback.exe @inputs startup cpu
.\taktvale-bellback.exe @inputs startup frame --serial
.\taktvale-bellback.exe @inputs startup frame
.\taktvale-bellback.exe @inputs startup present
```

For the longer Emberford recording, use its own kit.

```powershell
$kit = Get-Content -Raw kit.json | ConvertFrom-Json
$trip = $kit.expedition
$inputs = @('--view', 'scene.tvv', $trip.view.file_blake3_256,
            '--cooked', 'journey.tvx', $trip.file_blake3_256)
.\taktvale-bellback.exe @inputs startup cpu
.\taktvale-bellback.exe @inputs startup present --serial
.\taktvale-bellback.exe @inputs startup present --late-device
.\taktvale-bellback.exe @inputs startup present
```

## Measurement boundaries

- `startup cpu` also runs on a headless development host. Use the same
  `--save`, `--brief`, `--cooked`, `--scene`, `--view` and wind options as
  `watch`. A plain invocation uses the built-in brief. This probe covers an
  individual trip, without campaign or project setup.
- `cpu_us` splits argument and view loading, source I/O and full replay,
  landmark checks and rig construction, playback creation and seek, and the
  first camera and actor data. `through_image` ends before creating the static
  landscape or submitting any GPU work. The first interval includes launching
  the device worker when enabled. `take` identifies the verified
  recording. `state` and `trace` refer to the opening boundary.
- Windows x64 `startup frame` adds a D3D12 offscreen frame at the requested
  size and sample count. It reports the pixel SHA-256 and GPU counters.
  `render.us.through_first_frame` ends with synchronous readback. Compare
  pixels on the same adapter and driver.
- Windows x64 `startup present` creates one inactive, invisible window and
  submits the opening replay frame with the same overlay policy. The timer
  ends when Present returns. Distinguish `submitted` and `occluded`. This
  measures neither completion on the GPU nor time to visible scan-out.
- All modes start in the command runner, after collecting the OS arguments. They
  exclude OS process launch, output hashing, diagnostic queries, report
  serialization and teardown. The live clock stays stopped at the opening
  boundary. `render.us.before_setup` ends when the player starts building
  the stage. It includes `pre_window` (early landscape and device join, if
  enabled) and `window` (event loop and window creation for Present).
  `setup` runs from that boundary through attachment of the rig. `draw`
  includes HUD construction. Use `through_first_frame` for comparisons.
- Alternate the order of paired runs. Keep the inputs, adapter, driver,
  resolution and sampling fixed. Warm each executable and output mode
  separately for a warm comparison. Report launch order and cache state
  when measuring first-use costs.

## Work removed

For local movement [the solver](../physics/compound/src/world/walk.rs)
validates the swept bounds before looking for blockers. It constructs the
general convex sweep only as needed. A vertical capsule moving horizontally
or vertically against a sphere or level capsule has independent height and
horizontal distances. The strict test compares integer products, including
the height gap, and keeps tangency passable. The span and overlap checks
bound differences to two regions. Products of squared terms widen to
128 bits. Other shapes continue to use the convex solver. The prefix
search only needs one blocker until the first blocked prefix is known.
It collects every key in stable order at that prefix. The public contact
query still computes full distances.

An authored guide [resolves its cues](../action/src/frontier/compose.rs),
then replays the compiled mission. This replay checks the decoded trial
inputs against the ordinary guide, builds a private shot index and compares
the completed command lanes, tick, state and trace before returning the
index. This removes a third simulation of the same generated commands.
Every external save and binary trip still goes through full verification,
including journeys with a world anchor.

The [native stage](../rhi/d3d12/src/stage.rs) supports starting one hardware
device while the player verifies a trip. The player uses this path for
`watch`, `play` and the automatic frame and presentation probes with an
individual trip. After reading the view and wind, the player gives a
[worker](../rhi/d3d12/src/startup.rs) the adapter and validation policy only.
The caller verifies the recording, seeks, generates the landscape and joins
the worker **before** creating the event loop or window. It consumes the
device once. Queue, window, surface, uploads and submissions stay on the
caller. A failure in the trip or scene joins the worker on the way out
and preserves the input error. No scene bytes reach a device on that path.

The [startup budget](../rhi/d3d12/src/startup.rs) accounts for process
affinity. A single available processor keeps setup serial. If the device
thread cannot start, the player opens the device on demand. On this path
a [scoped worker](https://doc.rust-lang.org/std/thread/struct.Builder.html#method.spawn_scoped)
can still build the landscape concurrently. With three available
processors a second thread can build the
[painted pipeline](../rhi/d3d12/src/stage/pipeline.rs) alongside shadows,
particles, overlays and resolve. This [independent pipeline work](https://developer.nvidia.com/blog/advanced-api-performance-pipeline-state-objects/)
uses the shared device and root signature without recording commands.
Validation and WARP keep pipeline creation serial. On the early path the
caller can record the ready landscape during the scene compile. See
[first launches](cold-startup.md) for the other stages and the separate
forest policy.

- `--late-device` selects the previous order for one probe. It keeps the
  usual landscape and pipeline workers and opens the device at stage setup.
  `--serial` also disables those workers. The switches are mutually exclusive.
  For pipeline testing, set `TAKTVALE_PIPELINE_THREADS=1` in the player process.
- `render.early_device` reports use of the early device. `render.parallel`
  reports parallel device and landscape preparation in either order.
  `render.pipeline_threads` includes the caller. `render.device_attempts`
  counts actual device creation calls, including rejected adapters.
- `render.us.platform_start` is relative to command entry. `platform` covers
  `validation`, `dxgi_factory`, `adapter_selection` and `d3d12_create_device`.
  Selection includes enumeration and software filtering. Creation is
  cumulative over all attempts. `platform_wait` measures the caller's
  join or the entire synchronous open.
- With the early device, `environment` and `platform_wait` fall inside
  `pre_window`, and `platform` can overlap replay and terrain generation.
  Otherwise `environment` falls inside `setup` and `platform` inside
  `device_and_stage`. `pipelines` covers the root signature and pipeline
  states within `device_and_stage`. `resources` includes recording any
  initial landscape. `pipeline_wait` measures joining the scene worker or
  all pipeline work on the serial path. These counters overlap. The separate
  `upload` interval covers a deferred landscape replacement and release of
  the CPU mesh. An early landscape needs only the release there.

The game rules and the journal, trip, view and wire formats are unchanged.
The earlier movement optimization added an [action build input](../action/build.rs)
and changed the build source ID. The device scheduling change leaves the
action inputs intact. [Region quorum peers](../action/src/frontier/world/handoff/quorum/network.rs)
continue to require identical source IDs. Check that ID separately before
deploying to a cluster.

## Replay measurements

On Windows x64, a Core i5-13500 ran release builds using the pinned Rust
toolchain, the kit target flags and eight codegen units. The control used
`280229a` with the startup counters, serial landscape loading and the
original replay and pipeline code. The build checks in `924f041`
did not change those inputs. Each pair used fresh processes, alternating
run order after one warm-up per path. File and OS caches stayed intact.
The first two rows compare the same cooked trips and views in separate
directories, using the kit filename on both sides. The third uses the
editable Cold Signal brief with the Dusk JSON in an earlier CPU-only run.
Times are medians of `cpu_us.source_and_replay`, including file access,
reconstruction of all four lanes and indexing the verified replay.

| Input | Commands per seat | Before (ms) | After (ms) | Faster pairs |
| --- | ---: | ---: | ---: | ---: |
| Bellback, Dusk | 1,624 | 12.00 | 9.02 | 10/10 |
| Emberford, Trail | 3,518 | 60.34 | 26.19 | 10/10 |
| Cold Signal brief, Dusk | 1,624 | 21.52 | 10.16 | 8/8 |

The CPU-only probes also ran before the pipeline changes, at different
paths and under different system load. Medians for the two cooked trips
were 7.95 → 5.22 ms and 34.56 → 16.90 ms, respectively, faster in all ten
pairs apiece. Compare values within a run. The absolute time varies with
system load.

To localize the work, decode one set of commands with `Save::at`, start a
new [journal](../action/src/frontier/journal.rs) and time `Journal::step`
between consecutive boundaries. Require the complete resulting save to
equal the input. Use six alternating pairs of processes, each with one
warm-up and eleven measured passes. Take the median within each process,
then the median of those six values. This diagnostic excludes command
decoding and display indexing. It uses the pre-change solver in `1c4b615`
and the new one on the same kit recordings.

| Region of the replay | Boundary range | Before (ms) | After (ms) |
| --- | --- | ---: | ---: |
| Short journey to court | 0–901 | 1.75 | 1.75 |
| Short encounter through defeat | 901–1,258 | 3.25 | 1.60 |
| Full journey to court | 0–901 | 1.76 | 1.76 |
| Full encounter through defeat | 901–3,152 | 27.65 | 12.04 |

The encounter took less time in all six pairs on both trips. Movement
through the compound guardian mattered more than the bytes in the
[view file](cooked-views.md). Process launch and graphics setup are
outside these replay timings.

For an equivalent serial control in a scratch tree, use
`280229a` for `physics/compound`, `action` and the player's
`take.rs`. Keep the probes and the shared stage code from this revision.
Pass `--serial` to the frame and presentation probes. This also permits
repeating the comparison with the newer device and pipeline timers.
For a comparison within one build, `--serial` only isolates the graphics
workers. It keeps the same movement and guide implementation.

## Graphics measurements

The following measurements predate early device opening. See [device
startup](device-startup.md) for the isolated comparison.

The same PC used a GeForce RTX 4070 Ti with driver 32.0.16.2147,
1280 × 720 and four samples per pixel. Each pair ran the same camera,
wind, geometry and shaders. The probes kept driver and OS caches enabled.
The machine ran other workloads. Treat these as paired local observations.

### Warm starts

Use separate directories with the same player filename, inputs and
working directory. Run the older instrumented player with `--serial`
and the new player with its default settings. Warm both paths once per
mode and view. Alternate order across eight measured pairs, starting with
the new player. All presentation runs returned `submitted`. Both players
produced the same pixel hash on every readback for each view. Values are
medians. Peak working set was sampled every 40 ms.

| Trip and view | Endpoint | Before (ms) | After (ms) | Faster pairs | Peak working set (MiB) |
| --- | --- | ---: | ---: | ---: | ---: |
| Bellback, Dusk | Readback | 386.1 | 329.5 | 6/8 | 118.6 → 119.2 |
| Bellback, Trail | Readback | 429.9 | 357.2 | 7/8 | 167.6 → 168.1 |
| Emberford, Trail | Readback | 423.7 | 343.1 | 6/8 | 167.6 → 168.0 |
| Bellback, Dusk | Present | 561.8 | 524.2 | 7/8 | 124.2 → 124.8 |
| Emberford, Trail | Present | 623.9 | 579.7 | 8/8 | 173.2 → 173.8 |

The D3D12 platform still dominated the wait. Its median on the new
player was 413 ms for Dusk and 432 ms for the long trip in the hidden
window. Pipeline creation took about 5 ms in each case. The player built
the landscapes in 21 and 72 ms respectively while the device opened.
Median process CPU time including shutdown was 625 → 602 ms for Dusk
and 695 → 711 ms for the long trip. Elapsed time alone cannot establish
an energy saving.

Keep slow runs. One Emberford readback took 1,052 ms, of which 911 ms
was platform initialization. One Dusk presentation took 759 ms, with
623 ms in platform initialization. These runs support a comparison of
typical startup on this PC. They do not determine worst-case latency.

### Pipeline work

Separate the first run under a new executable name from restarting at the
same location. Copy the same binary to two new filenames per pair. Leave
the landscape worker enabled for both processes. Limit pipeline creation
to one thread for one copy and leave the other at the default. Verify one
and two threads respectively in the report. Reverse the order on the next
pair. This exercises path-sensitive driver work with an existing machine
cache. A freshly installed driver could behave differently.

With the full Emberford trip, six pairs of `startup frame` runs on new
paths gave 159.92 → 116.27 ms for pipeline preparation, faster in all six.
Through readback the medians were 517.77 → 453.01 ms, faster in five
pairs. Platform initialization varied independently. The median paired
end-to-end reduction was 5.1%. Median sampled peak working set grew by
about 3.4 MiB (40 ms polling). On six pairs of warm Dusk restarts, pipeline
preparation was 2.52 → 2.65 ms and the parallel version was faster twice.
The default targets first use. There is no evidence here that an extra
pipeline thread helps a warm start.

### Executable paths and memory

An exploratory run under different executable names suggested a large
working set increase. Changing the directory and filename of the same
control binary reproduced it. For Emberford with serial preparation,
median peak working set was 127.7 MiB at one path and 167.6 MiB at the
other (three warm pairs, 40 ms polling). In a separate five-pair control
using the same new executable at a fixed path with one pipeline thread,
enabling landscape overlap changed that figure by 0.2 MiB. The cause of
the path-dependent difference has not been established.

## Correctness checks

- Compare optimized movement with the general convex test in
  [the movement tests](../physics/compound/src/world/walk.rs). Cases
  include 6,000 generated sweeps, negative and extreme world positions,
  crossing segments, strict tangency, degenerate segments and invalid
  spans. Run the [contract tests](../physics/compound/tests/contract.rs)
  to check the complete blocking set.
- Compare the generated guide index against independent replay of the
  saved commands, including every event. Test a changed final trace, a
  wrong product identity and a placed prefix spanning the 32-bit clock.
- For both kit recordings, reconstruct the trip in a fresh `Journal`.
  Start with the state digest and trace at boundary zero. Decode each
  seat with `Save::at`, call `Journal::inspect`, then record the boundary,
  state digest, trace, commands, events and hit checks. The 1,624-step
  and 3,518-step logs matched byte for byte between the original and
  changed release builds on Windows and Linux. The final saves matched
  their original recordings. These are fixture tests, with no change to
  the scope of the formal proofs.
- With the two kit recordings, compare `plan` on all five views, then
  `inspect` at the following boundaries. Each platform kept every
  pre-change report byte for byte. Windows and Linux agreed on the
  complete plans, command and event data, state, trace and combat checks.
  Presentation floats and hashes of joint buffers already differed
  across platforms. Compare these within the same target.
- Compare the original player from `1c4b615` without instrumentation and
  the new kit player on the same adapter. PNG bytes and non-renderer
  report fields matched for Dusk shots 901 and 965, Fighters 1,024,
  Guardian 1,258, Emberford 3,152 and both Trail and Emberford HUDs at
  boundary zero. Both versions reported zero warnings.
- On Windows, limit only the new process to one, two or three logical CPUs.
  On the test PC this yielded serial preparation, landscape overlap only,
  then landscape overlap plus two pipeline threads. The three Dusk images
  matched.

| View | Inspect boundaries |
| --- | --- |
| Bellback Dusk | 901, 964, 965, 1,020, 1,258, 1,357 |
| Bellback Trail | 0, 300, 900, 1,358, 1,624 |
| Fighters | 1,024 |
| Guardian | 1,258 |
| Emberford | 0, 900, 901, 1,200, 3,152, 3,252, 3,518 |

On a Windows development machine with DXC and a D3D12 device, compare
serial and automatic preparation directly in one test process.

```powershell
cargo test --frozen --release --manifest-path viewer/bellback/Cargo.toml --bin taktvale-bellback tests::cooked::opening_a_frame_matches_serial_preparation -- --ignored --exact --test-threads=1
```
