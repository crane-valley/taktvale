# Ridgewater

Ridgewater simulates a moving window of wildlife on a large map. Follow four travelers, find the animal that fled, or check which actors left a region. The CLI needs no window, assets, server or graphics device.

For a visual check, [record a walk or photograph the herd](ridgewater-trail.md) with the same world file and actor IDs.

## Read one region

Run these commands with the action binary on the path. The example uses PowerShell 7.

```powershell
taktvale wilds schema
taktvale wilds run --sample
$q = (taktvale wilds sample | ConvertFrom-Json).query
$start = $q | ConvertTo-Json -Depth 16 -Compress | taktvale wilds query | ConvertFrom-Json
$q.since = $start.revision
$q.tick = 1
$delta = $q | ConvertTo-Json -Depth 16 -Compress | taktvale wilds query | ConvertFrom-Json
$delta.removed
$delta.metrics
```

At tick 1, traveler 1 leaves region `[-1,0]` and enters `[0,0]`. Apply `removed` by ID, replace or insert each complete body in `upsert` and save the new `revision`. To check a different region, set `since` to null for the first request. Set it to null again to compare an accumulated view with a fresh one. A repeated revision yields two empty lists. The [MCP operations](mcp.md) return the same structured data.

Edit the [sample world](../action/examples/ridgewater.json) and pass it on standard input to `taktvale wilds run`. Put that same world in `query.world` for each read. Querying replays through the requested tick. It copies only the requested page, or two pages for a delta. A page has at most 64 animals and 32 travelers. The revision binds the seed, radius, density, tick, coordinates and sorted bodies. It identifies the page contents, so two routes with identical pages can share a baseline. An invalid digest, a different page, a future tick, an inactive region or a reply over budget fails the request. A read never wakes a region.

## World version 1

- A region spans 64 meters on each horizontal axis. One meter is 4,096 units. Divide signed X and Z by 262,144 with floor rounding. Local coordinates are nonnegative. The map includes region coordinates from `-radius` through `radius`, inclusive, with a radius of 1 to 4,096.
- The world has a 32-bit seed, 1 to 64 animals per region and 1 to 32 paths. Assign one contiguous zero-based slot per path. Each path starts at an absolute coordinate pair and contains 1 to 1,024 legs. Every leg has a positive tick count and a signed step of at most 512 units per axis per tick. Every path must span the same 1 to 36,000 ticks and stay in bounds.
- At 60 Hz, advance all paths, update the union of their clipped three-by-three neighborhoods and then advance each active animal once. Load a deterministic herd on first use. Dormant animals freeze until reactivation. The next active step uses the current world tick. The default world retains sleeping rows in memory. On a headless host, [save and evict dormant herds](wildlife-storage.md) to visit the same regions in a later process. Animals stay in their home region.
- Travelers use IDs 1 through 32. Herd IDs encode the home region and a slot using the largest supported extent. Harts, hares and boars use independent integer waypoints. They flee the nearest traveler within eight meters, even across a region boundary. Equal distances favor the lowest traveler slot. Animals turn along home edges. Cosmetic animation has no influence on motion.
- Limit CLI input to 65,536 bytes. Budget `tick × paths × 9 × herd` at 12 million animal steps per command, even where players overlap. Select `max_bytes` from 512 through 16,384. Count the compact successful CLI object including the metrics, excluding its trailing line ending and any MCP framing. Errors do not contain partial snapshots.

The default 1,024-tick replay loaded 42 regions, put 14 to sleep and reactivated five. Six traveler crossings led to 784,392 animal steps including 2,319 fleeing steps. The schedule and final world hashes are pinned in the [tests](../action/tests/wilds.rs). Windows and Linux in debug and release produced four matching summaries and 32 matching page responses across the cases below.

| Radius | Regions in map | First read, body / JSON bytes | Tick 1 delta, body / JSON bytes |
| ---: | ---: | ---: | ---: |
| 8 | 289 | 600 / 2,470 | 1,176 / 1,409 |
| 64 | 16,641 | 600 / 2,470 | 1,176 / 1,409 |
| 512 | 1,050,625 | 600 / 2,470 | 1,176 / 1,409 |
| 4,096 | 67,125,249 | 600 / 2,470 | 1,176 / 1,409 |

