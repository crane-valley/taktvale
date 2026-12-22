# Save residents in separate regions

Follow a forester with a bundle and load the residents in the same
vicinity. The [Cedar Run handoff](crossing-ownership.md#find-a-transfer)
moves two carriers together. Their ownership cells are 4 m wide, the
navigation tiles are 8 m wide, and absolute positions use 64 m regions.
Here the save groups residents by 1 m squares. A reader can request a
2 m square around the first forester without loading the simulation.

This is an opt-in storage format for the headless party tool. A full
restart still needs the original plan or take and its placement. The
[portable player save](timber-field-saves.md) carries both and the
scene with its region files. Both storage modes reconstruct the same
authoritative state and retry receipt.

## Save and observe

From the repository root, choose a new private directory on a local
filesystem. Keep the output of the writer for the read step.

```powershell
cargo build --release --locked --manifest-path action/Cargo.toml --bin taktvale-party
$Target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'action/target' }
$Party = Join-Path $Target 'release/taktvale-party.exe'
$Route = @('crossing', 'action/examples/cedar-run.json', 'owners', 'action/examples/cedar-ownership.json')
$Dir = 'CedarPages'
$Start = & $Party @Route save 57 $Dir --storage-metres 1 | ConvertFrom-Json
$Tip = $Start.state.tip
$Step = & $Party @Route advance $Tip 58 $Dir --storage-metres 1 | ConvertFrom-Json
$Index = $Step.storage.index_sha256
$View = & $Party crossing $Dir watch $Index 1 2 0 | ConvertFrom-Json
$View.residents | Select-Object entity, generation, cell, bundle
```

Use the two digests for different purposes.

- `state.tip` identifies the expected starting state for an advance. Repeating the last starting tip and stop
  returns `replayed_commit: true` with zero writes. A stale tip with a
  different stop fails. Partition sizes do not enter the gameplay trace.
- `storage.index_sha256` selects an exact published layout. Take it from
  a trusted writer or a successful full `inspect`. A pin from the preceding
  save fails after an advance. A view only checks the selected index and
  the pages it reads. Someone who can supply both the files and the pin
  could replace both. Keep the directory private.

```powershell
$Retry = & $Party @Route advance $Tip 58 $Dir --storage-metres 1 | ConvertFrom-Json
if (!$Retry.replayed_commit -or $Retry.storage.written_pages -ne 0) { throw 'Retry changed the save' }
$Checked = & $Party @Route inspect $Dir --storage-metres 1 | ConvertFrom-Json
$Finish = & $Party @Route resume $Dir --storage-metres 1 --host dedicated | ConvertFrom-Json
$Whole = & $Party @Route run | ConvertFrom-Json
if (!$Finish.ok -or $Finish.state.tip -cne $Whole.state.tip) { throw 'Diverged on recovery' }
```

Specify the same `--storage-metres` for save, advance, inspect and resume.
Omit the option for the existing single-file layout. Switching layouts in
place is unsupported. A resume plays the remaining inputs in memory.
Its `state` describes the end of playback and `storage` still describes
the saved boundary. For a move to another OS, close every reader and
writer and copy the whole directory with the source and placement.

## Query a neighbourhood

```text
taktvale-party crossing DIR watch INDEX_SHA256 ENTITY VIEW_METRES RADIUS
```

The first four entities are the foresters. Entity 5 is the fox.
Both storage and view widths accept powers of two from 1 to 64 m.
Each grid starts at world zero. It uses floor division on X and Z
and includes the lower edge of each cell. The reader locates the
followed resident's view cell, then extends it by `RADIUS` cells in
both directions on each axis. Zero selects one square. Eight is
the maximum. The centre and results use exact integer coordinates.

The reader loads the index, the followed resident's storage page and
any other occupied storage pages intersecting the query square. It
filters individual feet positions before returning rows in entity order.
A large storage page can contain neighbours outside the query. Each
returned `cell` is still an ownership cell. The reader makes no line
of sight, team permission or gameplay decisions.

Independent readers hold shared locks. The writer and full recovery
commands use an exclusive lock. On a conflict, the operation fails
without waiting. Retry with a current receipt after the lock clears.
A missing selected page rejects the view. A missing page outside the
square can leave the view readable, but always rejects a full recovery.

## Publication and recovery

1. Verify the previous index, reassemble the checkpoint and compare
   it with a replay from the original inputs. Check the parent receipt
   before using its retry rule.
2. Write the next simulation record to the inactive one of two slots.
   It contains the shared world, stock and input history digests.
   Each resident row stores its own generation, feet, owner and bundle.
   Group those rows by storage square in stable order. Reuse identical
   pages from the current generation. Keep every referenced slot intact.
3. Use up to five free resident slots for new pages. Read back all
   candidate chunks and require the reconstructed checkpoint to match
   the original canonical bytes before replacing `resident-index.json`.
   The index is the single commit point.
4. After process interruption, only the index chooses the active slots.
   Unreferenced files can contain partially superseded data and take no
   part in recovery. There are at most twelve chunk files, the index and
   the lock, plus a staging file during a write or after an interruption.

The [storage code](../action/src/crossing/ownership/store/regions.rs)
uses the same SHA-256 digest convention as crossing receipts. These
are simulation checkpoints. [Virtual asset IDs](virtual-assets.md)
belong to a different format. The existing single-file layout avoids
the additional files and index. Use it when every load needs the
entire small checkpoint. The split layout enables partial reads,
with additional writes and checks on publication.

## Reproduce the host check

With the default Cedar Run plan and placement, create boundary 57 on
both Windows and Linux. For each directory advance to 58 on the other
OS, using `--host player --workers 1 --delivery late` on Windows and
`--host dedicated --workers 2 --delivery reverse` on Linux. Compare
every file before retrying and resuming on the original OS. Run this
with the same source revision on each side.

The Windows release and Linux debug builds on one machine produced
identical bytes for all 12 files at boundary 58. Both recognized the
retry and finished with the [original ownership tip](crossing-ownership.md#checks-and-limits).
All 70 view reports matched across systems for entities 1–5, all
seven view widths and radii 0 and 1. The index digest was
`4db625bc344a78d04dc95da80efea7ee3618aae9404266143b8b55801affd308`.

| Data at boundary 58 | Bytes |
| --- | ---: |
| Index | 997 |
| Shared simulation record | 1,636 |
| Five active resident pages | 1,029 |
| Resident payload for `watch INDEX_SHA256 1 2 0` | 222 |

The local query read the index and one page. These are application
payload sizes. They exclude filesystem overhead and the lock. The
advance wrote four resident pages and reused one. Unreferenced files
are excluded from the table.

## Evidence and limits

The [fault tests](../action/src/crossing/ownership/tests/regions.rs)
terminate an advancing process during simulation publication, resident
page updates and index publication. Each restart returns both original
rows or both transferred rows. The tests also change a bundle and its
page digest, reject the new index against the trusted pin and reject
the modified state on a full replay. Separate checks exercise negative
coordinates, different cell sizes, retries, shared locks and file bounds.

This covers one local writer, five residents and up to 4,096 recorded
inputs. Full recovery still replays the prefix. No latency or capacity
claim follows from the file sizes. Network subscriptions, simultaneous
authorities, an interrupted initial create and power-loss durability
require separate tests.
