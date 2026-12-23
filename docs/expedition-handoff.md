# Hand an Emberford expedition to another region

A party of four shares one camp, one wildlife simulation and one encounter.
Transfer the group together. The source can confirm movement up to the seam.
The destination replays the proposed step and returns a receipt. Only the
coordinator can publish that step and change the writer. For live transfer
between independent servers, use the [three-voter guide](region-quorum.md).

Use the pinned toolchain at the repository root. No graphics device or
live server is required.

```powershell
cargo build --locked --release --manifest-path action/Cargo.toml --bin taktvale --bin taktvale-party
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'action/target' }
$inspect = Join-Path $target 'release/taktvale'
$party = Join-Path $target 'release/taktvale-party'
$base = @('frontier','regions')
$PSNativeCommandUseErrorActionPreference = $true
$ErrorActionPreference = 'Stop'
```

## Stop before the first crossing

Use PowerShell 7.4 or newer and a fresh private directory on a local disk.
Check the destination and file names first. Keep portable files outside the
coordinator directory.

```powershell
$trip = & $inspect --read-only frontier world checkpoint --sample | ConvertFrom-Json
$trip.world_save | ConvertTo-Json -Compress -Depth 100 |
    Out-File start.json -Encoding utf8NoBOM -NoClobber
$s = & $party @base create Expedition start.json | ConvertFrom-Json
$s = & $party @base advance Expedition $s.active.writer $s.active.tip 3518 | ConvertFrom-Json
$s.active | Select-Object boundary, writer, world_tick
$s.pending
& $party @base export Expedition before.json | Out-Null
& $party @base offer Expedition proposal.json | Out-Null
```

For the standard placement the first crossing uses input 112. The source
still holds boundary 112. The proposed boundary is 113 at world tick
`9007199254741103`. `before.json` is the confirmed checkpoint. Send
`proposal.json` to the worker assigned to `$s.pending.writer`. Keep the
coordinator on one host throughout the transaction.

## Validate on the destination and commit