Body bytes measure copied rows in the page vectors on these x64 builds, excluding serialization scratch space. The first query copies 25 bodies. The next copies 25 old and 24 current bodies and returns 12 upserts and one removal. Changing the extent leaves the active set unchanged in this exercise.

## Observer snapshots

The [binary feed](../action/src/wilds/feed.rs) uses one sorted view per observer and a single previous baseline. Version `RWA1` uses a 79-byte header with a plan ID, slot, tick, base tick, row count and checksum. A full row costs 17 bytes. A delta omits unchanged rows. It uses two bytes for removal, seven for a relative move or pose change and 19 for insertion. Fall back to a full view if a displacement does not fit or the delta would cost as much. At most 608 rows fit in 10,415 bytes. Validate the stream, tick, indices, roster, home regions, visible population and resulting checksum before replacing a view. A missing baseline requests a full snapshot.

The checksum detects accidental corruption. [Follow a saved herd](wildlife-observers.md) from another trusted process over loopback. Observe different travelers, drop one baseline and compare the reconstructed histories before resuming. Remote authentication, transport under adverse conditions, input traffic and network delay need separate tests. The feed has its own format and leaves the existing session and settlement protocols unchanged.

## Load and recovery exercise

From `action`, build with `cargo build --locked --release --example measure_wilds`. Run the resulting `release/examples/measure_wilds` once per connection count with argument `4`, `8`, `16` or `32`. The fixed local exercise uses the simulation library directly so the two larger runs can exceed the per-request CLI budget.

Each observer takes a separate out-and-back route for 3,600 ticks, with 32 animals per region. Publish at tick zero and every six ticks. Send a full snapshot every second. Drop one message every two simulated seconds per seat. The next delta detects the gap six ticks later and triggers a synchronous full repair. Compare every delivered view to the source. Finally replay all paths from scratch and compare the world, schedule, counts and last views. These are simulated connections running as fast as possible on one thread.

| Seats | Active animals | Checked deliveries | Repaired | Sent bytes incl. drops and repairs | Full only at 10 Hz | B/s per seat |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 4 | 1,152 | 2,284 | 120 | 4,483,711 | 12,000,768 | 18,682 |
| 8 | 2,304 | 4,568 | 240 | 8,970,621 | 24,001,536 | 18,688 |
| 16 | 4,608 | 9,136 | 480 | 17,933,388 | 48,003,072 | 18,680 |
| 32 | 9,216 | 18,272 | 960 | 35,819,365 | 96,006,144 | 18,655 |

Three release processes per size on an i5-13500, first native Windows x64 and then Linux x64 under WSL. All deterministic results matched at each size. The table takes the median of each process statistic except the maximum tick, which is the worst sample across the three runs. Host cost sums world advancement and view construction, checksumming and encoding, including repair sends. It excludes client work, assertions, rendering, storage and transport. Repair time measures rejection through local full encode and receive, excluding the six ticks before detection. Replay time covers reconstruction through tick 3,600 before comparison.

| Platform | Seats | Host p50 / p99 µs | Max µs | Repair p99 µs | Replay ms | Process peak KiB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Windows | 4 | 7.9 / 47.7 | 153.8 | 21.2 | 28.1 | 5,564 |
| Windows | 8 | 16.5 / 101.0 | 183.3 | 25.1 | 55.5 | 5,980 |
| Windows | 16 | 37.3 / 215.1 | 347.6 | 19.1 | 126.3 | 6,724 |
| Windows | 32 | 89.9 / 404.8 | 542.7 | 17.9 | 337.4 | 8,152 |
| Linux | 4 | 8.2 / 54.6 | 98.5 | 17.6 | 30.0 | 2,660 |
| Linux | 8 | 15.9 / 100.7 | 266.6 | 25.2 | 57.1 | 2,860 |
| Linux | 16 | 35.8 / 207.2 | 434.4 | 24.0 | 127.8 | 3,516 |
| Linux | 32 | 86.3 / 443.8 | 4,938.8 | 22.4 | 318.3 | 4,836 |

Windows peak samples use the process peak working set polled every 8 ms and can miss changes just before exit. Linux uses maximum RSS from `/usr/bin/time`. These process measurements include the local receivers and the second simulation during replay. With 32 observers one world ends with 288 active and 384 sleeping regions and 516,096 bytes of animal rows. The runs cover one processor and one movement pattern. Clustered parties, long routes, real network recovery and rendering need separate budgets before choosing player limits.
