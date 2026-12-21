# Compare Fir Creek runs

Run from the viewer directory with the pinned Windows Rust toolchain.

    cargo run --frozen --release --no-default-features --example forest_compare -- images BASE_DIR OTHER_DIR [FRESH_HEATMAP_DIR]
    cargo run --frozen --release --no-default-features --example forest_compare -- timing BASE_TRACE.json OTHER_TRACE.json

Images use the full schedule and decoded RGBA hashes in each format-1 creek.json.
Scene and look sidecars, forest pack identities, dimensions, cameras, ticks and
lenses must match. Binary, shader and adapter differences are reported. A pixel
differs if any RGB channel differs. The outlier fraction uses maximum RGB
channel error greater than 24. MAE, RMSE and nearest-rank quantiles use all RGB
channels. Each frame reports the first pixel with the largest change in
`peak_pixel`, or null on a match. Coordinates start at zero in the top left.
For clips, temporal error is the absolute change in signed RGB error
between successive matched frames. A static color shift therefore does not
count as a temporal residual. Camera albums do not have temporal order.

The optional heatmap path must be a new directory outside both captures, with
an existing parent. All heatmaps use the same scale and black means identical.
comparison.json is written after all frames are read and checked. An errored
run may leave partial heatmaps. Use the process exit code and completed report.

Timing accepts deterministic format-1 serial or queued offscreen traces. It
checks paired ticks, camera, size, the look, content, the GPU adapter identity
and the timing setup, then calculates independent CPU and GPU distributions
from raw samples. Warm-up is excluded. Percent changes use the base quantile
as denominator and a zero baseline has no percent change. Paired differences
also have quantiles across the corresponding ticks. Backends can expose
different driver identifiers, so cross-backend runs require independent
verification of the physical adapter, installed driver and test conditions.
Window traces have no matched offscreen tick schedule.

When both records include renderer evidence, the offscreen target format,
sRGB encoding, sample count and scene MSAA must match. The comparator also checks
renderer size when present against the effective dimensions in the capture or
trace. A historical record can lack renderer metadata. Its raw results remain
comparable, with the missing configuration evidence marked in JSON. Renderer,
compiler, adapter and shader provenance remain visible for both sides.

The trace look and standalone effect records must agree when both are present.
Triangle workloads are compared by pass and paired tick when recorded. A
workload change is reported alongside the CPU and GPU timings, with changed
sample counts and the first differing tick. A timing change at different
triangle workload does not isolate a backend's cost at equal work.

A comparison reports differences. It does not certify visual parity,
performance improvement, host identity, or that two pass labels measure the
same GPU work across implementations.

## Compare two cooked packs

Use the same executable to capture or trace both packs. Keep the camera,
lighting, wind, rendering settings and hardware fixed. Use this mode to
check an asset change such as a new mesh layout or a silhouette mesh.

    cargo run --frozen --release --no-default-features --example forest_compare -- pack-images BASE_DIR OTHER_DIR [FRESH_HEATMAP_DIR]
    cargo run --frozen --release --no-default-features --example forest_compare -- pack-timing BASE_TRACE.json OTHER_TRACE.json

The directory digests must differ. The tool requires matching executable,
shader, cover shader, full look and renderer records. Both sides need
compiler and hardware identities. Timing also checks the pass columns
and timestamp period. The scene, camera and per-frame checks above still
apply. Each side carries its own `directory_sha256` in `provenance`.
The `comparison` field reports `pack-images` or `pack-timing`.

The tool cannot tell which assets changed from the two hashes. Record
the cook inputs and inspect the changed regions separately. Use the
ordinary `images` and `timing` modes for renderer changes with a fixed pack.
