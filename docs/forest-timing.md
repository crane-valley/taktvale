# Fir Creek frame timing

Start with the [forest build and data](fir-creek.md#start). A 240 Hz
display has a 4.17 ms refresh interval at its nominal rate. A 60 Hz
display has a 16.67 ms interval. Neither interval gives the rendering
cost of the scene. Measure the window, the render queue and individual GPU
passes separately.

## Limit displayed frames

`play` and `tour` default to 60 frames per second. Choose an integer
from 1 through 1000 or `unlimited`. F11 changes the cap in memory.
The four live shortcuts in the [Windows kit](fir-creek.md#windows-field-kit)
use `--display display.json`. A new kit contains this file.

```json
{
  "version": 1,
  "fps": 60
}
```

Choose either `--display FILE` or `--fps LIMIT`. The only valid string
for the JSON field is `"unlimited"`. The event loop uses a
[redraw deadline](https://docs.rs/winit/0.30.12/winit/event_loop/enum.ControlFlow.html#variant.WaitUntil)
and keeps updating the player at low frame limits. A small wakeup delay
can shorten the next interval by up to one eighth of its duration,
capped at 2 ms. After a larger delay the deadline starts over. No spin
loop is required. An unlimited run retains the swap chain's AutoVsync
policy. Neither setting requests a change to the desktop mode.

Space pauses the tour and animation. Moving the view, changing lighting
or stepping with N redraws the paused view with its requested detail.
Focus loss, minimization, occlusion reported by the OS and suspension
stop further work. Regaining availability restarts the clock without
simulating time spent away. The frame limit applies only to interactive
Fir Creek windows. The simulation uses elapsed time at 60 ticks per
second and retains its 250 ms clamp for long stalls.

## Reproduce a trace

Use a fresh destination for each JSON file. The first three commands
are headless. The last two open a window and exit after the requested
number of successful presents plus one warmup. Keep that window in
focus. Use `--fullscreen` in place of `--size 1080` to fill the primary
monitor at its current resolution.

```sh
taktvale-3d creek --size 1080 trace "$HOME/fir-creek.tvf" serial 360 walk > serial.json
taktvale-3d creek --size 1080 trace "$HOME/fir-creek.tvf" queued 360 walk > queued.json
taktvale-3d --quality lean creek --size 1080 trace "$HOME/fir-creek.tvf" queued 360 crossing > static.json
taktvale-3d creek --size 1080 --profile 600 tour "$HOME/fir-creek.tvf" > paced.json
taktvale-3d creek --size 1080 --fps unlimited --profile 600 play "$HOME/fir-creek.tvf" > free.json
```

- `trace PACK serial N CAMERA` waits for each submission to finish.
  The original `bench PACK N` still reports two synchronous laps.
- `trace PACK queued N CAMERA` allows up to three outstanding submissions.
  Both trace paths visit the same evenly spaced ticks as a benchmark
  lap. Use `walk` for the route or a named camera such as `crossing`
  to hold the viewpoint while wind, water and fire continue to move.
- `--profile N` uses the normal window, inputs and presentation policy.
  Use `tour` to follow the route or `play` for a manual or stationary
  trial. P is silent during profiling. Escape after the first measured
  frame produces a partial report. Compare `frames` with
  `requested_frames` and inspect the actual camera and tick sequence.
  Different display rates sample different route ticks.
- Each run accepts 16 through 3600 frames. A warmup clears startup work
  with one wait. Queued and window runs finish the outstanding work once
  at the end. The window relies on surface backpressure during the run.
  Normal play requests no timestamp features or query buffers.

## Interpret the JSON

Read `adapter`, `present_mode`, `monitor_at_exit` (window only),
`camera`, `scene`, `directory_sha256`, `look`, `shader` and `binary` to
identify the run. The monitor observation comes from the window system
at creation and after moves and display changes. Check each sample's
physical `size` and `fps_limit`. A null limit indicates no application
ceiling. The requested size can differ from the actual render extent.

| Field | Interpretation |
| --- | --- |
| `elapsed_ns`, `drain_ns`, `fps` | Wall time from the first measured frame through the last completion, final wait and total throughput. Excludes JSON generation and query readback. |
| `frame_start_fps` | Starts per second over the N−1 measured intervals. Use this for window cadence. |
| `cpu_ns` | Frame start interval, camera and scene preparation, slot wait, surface acquisition, command encoding including streaming and uploads, submission, present call, explicit completion wait and total CPU wall time inside the frame. |
| `gpu_ns` | Per-pass elapsed GPU time in ns and total time between the first and last marks. |
| `warmup`, `samples` | Separate first frame and measured rows. Use `gpu_columns` and `triangle_columns` to decode the arrays. Triangles describe submissions before rasterization. |
| `examples`, `acquire_skips` | Selected streaming counters and recoverable surface acquisition failures. |

Distributions use nearest ranks for p50, p95 and p99. The limit,
event handling, input, simulation and time spent inactive affect start
intervals. CPU render time starts when preparing a frame. A present
call can wait on the driver. Actual scanout and input latency require
separate measurements. Only compare equal passes, content, camera
ticks, sizes, lighting and effect settings. Use the
[comparison protocol](windows-renderer.md#capture-protocol).

Timestamps require both query and encoder timestamp features. Each
frame resolves its own aligned range. After the run a single asynchronous
map reads those ranges. Subtract counters before applying the
[queue period](https://docs.rs/wgpu/26.0.1/wgpu/struct.Queue.html#method.get_timestamp_period).
Reversed counters and zero-length frames yield null rows.
`valid_gpu_frames` excludes invalid rows. If unsupported, `timestamps`
is `unsupported`, GPU summaries and row times are null and the CPU
report remains available. `--no-timestamps` explicitly exercises the
CPU-only path and reports `disabled`.

## Separate shadow costs

The GPU columns cover particle simulation, near and far sun shadow maps,
local lights, ground bounce, reflected view, main view, particle drawing
and any associated resolve, scattering, final composition and total.
The hearth and lantern maps populate at warmup. Empty intervals may
still include timestamp overhead. The main view includes its material
and shadow lookups. Scattering includes bloom extraction and shafts.

For a diagnostic comparison, add exactly one `--omit` option before
`trace`. This changes the workload and may change later passes.
Normal rendering and captures reject the option.

| Value | Work removed |
| --- | --- |
| `near-casters` | Draws into the near sun map. The depth clear remains. |
| `far-casters` | Draws into the far sun map. The depth clear remains. |
| `surface-shadows` | Directional shadow tests on surfaces in the main and reflected views. Bounce, water and shafts keep their own tests. |
| `shafts` | The ray march through the sun shadows. Bloom extraction stays enabled. |

Use the pass delta as an estimate. Do not add differences across
runs as if GPU work were independent. Compare normal paths separately
for visual fidelity and performance.

### Baseline experiment

One Windows x64 release build on a Core i5-13500 and an RTX 4070 Ti
(driver 621.47, Vulkan) used the pinned pack, full daylight, 1920 × 1080
and the default `walk` in `queued` mode. Each of five configurations ran
three times for 240 frames. Run normal, near, far, surface, shafts, then
the reverse, then far, surface, shafts, normal, near. Keep the OS and
driver caches warm. The table pools 720 measured rows per configuration.

| Measured range | Normal p50 / p95 (ms) | With that diagnostic omission p50 / p95 (ms) |
| --- | ---: | ---: |
| Near sun map | 1.080 / 1.136 | 0.007 / 0.008 |
| Far sun map | 0.836 / 1.027 | 0.003 / 0.003 |
| Main plus reflection | 5.730 / 7.504 | 5.448 / 6.210 |
| Scattering | 0.129 / 0.154 | 0.065 / 0.074 |

The original GPU total was 8.422 / 10.397 / 11.254 ms at p50 / p95 /
p99. The two sun maps together took 1.918 / 2.276 / 2.649 ms and
received a median 6.86 million submitted triangles. Keep the full
shaft sampling rate while investigating shadow generation and main
view overdraw. These are baseline measurements on one machine.
A frame limit can save work per second even when the same frame
still takes as much GPU time.
