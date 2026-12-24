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

## Exact image checks

Take **both** native captures with [`creek --exact`](../../../docs/particle-blending.md).
For two existing directories, run one of the following commands.

    cargo run --frozen --release --no-default-features --example forest_compare -- --exact images BASE_DIR OTHER_DIR
    cargo run --frozen --release --no-default-features --example forest_compare -- --exact pack-images BASE_DIR OTHER_DIR

Both records must show native D3D12, 4× MSAA and `split-4x-v1`.
Recapture any standard or unmarked input. The offline tool cannot
change how a saved PNG was blended. It applies the usual checks on
the capture or pack pair, then reports `identical`. A single differing
channel fails the command after it writes the comparison and optional
heatmaps. Without `--exact`, the commands still report differences
for visual review.

## Review images offline

Create a new directory for a short review. These commands run from
`viewer`. Both optional labels must be present together. Each accepts
1–24 letters, digits, internal spaces or `-+()._/`.

    cargo run --frozen --release --no-default-features --example forest_compare -- gallery BASE_DIR OTHER_DIR NEW_DIR
    cargo run --frozen --release --no-default-features --example forest_compare -- pack-gallery BASE_DIR OTHER_DIR NEW_DIR "Full sheets" "Crown outline"

The first form accepts the same inputs as `images`. The second applies
the [two-pack checks](#compare-two-cooked-packs). Choose inputs with
matching camera and tick schedules. A gallery accepts up to 120 frames
and 110,592,000 pixels per side. This fits a 12-camera 4K album or a
53-frame 1080p clip. For longer runs, use `images` or `pack-images`
to find the interval of interest and capture just that interval.

Check the exit status before opening `index.html`. The first page
shows the earliest frame with the highest mean RGB error. Navigate
with the arrows or select a bar. Each bar shows mean absolute error
relative to the largest frame mean in this run. Split displays the
left half of A and the right half of B. Switch between A, B and
Difference without changing frame. The map shows the largest channel
difference per pixel, scaled by eight in red and two in green with
each channel capped at 255. Use 1:1 to see the original CSS pixel
dimensions and scroll. Locate marks the first pixel with the largest
channel difference. The two nearest-neighbor crops use the same
49 × 49 source region and shift inward at image edges.

The tool checks each decoded image and writes fresh PNGs from verified
pixels. Labels only appear as text. The page uses local HTML and CSS
with no scripts, network requests, engine or running server. Keep
the whole directory together. Read `gallery.pages` in `comparison.json`
for each frame's HTML, base, other and difference files in capture order.
The JSON indices start at zero. The displayed frame numbers start at
one. The JSON includes device, build and
asset evidence. Inspect it before sharing the folder. Failed runs can
leave an incomplete directory.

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

## Compare temporal stability against a spatial reference

    cargo run --frozen --release --no-default-features --example forest_compare -- stability SUBJECT_DIR REFERENCE_DIR [X,Y,W,H]

Use clips with at least two frames and the same camera schedule and
rendering inputs. Capture the reference at twice the width and height
and leave temporal rendering disabled there. The subject can use the
default renderer or the `wind-v1` temporal mode with a stride of at most four
ticks. Check the same scene,
ticks, lenses, wind, light, look, pack, executable, shaders, renderer,
compiler and adapter. The command verifies capture sidecars, frame
order, image dimensions and each decoded pixel digest. It checks
each renderer target size against its own clip before allowing the
size difference. All other renderer evidence must agree apart from
the recognized subject temporal key.

To measure a mesh change against a more detailed pack, keep temporal
rendering off on both sides and select `pack-stability`. Use the same
double-resolution reference clip for every candidate.

    cargo run --frozen --release --no-default-features --example forest_compare -- pack-stability SUBJECT_DIR REFERENCE_DIR [X,Y,W,H]

This variant requires different pack directory digests. It reports the
subject digest under `provenance.base` and the reference digest under
`provenance.other`. The camera, renderer and image checks still apply.
The metrics now include differences in assets as well as sampling.

The optional ROI uses subject pixel coordinates from the top left.
An omitted ROI uses the complete subject frame. The reference is
box averaged in linear light over the corresponding 2 × 2 source
pixels. The output reports absolute same-time luminance error and
magnitudes of the first and second differences of the signed error.
The second difference requires three frames. Per-pixel p95 and p99
use 1/4096 luminance bins. PNGs are decoded sequentially and only
luminance in the current ROI plus per-pixel history is retained.

The edge gradient ratio compares the subject and reference at strong
reference edges. The report also counts reference edges that disappear
while a subject edge remains, and newly visible reference edges that
remain weak in the subject. An empty cohort returns a null fraction.
Both fractions are clues for reviewing the paired images. Thin
geometry, disocclusion, the spatial reference filter, and differences
in edge placement can also produce these signals. Use a static
camera and controlled wind to study foliage shimmer. A walking
clip measures residual changes relative to the matching reference
in screen coordinates. Keep flames and interface elements outside
the ROI if the question concerns foliage.

## Compare builds against one reference

Use `build-stability` when a change to an executable or shader can also
change its high-resolution output. Capture two equal-size clips plus
one double-size spatial clip from the base executable. Hold the pack,
scene, camera schedule, wind, quality, rendering mode and hardware
fixed. Here `$Base` and `$Other` point to native forest players and
`$Pack` points to one archive. Use fresh directories.

```powershell
& $Base  --wind gale creek --size hd   clip $Pack canopy 140 8 1 before
& $Other --wind gale creek --size hd   clip $Pack canopy 140 8 1 after
& $Base  --wind gale creek --size 1440 clip $Pack canopy 140 8 1 reference
cargo run --frozen --release --no-default-features --example forest_compare -- build-stability before after reference
```

An optional fourth argument `X,Y,W,H` selects the same region in both
subjects. The base and reference must pass ordinary `stability` checks.
Both subjects can use the same supported temporal mode. The reference
always has history off. The other build must change the executable
or shader digest. A native DXIL artifact digest may change with it.
The compiler identity, toolchain evidence, cover shader, target,
adapter, settings and inputs must still agree. Use the same machine
and driver and record the changes between builds separately.

`metrics.base` and `metrics.other` use the same decoded reference pixels
for each tick. `metrics.other_minus_base` reports signed differences of
the three error means and the edge ratios. A negative error difference
means closer agreement with that reference. Missing observations remain
null. A smaller gradient ratio can also mean lost detail. Check the
gallery before choosing a filter.

The three provenance records include `frame_hashes_sha256`. This is
the SHA-256 of the ordered, lowercase, 64-character hexadecimal RGBA
digests concatenated as ASCII without separators. Compare reference
identities when evaluating more than one candidate.
