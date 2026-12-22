# Keep a world placement through co-op and restart

A [world checkpoint](world-checkpoint.md) can start a four-seat
[Emberford party](emberford-party.md). The host and every guest agree
on the fixed origin, the first world tick, the mission and the input
prefix. The world clock continues through the fight while the wildlife
clock pauses. Either host mode can write a [recovery log](emberford-recovery.md).

Use trusted loopback on one machine. The host tools need no GPU. Move
the **exported checkpoint** between machines after a session. Keep each
machine's private writer directory on its own local disk.

## Resume the same party on another host

Build the `action` binaries with `cargo build --locked --release --bins`.
These PowerShell 7 examples use a fresh directory and binaries on the path.
Check each command's exit status before using its output.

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

The host controls seat 0. Seat 2 leaves at boundary 963, writes
`crew/left.json` and returns at 3252. A new process catches up on
2,289 missing turns. Check for three final guest receipts. The lab
replays independently and compares the entire checkpoint.

Copy `entry.json`, `crew/left.json` and `first-end.json` to a second
working directory. Preserve the relative paths. This example works
in a Linux shell with the same binaries built for that host.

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

The dedicated host has four guest processes at completion. Seat 1
recovers 2,232 turns. The append operations commit 2,617 and zero
turns respectively. With the sample's rules 2 and scripted commands,
both files end at expedition boundary 3518 and world boundary
`"9007199254744508"`. The three intervals cover exploration, combat and
the return through the valley. A player who changes a command can
produce a different result.

## Live seats

Start a new session from a common checkpoint. Run each command in its
own terminal, using a free local port and new output paths.

```sh
taktvale-party frontier create private --resume entry.json
taktvale-3d frontier host 4252 2 --record red.json --world private
taktvale-3d frontier join 4252 1 --record blue.json --resume entry.json
```

Alternatively, use `taktvale-party frontier serve 4253 2 run --world private`
on a dedicated host. Connect both seats with `join` on that port, or
use `taktvale-party frontier bot 4253 1 --record blue.json --resume entry.json`
for seat 1. On restart, all guests need the same placement and a
prefix that the host can verify. A guest may be behind. A recording
made from the player window covers the turns that the view has applied.
Reopen and inspect the host directory for the committed boundary.

Use [Bellback with a world checkpoint](bellback-world.md) to play
from an exported prefix, compare edited inputs, join the same party
or capture an event with both clocks in the report.

## Data contract

- Pass the unwrapped `world_save` object to `--resume` or `append`.
  The CLI uses the existing strict readers for both save types. Storage,
  host, bot and guest reports in `taktvale-party` add a `world` field
  for a placed run. It contains the checkpoint metadata and digest.
  The receipt omits `expedition` and cannot start a game by itself.
  Save files retain the complete input lanes. Continue using plain
  saves with older local sessions. A placed party rejects plain saves
  even if the commands match.
- For an existing local-only reader, use the checkpoint's
  `expedition` field as a separate copy. That projection loses placement
  and world time. The two `taktvale-3d` party commands above retain the
  placement. Rendering still uses the bounded local valley and arena.
- The 73-byte greeting and 32-byte synchronization fields retain their
  sizes. For a placed session the mission field is SHA-256 of
  `taktvale-emberford-party-placed-v1`, a zero byte, the original 32-byte
  mission digest, three signed 64-bit absolute XYZ lattice coordinates
  and the unsigned 64-bit first tick. Integers are little endian. The
  stamp uses `taktvale-emberford-sync-placed-v1` with a zero byte and the
  original synchronization stamp in place of the mission digest, followed
  by the same coordinates and tick. A later prefix keeps the same mission
  field. The ordinary prefix check still covers admitted commands.
- A placed directory stores the complete world checkpoint in `start.json`.
  Its exact bytes are covered by the existing seed hash. The tape still
  uses three bytes per turn and its original local stamp. Recovery replays
  every selected turn with the checked world clock. An exhausted clock
  can still be inspected or exported. A failed batch leaves the earlier
  frontier intact. Reopen after any ambiguous write.
- Local saves, local wire fields and existing host directories keep their
  previous representation. Checkpoints are portable. Directory locks and
  the decision to run a particular copy stay local. Independent copies
  can diverge. This procedure provides neither automatic failover nor
  exclusive ownership across machines.

## Checks

[Process tests](../action/tests/placed_hosts.rs) cover the four-seat
lab, rejoin, extension, retries, a plain save and invalid envelopes.
[Storage tests](../action/src/frontier/crew/store/tests.rs) interrupt a
placed host before selection, after selection and after sending a turn,
then recover and reconnect a guest. [Network tests](../action/src/frontier/crew/tests.rs)
reject a different anchor, first tick and unplaced identity.
[View tests](../viewer/src/expedition/frontier/coop.rs) check the player
mirror and the resulting file. These checks do not measure LAN latency,
authenticate players or simulate a power cut.
