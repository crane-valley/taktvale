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
  Normal wgpu play requests no timestamp features or query buffers.
  The native queue allocates a query heap per slot but writes no marks
  during ordinary play.

## Interpret the JSON

Read `adapter`, `present_mode`, `monitor_at_exit` (window only),
`camera`, `scene`, `directory_sha256`, `look`, `shader` and `binary` to
identify the run. The monitor observation comes from the window system
at creation and after moves and display changes. Check each sample's
physical `size` and `fps_limit`. A null limit indicates no application
ceiling. The requested size can differ from the actual render extent.

| Field | Interpretation |
| --- | --- |
| `elapsed_ns`, `drain_ns`, `fps` | Wall time from the first measured frame through the last completion, final wait and total throughput. Excludes final JSON generation. Native slot waits include retirement and timestamp readback. |
| `frame_start_fps` | Starts per second over the N−1 measured intervals. Use this for window cadence. |
| `cpu_ns` | Frame start interval, camera and scene preparation, slot wait, surface acquisition, command encoding including streaming and uploads, submission, present call, explicit completion wait and total CPU wall time inside the frame. |
| `gpu_ns` | Per-pass elapsed GPU time in ns and the sum of the ten rendering stages. |
| `warmup`, `samples` | Separate first frame and measured rows. Use `gpu_columns` and `triangle_columns` to decode the arrays. Triangles describe submissions before rasterization. |
| `examples`, `acquire_skips` | Selected streaming counters and recoverable surface acquisition failures. |

