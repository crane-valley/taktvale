# First frame in native 3D players

[Opening a device for Bellback and Emberford](device-startup.md) also
works for three other players using the [native stage](native-stage.md).
The device still uses the same adapter policy. Starting its creation
while the CPU prepares the scene can shorten the wait before drawing.
See [first launches](cold-startup.md) for pipeline, mesh and texture
scheduling after the device opens.

## Who opens the device

| Player | Local work while the worker opens the device | Consumers |
| --- | --- | --- |
| [Ridgewater](ridgewater-viewfinder.md) | Load actor art and build the first camera district after checking the recording, brief and any resumed actions. | Local viewfinder, preview and photo shoots. |
| [Alder Reach](alder-direct.md) | Replay the selected inputs and build terrain, fixtures and actor art. | Local play, demo, smoke, record, capture and named shots from a plan. |
| [Timber Crossing](timber-crossing.md) | Open the selected session, build the landscape and load the actor book. | Local play, smoke and a single shot. |

One [worker](../rhi/d3d12/src/stage.rs) opens the platform. The caller
joins it before creating a window or event loop and hands the result to
the first stage only. A [window queue worker](first-device.md#a-single-launch)
can create the first raw command queue during window setup. The caller owns
the window, queue state, command recording, presentation and drawing.
A separate [landscape copy](warm-startup.md)
can fill large staging buffers during queue and target setup. Check
`render.landscape_worker` for that decision. Later stages open on demand.
Ridgewater checks the prepared district against the camera and can still
change districts after opening. Its viewfinder open timer excludes the
work done before window creation.

A single available logical processor, a thread launch failure, software
rendering or validation keeps device selection on the caller. This
includes the Ridgewater smoke tour with the debug layer. An early open
can run during CPU work which later fails. Dropping the request joins
the worker. A failed open on a valid path is reported once. No extra
attempt picks a different adapter.

CPU-only commands stay CPU-only. These changes exclude networked play,
Alder Reach's persistent world tools, Timber Crossing's profiling and
multi-view commands and the portable reference viewer. Lotus Crossing
and Lantern Tor have no native stage device to start here. Fir Creek
has a separate [budget and probe](#fir-creek-and-the-layout-budget).

## Compare schedules

Build the release players on Windows x64 as described in the individual
guides. With the executables on the path, run the following from the
repository root. Choose a new file for the Ridgewater reference.

```powershell
$views = 'viewer/ridgewater/examples'
taktvale-ridgewater reference action/examples/ridgewater.json 0 0 205 dusk.rwv
foreach ($mode in 'present', 'frame') {
    taktvale-ridgewater startup $mode --late-device dusk.rwv "$views/river-bank.json"
    taktvale-ridgewater startup $mode dusk.rwv "$views/river-bank.json"
    taktvale-alder startup $mode --late-device --hearthstead
    taktvale-alder startup $mode --hearthstead
    taktvale-crossing startup $mode --late-device --cedar --size hd --samples 4
    taktvale-crossing startup $mode --cedar --size hd --samples 4
}
```

The control `--late-device` goes immediately after the endpoint. It keeps
the same pipeline settings. The probe does not publish a journal, take
or image. To check a resumed Ridgewater camera, replace the brief with
`"$views/three-moments.json" --resume "$views/field-trip.json"`.
Both endpoints draw a fixed opening view without advancing the simulation.
Timber Crossing uses the paused overlay as in a single shot, accepts local
play settings including `--start` and `--seat`, and rejects `--save`.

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
from the timing table. The Fir Creek release executable was byte-identical
to the one used for the eleven dispatch checks below.

Separate affinity checks used the resumed camera, a Lean fair at dusk
and a single-sample Hearth view at turn 70 with seat 2. With one logical
processor each default launch selected on-demand setup. With two, each
used one early device. A software adapter and debug validation were
checked separately in Timber Crossing. Both stayed on demand. All eight
controls matched the corresponding opening state and RGBA digest.

To run the hardware checks from the repository root, use the same
toolchain and shader compiler as for the players. Set
`TAKTVALE_TEST_FIR_CREEK_PACK` to the source pack before the last command.

```powershell
cargo test --release --locked --manifest-path viewer/ridgewater/Cargo.toml --test session -- --ignored startup_
cargo test --release --locked --manifest-path viewer/alder-reach/Cargo.toml --test hearthstead -- --ignored startup_
cargo test --release --locked --manifest-path viewer/timber-crossing/Cargo.toml --test project -- --ignored startup_
cargo test --release --locked --manifest-path viewer/fir-creek/Cargo.toml --test player -- --ignored startup_
```

## Fir Creek and the layout budget

Fir Creek already has its own device worker. The forest path joins it
at the first upload, independently of the stage probes above. A source
scene on the native backend now qualifies with eight available logical
processors. A [cooked site](forest-cook.md) still needs twelve. The
budget respects process affinity. Reference rendering, validation and
CPU inspection do not use this worker.

Run the [startup command](forest-cook.md#reproduce-the-comparison)
twice in separate processes with the same pack, camera, quality and
effects. Insert `--late-device`
immediately after `startup` on the native backend for the control.
Compare `elapsed_ns.through_first_frame` through the first completed
offscreen frame, including scene input. Under `material_load`,
`device_worker_ns` measures the worker's platform open or is null for
on-demand setup. `device_open_ns` measures caller time acquiring the
device and upload queue, including any remaining wait. Do not add the
two overlapping intervals. Reference rendering reports a null
`material_load`. Typical source commands from a kit directory are

```powershell
$scene = '--quality', 'full', '--effects', 'fire.json', 'creek', '--backend', 'native', '--scene', 'scene.json', '--size', 'hd'
.\taktvale-fir-creek.exe @scene startup --late-device fir-creek.tvf
.\taktvale-fir-creek.exe @scene startup fir-creek.tvf
```

The selection trial used one experimental player with the
previous twelve-processor gate and a local override to force a worker
below it. Both schedules used the same executable. Run order alternated
between pairs at 1280 × 720 with matching shader, scene, directory,
draw counts, mesh transfers and warm pipeline library hits (22 Full,
20 Lean). No system or driver cache was cleared. The source case used
a compressed TVFIR002 pack and a JSON scene. The cooked case used a
TVFIR003 pack and its bound site. Compare within a row. Source and
cooked products are different inputs.

| Input | Affinity mask | Logical CPUs | Quality | On demand → worker (ms) | Median paired saving | Faster |
| --- | --- | ---: | --- | ---: | ---: | ---: |
| Source | `0x00ff` | 8 | Full | 562.7 → 534.0 | 5.72% | 4/4 |
| Source | `0x00ff` | 8 | Lean | 508.8 → 480.5 | 6.23% | 4/4 |
| Source | `0x3555` | 8 | Full | 553.5 → 527.3 | 4.79% | 4/4 |
| Source | `0x3555` | 8 | Lean | 482.9 → 468.5 | 4.32% | 4/4 |
| Source | `0x0055` | 4 | Full | 687.0 → 649.1 | 5.26% | 4/4 |
| Source | `0x0055` | 4 | Lean | 617.2 → 606.2 | 1.59% | 2/4 |
| Cooked | `0x00ff` | 8 | Full | 511.9 → 509.6 | 0.08% | 3/5 |
| Cooked | `0x00ff` | 8 | Lean | 449.4 → 440.8 | 1.07% | 5/5 |

The eight-processor source trials had roughly 34 ms of site work to
overlap. A cooked site had about 2 ms. The smaller gains on cooked
inputs and variable Lean results at four processors do not justify a
broader change. Runs at eight used two CPU placements on one chip.
The new 9–11 policy interpolates between that result and the previous
threshold of twelve. We did not run a controlled latency comparison at
those intervening budgets or on a physical eight-processor machine.

The production build also ran eleven control/default pairs. For source
Full, device setup stayed on demand at seven and used a worker at each
budget from eight through twelve. Cooked Full stayed on demand at eight
and eleven and used a worker at twelve. Both Lean paths were checked at
eight. Scene and renderer identity, placement counts, streaming and
direct upload summaries matched within every pair. These were dispatch
checks during other work. In particular, they do not establish a speed
gain at nine through eleven.

At tick 466 on the warm walk graph, two 720p comparisons across the
seven/eight boundary differed by 1 and 2 pixels in Full and 11 and 6
in Lean with standard particle blending. Repeated launches at the same
budget differed by 0–9 pixels. With eight CPUs fixed and only the
experimental schedule changed, the counts were 8 Full and 7 Lean.
Every difference was one code in one 8-bit color channel. Alpha matched.
All four comparisons with `--particle-blend split` were pixel-identical.
This checks a single view and leaves the default blend policy unchanged.
