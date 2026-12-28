# Transfer a live expedition between three servers

Run one [placed Emberford expedition](world-checkpoint.md) on three
independent `taktvale-party` processes. Each holds its own game, voter
file and private supervisor pipe. Only the current owner proposes game
inputs. Two different members must vote for a result before it is
confirmed. Any surviving pair can finish an interrupted decision.
To restart failed voters and follow the owner from one client, use
[supervised servers](region-client.md) after the bootstrap step below.

To add and retire voters during play, create a separate
[dynamic pool](region-membership.md).

Use [mutual TLS](region-transport.md) for authenticated and encrypted
voter and input traffic. All listeners bind only IPv4 loopback.
The commands below use the original plaintext mode. Only run them
on a trusted machine where everyone able to reach the ports is
trusted. Keep the directories and control pipes private. Neither
mode tolerates malicious voters or exposes a public listener.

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
$cluster = $null
foreach ($member in 'a','b','c') {
    $voter = & $party frontier regions bootstrap "node-$member" $member $group start.json | ConvertFrom-Json
    if (!$voter.ok -or ($cluster -and $cluster -cne $voter.local.cluster)) { throw 'Unexpected voter' }
    $cluster = $voter.local.cluster
    Write-Output "& '$party' frontier regions serve node-$member $member $group 34101 34102 34103"
}
```

For manual control, run the three printed `serve` commands in separate
terminals with the same working directory. The arguments after the
group are the routes to `a`, `b` and `c`, in order. Each member listens
on its own port. Use three distinct nonzero ports per routing table.
Peers must have the same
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

## Automatic failover and rejoin

To automate recovery, append `--auto-failover` to **each** printed
`serve` command. Keep the three control pipes open. With no flag the
commands above keep manual recovery. Use the same build on every member.
Peer probes and conditional prepare messages use the same version 1
voter files in plaintext mode. [Enabling TLS](region-transport.md#upgrade-rotate-and-recover)
upgrades the local voter record to version 2 for controllers or
version 3 for [individual players](region-players.md). Enabling
[managed voter trust](region-certificates.md#rotate-a-server-during-play)
requires version 4. A roster or client certificate change consumes a
decision without advancing the game. The world format is
unchanged. No failure timer or network observation enters a checkpoint.

Each member checks both configured routes in the background, including
when there are no supervisor commands. A returning server pulls missing
decisions in pages of up to 32. It replays each full page before
publishing that prefix. After a [long partition](region-partitions.md)
or another interruption, the next fetch starts at the last saved
boundary. A restart uses the original directory, identity, group and
command. It never recreates the voter or automatically takes ownership
back.

If both followers repeatedly lose contact with the owner at the same
head, only the next member in cyclic order attempts a claim. Its witness
checks its own suspicion again before promising. A timeout can prompt
a ballot. Only two durable votes can change ownership. An outstanding
accepted entry takes precedence over a new claim. The monitor can also
finish a pending round after a quick restart, without inventing game
input. A recovered decision may itself transfer ownership.

For example, start member `a` as follows, with the analogous commands
for `b` and `c` from the setup above.

```powershell
& $party frontier regions serve node-a a $group 34101 34102 34103 --auto-failover
```

* Read `{"op":"status"}`. Automatic mode reports `local.rejoin.state`,
  `observed_slots` and `remaining`. The latter counts decisions still
  missing from the largest advertised prefix. A zero can also mean no
  newer peer has been heard. Check `matched` and compare heads.
  In automatic mode `local.monitor` is null
  until a fresh observation for this head is available. `matched` lists
  peers reporting the same confirmed prefix and a working return route.
  If the local voter cannot load its [managed trust](region-trust-distribution.md),
  the monitor clears its observations and pauses probes until it can
  authenticate again. After an outage, `recovering` is true while the
  voter waits for a trusted owner's mirror to catch up. Probes continue,
  but missed observations do not count during that interval. It ends
  on a working return route, an explicit withdrawal of the owner or
  after one [confirmation lifetime](region-trust-failover.md#recover-safely).
  `owner_misses` counts consecutive missed observations for this head,
  saturating at 255. `suspect` becomes true at four misses. These signals
  help diagnose a partition. Only a committed result authorizes progress.
* Stop `a` before the first game input. Without sending any commands
  to drive recovery, expect `b` and `c` to agree on `owner: "b"`, a
  different head and the original world digest. Submit a proposal to
  `b` with that new head. With this setup the supervisor routes inputs.
  The [regional client](region-client.md) automates this step when
  running with dedicated client ports.
* Restart `a` with the same command. Wait for its head to match the
  survivors and inspect `local.monitor.matched`. The returning voter
  can vote on that prefix. Keep using the current head for new work.
  If a fetch fails, the monitor tries the other peer if it also reports
  a longer log. When neither transfer succeeds it skips the election
  for that pass.
* An owner restart can expose accepted votes with no learned decision.
  Two consecutive observations of pending work with a matching peer
  let the owner run a recovery ballot. Even a single prior vote may be
  selected. Inspect the result before retrying an uncertain input.

The [monitor](../action/src/frontier/world/handoff/quorum/monitor.rs)
waits 500 ms between passes. Each small probe uses 200 ms connect,
write and read budgets. It checks the peer's independently observed
return path, since a vote needs a callback. An observation expires after
two seconds and a new head resets suspicion. Data transfers, simulation,
storage, ballot retries and scheduling can delay detection. A slow server
can be replaced while it is still running. A stalled client with a healthy
voter does not trigger replacement.

A fixed successor avoids competing takeover attempts. Both surviving
voters are necessary in this group of three. This keeps the
[proposer selection](https://lamport.azurewebsites.net/pubs/paxos-simple.pdf)
separate from the safety of the decision. A randomized election as in
[Raft](https://raft.github.io/raft.pdf) is a candidate for larger groups.
Revisit probe intervals with measured per-route latency before extending
beyond loopback. The [etcd guidance](https://etcd.io/docs/v3.6/tuning/)
discusses the effect of heartbeat and election intervals on detection.

## Recover after loss

For manual recovery, stop the owner without touching its directory. Ask a remaining member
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
proposer to retry. A timeout alone cannot grant authority.

A write or readback error disables the voter until restart. Each directory
has an exclusive lock and one checksummed image published by the existing
[local file protocol](../action/src/publication.rs). Never clone, roll back
or bootstrap a missing voter under a used identity. An older voter image
can forget a promise and violate safety. Quarantine a lost disk. Use a new pool
for membership changes. Disk replacement, snapshot compaction, power-loss
durability and long-running service recovery need a separate protocol. Keep the original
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
advantage is claimed.

The [Rattle agreement proof](region-consensus.md) covers arbitrary
finite histories in this fixed group under explicit assumptions about
durable promises, proposal identity and learning. It proves agreement,
proposal provenance and consistency of learned prefixes. Separate
Rust tests compare ballot ordering, vote eligibility and recovery.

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

### Exercise automatic recovery

With the flag enabled, repeat both OS assignments from a fresh seed.
Compare all three full exports with the same continuous run at 113,
416, 500, 710, 901, 1200, 3252, 3417 and 3518.

1. At 416 isolate `c` in both directions. Its advance must fail with
   `no_quorum`. Let `a` take over with `b` and advance to 500. Heal the
   partition. Keep dropping `Fetch` from `c` to `b` while allowing all
   probes. Verify `c` catches up from `a` without an explicit `sync`.
   Then remove the filter.
2. At 710 stop owner `b`. Let `c` take over with `a`, advance to 901
   and restart `b`. At 901 stop owner `a` during the encounter. Let
   `b` take over with `c`, advance to 1200 and restart `a`.
3. On each return, reject an unused command for the old head. Repeat
   each confirmed input batch once on its original proposer. Expect
   nine duplicates, three automatic claims and 12 decisions in total.
   No test supervisor issues a claim or sends a sync.

The process tests also stop two members, interrupt just one direction,
then use a returning voter as the required witness at a crossing.
The fault tests interrupt a proposer after both durable votes. They
also cover a restart with no learned decision and a pending step whose
owner stays down. The step must precede the claim and replay only once.
