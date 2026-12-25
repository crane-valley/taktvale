# Manage voter trust through a server failure

Use `trust-keys ... --managed` when an operator must be able to withdraw
or replace a regional voter even after losing the machine that held
the original administrative directory. The directory is an enrollment
input. After enrollment the three managers store the authoritative
policy independently. Keep their disks, identities and failure domains
separate. A live pair can accept the next change. A single manager
cannot approve a new policy.

## Decision and compatibility

[Publisher failover](region-trust-failover.md) by itself keeps the last
policy available, but both forwarding processes still read one directory.
Two writable copies could accept different withdrawals for the same
revision during a partition. A file lock on either copy cannot fence the
other writer. The managed mode orders the rare administrative changes
independently of the game and of publication.

The manager handling an edit proposes one value for one revision using
the two phases of [Paxos](https://lamport.azurewebsites.net/pubs/paxos-simple.pdf).
A proposal needs two durable promises and two durable acceptances.
A higher ballot must carry forward the highest accepted edit returned
by its promise quorum. Managers persist their promises and votes before
replying. Every pair intersects. Losing the proposer after it collects
votes cannot give another caller a free choice at that revision.
The next manager can recover a pending edit even when the original
caller never received a reply.

The [regional agreement model](region-consensus.md) treats an accepted
edit and its original validation time as a single value. Its proof
applies to a fixed group of three managers. Each manager must preserve
that whole value during recovery. Trust expiry, authorization and the
publisher protocol are separate obligations.

This is a fixed three-member group with trusted managers, crash recovery
and protected stable storage. Reconfiguration, malicious managers and
restoring voting storage to an earlier point are outside this model.
For sustained writes or changing membership, compare a long-lived
[Raft leader and replicated log](https://raft.github.io/raft.pdf)
or an external consensus service. Here a few additional round trips
per rare change keep elections and a separate service dependency out of
the player-hosted installation. This choice makes no throughput claim.

Management has a separate issuer and application protocol over the
existing mutually authenticated [TLS 1.3](https://www.rfc-editor.org/rfc/rfc9846.html)
transport. A manager, an operator and a bridge reader have different
permissions. The managed distribution feed cannot silently switch to
a local directory. Single-publisher and redundant-publisher deployments
retain their protocols. A managed host must have both a publisher pair
and a management observation within [one 15-second lifetime](region-partitions.md).
An approved withdrawal takes effect at a host once that host receives
it or can no longer use the old policy. Clocks and management messages
stay outside the game save, simulation and decision log.

## Enroll once

Build the [authenticated party binary](region-transport.md) and
follow the [distribution setup](region-trust-distribution.md#start-the-services)
through creation or verification of `$source`. Keep `$party`, `$keys`,
`$run` and `$cluster`. Freeze writes to that source. Use a new protected
directory and the latest authoritative public policy. The example
has two receiving hosts. Choose 1 through 32 during enrollment.

```powershell
$feed = Join-Path $run 'managed'
$m = Join-Path $feed 'management'
& $party frontier regions trust-keys $feed $source 2 --managed
```

Verify `cluster`, `anchor`, `revision`, `digest`, `management` and `feed`
over a trusted administrative channel. Expect three managers, two
operators, three publishers and two forwarders. Give each service
only its own directories. Preserve the locks in writable directories.
Keep private keys and administrative pipes off the game network.

| Participant | Read-only identity under the feed | Sole writer under the feed |
| --- | --- | --- |
| Manager N | `management/manager-N` | `management/state-N` |
| Operator N | `management/operator-N` | None |
| Bridge N | `management/reader-N` and `forwarder-N` | None |
| Publisher N | `publisher-N` | `replica-N` |
| Follower N | `host-N` | `mirror-N` |

The original directory is no longer a writer. Retain it as an
enrollment record. A local `voter` edit there cannot change the group.
Never start another manager from a copy of a live member's state.
The manager and publisher groups have distinct identity pins and
issuers. The reader credential can only read a decision. **Protect
the forwarding credential as an administrator**. A publisher trusts
either enrolled forwarder to submit a valid snapshot. The forwarder
checks the management majority. Publishers do not independently
verify its votes.

A managed feed uses the separate `taktvale-trust/3.1` protocol. Only its
paired management group uses `taktvale-trust-authority/2`. To upgrade
an existing managed group follow the [coordinated restart](region-partitions.md#upgrade-a-managed-group).
A bridge checks the distribution ID and its reader and forwarding
slot numbers.
The local-directory `trust-replicate` command refuses managed feeds.
Switching from a file source to managed operation requires a coordinated
cutover to new identities, mirrors and launch paths. Retire the previous distribution
processes and never mix feeds. The new mode does not convert old
replica or mirror directories in place.

## Start and check services

Run one long-lived command per session with the same variables or
substitute absolute paths. Keep standard input open. Close it for an
orderly shutdown. The commands use distinct nonzero IPv4 loopback
ports in slot order. Use an [opaque relay](region-client.md#check-both-operating-systems)
for a local cross-OS test. Each manager listens on its own slot and
contacts the other two. Configure the three routes from each process's
point of view. The TLS certificate must match the slot at that end.

```powershell
& $party frontier regions trust-manager "$m/state-1" 34401 34402 34403 "$m/manager-1"
& $party frontier regions trust-manager "$m/state-2" 34401 34402 34403 "$m/manager-2"
& $party frontier regions trust-manager "$m/state-3" 34401 34402 34403 "$m/manager-3"
& $party frontier regions trust-publish "$feed/replica-1" 34301 "$feed/publisher-1"
& $party frontier regions trust-publish "$feed/replica-2" 34302 "$feed/publisher-2"
& $party frontier regions trust-publish "$feed/replica-3" 34303 "$feed/publisher-3"
& $party frontier regions trust-bridge "$m/reader-1" 34401 34402 34403 "$feed/forwarder-1" 34301 34302 34303
& $party frontier regions trust-bridge "$m/reader-2" 34401 34402 34403 "$feed/forwarder-2" 34301 34302 34303
& $party frontier regions trust-follow "$feed/mirror-1" 34301 34302 34303 "$feed/host-1"
& $party frontier regions trust-follow "$feed/mirror-2" 34301 34302 34303 "$feed/host-2"
```

A ready line means a process has started. Send `{"op":"status"}` over
each private pipe. Check the returned `local` values.

1. Managers report `available`, `revision`, `digest`, `promised` and
   `accepted` from local storage. `peers` describes the last survey.
   `refresh_ok` alone cannot establish agreement. Use `trust-admin`
   with `inspect` to read two matching decisions.
2. Both bridges run continuously. Check `authority.quorum`,
   `authority.agreed_by`, `authority.last_manager` and
   `authority.switches` for the read side. Check `quorum` and
   `stored_by` separately for delivery. Every poll needs two matching
   reads before the bridge can send an update. If it reports
   `authority_unavailable`, the displayed position can be from the
   last successful read. No destination is listed as confirmed.
3. Check the expected position on at least two publishers and on
   **every** required follower. Require `available` and `authority_fresh`
   on publishers and check their `authority_age_ms` against `max_age_ms`.
   Require `state` equal to `current` and `fresh` equal to `true` on
   followers. Start the game servers,
   watches and clients with `--tls IDENTITY_DIR --voters MIRROR_DIR`
   using their host's mirror. Keep the game voter quorum separate.

## Authorize a change

An operator can inspect or change the public voter policy. It cannot
vote as a manager. Use the same three manager routes for both commands.
Check the group and member before authorizing the exact parent revision
and digest. This example assumes the original B is active and A and C
can carry the game.

```powershell
$admin = @('frontier', 'regions', 'trust-admin', "$m/operator-1", 34401, 34402, 34403)
$before = & $party @admin inspect | ConvertFrom-Json
if (!$before.ok) { throw 'Check the management quorum' }
$before
```

After approval, use that exact snapshot. Keep the arguments and the
receipt for retries. Do not automatically rebase a conflicting edit.

```powershell
$withdraw = @($before.revision, $before.digest, 'b', 'revoke')
$revoked = & $party @admin @withdraw | ConvertFrom-Json
if (!$revoked.ok) { throw 'Check this request before proceeding' }
$revoked
```

Verify delivery on all required hosts. Check B is excluded and A and C
can still agree on a head. Follow the [key generation instructions](region-trust-distribution.md#withdraw-and-replace-one-voter)
on B. Send only its public issue report to the administrator. Check
the cluster, anchor, member and fingerprint. For slot 7, use the
verified report at `$report` and the withdrawn position.

```powershell
$install = @($revoked.revision, $revoked.digest, 'b', 7, $report)
$restored = & $party @admin @install | ConvertFrom-Json
if (!$restored.ok) { throw 'Check the replacement request' }
$restored
& $party @admin inspect
```

Match the receipt to the latest policy. Recheck bridges, publishers,
followers and game routes. Have B synchronize and verify its head and
save after replay. Do not replace a second voter before the first has
rejoined.

## Failure and recovery

- **One manager stops.** Each operator first tries its own numbered
  route and cycles through the other slots on an inconclusive response.
  The same submission goes to each route. The two remaining managers
  can decide without promotion. A bridge selects another agreeing
  manager automatically. Read `attempted`, `manager` and `learned_by`
  on a receipt. The latter lists managers that confirmed `current`.
- **An acknowledgment is lost.** A request can still complete in the
  background, including after `trust_decision_unconfirmed`. Retry
  exactly the same arguments with the same public issue file. Either
  operator can do so. A repeated request returns its original
  `request`, `revision` and `digest` alongside the present `current`
  position. A later approval can already have superseded it. Treat
  `stale_trust_revision` as a reason to inspect and obtain a new
  decision from the operator.
- **Two managers are unavailable.** A single manager cannot confirm a
  read or a new write. A manager with an outstanding acceptance withholds
  its public read until a decision resolves that vote. Bridges without
  two agreeing reads suspend delivery. Even three live publishers
  cannot renew a policy after the last observation expires. Keep the
  processes running. When a majority returns, verify the current
  digest at each layer and check [automatic rejoin](region-partitions.md).
  If a withdrawal cannot wait for expiry, isolate the affected endpoint.
- **A manager returns.** Restart it with its own latest intact state,
  identity and routes. It can pull missed decisions or receive an
  update from an outgoing peer. A pending vote triggers a fresh
  proposal after repeated observations. Other reachable managers
  may take over if the preferred holder cannot initiate a connection.
  Confirm the same digest on all three and inspect the current policy.
  Never restore a manager from enrollment or from a previous world save.
- **A voter certificate expires during recovery.** Complete the
  administrative decision before authorizing another change. The
  proposing manager records when it validated the replacement. Peers
  keep that time when they recover the vote or catch up. An operator
  cannot supply it. New approvals, live distribution of a replacement
  and TLS handshakes still check current validity. If the recovered
  certificate has expired, withdraw it or approve a fresh replacement
  and verify delivery to every host.
- **Storage is uncertain.** An ambiguous file publication stops that
  manager from voting or serving its copy until it reopens the store.
  A missing or damaged record cannot safely recreate forgotten votes.
  Preserve the surviving pair and do not clone it into the lost slot.
  Recover the actual latest record or plan a new enrollment from a
  verified public policy after fencing the old group. Protect clocks and
  plan a coordinated cutover before the 90-day service identities expire.

The [manager record](../action/src/frontier/world/handoff/quorum/transport/voters/distribution/authority/store.rs)
binds a single slot and group to the current public policy, request and
result digests, and a pending promise or vote. Its checksum detects
damage. There are at most 128 distinct replacement fingerprints and
259 changes, including withdrawals. No unbounded decision log is
required. A manager checks that an incoming history extends its own
and that the policy preserves retired fingerprints. It trusts peers
to announce only decisions supported by a majority.

Managers, bridges and followers wait 2,000 ms between rounds by default.
Choose 250 to 5,000 with `--poll-ms MS`. A manager uses a 900 ms peer
deadline per phase. The operator allows up to eight seconds for a
manager's reply after submitting the request. These limits control
retries. Disk stalls, contention and network conditions can delay
progress. No deadline changes which votes are required.

## Re-enroll after losing a manager disk

The remaining two managers can keep making decisions. To replace a
permanently lost slot, arrange a maintenance window. Freeze both
operators, drain any in-flight requests and resolve uncertain results.
Check the management ID and latest approved position against protected
operator records. Use a new directory on the administrative host.

```powershell
$approved = & $party @admin inspect | ConvertFrom-Json
if (!$approved.ok) { throw 'Two managers must agree' }
$seed = Join-Path $run 'cutover'
& $party @admin checkpoint $approved.revision $approved.digest $seed
```

A checkpoint requires two matching public snapshots at that exact
position. A manager with a pending acceptance refuses this request.
The operation cannot freeze concurrent administrators. Recheck the
digest before cutover and discard the checkpoint if anything advanced.
Keep approvals on hold and fence the old group before starting its
successor. Use the checkpoint as `$source` for a **new** enrollment,
then verify new identities, routes and game hosts before resuming play.

The checkpoint contains the public voter policy, including retired
fingerprints. It contains no private keys, management votes or request
receipts. Keep the old management ID with its receipts and never retry
an old command on the new group. A checkpoint cannot restore a member
within the original group. If two intact managers cannot confirm a
checkpoint, recover their protected current state before proceeding.

## Verification

Run the independent store and peer tests, then the process tests.
Use the pinned toolchain from the repository root.

```sh
cargo test --locked --manifest-path action/Cargo.toml --features region-tls --lib distribution::authority::
cargo test --locked --manifest-path action/Cargo.toml --features region-tls --test region_quorum management:: -- --test-threads=1
```

The [store tests](../action/src/frontier/world/handoff/quorum/transport/voters/distribution/authority/tests.rs)
interrupt each durable phase before and after replacement, reopen the
store and reject reused ballots or divergent receipts.
The [peer tests](../action/src/frontier/world/handoff/quorum/transport/voters/distribution/authority/node/tests.rs)
exercise authenticated one-way recovery and the loss of a proposer
after two acceptances. They also check the highest accepted value
wins over a competing edit and that a reader cannot submit a decision.
A backdated test certificate lets two managers recover an installation
after expiry and then withdraw it. Fresh approval and distribution
of the expired installation both fail.

The [process tests](../action/tests/region_quorum/management.rs)
remove access to the enrollment directory, kill a manager, bridge and
publisher during play, withdraw a voter and lose a second manager.
They cover automatic catch-up, replacement, checkpointing, replay,
competing operators, restart, wrong roles and misrouted identities.

### Cross-OS recovery drill

Repeat the [publisher drill](region-trust-failover.md#mixed-operating-systems)
with the managed feed. Keep the enrollment directory unchanged.

1. Place managers 1 and 3 with game voters A and B. Place manager 2
   with C. Run operator 1 and bridge 1 on the first OS and operator 2
   and bridge 2 on the second. Give each OS a follower. Add the three
   cross-OS manager routes for a total of twelve opaque relay pairs.
2. At boundary 901 stop manager 1, publisher 1 and bridge 1. Wait
   at least 16 seconds and check both hosts still agree. Ask operator
   1 to withdraw B. Expect attempts on 1 and 2 and confirmation by
   2 and 3. Retry via operator 2. Check C takes ownership at 901.
3. At 902 stop manager 2 as well. Expect bridge 2 to suspend updates.
   The remaining manager cannot confirm an inspection or install a
   replacement. After expiry both followers retain the withdrawal
   and report `fresh: false`. Confirm that play has paused.
4. Restart manager 1. After it catches up, install B in slot 7 through
   managers 1 and 3. Repeat the earlier withdrawal and check for its
   original receipt and the newer current position. Checkpoint with
   operator 2. Restart manager 2 and check all three agree. Verify B
   rejoins. At 904 restart B and complete the publisher disagreement,
   expiry and recovery drill. Swap the OS placements with new identities.

### Isolate a running manager

On Windows, leave all three managers running and accessible to the
operator. Reserve three loopback listeners, one per destination, that
complete TCP setup but never answer the TLS handshake. Use them for
both directions between 1 and 2 and between 1 and 3. Keep the link
between 2 and 3 intact.

Operator 1 tried manager 1 and then manager 2. Managers 2 and 3 confirmed
the withdrawal. A conflicting request routed only to 1 and the silent
listeners returned `trust_decision_unconfirmed`. Manager 1 still held
the seed. We stopped manager 2 and restarted manager 1 with a working
route to 3 while keeping the reverse route blocked. It caught up and the
pair confirmed the replacement. Restarting 2 with live routes restored
agreement across all three. Repeating the withdrawal returned its
original receipt without installing another revision.

### Interrupt the proposer

A separate Windows run kept manager 1's route to 3 silent. Managers
2 and 3 could contact each other. The operator could reach only 1.
We terminated 1 after both 1 and 2 had persisted matching acceptances
at revision 0, before a decision was recorded. The caller received
`trust_decision_unconfirmed`. Without another submission, 2 and 3
completed the withdrawal at revision 1. A retry through 2 returned
the original receipt. Manager 1 rejoined from its interrupted vote.
All three reported the same policy at revision 1.

### Observed results

These observations used the original managed protocols before the
[partition drill](region-partitions.md#mixed-operating-systems) introduced
the end-to-end limit.

Windows and Linux release builds with `region-tls` used 203 inputs
and action source
`836b1c90454f71dcea4a26df522bd2fa59fb6301967601c2c0c717943cd4a23e`.
In the cross-OS drill both hosts selected publisher 2 after the stops.
The observer confirmed agreement after 2,789 ms with manager 1 on
Windows and 952 ms with manager 1 on Linux. These observations include
stopping all three processes, polling at 450 ms intervals and checking
delivery acknowledgments. They do not measure the time to authorize
a new change or establish an upper bound.

In each placement, the withdrawal and replacement reached both hosts.
The seed stayed unchanged. A separate read of the files recomputed
each request ID and policy digest, checked the original approval
time against the certificate lifetime and verified the checkpoint,
all three publisher records, both mirrors and their confirmations. All
44 complete exports across the two placements matched continuous
replay. All 78 game decision links verified. Each group converged on
one game head with C as owner at 904 and world digest
`f9901b4313c37abfc5bdfd2cb9923fe43192fdb6a301e5e3820a6e7303ff9b1c`.

On Windows, both earlier protocols delivered a withdrawal with each
combination of new publisher and old follower or old publisher and new
follower. The older executable used action source
`39584058fcc4d86d4eae758e7cfc058af1015f8a38daecb1a1821382c43c45f7`.
The earlier forwarder refused the managed feed.

The original trials used independent processes and loopback relays on
one physical machine. [Later tests](region-partitions.md#observed-results)
cover repeated partitions. Physical LAN links, disk power loss and faulty
or malicious administrators remain outside these checks.