Distributions use nearest ranks for p50, p95 and p99. The limit,
event handling, input, simulation and time spent inactive affect start
intervals. CPU render time starts when preparing a frame. A present
call can wait on the driver. Actual scanout and input latency require
separate measurements. Only compare equal passes, content, camera
ticks, sizes, lighting and effect settings. Use the
[comparison protocol](windows-renderer.md#capture-protocol).

On wgpu, timestamps require both query and encoder timestamp features. Each
frame resolves its own aligned range. After the run a single asynchronous
map reads those ranges. Subtract counters before applying the
[queue period](https://docs.rs/wgpu/26.0.1/wgpu/struct.Queue.html#method.get_timestamp_period).
Reversed counters and zero-length frames yield null rows.
`valid_gpu_frames` excludes invalid rows. If unsupported, `timestamps`
is `unsupported`, GPU summaries and row times are null and the CPU
report remains available. `--no-timestamps` explicitly exercises the
CPU-only path and reports `disabled`.

## Indexed draw diagnostics

Use the dedicated Windows x64 player or the [combined native build](direct-forest.md#build-and-run).
Pick a camera and simulation tick first. This example inspects the same
view with and without wind history.

```powershell
& $App creek @Direct --tick 466 --size 1080 workload $Pack walk > draws.json
& $App creek @Direct --tick 466 --size 1080 --temporal wind workload $Pack walk > moving.json
$frame = Get-Content -Raw draws.json | ConvertFrom-Json -Depth 64
$frame.indexed.views
$frame.indexed.draws | Where-Object view -eq main |
    Sort-Object ps_invocations -Descending |
    Select-Object -First 10 model,level,material,instances,triangles,vs_invocations,ps_invocations
```

The command renders the preceding tick as warmup, repeating zero when
necessary, and waits for the requested pages. It then samples one
offscreen frame on the direct queue. The ordinary player and traces do
not allocate the per-draw query heaps. The report identifies the
camera, lens, tick, scene, pack directory, render settings, GPU,
compiler, source shader digest and executable.

- `indexed.views` totals the main view, planar reflection and two
  sun shadows. The reflection row is empty when disabled. Local shadows
  are already cached. Fullscreen work, particles and compute dispatches
  are outside this diagnostic.
- `indexed.draws` follows submission order. A mesh page identifies
  `model` and zero-based `level`. Generated geometry carries its local
  `generated` index instead. Group by view and material before comparing
  models. `vertices` and `indices` are the input ranges per instance.
- `triangles`, `ia_vertices`, `vs_invocations`, `clipper_output` and
  `ps_invocations` come from [pipeline statistics](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/ns-d3d12-d3d12_query_data_pipeline_statistics).
  The renderer checks the primitive count per draw against the index
  range and per view against the stream plan. Pixel shader invocations
  include work on pixels that may later be discarded. They cannot
  establish visible coverage, memory traffic or elapsed time.
- `instrumented_ns` brackets each draw with [timestamps](https://learn.microsoft.com/en-us/windows/win32/direct3d12/timing).
  Query overhead and altered draw overlap affect these intervals.
  Use them to identify candidates, then test changes with ordinary
  queued traces, including CPU and GPU tails. Avoid summing these
  intervals to estimate the normal frame time.

The diagnostic bounds the frame at 65,536 indexed draws and resolves
only completed ranges on the recording command list. The readback is
104 bytes per draw before allocation overhead. Both heaps and the
readback stay alive through the submission fence.

### Where to look in the forest

On an RTX 4070 Ti with driver 621.47, inspect the twelve album cameras
at tick 146 in Full, then sample `walk` at ticks 0, 155, 310, 466, 620,
775 and 930 in both presets. Use the default scene and lighting at
1080p. The table divides invocations for `sprays` by **all** pixel
shader invocations on the indexed draws of that view, pooled across
the seven walk samples. Query instrumentation is on in these captures.

| Preset | Main | Reflection | Near shadow | Far shadow |
| --- | ---: | ---: | ---: | ---: |
| Full | 25.2% | 7.9% | 94.0% | 28.4% |
| Lean | 12.5% | disabled | 94.2% | 26.9% |

The Full main view ranges from 6.0% at `lantern` to 87.6% at `canopy`.
In the near shadow at walk tick 466, `fir-0` and `fir-1` at level 1
alone account for about 110 million of 124 million invocations. In the
far shadow, the three `fir-far-*` materials make up 62.9% across the
seven Full samples. The two cascades have different hotspots.
Measure frame time separately after any intervention.

We tried delaying the normal and material fetches until after the
plant cutout. Three rotated orders of three 360-frame Full builds
at 1080p gave the following queued GPU medians. The explicit-gradient
variant evaluated UV derivatives before the discard. The implicit
variant used ordinary filtered samples afterward.

| View | Current (ms) | Explicit gradients (ms) | Implicit gradients (ms) |
| --- | ---: | ---: | ---: |
| Walk | 7.187 | 7.225 | 7.175 |
| Crossing | 7.939 | 7.985 | 7.944 |
| Canopy | 6.985 | 7.016 | 6.962 |

Neither trial showed a consistent frame-time benefit. Keep the
existing fetch order. Check the [filtering differences](../tools/forest-compat/observations.md)
before changing leaf sampling.

For the diagnostics themselves, four alternating 360-frame pairs per
preset and view compared the standard queued trace against the parent
build without this tooling. All 5,760 paired samples agreed on submitted
triangle counts. The largest absolute change in median GPU time was
0.042 ms. Full walk went from 7.229 to 7.271 ms and its CPU frame p99
from 8.853 to 8.670 ms. Lean walk went from 3.295 to 3.287 ms and its
CPU frame p99 from 4.531 to 4.400 ms. These measurements bound the
observed differences in this run on one adapter.

For the cost of repeating the particle draw with two sample masks,
see [particle blending](particle-blending.md#cost). Keep this setting
fixed when comparing geometry or shader changes.

## Ordered indirect draws

Use the [dedicated Windows player](direct-forest.md#dedicated-player)
or a combined viewer built with `native-forest`. Use the same executable,
settings and pack in each pair. Run correctness checks with validation
on and start fresh processes without it for timing.

```powershell
$D = @('creek','--backend','native','--size','hd')
& $App @D --validation debug --tick 146 --draws direct shot $Pack crossing one
& $App @D --validation debug --tick 146 --draws indirect shot $Pack crossing batched
& $App creek --backend native --validation debug retake $Pack batched again
& $Compare images one batched
& $App @D --draws direct trace $Pack queued 80 crossing > direct.json
& $App @D --draws indirect trace $Pack queued 80 crossing > batches.json
& $App --quality lean @D --draws indirect trace $Pack serial 96 walk > serial.json
```

`--draws indirect` keeps the existing CPU visibility list. It walks each
view in submission order. A run of at least four packets with the same
material and shader class uses one
[ExecuteIndirect](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-id3d12graphicscommandlist-executeindirect).
Shorter runs use the usual indexed calls. The
[command signature](https://learn.microsoft.com/en-us/windows/win32/direct3d12/indirect-drawing)
sets vertex slot 0, the index view and the indexed draw. Instance slot 1
and root arguments survive the call. Each record carries both full page
addresses and the original first instance. The 52 bytes of arguments
have four bytes of tail padding. One upload buffer per in-flight slot
grows from 64 KiB and can only be replaced after the slot fence. The
trial rejects more than 131,072 packets in a view or more than 131,072
encoded records across the frame.

Find `renderer.draws = "indirect-v1"` in the recording. A retake restores
that mode unless given `--draws direct`. Legacy recordings default to
direct. Use direct draws for `workload` and `graph` so each indexed draw
can be observed. Pass timestamps work with either mode. In a trace,
`direct.meshes.indirect` describes the last recorded frame. For each view,
`indexed` counts source packets, `draw_indexed` counts individual calls
and `execute_indirect` counts groups. A cold local shadow uses one stream
for all twelve faces. Call counts include all faces, upload bytes count
the stream once and capacity includes every slot.

### Short comparison

Windows x64, RTX 4070 Ti, driver 621.47, 1280 × 720, 4× MSAA, offline
DXIL, original pack. At `crossing` tick 146, both modes and the automatic
retake produced identical PNGs with the debug layer enabled. Of 402
regular indexed draws, 172 became 27 grouped calls and 230 remained
individual. The resulting 257 calls need 9,632 argument bytes. Cold
local shadow faces add 348 calls for 528 indexed draws and 1,064 bytes.
An earlier prototype grouped even singletons and required 216 calls
and 22,512 bytes for the regular views. 154 of those calls processed
one record apiece.

Each timing row gives the median of three process percentiles per
mode, in milliseconds, direct → indirect. The queued order was IDDIDI
and the serial order DIIDDI, with I for indirect. Camera samples,
ticks, submitted triangle counts, scene, look, pack, shader and binary
matched within each series. All rows had GPU timestamps. Frame time
includes CPU work and any queue backpressure or explicit wait.

| Route | CPU encode p50 / p95 | GPU p50 / p95 | Frame p50 / p95 / p99 |
| --- | --- | --- | --- |
| Full fixed, 80 queued | 1.277 / 2.350 → 1.807 / 2.609 | 5.693 / 5.748 → 5.728 / 5.774 | 5.641 / 6.384 / 6.943 → 5.671 / 6.808 / 7.541 |
| Lean walk, 96 serial | 0.836 / 1.744 → 0.806 / 1.831 | 2.277 / 2.736 → 2.288 / 2.773 | 3.556 / 5.345 / 8.758 → 3.460 / 4.461 / 5.065 |

The tails here are single-frame maxima within short processes. One
direct Lean frame took 20.594 ms. CPU results varied between processes
and the GPU median rose slightly in both series. Leave direct submission
as the default. Revisit the tradeoff with GPU culling and larger groups
before enabling it in a kit. These measurements exclude presentation.

## Streaming on the direct queue

The native [D3D12 player](direct-forest.md) adds `direct.streaming` to
the same serial, queued and window traces. Look at `with_upload` and
`without_upload` separately. The first upload of a mesh page can happen
several frames after it reaches the CPU cache. Compare the number of
frames and bytes in each group before interpreting quantiles. Empty
groups contain just a zero frame count.

Join `direct.streaming.samples[i]` to `samples[i]` by position. A displayed
frame may repeat a simulation tick. Both arrays exclude their own
`warmup` row. All times are nanoseconds.

| Field in a streaming row | Meaning |
| --- | --- |
| `accepted_bytes`, `worker_pages`, `worker_ns` | Bytes added to the CPU page cache this frame, count of accepted worker results and their summed load and validation time. Work can begin earlier and run concurrently. Synchronous loads count only toward bytes. |
| `pending`, `fallback_instances` | Outstanding high-detail requests at frame end and required instances that used an available lower level during this frame. |
| `prepare_ns` | Wall time selecting mesh pages and preparing instance data, including any synchronous page reads. This falls within the top-level CPU encode interval. |
| `upload_pages`, `upload_bytes`, `upload_ns` | First GPU use of pages in this residency period. Includes allocation, CPU copy and recording any copy commands. The warmup also includes generated geometry. |
| `index_ns` | CPU bounds checks for newly used index ranges. Existing pages can expose a new range. |
| `wind_updated`, `gpu.wind_ns`, `gpu.mesh_ns` | Whether the wind volume was refreshed and the GPU intervals bracketing frame inputs and mesh copies. Frame inputs also initialize render targets at startup. An empty interval may have a small nonzero cost. |
| `gpu.history_ns` | [Wind history](direct-forest.md#wind-history) filter within the scattering interval, present only when enabled and timed. The extra geometry work runs in the main pass. |
| `gpu.including_transfers_ns` | Two input intervals plus the ten rendering stages. The existing `gpu_ns.total` still measures those ten stages alone. |

The upload groups report `gpu_ns.history` only when every row has a
history measurement. Otherwise this summary is null or absent. Include
the cost of preserving the prior wind field in `gpu.wind_ns`. Adding
the history breakdown to the frame total would double count it.

The renderer uses [direct queue timestamps](https://learn.microsoft.com/en-us/windows/win32/direct3d12/timing)
and reads each slot after its existing fence completes. It adds two marks
when timestamps are enabled. There is no extra completion wait per frame.
`--no-timestamps` leaves CPU and byte counters available and returns null
GPU rows. Per-stage CPU and GPU values can overlap. Summing them does not
produce a frame time.

### Mesh transfer and slot reuse

Look at `dynamic_upload` when a frame stages individual pages. This
includes individual pages outside the initial batches during warmup.
Its `pages`, `arena_pages` and `arena_bytes` distinguish requests from
the count and payload bytes that fit in shared staging memory. Under
`cpu_ns`, inspect UPLOAD allocation (`upload_create_ns`), CPU mapping
(`map_ns`, `copy_ns`, `unmap_ns`), DEFAULT allocation
(`default_create_ns`) and GPU command recording (`record_ns`).
These are sums over individual pages within `upload_ns`. Use
`gpu.mesh_ns` to measure execution on the direct queue.

When a trace retires a slot it also reports `retire_before` for prior
work on that slot or `retire_after` for a synchronous completion.
Each has `fence_wait_ns`, `timestamps_ns`, `release_ns` and
`released_refs`. The last two include temporary uploads and evicted
resource references. Other references may keep an allocation alive.
Final draining after a queued trace lies outside these frame rows.

On an RTX 4070 Ti (621.47) and i5-13500, a 198,468-byte transfer
took 7.890 ms on the CPU, including 7.507 ms in UPLOAD creation.
The GPU transfer took 0.011 ms. This was one of six pairs of Full
and Lean 480-frame walks at 1080p testing 256 KiB per slot. It shows
one source of long uploads. The [previous](#matched-traces)
outliers had no per-allocation timing.

We compared three staging strategies in one instrumented release build
of the dedicated renderer from `8613dd1`. Rotate the starting strategy
through three rounds at each preset. Run `creek --size hd trace PACK
queued 96 walk` with the reference pack at Full and Lean. These shorter
walks include adjacent requests for 1,301,544 and 8,275,392 bytes in
Full. Compare CPU upload times across 54 post-warmup transfer frames
per strategy. Each handled 57 pages. Times are in milliseconds.

| Strategy | Pages using shared memory | CPU upload p50 | p95 | Maximum |
| --- | ---: | ---: | ---: | ---: |
| One temporary UPLOAD per page | 0 | 0.688 | 1.680 | 2.271 |
| 256 KiB per slot | 18 | 0.730 | 1.824 | 2.234 |
| Shared 9 MiB | 54 | 0.495 | 1.832 | 1.969 |

The shared buffer reduced median time. Its p95 rose. DEFAULT allocation
p95 rose from 0.621 to 0.875 ms. Map and unmap medians together stayed
under 0.005 ms in each strategy. Keep explicit write ranges and
[map and unmap](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-id3d12resource-map)
each upload. The diagnostic selector was local to the experiment.

The [native player](../rhi/d3d12/src/forest/scene/page_stage.rs)
uses a single [fence-tracked upload ring](https://learn.microsoft.com/en-us/windows/win32/direct3d12/fence-based-resource-management)
per scene. Each part remains reserved until its slot is acquired again
after retirement. Try the current offset, then the beginning. Restart at
zero when the last active span retires. Full uses 10 MiB to cover the
consecutive pair above. Lean uses 4 MiB for a largest observed request
of 3,114,972 bytes. See `direct.setup.mesh_upload_arena_bytes` for the
actual allocation. If the device runs out of memory during this
allocation or a page has no contiguous free range, use the temporary
path. First-frame batches and individual mesh lifetimes are unchanged.
The direct queue keeps the same number of frame slots and waits.

Repeat the 96-frame comparison against `1eb6af5` with the final
10 and 4 MiB limits. Alternate the starting build over three pairs per
preset. All 57 individual pages used shared staging after warmup.
With identical camera and lighting inputs, total upload bytes matched.
Background arrivals changed the main triangle count at two of 576
paired samples, at ticks 78 and 88. Those frames used different numbers
of lower-detail instances. Account for this when comparing frame costs.

| Walk | Transfer frames per build | CPU upload p50 | CPU upload p95 | Frame p99 | Frame maximum |
| --- | ---: | ---: | ---: | ---: | ---: |
| Full | 30 | 0.952 → 0.655 | 2.301 → 1.688 | 7.429 → 6.806 | 8.988 → 20.565 |
| Lean | 24 | 0.760 → 0.460 | 1.250 → 0.812 | 3.630 → 3.323 | 4.411 → 9.809 |

The frame columns include all 288 measured samples per build per
preset. Both maxima rose. The longest Full frame at tick 205 spent
10.237 ms allocating an 8,631,840-byte DEFAULT resource, despite
successful staging reuse. Its GPU mesh interval was 0.373 ms. The
longest Lean frame had zero uploads and spent 9.028 ms waiting for a
slot. Treat these short traces as diagnostics. A separate settled
`--wind gale creek --size hd clip PACK walk 152 8 8 NEW_DIR` and
retake matched all 7,372,800 pixels. The debug layer and GPU validation
also covered 16-frame walks with forced temporary uploads due to
faster camera motion, in queued and serial mode respectively.

### DEFAULT storage for moving cameras

A moving camera can bring high-detail pages into the scene after
warmup. A single [DEFAULT buffer](https://learn.microsoft.com/en-us/windows/win32/direct3d12/large-buffers)
lets those arrivals reuse GPU memory. Each new page keeps its own
bounded vertex and index views. The upload ring still supplies source
bytes. First-frame batches and their eviction rules are unchanged.

In Full, the dedicated player and the native backend request this
space for windows, walking traces, the walk benchmark and captures
whose lens changes. Lean, single shots, fixed traces and command-graph
inspections skip the reserve. Check `direct.setup.mesh_default_reserve_bytes` in a trace.
Zero means that the renderer used individual buffers. Full requests 26 MiB
to cover 25,492,392 bytes of post-warmup arrivals on the recorded walk.
Demand can change with the pack and route. A stationary player in an
interactive Full window can still pay for the entire reserve.

Check [DXGI local headroom](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_4/ns-dxgi1_4-dxgi_query_video_memory_info)
at setup. Require the reserve plus the full 512 MiB logical mesh limit
and the 24 MiB first-frame batch allowance to fit. This conservative
snapshot cannot predict other allocations or a later budget change.
If the query fails, the margin is too small or the reserve allocation
runs out of memory, keep the individual path. An unaligned or oversized
page and a fragmented or full pool also take that path. A failed
individual allocation remains an error.

The [range allocator](../rhi/d3d12/src/forest/scene/data/default_pool.rs)
uses the lowest fitting offset. Each evicted span waits for the fence
of the recording slot that observed the eviction. Reacquiring that
slot releases and merges adjacent spans. No extra fence wait is
introduced. Keep all copies before the draws. Each frame has one
[direct submission](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-id3d12commandqueue-executecommandlists).
The buffer [returns to COMMON](https://learn.microsoft.com/en-us/windows/win32/direct3d12/using-resource-barriers-to-synchronize-resource-states-in-direct3d-12)
after execution. A copy promotes it to COPY_DEST. A single transition
then allows vertex and index reads. Revisit the states and lifetimes
before batching multiple frame lists or using another queue.

When present, `direct.meshes.default_pool` reports live, retiring and
free bytes. Their sum must equal capacity. Inspect `largest_free_bytes`
for fragmentation. Compare `placements` and `total_placed_bytes` with
the counts and bytes of post-warmup uploads. The pool is separate from
the logical active page limit. The transfer counters include the shared
transition in CPU recording time.

#### Comparing allocation strategies

Use the Windows x64 dedicated player with the reference pack on the
RTX 4070 Ti (621.47) and i5-13500. Record `creek --size hd trace PACK
queued 96 walk` with validation off, timestamps on and history off.
Time setup before the first frame. Use nearest-rank percentiles on
measured frames after warmup. All times below are milliseconds.

An earlier build toggled the reservation in the same executable.
The three pairs per preset had identical triangle counts at every
sample. The Full CPU upload median fell from 0.801 to 0.052 ms but
the longest frame rose from 7.242 to 7.924 ms. In the latter frame
the CPU spent 1.616 ms copying 8,631,840 bytes. No DEFAULT allocation
occurred. A fixed crossing had no dynamic uploads. Reserving unused
space there cost 26 MiB in Full and 9 MiB in Lean after draining.

A second set of three pairs per preset compared startup allocation
with allocation on the first moving transfer. Deferring the buffer
put 0.614–1.141 ms of DEFAULT creation on the first upload. Transfer
p95 rose from 0.625 to 1.016 ms in Full and 0.264 to 0.781 ms in
Lean. Two of 576 paired frame samples had different triangle counts.
These prototypes timed the shared barrier outside the per-page
interval. Use the final implementation for end-to-end measurements.

#### Walking trials and preset decision

Compare the build from `8a6800f` with the candidate after including
the shared barrier in CPU recording time and checking the DXGI
margin. The test candidate enabled both presets, with a 9 MiB
reservation for the Lean walk's 8,534,652 bytes of arrivals. Alternate
which executable runs first for three pairs per preset. Repeat with
both preset and executable order reversed. Keep all samples.

| Preset | Transfer frames per build | CPU upload p50 | CPU upload p95 | Frame p50 | Frame p95 | Frame p99 | Frame maximum |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Full | 60 | 0.810 → 0.075 | 2.621 → 1.044 | 5.197 → 5.151 | 6.500 → 6.085 | 7.702 → 7.087 | 9.276 → 9.426 |
| Lean | 48 | 0.695 → 0.056 | 1.618 → 0.411 | 2.357 → 2.325 | 3.659 → 4.024 | 5.230 → 13.274 | 9.512 → 16.800 |

| Preset | GPU including transfers p50 | GPU p95 | GPU p99 | Setup p50 | Local MiB after drain |
| --- | ---: | ---: | ---: | ---: | ---: |
| Full | 5.210 → 5.159 | 5.976 → 5.653 | 6.222 → 5.962 | 1,286.8 → 1,305.3 | 564.78 → 566.28 |
| Lean | 2.339 → 2.358 | 2.809 → 2.775 | 3.119 → 2.830 | 941.6 → 1,061.5 | 236.68 → 237.34 |

Frame and GPU columns include 576 samples per preset per build. All
six pairs in each preset had a lower median CPU upload time. All
66 Full and 48 Lean post-warmup pages fit. Every walk uploaded
68,505,132 bytes in Full or 38,120,664 in Lean, including warmup.
Background arrivals changed the main triangle count at five paired
Full samples. The other pass counts and all Lean counts matched.
Setup varied substantially. This experiment does not isolate cold
starts or establish a GPU speedup.

All 14 candidate Lean frames over 8.33 ms occurred on the second walk
of the first set. Thirteen uploaded no pages. The longest took 15.337 ms
in preparation with zero uploads. Other slow frames included fence
waits over 10 ms. In the reverse-order set alone Lean frame p99 was
4.706 → 4.711 ms. The cause of the spikes remains open. Enable the
reserve for Full and keep individual DEFAULT allocations for Lean.
Revisit Lean with scheduler traces, paced display measurements and
more devices before adopting this policy there.

The two timed binaries had SHA-256 values
`4c0c149641d4fbab596bf0eb7ff5674d2fc19755db25e3489f831f1338c57586`
and `8b82c6d1d5a8b575034da9f5d68b5154dea0db5886f3f8777260c76a6631b97f`.
The second hash predates the Lean opt-out. Compare settled clips using
`--wind gale creek --size hd clip PACK walk 0 10 100 NEW_DIR` and
`retake`. Against the initial prototype with the reserve disabled, Full differed at one pixel and Lean at ten across 9,216,000
pixels each. Each difference was one channel code. Repeated captures
with the reserve disabled also differed. See the
[fire observations](direct-forest.md#fire-control).

### A walk with background loads

On a Windows x64 RTX 4070 Ti with driver 621.47, run Full at 1920 × 1080
with `creek --size 1080 trace PACK queued 2160 walk`. In one development
run the warmup uploaded 42,827,172 bytes. After warmup 18 worker results
arrived and 11 frames uploaded 25,492,392 bytes in total. The largest
upload was 8,631,840 bytes. There were no fallback instances.
The trace executable SHA-256 was
`f364afeb734e2fd31a1f5ce68e796802472875d8030e15b1a0c06d4b901511a6`.

The median upload frame spent 0.850 ms in CPU allocation and copy
recording and 0.022 ms in the GPU mesh interval. The maxima were 2.163
and 0.355 ms. The longest CPU frame (16.924 ms) had no new mesh transfer
and spent 16.215 ms waiting for a slot. This observation alone cannot
attribute that wait to a particular earlier submission. Keep the raw
rows for diagnosis and measure more camera paths before changing the
transfer policy.

A second build (`451188723f98de15d9b9b324ae55b4b3c709c8318c14615ccbc7cd2eb3546e05`,
SHA-256) matched the route, submitted triangle counts and upload totals.
Its longest CPU frame was 11.874 ms. The 16.924 ms outlier did not
repeat. A 180-frame window tour with a 60 FPS limit produced 180 valid
GPU rows and 59.99 frame starts per second. The serial, debug, GPU
validation and CPU-only controls also kept row and byte counts consistent.

### Initial camera and mesh preparation

In native Fir Creek, one [scoped worker](https://doc.rust-lang.org/std/thread/struct.Builder.html#method.spawn_scoped)
builds the terrain, water receivers, shelter and pinned model pages while
the calling thread creates the device, uploads materials and prepares the
pipelines. Only the caller touches the graphics device. With a single
available thread or a failed spawn, geometry follows device setup on the
caller. Both paths finish preparation before drawing. An upload failure
still joins any worker and preserves the upload error.

Preparation caches placement data and requests the fine pages needed by
the first camera. It uses the same horizontal distance, scale and quality
thresholds as a settled frame, before frustum culling. A clip starts at
its recorded tick. A warm command graph starts at its warmup tick. The
wider streaming margin stays inactive until later frames to avoid extra reads.
This path keeps the regular validation, [page budgets](fir-creek.md#compare-rendering-choices)
and eviction rules. The first draw checks the actual eye again and can
fetch missing pages if the camera moved. GPU transfers still happen on
first use.

Read `direct.setup.stream_load` in a native trace.

| Field | Interpretation |
| --- | --- |
| `parallel`, `wait_ns` | Whether the worker started, and the caller's time joining it after device setup. With serial preparation this time includes all geometry work. |
| `build_ns` | Wall time building static geometry and loading pinned pages. |
| `prefetch_ns` | Wall time preparing placement records, selecting detail and loading it into the CPU cache. |
| `detail.pages`, `detail.read_bytes`, `detail.mesh_bytes` | Extra fine pages, their stored TVF bytes and their resident bytes. These exclude pinned geometry and GPU uploads. |

These intervals can overlap the material loop. Measure time through the
first completed offscreen frame with `setup_ns.before_warmup` plus
`warmup.cpu_ns.frame`. Check `direct.streaming.warmup.accepted_bytes`
for additional CPU page loads during that frame.

Compare dedicated Windows x64 release builds at `d742617` and `ade14a6`
on an i5-13500 and RTX 4070 Ti (621.47). From the repository root,
run the [dedicated player](direct-forest.md#dedicated-player) as follows.
Repeat with `--quality lean`.

```powershell
& $Fir --quality full --effects viewer/effects/fir-creek.json creek --backend native --scene viewer/scenes/fir-creek.json --size hd trace $Pack queued 16 walk
```

Use the same compressed TVF (SHA-256
`e98ce2fc349c256037174533014d5570525a6108cc5a25fc3d5b945e25040ea0`).
Alternate process order across six pairs per preset. Times are medians
in milliseconds, including every pair in each series.

Use the repeat series for comparison. In the initial series, GPU polling
processes remained active after their readers stopped, adding background
work over time. For the repeat, stop those processes, use one-shot GPU
queries between runs and verify that each exits before launching the
player. Both series used the same binaries, files and order.

| Series | Preset | Through first frame, before → after | Faster pairs | Build | Prefetch | Caller wait | Fine pages |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Repeat | Full | 832.9 → 638.0 | 6/6 | 183.8 | 43.1 | 0.010 | 10 |
| Repeat | Lean | 645.3 → 541.0 | 6/6 | 100.2 | 20.0 | 0.011 | 6 |
| Initial | Full | 864.6 → 683.1 | 5/6 | 186.1 | 31.5 | 0.011 | 10 |
| Initial | Lean | 653.4 → 542.8 | 6/6 | 100.1 | 19.5 | 0.010 | 6 |

In the slower Full pair of the initial series, the new build spent
523 ms creating pipelines and 0.012 ms joining the worker. Its pipeline
times ranged from 9.02 to 9.96 ms in the Full repeat. Pipeline variation
also affects the total, so the two series cannot isolate the cost of
polling. All pairs matched first-frame triangle counts and GPU
mesh upload bytes, with zero additional CPU page loads on the new
build. Material reservations stayed within 96 MiB. Temporary material
data can now coexist with CPU geometry.

These runs reused files without clearing OS or driver caches and
exclude process launch and presentation. Measure again on smaller
CPUs and slower disks where material and mesh reads can compete.

Set `TAKTVALE_TEST_FIR_CREEK_PACK` and run
`cargo test --frozen --release initial_detail_matches_a_settled_frame_and_is_reused -- --ignored`
from `viewer/fir-creek` on Windows. Run once per pack encoding. The CPU
test compares the page set and draw data against demand loading and
also checks a changed first view and eviction.

### Material preparation before the first frame

With validation off, native rendering can open the hardware device
while generating a site with at least eight available logical CPUs.
A cooked site requires twelve for the same overlap. A worker handles
adapter selection and device creation. The first caller joins it
before creating the command queue. Later uploads create a device on
the caller. Scene inspection, pack verification and reference renderers
do not launch this job. See [device timing and the layout budget](stage-startup.md#fir-creek-and-the-layout-budget)
for the `startup --late-device PACK` control and the measured trade-off.

The CPU budget reserves the caller, then one thread for geometry, then
one for the environment if at least one material worker would remain.
Up to three workers read materials. The first read starts before the
owner opens the upload queue. Sky verification and ambient field generation
can overlap setup. Workers that fail to start leave the caller responsible
for their work. With no material worker the owner opens the queue before
reading materials.

The TVF cursor stays locked for each seek and read. Each worker
verifies its own byte vector against the original SHA-256 digest.
Single-layer materials borrow the three mip chains in that vector.
After a successful copy into staging, the owner can issue the same
allocation to a later read of exactly that size. Each read overwrites
the entire input and verifies it again. The four ground layers share
one scratch allocation during repacking.
When they fit the prefetch window, a worker prepares them first.
After verification the device owner records copies of that array and
releases the CPU reservation.
The loader reports read errors in directory order. Failure to open
the device or upload a material stops admission and joins the workers.

Before descriptor creation the renderer restores directory order and
remaps the shared normal sources along with the material keys. Batch
order can change without changing draw IDs, descriptors or the pack.
Without a suitable ground plan the loader follows directory order.

Read `direct.setup.material_load` in a native trace.

- `workers` counts material workers. `early_ground` reports whether
  ground was scheduled ahead. The pending window includes that result
  and holds at most one material per worker plus the current upload.
- `peak_reserved_bytes` covers input regions and the packed ground
  output, including idle archive buffers and one ground scratch layer.
  `reused_archive_bytes` counts cumulative bytes read into recycled
  single-layer buffers. The same allocation can contribute many times.
  The window is limited to 96 MiB. A material that exceeds this on
  its own runs alone. Environment images, thread stacks, OS caches,
  allocator overhead, staging buffers and driver memory are separate.
- `device_open_ns` measures owner time opening or joining the device and
  starting the upload queue. `device_worker_ns` measures the parallel device
  open or is `null` when the owner opened the device. These times overlap.
  `read_prepare_upload_ns` measures the material loop on the caller,
  including intermediate fence waits and excluding owner device setup
  and the initial [pipeline launch](direct-forest.md#pipeline-library).
  Material preparation can overlap both of those steps. Time spent on
  background pipelines can overlap the material loop.
  `submit_ns` measures the calls to upload each material within this
  interval, including any intermediate flush. `pipeline_owner_us`,
  `pipeline_build_us` and `pipeline_join_us` mirror the [pipeline
  counters](direct-forest.md#pipeline-library) in the one-frame probe.
  See [first launches](cold-startup.md#fir-creek) for a comparison with
  fresh executables and input files.
- `environment_parallel` reports whether a worker started.
  `environment_wait_ns` measures the join or serial preparation.
  `setup_ns.renderer` also includes the final upload flush and
  pipeline creation. All of these precede the warmup frame.

Read `direct.setup.material_placement` in a native trace or
`material_load.placement` in `startup` for the number of placed material
`textures`, their `heaps` and total `heap_bytes`, and the number of
`committed` textures. The [warm startup comparison](warm-startup.md)
explains which images can share a heap and when the upload queue can
serve the first frame.

Read `direct.setup.material_staging` for `copies`, `reused` and
`peak_retained_bytes`. Only the current startup upload can reuse these
buffers. A successful [fence wait](https://learn.microsoft.com/en-us/windows/win32/direct3d12/fence-based-resource-management)
makes a batch eligible. A failed signal or wait leaves it under the
existing queue lifetime guard. The next upload must match the exact
[copy footprint size](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-id3d12device-getcopyablefootprints),
including padding. Each copy uses the new texture's layout. Idle
buffers are capped at 8 MiB each and 32 MiB total, charged in 64 KiB
units. This cap excludes the active batch. The last flush releases the
pool before the owner collects the pipelines. Upload submits after a
whole material brings the batch to at least 16 MiB of input planes. The
renderer packs the material constants into one buffer in final descriptor
order. Mesh, wind, sky, ambient and readback buffers keep their own lifetimes.

See [constant normal maps](forest-canopy.md) for the distinction between
source bytes, bytes sent to textures and memory reported by DXGI.

#### Original worker comparison

Compare dedicated Windows x64 release builds at `1592e0b` and with
this change on an i5-13500 and RTX 4070 Ti (621.47). Use
`--quality full creek --size 1080 trace PACK queued 16 walk`
and repeat with Lean. Start a fresh process for each run and alternate
the order in ten pairs per preset. The runs reused the same files without flushing the OS cache.
Times below are nearest-rank milliseconds, before → after.

| Preset | Renderer p50 | Renderer p95 | Material loop p50 after | Peak reserved after |
| --- | ---: | ---: | ---: | ---: |
| Full | 970.5 → 725.2 | 1,040.9 → 782.8 | 258.1 | 100,663,200 B |
| Lean | 762.5 → 562.1 | 794.0 → 595.8 | 172.8 | 92,274,528 B |

All 20 pairs improved for renderer setup with five workers. The Full
warmup frame p95 rose from 46.6 to 60.9 ms. With ten samples p95
is the maximum. These results do not measure cold storage, time to
display or sustained frame rate. In a separate single-binary trial
with eight repetitions per mode, Full renderer p50 was 1,006.6 ms
with the old material copies, 933.4 with borrowing alone, 823.1 with
one worker and 744.8 with two. A four-run sweep with two through five
workers favored five for both presets on this PC. Revisit concurrency
on smaller CPUs and slower storage.

For a CPU check, set `TAKTVALE_TEST_FIR_CREEK_PACK` to the pack path
and run this from `viewer/fir-creek` on Windows with the SDK configured.

```text
cargo test --frozen --release compare_materials_to_the_reference_mip_walk -- --ignored
```

The test checks both presets against the reference mip visitor,
including all three plane digests and the order of material metadata.
It also checks device creation failure, upload cancellation and the
first reported error when several entries have bad checksums.
On Windows with Graphics Tools, run the WARP tests from `rhi/d3d12`.

```text
cargo test --frozen --release --features forest --lib forest::scene::normal_tests -- --ignored --test-threads=1
```

#### Overlap and staging comparison

We compared a Windows x64 release build of `eef9c1f` with two alternatives
on the same i5-13500 and RTX 4070 Ti (621.47). Both start the layered
read and the environment early and reuse retired staging buffers.
Keeping the verified array in CPU memory until its directory position
reserves about 64 MiB of the 96 MiB window in Full. Transferring it
first frees that space for the remaining reads and requires restoring
descriptor slots before building the tables.

Use `--quality full creek --backend native --size hd trace PACK queued 16 walk`
with the Fir Creek scene and effects, then repeat in Lean. Start a
fresh process for each observation. Rotate the launch order in groups of three.
Each process uses the same TVF, shader artifact, adapter and camera.
Leave OS and driver caches intact. Report medians of
`setup_ns.before_warmup + warmup.cpu_ns.frame` through GPU completion,
and sampled peak process working set. This interval excludes process
launch and presentation. Wins compare early transfer with the original
within a group.

Use a low-priority launcher. The default rows allow Windows to assign
all 20 logical CPUs. The constrained rows allow only logical CPUs
12–19. Both cases use five material workers. Start each group with
the same primed pipeline library for its preset. We observed compiler
activity during one constrained launch. All runs are included.

| CPU affinity | Preset | Groups | Original ms | Keep on CPU ms | Transfer first ms | Peak working set MiB, original → transfer first | Wins |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Default | Full | 6 | 653.8 | 568.1 | 501.6 | 427.9 → 392.2 | 6 / 6 |
| Default | Lean | 6 | 546.9 | 456.8 | 455.7 | 249.8 → 255.1 | 6 / 6 |
| 8 logical CPUs | Full | 6 | 1393.7 | 988.4 | 1052.4 | 422.8 → 390.0 | 6 / 6 |
| 8 logical CPUs | Lean | 6 | 1019.0 | 802.2 | 776.4 | 250.5 → 254.1 | 6 / 6 |

We chose to transfer the array first. This gave the shortest Full
median under default scheduling and the lowest Full peak working set
in both configurations. Keeping it on the CPU produced a shorter Full
median with restricted affinity but lost to the original in two of
those six groups. The default Lean medians for the two alternatives were
within 1.2 ms. Early transfer used about 5 MiB more than the original
in that case.

In the default runs, early transfer reused buffers for 45 of 103
copies in Full and 18 of 103 in Lean. Median time in the material
loop went from 271.5 to 173.9 ms in Full and 172.6 to 125.4 ms in
Lean. These timings measure scheduling and reuse together.

Two additional Full pairs started with empty application pipeline
libraries. Early transfer took 581 and 480 ms, versus 635 and 615 ms
for the original. Pipeline creation in the selected build took
107 ms in one run and 4 ms in the other. This small check leaves
OS and driver caches intact.

We also compared pixels in separate 1280 × 720 captures. Both
alternatives matched the reference digest and every decoded pixel
for Full and Lean stills at tick 146 and for three consecutive frames
with temporal wind and split particles. That gives ten matching pairs.

An earlier instrumented trial on `86f256b` compared the same early
reads with one or two outstanding upload batches, without buffer reuse.
The Full medians in two four-pair runs were 557 → 556 ms and
514 → 521 ms. That build kept the 48 MiB submission threshold and
waited for each batch before reusing any buffer. The [first-launch
comparison](cold-startup.md#fir-creek) revisits the threshold with
reuse enabled. Retest on lower-core CPUs, other GPUs and cold storage
before generalizing these results.

### First-frame mesh batches

On the native path, small pages requested together at startup can
share one upload buffer and one default buffer. Each page retains its
own key, vertex and index ranges, validation and lifetime. This leaves
the pack, the shader inputs and later streaming decisions unchanged.
Evicting one slice cannot free the buffer while another slice is live.
The recording slot keeps a reference through its fence on eviction.

Only the initial load participates. A batch holds up to 2 MiB of
four-byte-aligned pages. A conservative 24 MiB input budget and a
4,096-page cap bound the pool, including slices that may become
stranded. The budget can include unpaired pages. Large pages, singletons
and subsequent loads use individual allocations. In `direct.meshes`,
`batched_pages`, `batches` and `batched_bytes` describe the initial
groups. `retained_batch_bytes` counts the unused slices in partly
resident buffers at the end. Add it to `active_page_bytes` to estimate
the live mesh buffer payload. Driver alignment, staging, buffers
awaiting retirement and other resources are outside this count.

Compare dedicated Windows x64 release builds at `2a21eed` and with
batching. On the RTX 4070 Ti (621.47), run six alternating pairs for
each combination of Full or Lean and walk or crossing. For example,
use `--quality full creek --size 1080 trace PACK queued 16 walk`.
Read only `direct.streaming.warmup` for these comparisons. The initial
page counts, uploaded bytes, camera and submitted triangle counts
agreed. Background work can complete on different subsequent frames.

Times are nearest-rank medians in milliseconds, individual → batched.
The frame includes waiting for the GPU. It excludes the previous
renderer setup, including texture uploads, and does not measure
time to first display.

| View | Pages sharing buffers | Buffers | CPU upload | GPU mesh copies | First frame |
| --- | ---: | ---: | ---: | ---: | ---: |
| Full walk | 106 | 9 | 36.939 → 11.465 | 1.738 → 1.739 | 76.673 → 45.378 |
| Full crossing | 111 | 11 | 43.061 → 17.968 | 2.659 → 2.664 | 111.532 → 79.552 |
| Lean walk | 104 | 9 | 32.165 → 8.588 | 1.196 → 1.196 | 60.008 → 29.818 |
| Lean crossing | 106 | 9 | 33.704 → 9.777 | 1.343 → 1.343 | 73.862 → 44.005 |

CPU upload and first-frame wall time fell in all 24 pairs. The
2,160-frame Full walk ended with 242,652 bytes stranded in the
15,794,220 bytes initially grouped. A separate six-run sweep per view
tried 256 KiB, 2 MiB and 16 MiB batches with a 64 MiB ceiling.
Full walk median CPU upload was 21.266, 13.572 and 7.639 ms respectively.
The largest groups tied the lifetime of up to 16 MiB to a single
page and grouped 65,483,316 bytes at the crossing. The 2 MiB limit
keeps most of the first-frame benefit with less risk of retention.

We also tested [GPU upload heaps](https://microsoft.github.io/DirectX-Specs/d3d/D3D12GPUUploadHeaps.html)
per page on the same device. Four interleaved 360-frame Full walks
per mode produced 44 post-warmup upload frames per mode. Replacing
every staged copy reduced GPU mesh p95 on those frames from 0.354
to 0.001 ms but raised CPU upload p95 from 2.131 to 3.302 ms.
Keep the default-heap path for streaming. Retest with different
workloads and memory architectures before changing that choice.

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

## Sun shadows on the reference renderer

The two directional depth maps follow the camera on a texel grid.
Use the projected model box on both light axes, expanded by an allowance
for the maximum branch or ground-cover motion. A tree behind the camera
can still shadow the path, reflection, light shafts or indirect light.
Exclude casters from the far map only when the expanded footprint fits
inside the start of the blend band with another four far texels to spare.

A tree's projected trunk-to-crown segment at the root's elevation selects
branch detail for shadows crossing the walking area. Other distant trees
retain their silhouette. This is a stable detail heuristic across camera
motion. It does not exclude a tree from the map. Changes to the sun or
a different walk boundary may change the selection. In the near map,
small stones, twigs and roots can use their last level when its clustering
grid width times scale is under 1.6 shadow texels. The pack format and
clustering widths are unchanged. The per-material counts in the capture
report include submitted geometry before clipping or alpha rejection.

A separable tent now weights four bilinear comparison reads to filter
coverage between texel centers. Surface shadows and light shafts both
blend from 82% to 98.4% of the near extent. Retain 26 shaft steps, the
existing map sizes, per-frame wind updates and the main view's material
filtering. Cap anisotropy at two for distant shadow cutouts. See the
[shadow mapping reference](https://learn.microsoft.com/en-us/windows/win32/dxtecharts/cascaded-shadow-maps)
for background on snapping, comparison filtering and transitions.

### Matched camera experiment

The baseline was the release player from `e6f08d2`. Compare on the same
Windows machine and driver as above, using `creek --size 1080 trace PACK
queued 360 walk` and the fixed `crossing` camera. Run each pair in order
A/B, B/A, A/B for both quality settings. Both paths span ticks 0–930,
including the wind and particle updates. Pool 1,080 rows per cell and
compute nearest-rank percentiles. Sum the near and far durations for
each frame before taking percentiles. GPU times are p50 / p95 / p99 in
milliseconds. Triangle counts are median millions for those two maps.

| Quality and camera | Shadow triangles before → after | Sun maps before | Sun maps after | GPU total before | GPU total after |
| --- | ---: | ---: | ---: | ---: | ---: |
| Full walk | 6.858 → 5.744 | 1.918 / 1.971 / 2.005 | 1.640 / 1.662 / 1.809 | 8.410 / 9.207 / 9.503 | 8.214 / 8.916 / 9.106 |
| Full crossing | 7.469 → 6.191 | 2.010 / 2.181 / 2.196 | 1.706 / 1.809 / 1.823 | 9.857 / 10.130 / 10.301 | 9.627 / 9.851 / 9.981 |
| Lean walk | 5.534 → 4.603 | 0.801 / 0.821 / 0.828 | 0.710 / 0.723 / 0.729 | 3.829 / 4.312 / 4.362 | 3.752 / 4.281 / 4.330 |
| Lean crossing | 6.104 → 4.866 | 0.856 / 0.871 / 0.873 | 0.725 / 0.737 / 0.738 | 4.034 / 4.097 / 4.223 | 3.956 / 4.016 / 4.140 |

Full walk near/far p50 moved from 1.077/0.837 to 1.027/0.620 ms.
The extra projection work increased CPU encode p50 from 1.347 to
1.411 ms. Main shading with the new shadow filter took 5.094 ms versus
5.037 ms. Full walk CPU frame p95 moved from 9.317 to 9.051 ms. Lean
walk CPU frame p99 moved from 4.553 to 4.573 ms. Single outliers can
still be slower. Recheck CPU-limited configurations separately.

A prototype that drew overlapping levels for a camera-dependent tree
transition increased far shadow time. Two cached 2048² D32 static
layers would require another 32 MiB plus depth copies or a merge.
[wgpu 26 depth copies](https://docs.rs/wgpu/26.0.1/wgpu/struct.CommandEncoder.html#method.copy_texture_to_texture)
require the whole texture extent. Defer that experiment to the native
renderer. Preserve this path for comparison.

### Visual checks

Compare all 12 daylight and dusk views at 1080p, with gale wind at dusk,
plus the night camp and a Lean HD album. Mean absolute daylight RGB
change was 0.68 on an 8-bit scale, with 0.46% of pixels changing by more
than 24 in any channel. The corresponding dusk figures were 0.79 and
0.63%. The largest single-channel dusk difference was 212. Inspect
the brook, contact shadows, alpha edges and moving highlights even when
the mean is low. An immediate daylight retake matched all 12 PNGs.

With gale wind, compare HD clips starting at tick 300, stride two,
for 60 frames on `walk` and 48 at `crossing`. The mean absolute change
in signed RGB difference between consecutive frames was 0.91 and 0.69
respectively. These figures measure a change in rendered output and
include real motion. They cannot certify absence of shimmer or prove a
quality gain. Keep fast motion, low sun and unusual custom scenes in
the [renderer migration checks](windows-renderer.md).

### Displayed workload

On the same 1920 × 1080, 240 Hz monitor, run the updated release player
with `--size 1080 --profile N` and either `--fps 60` or `--fps unlimited`.
Use `tour` for movement and `play` with no input for a stationary camera.
The capped runs used 360 frames each. Uncapped runs used 540 for Full
and 900 for Lean. Poll board utilization and power at 200 ms intervals,
excluding startup and the first measured second. There were 12–25
board samples per run.

| Preset and view | Frame starts/s capped / uncapped | Mean GPU busy (%) | Mean board power (W) |
| --- | ---: | ---: | ---: |
| Full moving | 60.0 / 110.0 | 52 / 100 | 169 / 279 |
| Full stationary | 60.0 / 114.0 | 51 / 100 | 167 / 281 |
| Lean moving | 60.0 / 241.3 | 25 / 100 | 83 / 278 |
| Lean stationary | 60.0 / 247.0 | 25 / 100 | 82 / 282 |

These short observations include other desktop GPU work. Frame starts
can exceed physical scanout. Wall-clock runs cover different tick ranges
and cannot isolate the change in shadow cost. Use the fixed tick traces
for that comparison.

## Reusing static placement data

The renderer keeps a packed instance record, a horizontal distance bound
and transformed bounds per immutable site placement. The first pass over
a site builds the cache. Replacing the site rebuilds it. The sample has
36,266 placements, so 100 bytes per placement cost about 3.46 MiB of CPU
memory before vector overhead and reused draw lists. Wind, light, camera,
detail selection, fades and page residency still update each frame. The
renderer retries pending page requests, including the case where a later
instance needs the highest level immediately.

Compare Windows x64 release builds of the combined viewer at `a02b57a`
and with this change, using the [native renderer](direct-forest.md) with
validation off, the same RTX 4070 Ti (621.47) and the same pack. For each
preset and camera, run six interleaved pairs, reversing the starting order
after the first three. Use `--quality full` or `--quality lean` followed by
`creek --backend native --size 1080 trace PACK queued 360 CAMERA`. Pool the
2,160 samples per build and row. The camera, ticks, settings and submitted
triangle counts matched in each pair.

Times are in milliseconds, before → after. CPU encode includes preparation
and command recording. CPU frame includes waiting for a free frame slot.

| Preset and view | Encode p50 | Encode p95 | Encode p99 | GPU p50 | CPU frame p99 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Full walk | 1.261 → 1.052 | 2.183 → 1.843 | 2.830 → 2.653 | 7.381 → 7.383 | 8.889 → 8.950 |
| Full crossing | 1.450 → 1.228 | 2.185 → 1.778 | 2.670 → 2.436 | 8.192 → 8.172 | 9.210 → 9.141 |
| Lean walk | 0.804 → 0.662 | 1.304 → 1.257 | 1.999 → 1.761 | 3.369 → 3.382 | 4.345 → 4.403 |
| Lean crossing | 1.025 → 0.785 | 1.210 → 1.059 | 1.457 → 1.416 | 3.550 → 3.546 | 3.892 → 4.012 |

The median encode cost fell in all 24 pairs. GPU throughput stayed similar,
with more CPU time waiting for a slot. Frame p99 increased in three rows.
The largest Lean crossing encode took 9.984 ms after the change versus
2.274 ms before. The first frame waits for required detail. Later queued
frames use the same background page worker as unpaused play. For
example, the dedicated and combined native viewers can admit pages on
different frames. The paired runs above had the same triangle counts
at each tick. This does not bound the cost of a later page arrival.

Compare the twelve Full daylight shots, a night camp view, twelve Lean
shots and two gale walk clips (60 frames from tick 300 and 40 at dusk from
tick 752, strides two and four). Of 176,256,000 pixels in 125 paired images,
38 changed by at most one code value per channel. The renderer also shows
small variations on repeated captures around the fire.

## Depth order on the direct queue

For the main and reflected views the native renderer now groups intact
draws into four-metre bands along each view's forward axis. It estimates
the smallest view-space depth from the first, middle and last
instance origins, saturating at the band starting at 180 metres.
Terrain and long batches can span multiple bands. This estimate only
chooses submission order. Draws keep their previous order within each
band. Shadows, mesh detail, shaders and depth tests are unchanged.

The aim is to reject hidden work earlier. Alternating the old order,
two- and four-metre bands after opaque geometry, a mixed group and
four-metre bands across all materials favoured the last option in a
preliminary trace. The renderer still pays for CPU binning and can
change pipeline and material more often.

### Paired runs

Compare the dedicated release player at `7e2a2a9` with this revision.
On an RTX 4070 Ti (621.47) and i5-13500, alternate the binaries for
six pairs per row. Use `--quality full` or `--quality lean` followed
by `creek --size 1080 trace PACK queued 480 CAMERA` with validation off.
Pool 2,880 measured frames per build per row. Times are in milliseconds.

| Preset and camera | GPU p50 | GPU p95 | GPU p99 | Main p50 | CPU encode p50 | Frame p99 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Full walk | 7.405 → 7.282 | 7.854 → 7.812 | 8.042 → 7.974 | 4.250 → 4.104 | 0.945 → 0.928 | 8.847 → 8.679 |
| Full crossing | 8.230 → 7.960 | 8.351 → 8.075 | 8.453 → 8.146 | 4.945 → 4.726 | 1.142 → 1.119 | 8.845 → 8.550 |
| Lean walk | 3.394 → 3.300 | 4.036 → 3.991 | 4.104 → 4.033 | 2.425 → 2.340 | 0.601 → 0.605 | 4.467 → 4.485 |
| Lean crossing | 3.567 → 3.481 | 3.614 → 3.529 | 3.647 → 3.651 | 2.554 → 2.485 | 0.753 → 0.787 | 4.255 → 4.300 |

Camera, tick, settings, pack directory, shader and submitted triangle
counts matched for each sample. Both main and total GPU medians fell
in all 24 pairs. Total GPU p99 fell in 21. The change costs some CPU
time in Lean. Both Lean frame p99s rose, and the slowest Lean walk frame
took 13.479 ms versus 8.470 ms. Reflection p50 on the Full walk rose from
0.573 to 0.583 ms. This comparison measures queue throughput without
presentation. It does not measure fragment invocations or prove the same
speedup on other hardware.

### Image checks

Use the [capture commands](fir-creek.md) with the default scene and
compare the builds using `forest_compare images`. Capture daylight albums
at tick 146 with default wind at 1080p and calm at 1440p. Also record
1080p gale walks at dusk in Full (40 frames from tick 752, stride four)
and by day in Lean (60 frames from tick 300, stride two). Draw order
can break depth ties differently. Across these 124 pairs, 32 of
276,480,000 pixels changed by more than 24 codes in any RGB channel.
The largest channel change was 71 in the Lean walk.

For a separate 3840 × 2160 check, shoot `crossing` at tick 146 with
`--size 2160` on all three backends. The dedicated player, its retake
and the combined native viewer produced the same pixel digest. Relative
to native, wgpu DX12 differed by more than 24 codes at six pixels and
wgpu Vulkan at 2.068% of pixels. These across-backend results include
sampling differences discussed in [the migration notes](direct-forest.md).

## Native shadow casters

The [draw counters](#indexed-draw-diagnostics) identify alpha-tested branch
cards as the main source of pixel shader invocations in the near sun
map. Two changes reduce work without reducing detail or changing the
shadow filter.

1. On pinned pages, the player recognizes the cooker's exact four-vertex
   `sprays` cards, including their diagonal and winding. An extra index
   range sorts whole cards by descending local Y of the first corner,
   breaking ties by source order. This is a cheap approximation to
   drawing upper foliage first. No camera or per-frame sort is needed.
   Only the near sun view uses this range. Each instance still uses its
   original vertices, alpha map, bend and wind field.
2. A zero cutout flag selects a depth-only
   [graphics pipeline](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/ns-d3d12-d3d12_graphics_pipeline_state_desc)
   for opaque geometry, including the terrain. The vertex program,
   depth bias, comparison, root layout and descriptors match the
   cutout path. The new pipeline omits the pixel shader. All other
   materials keep their alpha test. This adds one prebuilt pipeline
   in each preset.

A page must pass the ordinary pack checksum and layout checks first.
The budget reserves **all** reachable page levels before assigning any
spare space to extra indices. The extension is capped at 256 KiB across
all pinned pages. If a complete range does not fit or the topology differs,
keep the original. The reference pack adds 185,568 bytes of indices for
7,732 cards, including 6,316 on the three adult fir middle levels. The
same 185,568 bytes are uploaded once in warmup. The stream includes
them in its pinned and resident byte counts. They do not increase
source bytes read. Each native vertex and index view must stay aligned,
ordered and in bounds. Index values are checked for each distinct pair
of ranges, even when two ranges share the same vertices.

### Alternatives and scope

We left the reference renderer unchanged. Sorting whole trees along
the sun direction made little difference. Applying the new index order
to all passes changed 922 of 24,883,200 pixels by over 24 codes in a
12-frame gale clip looking up at the canopy. Separating the near
shadow indices preserves draw order in the main view, reflection, far
cascade and local lights. Grouping opaque draws before all cutouts was
also slower in a short Full walk trial.

An earlier depth-only experiment on the first direct renderer was
inconclusive. With the current dedicated player we rotated three builds
for three runs of 300 queued frames at 1080p. Full walk near-shadow
medians were 1.153 ms on the baseline, 1.068 with the separate indices
and 1.044 with both changes. Lean walk medians were 0.498, 0.493 and
0.480 ms. The incremental effect of the opaque pipeline is small on
this card. Recheck other devices and scenes before generalizing.

At `--tick 466 --size 1080 workload PACK walk`, Full near-shadow
pixel shader invocations fell from about 123.7 to 101.6 million, and
Lean from 31.8 to 28.8 million. The following timings use ordinary
`trace` runs without draw counters.

### Matched traces

Compare the dedicated release player at `234a886` and this revision
on an RTX 4070 Ti (621.47) and i5-13500. Alternate the starting build
for six pairs per row. Use `--quality full` or `--quality lean`,
then `creek --size 1080 trace PACK queued 480 CAMERA`. Leave history
and validation off. Pool 2,880 frame samples per build per row.
All times below are in milliseconds.

| Preset and camera | Near p50 | Near p95 | Far p50 | GPU p50 | GPU p95 | GPU p99 | Frame p99 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Full walk | 1.158 → 1.051 | 1.185 → 1.076 | 0.684 → 0.678 | 7.266 → 7.136 | 7.802 → 7.635 | 7.971 → 7.772 | 9.371 → 9.099 |
| Full crossing | 1.225 → 1.120 | 1.245 → 1.141 | 0.687 → 0.680 | 7.974 → 7.879 | 8.079 → 7.969 | 8.167 → 8.048 | 8.606 → 8.560 |
| Lean walk | 0.500 → 0.482 | 0.516 → 0.498 | 0.268 → 0.266 | 3.304 → 3.284 | 4.015 → 3.979 | 4.074 → 4.040 | 4.518 → 4.580 |
| Lean crossing | 0.510 → 0.496 | 0.525 → 0.510 | 0.269 → 0.267 | 3.473 → 3.459 | 3.524 → 3.509 | 3.553 → 3.532 | 4.022 → 3.953 |

All 24 pairs had lower median GPU time and lower near-shadow p50,
p95 and p99. GPU p99 fell in 21 pairs and frame p99 in 16. The
submitted triangle counts, camera samples, scene, lighting, effects,
pack directory, quality settings and post-warmup upload totals matched.
These traces exclude presentation and do not predict power savings.

The Lean walk frame p99 rose slightly. The slowest Full walk frame
also rose from 17.142 to 30.102 ms. In the second candidate run at tick
44, CPU upload work for a 224,268-byte page took 29.240 ms while the
GPU mesh copy took 0.011 ms. At that tick all five other candidate
runs spent less than 1.6 ms on the entire CPU encoding step. This
does not isolate the cause of the outlier. Keep measuring per-page
upload costs separately from steady shadow work.

- Baseline player SHA-256 `522d84c10af0f8c6a165f062b7ef490c2e8bcfd2bfc4f6d73c42ac3ddb246379`
- Candidate player SHA-256 `c15e188c9e1b59281f2d7637ea6824e2ef663d9062dd28a712375155b7493275`

### Shadow image checks

Repeat the [daylight albums and gale walks](#image-checks) above,
then add a Full gale clip with `--temporal wind` and
`clip PACK canopy 140 24 1 NEW_DIR` at 1080p. Also capture `crossing`
at tick 146 at 3840 × 2160. Use `forest_compare images` on each pair
of directories. Across 149 pairs, 43 of 334,540,800 pixels changed,
with a maximum absolute RGB channel difference of one 8-bit code.
The 4K shot and all 24 frames with wind history matched exactly.
The native debug layer and GPU validation completed on separate
diagnostic runs with the reference pack.

## Native reflection visibility

Use `triangles[1]` under `samples` to see whether a frame actually
submitted reflection geometry. The `reflections` setting still describes
the requested look. Use the reflection timestamp for measured time.
A skipped interval can still cost a timestamp quantum.

The [receiver test](../viewer/src/expedition/gpu/woodland/stream/native/water.rs)
uses the same grid as the main depth pass. The
[composite shader](../viewer/src/expedition/gpu/woodland/finish.wgsl)
can sample the mirror only where a downward ray reaches the water plane
in front of the scene and before view depth 65. First test the steepest
ray. Then test the viewing frustum against low terrain patches. A patch
covers six by six cells, including all boundary vertices. If solid ground
starts below the near plane rays and rises above the water plane along
every such ray, it blocks the mirror.

Allow for the offset between pixel centers and the
[multisampled depth](https://learn.microsoft.com/en-us/windows/win32/direct3d11/d3d10-graphics-programming-guide-rasterizer-stage-rules).
Retain uncertain views, including those near the ground or with a view
over the terrain rim. Below 720 pixels in height or above a 3:1 aspect
ratio only the plane test runs. Revisit these bounds when changing
projection, raster samples, terrain displacement or the water shader.
The test affects the native renderer only. Wind history contains the
HDR scene before water compositing and survives a visibility change.
Changing the requested reflection setting still invalidates history.

A trial [scissor rectangle](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-id3d12graphicscommandlist-rssetscissorrects)
on the reflected view retained its draw and vertex work. Two pilot
pairs gave inconsistent results. Keep the full reflected view whenever
a receiver may be visible, including geometry outside the main camera.

### Reflection traces

Use the two dedicated release players below on the same RTX 4070 Ti
(621.47) and i5-13500. Alternate the first build, five pairs per camera,
with `--quality full creek --size 1080 trace PACK queued 480 CAMERA`.
Use the default scene and pack, validation and temporal history off.
Each row pools 2,400 frames per build. Times are in milliseconds.

| Camera | Skipped in candidate | Mirror p50 | GPU p50 | GPU p95 | GPU p99 | Frame p99 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| camp | 2,400 / 2,400 | 0.481 → 0.000 | 7.322 → 6.845 | 7.558 → 7.207 | 8.158 → 7.832 | 8.574 → 8.090 |
| canopy | 2,400 / 2,400 | 0.047 → 0.000 | 6.902 → 6.840 | 7.564 → 7.204 | 8.286 → 7.882 | 8.914 → 8.141 |
| crossing | 0 / 2,400 | 0.634 → 0.648 | 7.841 → 7.881 | 8.019 → 8.053 | 8.732 → 8.546 | 8.871 → 8.691 |
| walk | 805 / 2,400 | 0.590 → 0.575 | 7.203 → 7.004 | 7.806 → 7.378 | 8.277 → 8.062 | 9.023 → 8.655 |

Median GPU time fell in all five pairs on each of the three views
with skips. It rose in all five pairs on `crossing` where the mirror
stayed visible. Budget for that small regression when choosing views.
On the walk, the last 161 frames per run skipped the pass starting at
tick 619. Every pair matched main and sun triangle counts and matched
reflection triangles wherever the pass ran.

The samples include stalls in the third round. The longest candidate
frame in `camp` took 524.489 ms with 517.852 ms in submission. A nearby
GPU sample spent 519.516 ms inside the near shadow interval. The next
baseline run in `canopy` reached 228.040 ms with 220.502 ms in submission.
The timings do not isolate the cause. On walk tick 36 the candidate
also recorded 33.299 ms in CPU encoding, including 32.208 ms uploading
one 3,114,972-byte mesh page. The GPU copy took 0.130 ms. Check upload and
submission times before drawing conclusions about worst cases.

- Baseline player SHA-256 `c15e188c9e1b59281f2d7637ea6824e2ef663d9062dd28a712375155b7493275`
- Candidate player SHA-256 `54d689f6878896a65b3a99657b2f83d95cb811bd39da9a8d1e1abf624cb69e2a`

### Reflection image checks

Retake the two daylight albums and the Full dusk walk from the
[image checks](#image-checks) and the gale canopy clip from the
[shadow checks](#shadow-image-checks). Also compare the walk through the
visibility transition with `--wind gale creek --temporal wind --size 1080
clip PACK walk 506 56 4 NEW_DIR`. Compare 24 additional views per
scene at tick 307 with `--reflections only --wind gale`, ripple 3,
seed 7 and width 0.65 at 720p, then seed 304 and width 2.6 at 1080p.
Include a turn with focal lengths 0.75 to 5 and views near the ground
and above the rim. All 48 reflection-only images matched. Across the
192 pairs, 123 of 389,836,800 pixels differed, at most one 8-bit RGB
code per channel. The debug layer and GPU validation ran separately
at 720p on walk and camp respectively.
