# Keep voter trust available through a publisher outage

Use this mode when a game needs to keep checking and replacing voter
identities during a distribution outage. The normal
[single publisher](region-trust-distribution.md) remains available.
For redundant administrative decisions as well as publication, use
[three managers](region-trust-authority.md). All modes require
`region-tls`, an operator-managed voter policy and a separate mirror
on each receiving host. Groups using version 4 voter records can keep
their records, player grants and saves. This guide covers forwarding
from a protected directory. For the time limit on a managed feed,
see [partition recovery](region-partitions.md).

## What survives a failure

| Component | Function | Loss of one instance |
| --- | --- | --- |
| Three publishers | Each stores the public voter policy on its own disk and answers polls. | Two matching replies let each host continue. |
| Two forwarders | Both read the same protected source and send changes to all publishers. | The other keeps sending updates. |
| One follower per host | Compares replies and maintains that host's mirror. | The host has only the time left on its existing confirmation. |
| One administrative source | Orders withdrawals and replacements. | Publishers can still confirm the last replicated policy. New decisions require the operator to recover this source. |

A follower contacts all three publishers on every poll. Its current
publisher stays selected while it agrees with at least one other
publisher. If necessary the follower switches to the lowest numbered
member of the agreeing pair. A returning publisher catches up from
either forwarder. There is no manual promotion or automatic switch
back to a recovered lower number.

Keep separate failure domains for each publisher, including independent
storage. The commands below demonstrate process failures on one
machine. That machine, its disk and its network are shared risks.
The distribution quorum and the [three voters](region-quorum.md)
serve different purposes. A publisher never gets a vote over the
world. Keep two game voters healthy as well.

## Enroll a group

