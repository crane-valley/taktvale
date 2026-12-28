# First launch without a stage pipeline library

When a player has no saved library, the driver builds pipeline state
objects (PSOs) from the packaged DXIL. The main scene PSO was still
holding up the first frame on [two threads](stage-pipelines.md#reduce-work-without-a-saved-library).
Picking a smaller pixel program for each known material set cut the
wait by a median of 20.9 ms across 42 paired starts. The median
paired saving through the first hidden Present was 20.4 ms, with
substantial variation across runs and views.

## Pick one scene program

[DXC](../tools/forest-shaders/src/stage.rs) compiles the alternatives at
build time. [Program](../rhi/d3d12/src/stage/pipeline.rs) selects one
before opening the cache. The choice adds no draw or later compilation.

| Player | Why the smaller program works | Scene shader |
| --- | --- | --- |
| Timber Crossing | Background clear, no sky triangle | `linear_ground_ps` with lamp shadows, `linear_plain_ps` without |
| Bellback | Court only, no trail or lamp shadow | `painted_court_ps` |
| Emberford | One stage can enter the court and return to the trail | `painted_trail_ps` |
| Alder Reach | Ordinary water, no trail | `settlement_local_ps` in Full and Lean |
| Ridgewater | Trail and distant peaks, no lamp shadow | `valley_trail_ps` |

Use `Stage::prepare_with_device` for open-ended content. It requests
`Materials::All`. A zero lamp shadow size sets the uniform width to
zero, so Painted and Valley can omit lookups and keep the light.
For `Stage::prepare_with_materials`, the declaration must cover
replacement meshes, actors and rig parts throughout the stage lifetime.
`NoSky` rules out tag 20 and `NoTrail` rules out [40 and 41](../viewer/bellback/src/arena/trail.rs).
Tag 2 is ordinary water. Unsupported combinations use a broader shader.

Tests inspect the [court](../viewer/bellback/src/arena.rs),
[village](../viewer/src/expedition/camp/tests.rs) and
[crossing](../viewer/timber-crossing/src/tests.rs). The [rig reader](../viewer/src/parts.rs)
restricts tags to 3, 6, 8, 19 and 21–24. Change the material declaration
if adding a new tag. The stage does not scan vertices to make this choice.

The [shader](../rhi/d3d12/src/stage/stage.hlsl) shares the highlight calculation for ordinary
and flowing water and keeps each material's coordinates. Mutually
exclusive patina, wood grain and bark paths reuse the same inlined
noise calculation. Sun filtering keeps 16 samples and the village
keeps 12 unrolled local shadow taps in Full. Folding the distant peaks
into the ground branch shrank Valley further but changed one green
channel by one code on a field trip. Keeping the early return restored
the original image.

## What costs time

The [forest](direct-forest.md#overlapping-cold-builds-with-material-uploads)
already hid 180–192 ms of PSO work behind other tasks, with median
waits of 5.5–7.0 µs. The two [Vulkan rooms](cold-startup.md) use a
different backend. The [stage](stage-pipelines.md#new-executable-paths)
still waited tens of milliseconds for a scene PSO on an empty cache.

[NVIDIA's PSO guidance](https://developer.nvidia.com/blog/advanced-api-performance-pipeline-state-objects/)
identifies shader complexity as a source of compilation cost.
In a two-process diagnostic under variable load, replacing procedural
noise (`veil`) with a constant cut the median Valley call from 169 to
57 ms and Settlement from 187 to 81 ms. The compiler can fold downstream
work too. This isolated a useful lead but changed the picture. We kept
the noise and removed duplicate evaluations and unused paths.

## Isolate the scene pipeline

In six processes at new paths, open one device per process. Use
matching root signatures, the same vertex stage for each pair, 4× MSAA
and an RGBA8 sRGB target. Keep all states alive. Rotate and reverse
the order across processes and repeat within each process. There is no
game, window, command queue, application library or runtime DXC
invocation. Load the DXIL and create the root signature before
starting the timer. Bellback and Emberford share the reference Painted
call. Only the final column is in **microseconds**. This control
excludes the single-sample variants.

| Player | Scene call, ms | Paired saving | Faster | Repeat, µs |
| --- | ---: | ---: | ---: | ---: |
| Ridgewater | 116.3 → 104.2 | +15.8 | 6/6 | 21.0 → 20.0 |
| Alder Reach | 119.3 → 94.0 | +30.5 | 6/6 | 24.0 → 31.5 |
| Bellback | 76.9 → 52.6 | +27.1 | 6/6 | 20.5 → 23.5 |
| Emberford | 76.9 → 68.8 | +7.9 | 6/6 | 20.5 → 21.5 |
| Timber Crossing with Cedar | 38.9 → 21.3 | +16.7 | 6/6 | 26.5 → 18.0 |

The median paired savings ranged from 7.9 to 30.5 ms, with a shorter
first call for every selected program in all six processes. The
Windows calling-thread counter moved in roughly 15.6 ms steps. It
reported less CPU time in 25 comparisons and the same in five.
System CPU use was 29.1–43.6% during these controls. The driver call
can include validation, cache lookup and native compilation. The
comparison cannot separate those internal costs.

## First launch at a new path

For each view, six pairs used empty application directories and new
paths. The reference ran first in three pairs, the candidate in three.
All times are milliseconds. The PSO span includes the library lookup.
The join measures how long the owner waits for the scene worker
after preparing resources. Each arrow compares medians. The saving
is the median of the reference minus the candidate **within each
pair**. The last column counts earlier returns from the first hidden
Present.

| Player | Scene PSO | PSOs + open | Join wait | First Present | Paired saving | Earlier |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Ridgewater | 136.9 → 139.2 | 137.8 → 139.9 | 89.8 → 99.1 | 471.1 → 424.6 | -10.7 | 2/6 |
| Alder Reach | 153.3 → 111.8 | 154.5 → 112.6 | 79.6 → 46.7 | 460.5 → 420.5 | +7.3 | 3/6 |
| Bellback | 133.2 → 71.3 | 134.1 → 72.2 | 50.3 → 13.2 | 415.2 → 375.8 | +53.4 | 5/6 |
| Emberford | 117.2 → 121.3 | 118.1 → 122.3 | 42.2 → 35.1 | 455.2 → 443.0 | -35.3 | 2/6 |
| Timber Crossing with Cedar | 57.6 → 30.7 | 58.4 → 31.4 | 13.1 → 0.0 | 314.3 → 290.7 | +13.2 | 5/6 |
| Alder Reach Lean | 127.4 → 99.7 | 128.1 → 100.5 | 92.3 → 64.8 | 387.9 → 383.4 | +33.5 | 5/6 |
| Timber Crossing 1x | 54.7 → 27.4 | 55.6 → 28.4 | 23.4 → 3.0 | 317.5 → 279.1 | +28.4 | 5/6 |

Across the 42 pairs the scene call was 22.0 ms shorter in the median
(32/42 faster). The final join was 20.9 ms shorter (36/42 faster).
The first hidden Present returned earlier in 27/42 pairs. The median
saving was 22.5 ms with the reference first and 14.9 ms with the
candidate first. The difference between two group medians can have the
opposite sign from the median of the paired differences.

Device creation took 216.2 and 214.2 ms in the group medians. Individual
pairs varied by as much as 134.3 ms in that call alone. Device and
queue code did not change. Initial system CPU use after a 740 ms sample
was 3.2–30.9%. It was 10.0–92.1% during each run (median 32.7%).
Starts within a pair were 3.2 seconds apart in the median, up to
138.5 seconds while waiting for capacity. Considering only the 27 pairs
with system CPU use at or below 45% during both runs, the first
Present was 18.4 ms earlier in the median (18/27).

### Retest three uncertain openings

Two views returned later in four of six pairs. Alder Reach in Full
split evenly. We repeated those three with the same executables,
inputs and checks, using eight more pairs each and a 20% CPU limit
before launch. System CPU use during these runs was
7.9–98.6% (median 19.9%). This table shows **paired savings**
in milliseconds. A negative value means a longer interval.

| Sample | Scene PSO | Join | First Present | Earlier | Device |
| --- | ---: | ---: | ---: | ---: | ---: |
| Ridgewater | +9.5 | +5.9 | +6.4 | 5/8 | -7.5 |
| Alder Reach | +44.1 | +40.2 | +30.8 | 5/8 | -4.8 |
| Emberford | +12.1 | +12.4 | +3.8 | 4/8 | -6.3 |

The join was shorter in 22/24 pairs and Present returned earlier
in 14/24. One pair spanned over 19 minutes while awaiting a lower CPU
reading. In the 18 pairs with launches at most 15 seconds apart, the join was
shorter in 17 and Present returned earlier in ten. The scene PSO
savings repeat more reliably than the first-frame savings. The
first-frame change in Emberford remains uncertain.

Process CPU time fell by 23.4 ms in the median of the original
42 pairs and rose by 15.6 ms in this retest. These data do not
establish an energy saving.


Four Alder Reach runs across two of these pairs took 858–1213 ms
to return from Present despite scene PSOs of 97–179 ms. The rig
uses a separate compute PSO outside the graphics library. In six more
processes at fresh paths, alternating which PSO ran first, its initial
call took 9.5 ms in the median (maximum 20.7 ms), against 106.5 ms for
the selected scene. This control did not reproduce the longer stalls.

## Second launch

Use fixed paths, prime both players and compare empty and populated
directories. The first two columns measure time through the first
hidden Present. The third measures the scene call on a hit. All
values are in milliseconds.

| Player | Empty library | Primed library | Scene call on hit |
| --- | ---: | ---: | ---: |
| Ridgewater | 319.4 → 331.3 | 304.4 → 311.7 | 1.19 → 2.22 |
| Alder Reach | 341.7 → 292.9 | 334.9 → 383.7 | 1.70 → 1.66 |
| Bellback | 289.4 → 277.0 | 293.6 → 275.1 | 1.48 → 1.47 |
| Emberford | 352.8 → 331.8 | 284.4 → 310.2 | 1.64 → 1.24 |
| Timber Crossing with Cedar | 305.4 → 254.4 | 330.4 → 276.6 | 1.68 → 1.32 |
| Alder Reach Lean | 250.7 → 251.8 | 328.6 → 364.3 | 1.62 → 1.54 |
| Timber Crossing 1x | 249.0 → 315.3 | 251.0 → 320.6 | 1.30 → 2.20 |

Across all 28 measured opens with a primed library, all 120 states
loaded without a rewrite. Median PSO join times were 7 and 9 µs.
With the library primed, the first Present took 9.5 ms longer in
the median pair (5/14 earlier). With an empty directory at a familiar
path it took 3.4 ms less (7/14 earlier). Each view has only two measured
pairs per condition. Device and other setup costs dominate those runs.

Four more primed pairs per view started at or below 20% CPU use.
All 240 states loaded without a rewrite. The median join was 8 µs
in both builds. Present returned 3.3 ms earlier in the median pair
(15/28 earlier). Excluding four pairs that coincided with a separate
rendering check, the median change was 1.3 ms later (12/24 earlier).
Excluding another four pairs with gaps over 15 seconds, including
one of 31 minutes, gave the same median (10/20 earlier). There is no
clear benefit on a primed cache.

The OS and driver caches stayed intact in every test. Even without
an application library, a familiar path can have a fast driver hit.
An empty directory does not simulate a factory-new installation.

## Package and process cost

The byte count covers the selected pixel program, including the DXIL
container. CPU time in milliseconds covers the whole player process
including worker threads, reporting and shutdown. Peak working set in MiB was
sampled every 40 ms. PSO wins count faster calls for the scene state.

| Player | DXIL bytes | Reduction | PSO wins | Process CPU | Peak MiB |
| --- | ---: | ---: | ---: | ---: | ---: |
| Ridgewater | 32,788 → 29,444 | 10.2% | 2/6 | 687.5 → 578.1 | 256.5 → 256.1 |
| Alder Reach | 33,032 → 26,824 | 18.8% | 4/6 | 773.4 → 757.8 | 456.4 → 454.1 |
| Bellback | 26,108 → 18,324 | 29.8% | 5/6 | 617.2 → 515.6 | 153.1 → 148.8 |
| Emberford | 26,108 → 22,752 | 12.9% | 4/6 | 718.8 → 687.5 | 201.6 → 199.6 |
| Timber Crossing with Cedar | 15,336 → 11,576 | 24.5% | 6/6 | 421.9 → 414.1 | 144.5 → 142.0 |
| Alder Reach Lean | 33,032 → 26,824 | 18.8% | 5/6 | 539.1 → 562.5 | 228.8 → 225.9 |
| Timber Crossing 1x | 15,336 → 9,736 | 36.5% | 6/6 | 437.5 → 382.8 | 139.2 → 136.0 |

Embedding six more pixel programs added 116.0 KiB to Ridgewater,
117.5 KiB to Alder Reach, 121.5 KiB to the Bellback and Emberford
player, and 124.5 KiB to Timber Crossing. The cook grew from 15 entries to 21.
Each scene still creates one main graphics pipeline.
The library key is conservative. Updating any shader can invalidate
a library for another material set on the next open.

## Draw cost

Removing a uniform guard on the lamp and reordering lighting and
surface work cost an extra 44.5 µs in Alder Reach Lean (median of
54 paired draws). The selected shader keeps the guard and lighting
order. Lean omits the cube map and lamp PSO.

| Player | Scene GPU µs | Paired change | Changed pixels |
| --- | ---: | ---: | ---: |
| Ridgewater | 514.0 → 521.2 | +3.1 | 0, 0, 0 |
| Alder Reach | 736.3 → 734.2 | -2.0 | 0, 0, 0 |
| Bellback | 262.1 → 258.0 | -4.1 | 0, 0, 0 |
| Emberford | 362.0 → 367.6 | +3.6 | 0, 0, 0 |
| Timber Crossing with Cedar | 185.9 → 186.4 | 0.0 | 0, 0, 0 |
| Alder Reach Lean | 328.2 → 327.2 | -0.5 | 0, 0, 0 |
| Timber Crossing 1x | 134.7 → 136.7 | +2.0 | 0, 0, 0 |

Each row compares 54 timed draws per version (three processes,
18 rounds each). Each round rotates three programs, including an
intermediate candidate, on one device. The paired change is selected
minus reference. A positive value means more GPU time. The three
pixel counts cover one readback pair per process. The table measures
one scene pass on a single host. It cannot establish a frame-rate
gain or identical cost on other hardware.

All seven startup readbacks matched with and without a library.
Eleven more PNGs matched byte for byte (14,745,600 pixels), including
the trail, court, Ridgewater and village at dusk and night. WARP
checks panels with both kinds of water, moving vertices, distant
peaks and several lamp settings. Three more Timber Crossing PNGs
(2,764,800 pixels) matched with [cooked palettes](procedural-materials.md#timber-crossing-comparison)
enabled in both builds on `41c31ae`. All three differ from the default
palette.

The [second recipe](stage-pipelines.md#reuse-a-compatible-library) covers
all 21 entries and uses bit 5 to distinguish reduced material sets.
With copies of the previous `05.bin` and `07.bin` in a private capture
directory, Bellback missed its separate `25.bin`. Emberford and
Ridgewater each rejected the stale key for its slot. A second pass
loaded 5, 5 and 4 states respectively with no rewrites. All six images
matched.

## Reproduce

Use the [stage inputs and build settings](stage-pipelines.md#repeat-the-comparison)
on Windows x64. Local runs used a Core i5-13500, GeForce RTX 4070 Ti,
driver 621.47 and SDK 10.0.26100.0. Use 1280 × 720, two pipeline
threads, validation off and one process at a time.

1. For each launch copy the player into a new directory. Check its
   digest and give it a private, empty absolute `LOCALAPPDATA`. Keep
   the cache enabled. Alternate versions and rotate views.
2. Run `startup present`. Check for a miss, one device attempt, zero
   warnings and a submitted frame. Read `scene_pipeline`, `pipelines`
   plus `pipeline_cache.open_us`, `pipeline_wait` and `through_first_frame`
   in microseconds. These overlap. The last timer stops on return from
   the first hidden Present and excludes process launch, shutdown
   and display scanout.
3. Repeat at fixed paths with empty and primed directories. Check hits
   and slots. Prime `startup frame` separately. Compare game state,
   readbacks, dimensions and vertex counts.
4. To isolate GPU costs, swap only the scene pixel program. Keep the
   render targets, geometry, pose and lighting fixed. Exclude setup and
   readback from the timestamps. Rotate the order of the draws.

The two extra views omit the local shadow map. The last command checks
the material panels and the two Painted slots with [Graphics Tools](native-stage.md#build-and-check)
and a hardware adapter supporting pipeline libraries.

```powershell
taktvale-alder --lean startup present --hearthstead
taktvale-crossing startup present --size hd --samples 1
cargo test --locked --release --manifest-path rhi/d3d12/Cargo.toml --features stage --lib -- --ignored --test-threads=1 warp_reduced_material_sets court_and_trail_coexist
```

The timing builds are a matched pair from `5207758` with just the
stage, sample and shader changes overlaid on the candidate. This
keeps unrelated game and asset changes out of the timing comparison.
The four integrated players on both `41c31ae` and `50ea1ea` contained
the same 20 graphics shaders as the candidate and reproduced the same
11 PNGs.
