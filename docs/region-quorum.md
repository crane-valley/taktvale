# Transfer a live expedition between three servers

Run one [placed Emberford expedition](world-checkpoint.md) on three
independent `taktvale-party` processes. Each holds its own game, voter
file and private supervisor pipe. Only the current owner proposes game
inputs. Two different members must vote for a result before it is
confirmed. Any surviving pair can finish an interrupted decision.

Use this bounded experiment on a trusted machine. The listener binds only
IPv4 loopback. Everyone able to impersonate a configured endpoint is
inside the trust boundary. There is no peer authentication, encryption,
malicious voter tolerance or public listener. Keep the directories, ports
and control pipes private. A deployment spanning hosts would need
independently authenticated, protected routes in both directions.

## Run the sample

Use the pinned toolchain and PowerShell 7.4 or newer. Start at the
repository root in a fresh test location with three free ports. Supply
a new group ID for each independent run. Keep it for restarts.

```powershell
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
cargo build --locked --release --manifest-path action/Cargo.toml --bin taktvale --bin taktvale-party
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'action/target' }
$inspect = Join-Path $target 'release/taktvale'
$party = Join-Path $target 'release/taktvale-party'
$group = [guid]::NewGuid().ToString('N')
$start = & $inspect --read-only frontier world checkpoint --sample | ConvertFrom-Json
$start.world_save | ConvertTo-Json -Compress -Depth 100 |
    Out-File start.json -Encoding utf8NoBOM -NoClobber
foreach ($member in 'a','b','c') {
    & $party frontier regions bootstrap "node-$member" $member $group start.json
    Write-Output "& '$party' frontier regions serve node-$member $member $group 34101 34102 34103"
}
```

Run the three printed `serve` commands in separate terminals with the same
working directory. The arguments after the group are the routes to
`a`, `b` and `c`, in order. Each member listens on its own port. Use
three distinct nonzero ports per routing table. Peers must have the same
action source fingerprint, group (32 lowercase hex digits), protocol and
seed checkpoint. Only the seed is copied at bootstrap. No shared disk,
separate coordinator process or graphics device is required.

The first output line contains `op: ready` and a `local` snapshot. Paste
the following line into `a`, replacing `HEAD` with its `local.head`.

```json
{"op":"propose","head":"HEAD","change":{"advance":3518}}
```

With all members available, `a` stops at boundary 113 and `b` takes over.
On `b`, ask for `{"op":"status"}`. Match its `local.head` to the
decision's `head`. Repeat the proposal there with the new head, then
continue on the owner shown by each result. The remaining transfers are
416, 710, 901 (enter the encounter), 3252 (resume the valley) and 3417.
The last proposal finishes at 3518. Confirm that `local.world.digest`
matches the `world_save.digest` of a continuous replay.

```powershell
$ref = $start.world_save | ConvertTo-Json -Compress -Depth 100 |
    & $inspect --read-only frontier world resume | ConvertFrom-Json
$ref.world_save.digest
```

## Control one process

Send one JSON object per line on standard input, up to 4096 bytes including
the line ending. Standard output carries one JSON reply per line. Close
standard input to stop the server. Restart it with the **same** `serve`
command and voter directory.