Follow the [single publisher setup](region-trust-distribution.md#start-the-services)
through creation or verification of `$source`. Keep `$party`, `$run`,
`$keys` and `$cluster`. Replace its `trust-keys` invocation with this
PowerShell command in a protected directory. The example has two
receiving hosts. The supported range is 1 through 32.

```powershell
$feed = Join-Path $run 'redundant'
& $party frontier regions trust-keys $feed $source 2 --redundant
```

Verify the returned `cluster`, `anchor`, `revision`, `digest` and `feed`
over a trusted administrative channel. Expect `publishers` = 3,
`required` = 2 and `forwarders` = 2. Provision only the following
directories to each participant. Keep each lock file in place.

| Participant | Assigned directories under `$feed` | Other access |
| --- | --- | --- |
| Publisher N | Read `publisher-N`, exclusively write `replica-N` | None |
| Forwarder N | Read `forwarder-N` | Read the same protected `$source` |
| Follower N | Read `host-N`, exclusively write `mirror-N` | None |
| Voters and clients | Read the local `mirror-N` | Their own gameplay identities |

Use the new directories as a set. Do not copy one publisher's key to
another slot. Do not create independent writable source directories.
For migration, stop the old services and game traffic, verify the
latest operator policy, enroll a new feed and update every mirror
path before resuming. Use the same procedure before distribution
certificates expire after 90 days or after a suspected compromise.
Keep old identities out of the new deployment.

## Start and inspect the services

Start each line as a separate process with private input and output.
Keep standard input open. The service ports use IPv4 loopback. Port 0
on a publisher chooses a free port reported in `local.port`. Pass three
distinct nonzero ports to each forwarder and follower, in publisher
order even when using [opaque relays](region-client.md#check-both-operating-systems).

```powershell
& $party frontier regions trust-publish (Join-Path $feed 'replica-1') 34301 (Join-Path $feed 'publisher-1')
& $party frontier regions trust-publish (Join-Path $feed 'replica-2') 34302 (Join-Path $feed 'publisher-2')
& $party frontier regions trust-publish (Join-Path $feed 'replica-3') 34303 (Join-Path $feed 'publisher-3')
& $party frontier regions trust-replicate $source 34301 34302 34303 (Join-Path $feed 'forwarder-1')
& $party frontier regions trust-replicate $source 34301 34302 34303 (Join-Path $feed 'forwarder-2')
& $party frontier regions trust-follow (Join-Path $feed 'mirror-1') 34301 34302 34303 (Join-Path $feed 'host-1')
& $party frontier regions trust-follow (Join-Path $feed 'mirror-2') 34301 34302 34303 (Join-Path $feed 'host-2')
```

Send `{"op":"status"}` on a process's supervisor pipe and inspect
`local`. A ready line can precede the first successful poll. Check
the feed ID, revision and digest against the operator record at each
step. A status report describes that process's observations.

1. Check each publisher's `publisher` number and `available` flag.
2. Check that a forwarder reports `quorum` and at least two distinct
   slots in `stored_by`. Expect `current` with three acknowledgments,
   `degraded` with two and `no_quorum` with fewer. `source_error`
   means the local policy could not be read or accepted. `refused_by`
   lists authenticated rejections. `failed_routes` lists missing or
   invalid replies, including failed TLS checks. If a publisher missed
   an update, its first response to a position probe can be a refusal.
   The next attempt includes the snapshot. Investigate persistent
   refusals before relying on the update.
3. Wait for each follower to report `state` = `current`, `fresh` = true
   and two or three slots in `agreed_by`. `last_publisher` records the
   last successful selection. `switches` counts changes since launch.
   Publishers report recent host confirmations in `reported_current`.
   A host report alone cannot establish a quorum.
4. Start the [game processes](region-certificates.md#rotate-a-server-during-play)
   with `--tls IDENTITY_DIR --voters MIRROR_DIR`. Use the mirror for the
   respective host on every start. Confirm the digest in the game's
   `voter_trust` after an exchange.

## Revoke or replace a voter

Follow the [withdrawal and replacement procedure](region-trust-distribution.md#withdraw-and-replace-one-voter)
only at `$source`. A successful `voter` command records a **local**
change. Verify the new digest at a forwarder with quorum and then on
every intended host before relying on it. A recovering host can skip
intermediate revisions. To require observation of a withdrawal, wait
for it on those hosts before authorizing a replacement.

If the source is inaccessible or both forwarders stop, publishers can
keep confirming the last replicated policy while their certificates
remain valid. The 15-second host confirmation bounds loss
of contact with a publisher quorum. It does **not** bound the delay
from a local edit to delivery. Monitor forwarder progress separately.
If an urgent withdrawal cannot be confirmed, isolate the affected
voter or stop traffic until the update has reached the required hosts.

## Recover safely

- For a failed publisher, check that the remaining pair agrees on the
  expected digest. Restart the failed process with its original key,
  replica and port. Keep at least one forwarder running. Check for
  three stored copies, then three agreeing replies. A stale slot cannot
  supply a second vote for a newer position.
- With fewer than two matching replies a follower reports `no_quorum`
  and clears `agreed_by`. Its previous confirmation is usable only
  until it expires. Two matching refusals or an invalid installation
  trigger immediate local invalidation. Check the [failure states](region-trust-distribution.md#failure-and-recovery)
  for storage and clock faults.
- After expiry the game blocks regional exchanges. Keep the latest
  mirrors, voter records and existing control pipes. Repair the routes
  or storage, wait for fresh matching replies and retry against the
  original head. Avoid falling back to manual directories or a single
  endpoint.
- Check `local.monitor.recovering` on a voter after a local trust
  outage. Two voters may share a host and regain trust before the
  owner can answer. They keep probing but count no misses until they
  see the owner with a working return route, the current policy
  explicitly withdraws the owner or 15 seconds elapse. The interval
  starts with the first resumed sample and uses a monotonic clock.
  If the owner really failed during the outage, this can delay a new
  nomination by up to 15 seconds. The normal four missed observations
  and a second voter's agreement are still required. Existing games
  can exchange data as soon as they authenticate. This wait never
  extends a host confirmation.
- A failed replica write requires reopening the store. Verify its
  identity and latest policy independently. Recover damaged or lost
  files from a protected current backup of that slot or enroll a new
  feed. Never roll back trust files with a world save.

Both forwarders and followers wait 2,000 ms after a round by default.
Append `--poll-ms MS` to choose 250 through 5,000 ms. Three parallel
requests share a two-second network deadline. A silent route can
delay the round. The 15 seconds start at the beginning of the
confirmed host poll, including request time. An unchanged confirmation
usually renews after five seconds. These are operating parameters.
Disk stalls, scheduling and clock faults can affect observed timing.

## Design boundaries

The [distribution protocol](../action/src/frontier/world/handoff/quorum/transport/voters/distribution.rs)
uses the existing [TLS 1.3](https://www.rfc-editor.org/rfc/rfc9846.html)
stack with a distinct `taktvale-trust/2` application protocol and
version 2 feed. Each route checks its own enrolled publisher certificate.
A repeated listener behind two ports cannot count twice. The server
identifies each caller from its authenticated certificate. Only the two
explicitly pinned forwarding identities can submit public snapshots.
A follower can only poll. No private key travels in a snapshot.

[Replica storage](../action/src/frontier/world/handoff/quorum/transport/voters/distribution/replicas.rs)
binds each record to a feed and slot. A publisher checks the original
authority, monotonic revision, complete digest and identity retirement
rules before persisting a change and acknowledging it. A repeated update
at the same position is safe. After an acknowledgment a forwarder can
probe that position without the snapshot and resend it after a miss.
Local checksums detect damage. Protect both forwarding identities as
administrators, along with the source, bootstrap, local clocks, storage
and backups. An authorized forwarder can speak for the operator.

Compared with retrying the first reachable publisher, a
[majority](https://etcd.io/docs/v3.6/faq/) keeps one stale replica
from independently renewing a mirror. Replies must match in full
during a single poll. Every two-member quorum shares a publisher
with every other quorum. Once two stores have advanced, a later poll
cannot confirm the superseded position from two intact stores. In-flight
replies and earlier confirmations can remain usable for their bounded
lifetime.

The `--redundant` option retains a single administrative source. Concurrent
writers, malicious authorities, full storage rollback and proof of
every missed revision are out of scope. A replicated write log such
as [Raft](https://raft.github.io/raft.pdf) would require additional
election and recovery rules for administrative writes. This mode
instead pays for three authenticated routes per poll, two agents and
separate stores. It introduces no new dependency. Revisit the choice
if multiple writers, long partitions or measured handshake costs
require a different model.

## Verification

Run from the repository root with the pinned toolchain.

```sh
cargo test --locked --manifest-path action/Cargo.toml --features region-tls --lib --test region_quorum distribution:: -- --test-threads=1
cargo test --locked --manifest-path action/Cargo.toml --features region-tls --lib quorum::monitor:: -- --test-threads=1
cargo test --locked --manifest-path action/Cargo.toml --test region_quorum a_binary_without_region_tls -- --test-threads=1
```

The [unit tests](../action/src/frontier/world/handoff/quorum/transport/voters/distribution/replicas/tests.rs)
exercise all 216 arrangements of six representative replies with four
initial selections, role and slot binding, conflicting withdrawals,
damaged stores and interruption at four publication stages. The
[process tests](../action/tests/region_quorum/redundancy.rs) kill a
publisher and a forwarder, replace a voter, restart a stale publisher
and a follower, and exercise two routes presenting one identity
alongside a silent port. They also check a restarted forwarder with
an old backup and a damaged source. Another test resumes the two
witnesses while keeping the owner's mirror offline past the normal
election threshold.

### Mixed operating systems

Use the [certificate replay drill](region-certificates.md#mixed-operating-system-check)
with the following changes. Compare complete exported saves with
continuous replay at each checkpoint. Record the publisher positions
and follower selections outside the simulation.

1. Place A, B, the operator source, both forwarders and publishers
   1 and 3 on one OS. Place C and publisher 2 on the other. Give each
   OS its own follower. Use nine opaque relay pairs including the
   three cross-OS publisher routes. Poll every second.
2. Start with all three publishers at revision 0. At tick 901 stop
   publisher 1 and forwarder 1. Confirm both hosts select publisher
   2 with agreement from 2 and 3. Wait another 16 seconds and check
   both hosts can still export. Withdraw B at the source. Confirm
   revision 1 and C's takeover without advancing the clock. At tick
   902 replace B in slot 7. Confirm revision 2 and B's return. Reach
   904 and restart B with its original vote history.
3. Stop forwarder 2 and restart publisher 1 at revision 0. Check that
   2 and 3 still confirm revision 2. Stop publisher 2, leaving two live
   publishers with different policies. Wait for both confirmations
   to expire. Check that B's sync returns `no_source`, a remote export
   returns `no_route` and local failure observations have cleared.
4. Restart forwarder 1. Verify publishers 1 and 3 agree at revision
   2 and the mirrors recover without changing the game head. Restart
   publisher 2 and verify three matching replicas. Compare the exported
   world and all three voter logs. Repeat with the OS placements
   reversed, fresh identities and separate storage.

### Recorded checks

In an earlier build, both witnesses could recover on one host before
the owner's mirror on the other. They counted the interval as owner
loss. With the operator on Linux this added a fourteenth decision
transferring ownership to A at tick 904 without changing the world
digest. Holding the owner's follower back for 2.6 seconds after its
witnesses reconnected reproduced the fault on both operating systems.
The regression test requires the original head and owner and zero
misses during that gap.

The Windows and Linux release executables with `region-tls` used action
source `39584058fcc4d86d4eae758e7cfc058af1015f8a38daecb1a1821382c43c45f7`.
The supervisor observed both followers on publisher 2 after
2,769 ms with the operator on Windows and 1,415 ms with the operator on
Linux. Each measurement started before stopping publisher 1. It also
includes stopping forwarder 1, checking storage acknowledgments and
polling status at 450 ms intervals. These are single observations.

Across both placements, 44 complete exports matched continuous replay.
All six voter logs had 13 decisions each, including one recovery claim.
An independent check verified the 78 decision links, all six replica
records, four mirrors and four confirmations. Both groups finished
at tick 904 with C as owner and world digest
`f9901b4313c37abfc5bdfd2cb9923fe43192fdb6a301e5e3820a6e7303ff9b1c`.
All three publishers acknowledged the replacement after recovery.

On Windows, the single-publisher setup also propagated a withdrawal
between this build and the earlier build with action source
`592d8062384bada193d2b20d8325471221f07a56ef18ba611188e5106430fb21`,
in both publisher and follower roles. In a separate redundant group,
a second forwarder sent a conflicting withdrawal at revision 1. All
three publishers refused it. The host retained the first withdrawal.

Two additional Windows checks stopped A while all host confirmations
had expired. Restarting just the witnesses' follower led to a normal
handoff to B after 18,983 ms. With A explicitly withdrawn it took
3,298 ms. These single observations include follower startup and
status polling through the first confirmed claim. A rejoined using
the current policy in both cases. All three exports in each check
matched the original save.

The trials used loopback and encrypted traffic relayed on one physical
machine. Physical LAN behavior, sustained partitions and throughput
at the host limit remain unmeasured.
