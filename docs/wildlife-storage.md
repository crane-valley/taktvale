# Save wildlife between visits

A traveler leaves a herd behind. Other parts of the valley keep moving.
Return to the herd in another process and compare every animal with an
uninterrupted [Ridgewater](ridgewater.md) route. The headless party
tool uses disk space for sleeping herds. A regular `wilds run` still
keeps every visited herd in memory. Use [local observer streams](wildlife-observers.md)
to follow different travelers in other processes during an advance.

## Leave and come back

Build from the repository root. Use a new private directory on a local
drive. Keep the plan with the save when moving it to a different machine.

```powershell
cargo build --locked --manifest-path action/Cargo.toml --release --bin taktvale-party
$Target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'action/target' }
$Party = Join-Path $Target 'release/taktvale-party.exe'
$Route = @('wilds','action/expedition/content/ridgewater.json')
$Half = & $Party @Route save 512 Valley | ConvertFrom-Json
$Asleep = & $Party @Route region -2 0 Valley | ConvertFrom-Json
$Asleep.region.animals | Select-Object -First 2
$Step = & $Party @Route advance $Half.tip 1024 Valley | ConvertFrom-Json
$Step.traffic
$Awake = & $Party @Route region -2 0 Valley | ConvertFrom-Json
$Awake.region.animals | Select-Object -First 2
$Check = & $Party @Route check Valley | ConvertFrom-Json
if (!$Check.checked -or $Check.tip -cne $Step.tip) { throw 'Check failed' }
```

The first traveler crosses east on tick 1. The region at `[-2,0]`
goes to sleep. When the traveler returns on the last step, the same
animals take one step using tick 1,024. No movement accumulates while
asleep. The other travelers can keep a region active even after the
first one leaves. The union of their interest sets determines activity.

| Operation after `wilds PLAN` | What to use |
| --- | --- |
| `save TICK NEW_DIR` | Start from zero. Keep the returned `tip` to advance. |
| `inspect DIR` | Recover and verify the committed files. Read `state.tick`, `state.digest`, `state.counts` and `tip`. |
| `region X Z DIR` | List the animals in one visited home region. Read `region.active` without waking it. Unvisited regions fail. |
| `advance TIP STOP DIR` | Advance from the current tip. An exact retry of the latest advance returns `replayed_commit: true` with zero new steps. |
| `check DIR` | Also simulate the whole prefix with the in-memory world and compare the activity schedule, counters and digest. |

Use `state.digest` to compare gameplay across routes with different
checkpoint schedules. A tip identifies one publication including the
previous tip and file slot. An older tip cannot move the world backward
or advance it to another destination. An error returns a nonzero exit
code and one JSON diagnostic.

## How recovery works

1. Keep active animal rows in memory. When the last observer leaves a
   region, write the frozen rows to a scratch slot. Retain the coordinates,
   slot and a digest for lookup. Reuse a scratch slot only after the
   herd wakes. Verify its bytes before simulating the next step.
2. On publication, write the inactive pack. Use the existing world digest
   order, active regions sorted by X and Z, then sleeping regions in the
   same order. Within a herd, preserve the original animal order. Sync the
   pack, reopen it, check its length and verify its digest. Only then
   replace `wildlife.json`. The writer lock covers the entire operation.
3. On restart, check the plan and replay only the travelers and changes
   in region membership. This reconstructs the active and sleeping keys,
   path cursors, observers, travelers, counters and running schedule hash.
   The saved flight count is range checked. Use `check` to recompute it.
4. Read the selected pack in order, verifying the complete state. Keep
   the active rows and one reference per sleeping region. Discard the
   temporary sleeping rows after each region. A later wake reads its
   page from the pack or from the current run's scratch file.

Each animal uses 11 bytes on disk. Its two local coordinates are
little-endian 32-bit integers. Two signed bytes store heading and one
byte stores motion. Region, seed and herd slot regenerate ID and species.
The world index pins the plan, tick, counts, pack hash, activity schedule
and simulation digest. The same SHA-256 conventions as the simulation
apply to checkpoints. The files carry no remote authentication. Use only
trusted private storage. Stop all processes before copying a directory.

Two alternating packs, one scratch file, the index and lock suffice.
There can also be a publication staging file. Only the index selects
committed data. Failed first creation can leave an incomplete directory.
Keep it separate and choose a new name. A failed advance can be retried
with the original tip and stop, including after index replacement.

## Budgets