| Command | Meaning |
| --- | --- |
| `{"op":"status"}` | Inspect this server's last learned state. `accepted` means there is a tentative vote beyond it. |
| `{"op":"export"}` | Return the local confirmed `world_save` and the matching `local` snapshot. Use the [handoff query](expedition-handoff.md#inspect-and-recover) on that save to inspect contacts, events, clocks and a crossing receipt. |
| `{"op":"sync"}` | Pull confirmed suffixes from reachable peers and replay before publishing. `sources` lists successful reads. |
| `{"op":"propose","head":"HEAD","change":{"step":[14,14,4,4]}}` | Submit four actual [input codes](../action/src/frontier/journal.rs) for one tick, in seat order. Each is in 0–62. |
| `{"op":"propose","head":"HEAD","change":{"advance":3518}}` | Follow the mission guide and overrides to the first region or clock change, the specified absolute local boundary, the end of the expedition or 4096 inputs, whichever comes first. |
| `{"op":"propose","head":"HEAD","change":"claim"}` | Ask a non-owner to take over. A successful claim changes the physical owner and head with no game input, clock advance or extra logical region crossing. |

`status`, `export` and `sync` can be stale. They do not establish a
quorum read. Never grant a write from a checkpoint or a local owner name
alone. Use the exact head and require `ok: true` **and** `applied: true`
before treating a proposal as successful. Inspect `outcome` and deduplicate
effects by the decision head.

* `committed` confirms the submitted change. `notified` lists peers that
  responded to the subsequent refresh. A missing response does not undo
  the decision. Issue `sync` on a lagging destination.
* `duplicate` retrieves the historical decision for this parent, actor and
  change. Its `head` can be older than `local.head`.
* `recovered` reports `applied: false`. A previous proposal won. Inspect
  `chosen.vote.entry` and re-evaluate the request against the resulting
  state. Never blindly resubmit game input on a different head.

## Recover after loss

Stop the owner without touching its directory. Ask a remaining member
to `sync` and then `claim` using its current head. If a previous input
wins, inspect it before deciding whether a claim is still needed. When
the old server returns, `sync` it before using it again. The new owner
can continue across a seam with either surviving peer.

On timeout, `uncertain_vote`, `no_quorum` or `preempted`, check the
learned prefix. Retry the exact original proposal on the same member if
appropriate. A single acceptance can still be adopted or superseded.
A lost response does not tell you whether the command reached a majority.
If a retry discovers its exact decision during prepare, it returns
`duplicate`. A different command against a consumed head fails with
`stale_head`. Even an isolated owner cannot confirm an input alone.
Two active proposers can preempt each other. Allow a single reachable
proposer to retry. No timeout, port number or wall clock changes ownership.

A write or readback error disables the voter until restart. Each directory
has an exclusive lock and one checksummed image published by the existing
[local file protocol](../action/src/publication.rs). Never clone, roll back
or bootstrap a missing voter under a used identity. An older voter image
can forget a promise and violate safety. Quarantine a lost disk. Membership
changes, disk replacement, snapshot compaction, power-loss durability and
long-running service recovery need a separate protocol. Keep the original
[local transfer commands](expedition-handoff.md) and their files separate.

## Decision and limits

The [implementation](../action/src/frontier/world/handoff/quorum.rs)
uses a fresh two-phase [Paxos](https://lamport.azurewebsites.net/pubs/paxos-simple.pdf)
decision per log position. The seed and group identify the first head.
Each next head covers the parent, actor, change, physical owner, effective
boundary, logical writer and checkpoint digest. Repeated rounds for the
same decision produce the same head. A return to the same server with
unchanged game state produces a different head after intervening claims.

1. A proposer reserves a higher numbered ballot in its own voter file.
   The member ID breaks ties. A promise preserves any prior vote. The
   proposer and a second distinct member form the prepare quorum.
2. Adopt the highest accepted entry in that pair, if any. Otherwise
   propose the requested change. For a new crossing the next available
   voter in cyclic order becomes the recipient. It independently simulates
   the inputs and stores its vote before the proposer stores its own.
3. After both accepts, publish the decision locally. Notify peers to pull
   and validate the committed suffix over their configured return routes.
   A poll carries a reference to work at the proposer. An inbound frame
   alone cannot install a decision. A later quorum intersects any earlier
   majority and must carry forward its choice.
4. Keep a verified simulation between commands. Discard a superseded trial
   and rebuild from the confirmed tape. Restart checks the complete log,
   voter promises, pending acceptance and every resulting checkpoint.
   Neither ballots nor network timing enter the game save.

This extends the single-coordinator experiment with independent failure
and recovery. All members replay the party. It does not shard simulation
work. The 4096-decision limit, 4 MiB voter file, whole-image writes, four
blocking listener workers per member and extra confirmation trips suit
bounded tests. Measure memory, tail latency and write amplification before
using this path at a game tick rate. A stable leader with a replicated log
as in [Raft](https://raft.github.io/raft.pdf) or an integration such as
[OpenRaft](https://docs.rs/openraft/latest/openraft/docs/getting_started/index.html)
merits comparison for continuous traffic and changing membership. The
small fixed group keeps existing Rust dependencies and the replay oracle,
at the cost of owning the voting logic and its failure tests. No speed
advantage or formal proof is claimed.

## Verify

```sh
cargo test --frozen --manifest-path action/Cargo.toml --lib frontier::world::handoff::quorum
cargo test --frozen --manifest-path action/Cargo.toml --test region_quorum
```

The [process tests](../action/tests/region_quorum.rs) exercise real
supervisor pipes and TCP sockets. The [fault tests](../action/src/frontier/world/handoff/quorum/tests.rs)
kill a coordinator after both votes and before any learned decision.
The [schedule test](../action/src/frontier/world/handoff/quorum/replica/schedules.rs)
checks all 1680 interleavings for the specified two proposals, member
choices and four ordered actions each. It checks each recovery pair
after a decision. This is a finite test of the voter rules.

A local interoperability check placed `a` and `b` on Windows and `c` on
Linux, then swapped OS assignments. Test-only standard I/O pipes relayed
length-prefixed loopback messages across the VM boundary. To repeat the
partition case, drop both directions of the cross-OS routes at boundary
416, when `c` is the owner. Leave all three processes running.

* Ask `c` to advance to 570. Expect `no_quorum` and an unchanged head.
  Have `a` claim ownership with `b` and advance to 500.
* Restore the routes. Retry the old request on `c`. Expect `stale_head`
  and the new prefix. Have `c` reclaim at 500, then continue the sample.
* Retry each of the seven guide proposals. Restart the owner at 901.
  Compare each export with `frontier world resume BOUNDARY` from the
  same seed at the six crossings, 500 and the finish.

In both OS assignments the surviving pair advanced, the old request was
rejected and all 48 checkpoint comparisons matched. These checks used
one physical machine. Authenticated transport, separate physical hosts
and WAN behavior remain untested.
