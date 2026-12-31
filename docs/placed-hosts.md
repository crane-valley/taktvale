# Keep a world placement through co-op and restart

A [world checkpoint](world-checkpoint.md) can start an [Emberford party](emberford-party.md).
The world file then holds the fixed origin and the first world tick next to the
mission, so host and guests agree on all of them. The world clock goes on during the
fight while the wildlife clock pauses.

Move the exported checkpoint between computers. Each keeps its own
[world directory](emberford-recovery.md) on a local disk.

## Resume the same party on another host

Build the binaries in `action` with `cargo build --locked --release --bins`. These
PowerShell 7 commands use a new folder and binaries on the path.

```powershell
$ErrorActionPreference = "Stop"
$PSNativeCommandUseErrorActionPreference = $true
$start = taktvale --read-only frontier world checkpoint --sample | ConvertFrom-Json
$start.world_save | ConvertTo-Json -Depth 100 -Compress |
    Out-File -LiteralPath seed.json -Encoding utf8NoBOM -NoClobber
taktvale-party frontier create river --resume seed.json
taktvale-party frontier advance river 901
taktvale-party frontier export river entry.json
$party = taktvale-party frontier lab player 4 crew --gap 2 963 3252 --world river |
    ConvertFrom-Json
$party.world
$party.traffic
taktvale-party frontier export river first-end.json
```

Seat 2 leaves at 963, writes `crew/left.json` and returns at 3,252. The report shows
three receipts. Copy `entry.json`, `crew/left.json` and `first-end.json` to the second
computer and keep the relative paths.

```sh
set -e
taktvale-party frontier create ford --resume crew/left.json
taktvale-party frontier lab dedicated 4 travel --gap 1 1020 3252 --world ford
taktvale-party frontier export ford second-end.json
cmp first-end.json second-end.json
taktvale-party frontier create bridge --resume entry.json
taktvale-party frontier append bridge second-end.json
taktvale-party frontier append bridge second-end.json
taktvale-party frontier export bridge checked.json
cmp first-end.json checked.json
taktvale --read-only frontier world resume < checked.json
```

The appends commit 2,617 turns and none. Both files end at turn 3,518 and world tick
`"9007199254744508"`. A player who gives another command gets another result.

For live seats create a world from a checkpoint and serve it with
`taktvale-party frontier serve 4253 2 run --world private`. Guests get the placement
from the host.

## Data contract

- Pass the plain `world_save` object to `--resume` or `append`. The commands read both
  kinds of recordings. Reports of a placed run have a `world` field with the metadata
  and the digest of its checkpoint. It cannot start a game by itself.
- A party with a placement and one without never share a history, even if their
  commands match. The start of the world decides.
- For a tool that knows only local recordings, copy the `expedition` field. The copy
  has no placement and no world clock.
- An exhausted world clock ends the expedition. It can still be inspected and
  exported.
- Copies of a world can go different ways. Nothing moves a running host to another
  computer or decides between two copies.

## Checks

[Process tests](../action/tests/placed_hosts.rs) cover the four-seat lab, the return of
a guest, extensions, retries, plain recordings and invalid checkpoints. The
[store](../action/expedition/src/host/store_tests.rs) and
[network tests](../action/expedition/src/host/tests.rs) interrupt a placed host and
refuse another anchor or first tick.
