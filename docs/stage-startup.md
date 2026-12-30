# First frame on the native stage

A player on the [native stage](native-stage.md) can start creating the
device while the CPU prepares the scene. This shortens the wait before
drawing. The adapter policy stays the same.
The measurements below include players that [ADR 0005](adr/0005-retire-old-renderers-and-samples.md)
removed. Only the Alder Reach rows can be repeated in this revision.

## Who opens the device

[Alder Reach](alder-player.md) replays the selected inputs and builds
terrain, fixtures and actor art while a worker opens the device. This covers
local play, demo, smoke, record, capture and named shots from a plan.

One [worker](../rhi/d3d12/src/stage.rs) opens the platform. The caller
joins it before creating a window or event loop and hands the result to
the first stage only. A [window queue worker](first-device.md#a-single-launch)
can create the first raw command queue during window setup. The caller owns
the window, queue state, command recording, presentation and drawing.
A separate landscape copy
can fill large staging buffers during queue and target setup. Check
`render.landscape_worker` for that decision. Later stages open on demand.

A single available logical processor, a thread launch failure, software
rendering or validation keeps device selection on the caller. This
An early open
can run during CPU work which later fails. Dropping the request joins
the worker. A failed open on a valid path is reported once. No extra
attempt picks a different adapter.

CPU-only commands stay CPU-only. These changes exclude networked play
and Alder Reach's persistent world tools.

## Compare schedules

Build the release player on Windows x64 as described in its guide. With
the executable on the path, run the following from the repository root.

```powershell
foreach ($mode in 'present', 'frame') {
    taktvale-alder startup $mode --late-device --hearthstead
    taktvale-alder startup $mode --hearthstead
}
```

The control `--late-device` goes immediately after the endpoint. It keeps
the same pipeline settings. The probe does not publish a journal, take
or image.
Both endpoints draw a fixed opening view without advancing the simulation.

Each invocation prints one JSON object. Compare the following fields.

- Require matching `state`, `size`, adapter LUID, driver, stage sample
  count and pipeline thread count. Check `render.device_attempts`,
  `render.early_device` and `render.warnings`. The control always reports
  a late open. A default run can also take that path on a limited host.
- `frame` waits for a synchronous readback. Compare
  `render.rgba_sha256` at the same scene and boundary. `present` creates
  an inactive, hidden window. Require `render.present` to be `submitted`
  for a timing comparison. Record occlusion separately. The time to
  actual display on a monitor is unmeasured.
- `render.us.through_first_frame` starts at probe parsing and ends at
  readback or return from Present. It includes input loading after
  parsing starts. It excludes process launch, global flag handling,
  hashing the image, serializing the report and shutting down.
- `pre_window` includes the join for an early open. `window` covers the
  event loop and window setup for presentation. `platform_start` is an
  offset from the start. `platform` measures the open including
  `dxgi_factory`, `adapter_selection` and `d3d12_create_device`.
  `platform_wait` measures joining the worker or the whole on-demand
  open. These intervals overlap. Subtracting the wait from platform
  time is an estimate of work hidden by the schedule, with thread
  overhead included in the wait.
- `render.queue_worker` indicates whether the first direct queue was
  created on another thread. `create_command_queue` times the call.
  `queue_wait` covers the join or the whole call on the serial path.
  Neither timer includes attaching fences or recording commands.
- `resources` covers the queue wait, queue state, output, targets and initial mesh recording.
  `pipelines` includes the root signature and ends when the last pipeline
  finishes. `pipeline_wait` times the final join or all pipeline work in
  serial mode. Resource recording can overlap the scene pipeline. To keep
  queue creation on the caller when comparing device schedules, set
  `TAKTVALE_PIPELINE_THREADS=3` for both runs. A cap of `1` keeps pipeline
  work and the initial landscape copy on the caller as well.
  Check [stage pipeline reuse](stage-pipelines.md#which-wait-grew)
  for the scene and caller intervals. Record `render.pipeline_cache`
  and keep the library condition fixed when comparing schedules.

## Local startup measurements

The three release players used the changes on top of `8b0a216` with
the pinned toolchain, static CRT and eight release code generation units.
The machine ran Windows x64 build 26300, a Core i5-13500 with 20 logical
processors and an RTX 4070 Ti with driver 32.0.16.2147. The commands
above used 1280 × 720 and four samples, with validation off.

Use one executable per game at a fixed path and start a new process
each time. Leave the OS and driver caches intact. Warm both schedules
once per case, then rotate the six cases between rounds and alternate
which schedule runs first. The initial six pairs per case all appear
below. The small difference for Timber Crossing prompted another six
pairs per endpoint with that player alone, pooled with the first six.
That repeat favored the worker for five of six readbacks and all six
submissions. CPU and process checks at the boundaries cannot rule out
other activity within a run.

The arrows compare on-demand and early medians in milliseconds.
Savings are the median of the percentage saved in each pair. The last
two columns are median paired changes (early minus on demand) for the
entire process. CPU time includes every thread and was quantized to
15.625 ms. Peak working set was polled at 40 ms intervals, so the last
part of a run can be missed. These are coarse cost checks.

| Player | Endpoint | Through first frame (ms) | Paired saving | Faster | Caller wait (ms) | CPU Δ (ms) | Peak Δ (MiB) |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Alder Reach | frame | 416.7 → 292.1 | 28.98% | 6/6 | 201.9 → 77.3 | +7.8 | +0.5 |
| Alder Reach | present | 435.1 → 307.9 | 30.94% | 6/6 | 205.5 → 77.0 | −7.8 | +0.2 |
| Timber Crossing | frame | 245.2 → 238.6 | 3.01% | 9/12 | 194.0 → 185.2 | +7.8 | −1.1 |
| Timber Crossing | present | 266.5 → 259.3 | 4.24% | 11/12 | 190.9 → 184.5 | −23.4 | +0.9 |
| Ridgewater | frame | 315.5 → 260.9 | 16.74% | 6/6 | 196.5 → 144.5 | −7.8 | +0.3 |
| Ridgewater | present | 336.6 → 285.5 | 17.94% | 6/6 | 198.0 → 146.9 | 0.0 | +0.5 |

Each player produced one state across both endpoints and one RGBA
digest across all readbacks. Every hidden submission succeeded.
All 96 timed launches used the same adapter, a single device attempt
and one pipeline thread. Across conditions, median D3D12 device
creation took 179–193 ms, factory creation 12–16 ms and adapter
selection under 0.2 ms. The worker hides part of device creation.
The duration of the driver call itself varied in both directions.

A separate hidden Present check on the same PC restricted each process
to two logical processors (mask `0x5`), with one warm-up pair per game.
All twelve timed pairs improved. Four-pair medians were 408.2 → 299.6 ms
for Alder Reach, 319.6 → 272.5 ms for Ridgewater and 256.8 → 249.3 ms
for Timber Crossing. This exercises the smallest worker budget on
one machine. It does not model other CPU architectures.

The settlement and district have substantially more work to overlap
than the crossing. The latter hid about 11 ms in the median launch.
Four of its 24 pairs were slower with the worker. Keep the on-demand
control to reassess on a different CPU or driver. These runs do not
measure power, uncached launch, interactive frame rate or input latency.

## Verification

The release binaries built from `44da7c9` and the modified players
on `8b0a216` produced byte-identical PNGs for a resumed Ridgewater
preview, both Hearthstead dusk shots after 83 inputs (tick 600) and
the Cedar shot at turn 58. The session reports and settlement state
matched. Short hidden smoke runs submitted 13, 9 and 10 frames,
respectively, without occlusion.

A rebuild on `3b5365b` reproduced those four PNGs and the state reports
from `44da7c9`. One more pair per stage player and endpoint matched the
earlier adapter, settings, device attempt count, state and all readback
digests. Another build was running, so the twelve launches are excluded
from the timing table.

Separate affinity checks used the resumed camera, a Lean fair at dusk
and a single-sample Hearth view at turn 70 with seat 2. With one logical
processor each default launch selected on-demand setup. With two, each
used one early device. A software adapter and debug validation were
checked separately in Timber Crossing. Both stayed on demand. All eight
controls matched the corresponding opening state and RGBA digest.

To run the hardware check from the repository root, use the same
toolchain and shader compiler as for the player.

```powershell
cargo test --release --locked --manifest-path viewer/alder-reach/Cargo.toml --test hearthstead -- --ignored startup_
```