The [route limits](ridgewater.md#world-version-1) apply. The command
also limits a route to 8,192 visited regions and each advance or initial
save to 32,768 evictions. At 64 animals per region a full pack holds
at most 5,767,168 bytes. Narrower herds use proportionally fewer bytes.
The in-memory index still grows with the number of sleeping regions.

`steps` counts individual animal updates in new turns.
`replayed_animal_steps` counts the independent check. File verification
and the traveler prefix still cost time at startup. `pages.bytes` gives
the selected pack length. `traffic.wake_bytes_read` counts only page
reads needed to wake animals during the interval. Inspection and region
queries verify the full committed pack. Use the [active view API](ridgewater.md#read-one-region)
for bounded responses on the ordinary path.

## Reproduce the checks

The sample route saved at 512 on Windows and continued to 1,024 on
Linux. The opposite direction produced identical files. Both sides
matched on seven reports including the frozen and active views, the
retry and the full replay. Five groups woke from the saved pack. The
restart stepped 373,824 animals. Continuous replay stepped 784,392.
The selected pack held 11,088 bytes. The [in-memory fixture](../action/expedition/tests/wilds.rs)
has the same schedule and world digests.

The [storage tests](../action/expedition/src/wilds/sleep/tests.rs) compare individual
animals and encoded feed inputs during repeated diagonal crossings.
They terminate a child writer after the active groups, after pack sync
and at three stages of index publication. After each stop they check the
committed generation and retry the advance. The checks cover local
process loss. They do not simulate a failed drive or sudden power loss.

## Measure a longer trip

```sh
cargo run --locked --release --manifest-path action/Cargo.toml --example measure_dormancy -- NewResults
```

The [exercise](../action/examples/measure_dormancy.rs) uses disjoint
out-and-back paths, radius 4,096 and ten animals per home region.
It turns around at tick 1,800. Every sleeping group at that point wakes
on the way home. The last tick is 3,600. All cases compare the final
world, activity schedule and counts with the in-memory simulation.
The number of travelers is a count of simulated paths on one host.

| Travelers | Active groups | Sleeping groups | Sleeping body bytes in RAM by default | Disk store lookup bytes in RAM | Pack bytes |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 4 | 36 | 80 | 19,200 | 3,840 | 12,760 |
| 8 | 72 | 160 | 38,400 | 7,680 | 25,520 |
| 16 | 144 | 320 | 76,800 | 15,360 | 51,040 |
| 32 | 288 | 640 | 153,600 | 30,720 | 102,080 |

Body bytes count the sleeping `Body` rows at turnaround. Lookup bytes
count an in-memory coordinate, file selector, offset and digest per
sleeping group on these x64 builds. Both omit container capacity,
allocator overhead, temporary buffers and the file cache. A tiny herd
can cost more to index than to keep in memory. This comparison does
not measure process memory.

| OS | Travelers | Replay to turn (ms) | Simulate and save (ms) | Inspect from disk (ms) | Reopen, return and publish (ms) |
| --- | ---: | ---: | ---: | ---: | ---: |
| Windows | 4 | 4.692 | 16.438 | 0.839 | 16.209 |
| Windows | 8 | 9.210 | 20.344 | 1.106 | 21.742 |
| Windows | 16 | 18.474 | 30.332 | 1.747 | 34.184 |
| Windows | 32 | 37.381 | 53.632 | 3.055 | 55.062 |
| Linux | 4 | 4.418 | 11.914 | 0.191 | 9.861 |
| Linux | 8 | 8.975 | 17.420 | 0.335 | 15.008 |
| Linux | 16 | 18.039 | 28.893 | 0.652 | 26.211 |
| Linux | 32 | 37.729 | 45.713 | 1.231 | 45.378 |

Medians of three release runs per OS on one i5-13500. Each used a
new directory on the local Windows or Linux filesystem. The Linux
guest ran on the same PC. No cache flush, GPU or network was involved.
All twelve pairs of directories matched byte for byte. Timers cover
the operation in the same process, excluding process startup. Replay
includes computing the reference digest. Inspect verifies the files
just written. The two publication columns include animal simulation,
local writes, synchronization and readback. The final column also
includes opening the midpoint and waking its sleeping herds.

Reopening was cheaper than recomputing the prefix here. Writing a
checkpoint cost more than reaching the same tick in memory. Keep
the in-memory path for short uninterrupted runs. Measure on the
target storage before choosing a save interval.