The receiver needs only the read-only CLI and the proposed checkpoint.
No files from the private directory are needed. The same check is available
as [an MCP tool](mcp.md#tool-arguments).

```powershell
$r = Get-Content -Raw proposal.json |
    & $inspect --read-only frontier world handoff | ConvertFrom-Json
$r.before.run.survey.travelers | Select-Object slot, at, waypoint
$r.events
$ack = $r.transfer
```

Check the source tip, destination and effective boundary against the offer.
Return the three arguments below to the coordinator. A receipt describes
one verified input, including its four commands and resulting events.

```powershell
$s = & $party @base inspect Expedition | ConvertFrom-Json
if (!$ack -or $r.before.tip -cne $s.active.tip -or
    $ack.writer -cne $s.pending.writer -or $ack.boundary -ne $s.pending.boundary) {
    throw 'Unexpected offer'
}
$confirm = @('commit','Expedition',$ack.writer,$ack.boundary,$ack.receipt)
& $party @base @confirm
& $party @base @confirm
$s = & $party @base inspect Expedition | ConvertFrom-Json
if ($s.pending -or $s.active.tip -cne $ack.tip) { throw 'Transfer incomplete' }
& $party @base export Expedition after.json | Out-Null
```

Both commits return the same `confirmed` object. A late duplicate can
retrieve its original receipt even after the group moves back. Inspect
the current writer before sending more inputs. A historical receipt is
only evidence for the named step.

## Finish a recording

Repeat `advance`, `offer`, verification and `commit` with the latest
`active.writer` and `active.tip`. Stop at the target or when the expedition
finishes. Give each export a new name. Use the following loop after the
first confirmation to run both roles locally.

```powershell
while ($s.active.boundary -lt 3518) {
    $s = & $party @base advance Expedition $s.active.writer $s.active.tip 3518 | ConvertFrom-Json
    if ($s.pending) {
        $file = "step-$($s.pending.boundary).json"
        & $party @base offer Expedition $file | Out-Null
        $r = Get-Content -Raw $file | & $inspect --read-only frontier world handoff | ConvertFrom-Json
        $ack = $r.transfer
        if (!$ack -or $ack.writer -cne $s.pending.writer -or $r.before.tip -cne $s.active.tip) {
            throw 'Unexpected recipient or source'
        }
        & $party @base commit Expedition $ack.writer $ack.boundary $ack.receipt | Out-Null
        $s = & $party @base inspect Expedition | ConvertFrom-Json
    }
}
& $party @base export Expedition finish.json | Out-Null
$reference = Get-Content -Raw start.json |
    & $inspect --read-only frontier world resume | ConvertFrom-Json
if ($s.active.tip -cne $reference.world_save.digest) { throw 'Different final checkpoint' }
```

Append `--tape WORLD_FILE` to each advance to consume the actual four
recorded lanes from a longer [placed checkpoint](world-checkpoint.md).
This requires a verified extension of the active prefix, including the
same mission, anchor, start clock and controls. An input mismatch within
the same mission identifies the first input and seat. The requested
boundary must fit that file. Without the option, future commands come
from the guide and the authored control spans.

For [a campaign](expedition-campaigns.md), start each leg from its
`start.json`, advance with `--tape` and its `save.json`, and claim the
final confirmed export. Deployment identity and supplies stay in the
original mission. A region change does not grant another delivery.

## Inspect and recover

- `frontier world handoff [BOUNDARY]` takes a single `world_save` on
  standard input. The optional local **resulting** boundary defaults to
  the end. Boundary zero has no preceding input. `index` counts transfers
  across the whole verified tape and gives the first, previous and next
  transfer boundaries. Only a change of owner produces `transfer`.
  `before` and `after` include the writer, fixed anchor, world tick, clock
  spans, four valley positions, route and stock information, wildlife
  digest, encounter state and ordered transcript digest. `clocks` lists
  wildlife and encounter ticks in that order. The `ownership` digest covers
  the initial address and every change up to that boundary, including the
  local and global effective ticks. Reopening the coordinator checks it
  even when two histories have the same final writer and generation.
- The private coordinator serializes writers under the existing directory
  lock. One versioned record holds the active writer, a phase, the
  [world checkpoint](world-checkpoint.md) and a checksum. When prepared,
  the tape includes exactly one tentative step. Replay must find a real
  crossing on that last step and reconstruct the named predecessor.
  Export always selects the confirmed prefix. Only `offer` exports the
  proposal. The receiver must treat it as tentative until confirmation.
- If delivery is delayed, use `inspect` and repeat `offer` with a new
  path. Neither side can advance while a transfer is pending. Reopen
  after a write error and check the published state. If the confirmation
  was lost, repeat `commit`. Replaying a matching receipt never publishes
  a second step. A stale writer, wrong destination, mismatched receipt,
  invalid record or exhausted world tick leaves the last publication intact.
- To move a closed coordinator to another OS, finish the pending commit,
  export the confirmed world, retire the original and use `create` with a
  new private directory. It adopts every transfer in that prefix. Keep
  one authoritative copy. Independent directories can fork history.

## Verify both sides of every transfer

Use a continuous run as the reference. For each proposed step, compare
`before`, `after`, `commands`, `events` and `transfer` with a read-only query
at the same boundary in the reference file. Retry the receipt and try
the previous writer. Export both sides, move the confirmed successor
to the other OS and repeat. Independently run `frontier world resume`
from **each** exported side through the end for these guide recordings.
A manual recording needs its original future inputs instead.

| Recording | Transfer boundaries | Final boundary |
| --- | --- | --- |
| Standard placement | 113, 416, 710, 901, 3252, 3417 | 3518 |
| Spark | 251, 549, 838, 901, 1307, 1344 | 1573 |
| Ford | 340, 688, 1040, 1135, 1749, 1809 | 2107 |
| Quarry | 263, 555, 838, 885, 1655, 1692 | 1921 |
| Crown after either route | 265, 616, 919, 1037, 2331, 2392 | 2612 |

The Windows and Linux release builds on one machine checked the standard
placement in both directions and five campaign legs, sharing Spark and
running Crown once per branch. All 84 restarts around 42 transfers matched
the final input lanes, clock spans, state, event trace and checkpoint
digest. Both campaign progress files matched continuous play byte for
byte. The [process tests](../action/tests/world_handoff.rs) and
[publication tests](../action/src/frontier/world/handoff/store/tests.rs)
also cover manual inputs, stale generations and interrupted writes.

## Ownership rule

Version 1 uses half-open 32 m squares in world XZ, independent of the 64 m
coordinate encoding. Sum the four world positions in integer units, then
floor each sum divided by `4 × 32 × 4096`. This keeps fractional centroids
on the correct side of a negative seam. Using the group centroid avoids
splitting simultaneous decisions over the shared camp. A traveler can be
outside the writer's square. References to the other squares have no
write permission.

The encounter has a separate writer at the paused valley address.
The input at local tick `t` belongs to the old writer. A changed square
or clock transfers the whole group at boundary `t + 1` and increments
the generation once, starting at 1. The anchor stays fixed. Replaying the
prefix reconstructs stable seat numbers, resource timers, route cursors,
contacts, actions, AI and both clocks. There are no asynchronous navigation
jobs in this expedition. Camera shifts and visual streaming do not enter
the authority calculation.

The small, bounded expedition can afford to replay its prefix on reopen.
That lets the receiver use the existing version 1 save, including old
missions, without a second serialized simulation or a separate event log.
The receipt binds the source and destination writer IDs, both checkpoint
digests, ownership history, boundary, commands and events with
separate SHA-256 domains.
The hashes check agreement between trusted processes. They provide no
authentication. This protocol uses one local commit point. The separate
[quorum experiment](region-quorum.md) preserves the checkpoint while
changing the physical owner. Untrusted writers, public host migration,
long-running partitions and power-loss durability remain open.
