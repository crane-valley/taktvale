# Change the servers of a running expedition

Use a pool for one [placed expedition](world-checkpoint.md) on independent
`taktvale-party` processes. Add or retire one voter at a time while the
expedition runs. The server that owns the expedition can also retire.
The game clock advances only on gameplay commands.

A pool has **3 to 7 voters**. Provision 3 to 31 distinct identities at
creation. Only the first three have routes or votes initially. An unused
identity can join later on a newly chosen port. Retiring an identity is
permanent in this pool. Use a spare identity to replace a failed machine.
Keep at least one spare if any of the first three might need replacing.

This profile uses mutual TLS on IPv4 loopback and a private JSON control
pipe per process. It has its own enrollment, protocol and durable record.
The [fixed trio](region-quorum.md), routed players, automated owner
monitor, live certificate changes and [trust managers](region-trust-authority.md)
keep their existing formats and membership. There is no in-place conversion
or mixed-profile vote.

## Start a private pool

Use the [protected group prerequisites](region-transport.md#start-a-protected-group).
Build once from the repository root. In PowerShell 7.4 or later, set
`$work` to an existing private scratch directory outside the repository.
All ports below must be free.

```powershell
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
cargo build --locked --release --manifest-path action/Cargo.toml --features region-tls --bin taktvale --bin taktvale-party
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'action/target' }
$release = (Resolve-Path -LiteralPath (Join-Path $target 'release')).Path
$party = Join-Path $release 'taktvale-party'
Set-Location -LiteralPath $work
$start = & (Join-Path $release 'taktvale') --read-only frontier world checkpoint --sample | ConvertFrom-Json
$start.world_save | ConvertTo-Json -Compress -Depth 100 |
    Out-File start.json -Encoding utf8NoBOM -NoClobber
& $party frontier regions pool-create pool start.json 7 28101 28102 28103
```

Keep the seven `pool/server-ID` directories private and separate. Each
contains a unique key, a roster of certificate fingerprints and its own
locked ledger. The issuer and enrollment identify the pool, together with
the initial world digest and routes. Never copy an identity into service
twice, restore a stale image or recreate a lost ledger. Provision a fresh
pool after a failed creation. The test identities last 90 days. Finish
the exercise before they expire.

Start each line in a separate terminal or child process with the same
working directory and executable. In a fresh PowerShell session set
`$party` to the absolute path of the binary. Start server 4 when ready
to add it. Linux uses the same arguments after the executable name.

```powershell
& $party frontier regions pool-serve pool/server-1 28101
& $party frontier regions pool-serve pool/server-2 28102
& $party frontier regions pool-serve pool/server-3 28103
& $party frontier regions pool-serve pool/server-4 28104
```

The first JSON line is `ready`. Check `local.cluster`, `local.member`,
`local.port` and `local.role`. A learner has no vote. Each following command
takes one line of at most 4,096 bytes. Close stdin to stop a server.
Restart with its original directory and port. The listener verifies the
peer certificate against the enrolled number and checks the build,
cluster and both endpoints on every exchange.

## Change a live configuration

Send the following commands one at a time to server 1. Substitute
`local.head` from the previous reply for each placeholder. Check `ok`,
`outcome` and `local.voters` before continuing.

```jsonl
{"op":"status"}
{"op":"propose","head":"<initial>","change":{"add":{"id":4,"port":28104}}}
{"op":"propose","head":"<after-add>","change":{"remove":2}}
{"op":"propose","head":"<after-removal>","change":{"step":{"inputs":[4,4,4,4],"to":4}}}
{"op":"export"}
```

| Operation | Meaning |
| --- | --- |
| `status` | Inspect local confirmed state, epoch, routes, retired IDs and outstanding ballot. A local view can lag. |
| `add` | The owner admits an unused identity on a distinct nonzero port after it durably acknowledges the exact parent. |
| `remove` | The owner retires one active voter. If it retires itself, the lowest surviving ID becomes owner in that same decision. |
| `step`, `advance` | The owner submits four [input codes](region-quorum.md) or a scripted batch such as `{"advance":{"until":12,"to":3}}`. The active destination takes ownership only on a regional crossing. |
| `"claim"` | Another voter can request ownership with `{"op":"propose","head":"<current>","change":"claim"}`. It still needs a majority. |
| `export` | Read the local confirmed world save. It contains gameplay history. The ledger also carries membership and votes. |

A learner joining from an older baseline may not recognize the current
owner. In that case explicitly authorize that enrolled sponsor on the
learner, for example `pool-serve pool/server-5 28105 --sponsor 4`. This
allows receipt of a checked prefix from server 4 while the recipient is a
learner. It grants neither party a new vote. Protect the local pipe and
trust the operators of **all** enrolled machines. A nominated learner
can receive history before the decision to admit it succeeds.

## Recover an interrupted change

If a reply is lost, inspect the head and voter list on more than one
server. A timeout cannot tell you whether an entry reached a majority.
Use a trusted, up-to-date donor to bring a lagging node forward, then
request recovery on an active voter at the pending parent.

```jsonl
{"op":"sync","id":4,"port":28104}
{"op":"recover","head":"<pending-parent>"}
```

* `committed` confirms the requested entry. `recovered` confirms a prior
  value that was adopted instead, including one discovered during another
  proposal. Inspect `chosen.vote.entry` and the resulting head. Never
  silently rebase a request onto another head.
* `no_reported_vote` means this prepare majority reported no vote.
  An isolated acceptance may still exist. A fresh proposal at that same
  parent must run both phases again.
* `no_prepare_majority` cannot authorize a change. After `uncertain_vote`,
  a timeout or a conflicting proposal, stop competing proposers, compare
  confirmed heads, sync and recover. The `misses` array records peer IDs,
  exchange stages and coarse error categories. A missed notification can
  coexist with a confirmed decision.
* If a process exits during publication, reopen the same ledger. A bad
  checksum, altered identity, invalid election, wrong route or inconsistent
  replay blocks service. An ambiguous write also stops participation until
  reopen. The file lock prevents two writers in one directory.
* An offline server can learn its retirement, including earlier commands
  it missed, from a surviving donor. Its suffix ends at the removal.
  Keep the retired process stopped afterward. A stale copy may still
  believe it is active, but it cannot form an independent old majority.

## Why a configuration change has one position

The [fixed profile](region-quorum.md) uses a separate two-phase decision
at each parent. Here the same [ballot and vote rules](../action/src/frontier/world/handoff/quorum/replica.rs)
also operate on numbered servers. Configuration changes occupy ordinary
positions alongside the [game entries](../action/src/frontier/world/handoff/quorum.rs).
A learner replays the full prefix before its admission. Every decision
requires a strict majority of the voters derived **before** that entry.
A proposer waits for distinct approvals from the same electorate in each
phase and inherits the highest accepted value among its promises. The
next instance can start only at a learned head.

For example, 1 and 2 can admit 4 to a trio. From that point it takes
three votes to retire 2. Only the following position can be decided by
two members of 1, 3 and 4. The new voter cannot approve its own admission.
A departing voter can approve its own removal. A fresh removal also
checks that a majority of the prospective survivors acknowledges the
current prefix. This readiness check reduces avoidable stalls. It cannot
guarantee future availability or veto recovery of an accepted value.

The head commits to the whole semantic command, including its parent and
the exact route of an addition. Ballot numbers and witness lists can
differ when the same value is recovered. They leave the head unchanged.
The [ledger](../action/src/frontier/world/handoff/quorum/membership/ledger.rs)
validates a complete suffix in memory, reconstructing each voter set and
replaying gameplay before publishing a single replacement image. Only
that publication clears the old promise. A removed server cannot vote on
the next parent. No new configuration can be installed by editing a port
list, by counting a learner or by timing out.

This is the one-position case of the membership scheme in
[Paxos Made Simple, section 3](https://lamport.azurewebsites.net/pubs/paxos-simple.pdf).
[Raft joint consensus, section 6](https://raft.github.io/raft.pdf)
uses overlapping configurations with two separate majorities. A single
in-flight position lets us keep the current game protocol and derive the
next voters directly from the log. The cost is serial decisions and
a full catch-up before admission. The
[learner promotion check](https://etcd.io/docs/v3.6/op-guide/runtime-configuration/)
is a useful precedent for separating synchronization from voting. Revisit
the protocol before introducing pipelined decisions, compaction or
unbounded service lifetimes.

## What is checked

The [Rattle argument](region-consensus.md#changing-voters) proves model
safety under crash recovery with durable, non-equivocating voters and
faithful learning. The [network](../action/src/frontier/world/handoff/quorum/membership/network.rs)
authenticates each peer. The trusted server reports witness IDs without
individual signatures on the receipts. Protect private keys, control pipes,
the enrollment and every voting image against disclosure, rollback and
tampering. The protocol cannot tolerate Byzantine peers or recover a
lost majority. Removal fences voting and future transfers. It cannot
erase data already received or replace certificate revocation.

The bounded experiment supports 4,096 decisions, a 4 MiB ledger and
4 MiB frames. Budget a position for each addition, removal, ownership
claim, input or batch. Suffix transfer uses one bounded exchange.
Large-world replay, TLS and file publication can take time. No latency,
liveness, power-loss or cross-machine guarantee follows from the proof.

Run the shared tests in the pinned toolchain.

```bash
cargo test --locked --manifest-path action/Cargo.toml --features region-tls --lib --test region_quorum membership::
bash tools/check.sh consensus
```

The [process tests](../action/tests/region_quorum/membership.rs) rotate
every initial voter, check strict majorities at four and seven voters,
race admission with takeover, rejoin a retired server and compare
reopened world saves with uninterrupted play. The
[fault tests](../action/src/frontier/world/handoff/quorum/membership/tests.rs)
interrupt publication and stop the owner after the votes for its own
removal are durable but before any learner records the change. Physical
LAN links and a dynamic trust-management quorum remain separate work.

To compare Windows and Linux, set `TAKTVALE_CONSENSUS_EVIDENCE` to a
new empty directory on each host before the Cargo command. Compare
`pool-replay.json` byte for byte. It contains the world save checked on
all three survivors, their IDs, retired IDs, owner, writer, epoch and
position count. Ports, keys and certificate-dependent hashes stay out
of the comparison. Also compare `pool-voter.json`, a reopened voter
record with a synthetic enrollment, fixed ports and a durable promise
immediately after admission. The [ballot checks](region-consensus.md#reproduce)
write four additional files when run in the same environment.
