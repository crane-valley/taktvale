# Keep an expedition client connected across server failures

Run one `watch` process per [regional voter](region-quorum.md) and one
`client` process per input stream. Each watch starts and supervises its
own voter. A client can keep its input pipe open while different voters
own the party. A step still carries the four players' inputs together.
This path is for the placed Emberford expedition. It does not replace
the separate [seat protocol](emberford-party.md).

Use [mutual TLS](region-transport.md) to authenticate both endpoints
and encrypt the traffic. Each child listens on two IPv4 loopback ports,
one for peers and one for clients. To assign seats, disable a player
or restrict access to the full save, use [individual identities](region-players.md).
[Renew and revoke certificates](region-certificates.md) through the
private voter pipe and reauthenticate on an existing client pipe.
To follow voter key changes on a client host, use its
[local mirror](region-trust-distribution.md) with `--voters`.
The controller and plaintext examples here allow full-party input and
export. The cluster ID is public metadata.

The commands below demonstrate the original plaintext mode on a
trusted machine. Anyone able to reach a port is inside its trust
boundary. The build, member, protocol and cluster checks only catch
routing mistakes. A TLS-upgraded voter refuses this mode.

## Start the group

Build the two [sample binaries](region-quorum.md#run-the-sample) and
bootstrap the three directories once. Keep the `$party`, `$group` and
`$cluster` variables from that setup. Use six free ports and leave the
manual servers stopped. Run the following in the same PowerShell session
to print the commands.

```powershell
$port = 34201
foreach ($member in 'a','b','c') {
    Write-Output "& '$party' frontier regions watch node-$member $member $group 34101 34102 34103 $port $cluster"
    $port++
}
Write-Output "& '$party' frontier regions client $cluster 34201 34202 34203"
```

Paste each of the first three commands into its own terminal in the
same directory. Each watch prints a JSON `ready` line after the child
opens its existing voter file and binds its two ports. Run the last
command in a fourth terminal. The client checks two matching views,
including the owner, before printing its own `ready` line. The three
client ports always name members `a`, `b` and `c` in that order.

Keep standard input open in all four terminals. After a full stop, use the same
commands and original files. Never repeat bootstrap under an existing
group ID. For an existing installation, use the `local.cluster` value
from the original bootstrap or a trusted local `serve` status.
It identifies the group and seed and stays fixed across owner changes.

## Drive the client

Send one JSON object per line, up to 4096 bytes including the line
ending. Replace `HEAD` with the `local.head` from the client.

```json
{"op":"propose","head":"HEAD","change":{"advance":3518}}
```

With all three voters up, the first batch stops at 113 and transfers
ownership to `b`. Enter `{"op":"status"}` in the **same client**.
Expect `route.member` to be `b` and `route.port` to be 34202. Repeat the
advance with the current head through the [remaining crossings](region-quorum.md#run-the-sample).
To drive one tick directly, use `"change":{"step":[4,4,4,4]}` in the
same command. Inspect `{"op":"export"}` to compare the confirmed
`world_save` with uninterrupted play. Clients cannot submit a claim,
sync a voter or restart a process.

* `route` identifies the endpoint that returned the result. `switches`
  counts changes between successful replies in this client process.
  `attempts` counts dispatches for this request. A crossing may already
  have changed `local.owner` by the time the previous owner replies.
* Before each dispatch, the [client](../action/src/frontier/world/handoff/quorum/route/client.rs)
  contacts the configured endpoints, preferring the last successful one.
  It requires the same owner, head and decision count from two distinct
  members including the owner, and rejects regression below its last
  observed position. Before execution the owner checks for a second
  member at the same head with no pending acceptance. This also covers
  controller exports and duplicate receipts after discovery. A status
  or export can still go stale. Only a decision with two durable votes
  confirms an input.
* Keep the original head and exact change until there is a receipt.
  A timeout, broken socket or change of owner triggers rediscovery.
  The client allows 200 ms per discovery probe, three seconds per
  dispatch and a 15-second budget per command. On routed servers each
  peer reply has a one-second budget. A silent peer can delay a vote
  or a notification, even if TCP connects. A missing route yields
  `no_route`. After a dispatch without a conclusive result a proposal
  can return `uncertain_input`. Retry the **same** command, even if you
  have to restart the client. These budgets do not cancel work on a server.
* An input means the first game decision after that exact head. The
  voter may skip intervening ownership claims, which consume no game
  input. If that decision already matches, it returns `duplicate` and
  its original receipt, even after more gameplay. A different first
  input or an unknown head returns `stale_head`. Check `ok` and
  `applied`, and deduplicate effects by the receipt's `head`. Use
  `local.head` when choosing a **new** input. Two clients issuing the
  same change on the same parent represent one logical action.

## Inspect or stop a watch

Send `{"op":"status"}` to a watch. The response shows the child PID,
the generation and its last observed transport, head, owner, decision count and
[monitor](region-quorum.md#automatic-failover-and-rejoin). The initial
generation is 1. A running child may still be catching up. Check
[`voter.observed.rejoin`](region-partitions.md#read-the-status) and compare
`voter.observed.head` with the surviving pair. The watch samples the
private control pipe roughly once a second and separately checks for
process exit every 200 ms. A failed health check or 30 seconds without
a reply also triggers recovery. In the player profile a watch also
reports public certificate status under `voter.observed.certificates`.
It forwards a bounded private `certificate` command to the current
child between heartbeat exchanges. Check the receipt and current head
after an uncertain reply.

The [watch](../action/src/bin/party/frontier/regions/watch.rs) waits
for its previous child to exit, then reuses the same executable,
directory, identity and ports. Initial startup errors fail immediately.
After an outage, `backoff` reports the next attempt and delay. The
default delays are 500, 1000, 2000 and 4000 ms. Append
`--restart-ms 5000` to a watch command to give the surviving pair
time to transfer ownership before restart. The first delay accepts
250 through 30000 ms and doubles up to 30000 ms. A run of at least
60 seconds resets the failure count. After four unsuccessful restarts
or repeated short runs, `halted` requires operator intervention.
Preserve all original files. A missing or invalid record cannot be
replaced safely by starting from the seed.

If a restart after a running child returns `voter_trust_unconfirmed`,
the watch reports `waiting_for_trust` with the same attempt and
generation. Keep the follower running. No voter listens during this
wait. The watch retries after 2 seconds and doubles the delay up to
30 seconds. A usable confirmation lets the replacement start. Check
persistent failures for a damaged or missing mirror confirmation. Other
startup errors still count toward the restart limit.

A short outage can end before the ownership monitor elects a successor.
A longer one can move the party while the child is down. On rejoin
the old voter catches up and does not reclaim ownership. Closing the
watch's input stops its child and cancels further restarts. The client
can also be closed independently. Replacing a failed watch, rebooting
a machine and routing over authenticated remote links are outside this
experiment.

## Design and checks

Manual servers still offer the original private control pipe. Using
[Rust child handles](https://doc.rust-lang.org/std/process/struct.Child.html)
keeps the same command on player hosts and headless servers without
installing services. Each member costs one extra process and a control
pipe. Separate client listeners keep slow client requests out of the
peer worker pool. Revisit native [Windows service recovery](https://learn.microsoft.com/en-us/windows/win32/api/winsvc/ns-winsvc-service_failure_actionsw)
or [systemd restart policies](https://www.freedesktop.org/software/systemd/man/latest/systemd.service.html)
for machine startup and supervision beyond the parent lifetime.

Per-command [client sequence numbers](https://raft.github.io/raft.pdf)
are an alternative for independently queued actions. This experiment
uses the existing decision history and one four-seat action per input
position. Retry needs no separate disk format, persistent client counter or
central proxy. Scanning the bounded history on retry and opening short
TCP connections have costs. Revisit both before log compaction or
continuous high-rate streaming.

```sh
cargo test --frozen --manifest-path action/Cargo.toml --test region_quorum routing::
cargo test --frozen --manifest-path action/Cargo.toml --lib frontier::world::handoff::quorum::route
cargo test --frozen --manifest-path action/Cargo.toml --bin taktvale-party backoff
```

The [process tests](../action/tests/region_quorum/routing.rs) interrupt
a write before the promise can be published, then require the restarted
voter for the next crossing. A relay withholds a successful reply until
the client has retried on the new owner. Other checks cover incorrect
routes, conflicting inputs after two claims, a missing voter file and
an unresponsive peer that still accepts TCP connections.
These tests give no recovery time guarantee or formal proof.

### Check both operating systems

Start a fresh group with `a` and `b` on Windows and `c` on Linux,
then repeat with the operating systems reversed. Use the same build,
`--restart-ms 5100`, one client on each OS and test-only relays for
the loopback ports across the VM boundary. Keep both clients open.
For each simulated crash, stop only the child identified by its watch.
After each restart require generation 2 on that watch and the same
head on all three voters. Submit the next batch during each outage.
Let the client retry. Do not send a claim, a sync or a restart command.

1. Stop `a` at the start. Advance to 50 via `b`, then follow the guide
   to 113. The new owner is `c`.
2. Isolate only the peer traffic of `c` in both directions. Keep its
   client port reachable. Advance to 250 via `a`. Check that `c` still
   reports the old head before restoring the peer routes.
3. Continue to 416 and 710. Stop `c`. Advance via `a` to 901 and
   wait for `c` to rejoin. Stop `b` and advance to 1200 via `c`.
4. Continue to 3252, 3417 and 3518. After every batch, retry it from
   the other client and try a different change with the original head.
   Require a duplicate and a rejection respectively. Compare both
   exports with `frontier world resume BOUNDARY` from the initial save.

Expect ten game decisions, four claims, three child restarts and 20
complete save comparisons per run. The two OS assignments exercise
both directions of the client and peer protocols on one machine.
