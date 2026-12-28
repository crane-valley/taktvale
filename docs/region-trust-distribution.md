# Distribute voter trust during play

A single operator can [change a voter](region-certificates.md#rotate-a-server-during-play)
in one protected source directory. A read-only publisher and one
follower per host copy those changes to running servers and clients.
This is an opt-in addition to the three-voter player profile. Keep two
healthy voters available. A transfer cannot add a voter, grant a seat,
advance the game clock or recreate voting history.

This guide uses one publisher. To keep serving and updating voter
policies through a publisher outage, use the
[three-publisher setup](region-trust-failover.md). Use a
[management quorum](region-trust-authority.md) to keep authorizing
changes through loss of the original administrative host as well.
All three modes use the same game commands. Managed feeds deduct
[upstream time](region-partitions.md) from the 15-second lifetime.

## Contract

The publisher sees the original operator-managed `voters.json`. It
accepts only a read request over a separate mutually authenticated TLS
1.3 connection. A host presents its last revision and digest. It gets
a confirmation or the latest bounded public snapshot. Each host has
its own distribution key. This channel remains available to repair a
host whose voting key was withdrawn. A voting identity, steward or
player key cannot act as a publisher or follower.

Bootstrap the distribution authority and initial state over a trusted
administrative channel. A follower pins the publisher, cluster, original
voter authority and initial checkpoint. It rejects rollback, disagreement at
the same revision and reuse of a retired identity. A follower may skip
intermediate revisions. Compare its current revision and digest with the
source when coordinating a replacement. A disconnected host can miss a
short-lived intermediate state.

Only the follower writes its local mirror. The game has read access.
The mirror retains the latest accepted configuration across shutdown.
A separate, short-lived local confirmation binds that exact copy to a
recent authenticated poll. An unconfirmed or expired mirror cannot be
used for regional exchanges. Decisions ordered before a change may
still finish. A live connection cannot cross a change of policy.

The publisher, each administrative installation, local file permissions,
clocks and backups are trusted. The application cannot detect a rollback
of the entire administrative state. Do not restore an old trust directory
with a world save. Voter record version 4 and the existing gameplay
protocols remain unchanged. Operators can continue to use manual trust
directories. An updated game binary is required to read a mirror.

## Start the services

Use the same build with `region-tls` for all processes. The following
PowerShell 7.4 examples use one machine, separate processes and a
private working directory. Start with [player identities](region-players.md#start-with-no-grants).
Stop before starting the watches. Keep `$party`, `$cluster`, `$run` and
`$keys` from that setup.

Create the source **once**. To automate an existing stopped group,
keep its current trusted directory as `$source` and omit the `trust`
command. Verify its revision and digest against operator records first.
Use a new, protected directory for every enrollment.

```powershell
$source = Join-Path $run 'source'
$feed = Join-Path $run 'distribution'
& $party frontier regions trust $source $cluster (Join-Path $keys 'a')
& $party frontier regions trust-keys $feed $source 2
```

`trust-keys` takes the host count (1 through 32). Verify the returned
`feed`, `cluster`, `anchor`, `revision` and `digest` through the trusted
channel. Protect the parent directory on Windows. Grant access to
each participant's files only. Never distribute the entire tree.

| Path under `$feed` | Who needs it |
| --- | --- |
| `publisher` | The single publisher, with read access to `$source` |
| `host-N` | The follower on host N, with its own private key |
| `mirror-N` | The follower as sole writer and local game processes as readers |

Keep the original files in each assigned directory, including the
mirror's `writer.lock`. At enrollment there is no confirmation. The
publisher and host certificates have separate server and client
purposes, last 90 days and come from a fresh issuer. Its signing key
is discarded. No gameplay or distribution private key travels in a
poll or in the public trust files.

Use separate sessions with the variables set above or substitute
absolute paths. Run each command with private standard input and output.
Keep input open until shutdown. This example uses port 34301. To
choose a free port supply 0 to the publisher and pass the nonzero
`local.port` from its ready line to both followers. The listener and
outgoing connections use IPv4 loopback. Cross-OS experiments can
forward the encrypted bytes through [opaque relays](region-client.md#check-both-operating-systems).

```powershell
& $party frontier regions trust-publish $source 34301 (Join-Path $feed 'publisher')
& $party frontier regions trust-follow (Join-Path $feed 'mirror-1') 34301 (Join-Path $feed 'host-1')
& $party frontier regions trust-follow (Join-Path $feed 'mirror-2') 34301 (Join-Path $feed 'host-2')
```

Each tool prints a ready line and accepts only `{"op":"status"}` on
its supervisor pipe. Read the returned `local` object. The follower
can be ready while its first request is still in flight. Wait for both
followers to report `state: "current"`, `fresh: true` and the expected
feed, revision and digest. A host reports its confirmed position back
to the publisher on a subsequent poll. Check `available` and
`reported_current` at the publisher. This list records reports received
in the last 15 seconds for that position. A source read or validation
error clears the list. Even if an administrator restores identical
bytes, each host must report again. A report cannot prove that a
voter is online or already using the selected key.

Start each `watch`, `serve` and `client` with its own `--tls IDENTITY_DIR`
and append `--voters MIRROR_DIR` using its host's mirror. For example,
place A and B on host 1 and C on host 2. Clients on those hosts can
use the same respective mirrors. Use the [version 4 setup](region-certificates.md#rotate-a-server-during-play)
on every restart. Keep the publisher and both followers running.

## Withdraw and replace one voter

Choose a time when A and C can agree. On the administrative machine
withdraw B at revision 0. The new revision is 1.

```powershell
& $party frontier regions voter $source 0 b revoke
```

Check both mirrors before proceeding. Verify the surviving pair can
agree on a head. On B create a new key in an unused positive slot
under its original identity. Deliver only the public report to the
administrator and verify the fingerprint, cluster, anchor and member.

```powershell
$b = Join-Path $keys 'b'
$report = Join-Path $run 'b-7.json'
& $party frontier regions renew (Join-Path $b 7) $cluster b $b |
    Out-File -FilePath $report -NoClobber -Encoding utf8NoBOM
```

Install the verified report once at the source.

```powershell
& $party frontier regions voter $source 1 b 7 $report
```

Check revision 2 and the returned digest at each follower. After a
fresh exchange compare the server's `local.voter_trust`, the watch's
`voter.observed.voter_trust` and the client's `route.voter_trust`.
They report the source digest even though each mirror has its own
host binding. Verify B has replayed the missing decisions and can
synchronize. A mismatch, expired identity or missing slot prevents
B from rejoining. Keep B's original voter record and slot 7.

A routine rotation can install a new slot in one update without a
prior withdrawal. A host that missed both changes can apply the
latest snapshot in one step. To require observation of the withdrawal,
verify it on every host **before** installing a replacement. A follower
cannot write to the source and `voter` refuses edits to a mirror.

## Failure and recovery

A follower waits 2,000 ms after each attempt by default. Use
`--poll-ms MS` to select 250 through 5,000 ms. The poll carries only
the feed ID, position and whether the local copy was confirmed.
An unchanged position needs only a confirmation. The follower
normally refreshes `confirmation.json` after at least five seconds,
or immediately on change or loss of a valid receipt. Its lifetime
is **15 seconds from the start of the confirmed poll**, measured on
the local wall clock. An outage can therefore leave less than 15
seconds of useful time. Keep clocks accurate and monitor both services.

| Observation | Action |
| --- | --- |
| `starting` or `unreachable` | Verify the port, clocks, certificates and publisher. Connection and TLS failures preserve only the remaining validity of the last confirmation. |
| `rejected` | Check the publisher's `available`, feed, revision and digest against operator records. A refusal, invalid snapshot or installation failure triggers local invalidation. Restore the correct source and let the follower retry. |
| `storage_error` or `clock_error` | Isolate the host. Check the protected directory and system clock. A failed invalidation can leave a previous confirmation usable until expiry. |
| `fresh: false` | Wait for a confirmed poll. Check the local mirror and enrollment. Do not start games against an unconfirmed copy. |
| `no_route` or `no_source` after an outage | Restart the publisher with the same keys, latest source and port. Confirm both mirrors and retry the original request against its original head. |

`state` describes the last poll. `fresh` checks the current files when
status is requested. The follower also reports `polls`, `updates` and
`failures` since launch. Losing the follower itself also ends
renewals. Restart it with the same directory and key. An expired,
missing, mismatched or future-dated confirmation blocks use of that
mirror even across a game restart. Never replace it with a manual
directory to clear an outage. Restart a halted watch only after fixing
the cause. Restore a lost or damaged mirror from a protected copy of the
same host at its latest verified revision, or enroll a new feed.
A world save cannot repair it.

When a voter cannot load its local trust, its next monitoring pass
clears observations and pauses peer probes. Recovery starts a new
sequence of observations. If both witnesses recover before a trusted
owner, they probe for up to 15 seconds before counting misses again.
A working return route or an explicit withdrawal ends the wait.
Two available voters can still replace an owner whose own identity
or route remains unavailable.

In this setup the single publisher is an availability dependency.
If all copies expire, even a healthy pair cannot continue regional
play.
Plan a controlled replacement of the distribution credentials before
expiry or after a suspected key compromise. Stop traffic, verify the
source independently and enroll a new feed, then update all launch
paths and retire the old distribution identities. The publisher
cannot rotate its own trust root over this channel.

## Protocol and trade-offs

The [publisher and follower](../action/src/frontier/world/handoff/quorum/transport/voters/distribution.rs)
reuse [TLS 1.3](https://www.rfc-editor.org/rfc/rfc9846.html),
[client](https://docs.rs/rustls/latest/rustls/client/struct.ClientConfig.html)
and [server](https://docs.rs/rustls/latest/rustls/server/struct.ServerConfig.html)
certificate verification and [certificate issuance](https://docs.rs/rcgen/latest/rcgen/struct.CertificateParams.html).
The dedicated `taktvale-trust/1` protocol uses one fresh handshake per
request, mandatory client authentication and exact certificate pins.
The connector verifies `publisher.trust.invalid`. Resumption, tickets
and early data are disabled. The endpoint accepts no administrative
commands. Four workers bound concurrent service. Polls are limited to
512 bytes, public manifests to 32 KiB and encoded answers to 66,048
bytes including JSON escaping. Each frame carries a separate four-byte
length. The receiver checks it before allocating the message body.

Manual copying still works without a publisher. Polling removes
per-host edits and keeps distribution independent of a lost voting
identity. It adds handshakes, a background process per host and a
short-lived file that readers check at exchange boundaries. Offline
signed snapshots would need a protected signing workflow and their
own freshness policy. No new dependency or custom signature scheme
was added. The polling interval and host limit are operating choices.
Throughput at the limit and performance on a physical network remain
unmeasured.

For [rollback and freeze risks](https://theupdateframework.io/security/),
a follower retains the last accepted version 2 `voters.json`, including
its feed and host. It refuses older positions, conflicting digests,
loss of previously recorded fingerprints, a return to an original
identity after retirement or a replacement that fails the selected
voter's certificate checks. It can check consistency with the last
accepted copy. It cannot prove every hidden intermediate decision
or detect a publisher deliberately showing different valid histories
to different hosts.

A changed policy is published before its confirmation. A previous
receipt cannot confirm a new digest. The publisher and followers
compare the digest of the canonical manual version 1 manifest.
Local checksums detect accidental changes. Authentication depends
on TLS and protected storage. The publisher and all copies of the
administrative state must remain trustworthy. Polling and receipt
times never enter simulation, voting records or saves.

## Verification

Run the distribution checks with the pinned toolchain. The second
command exercises a binary built without the optional TLS stack.

```sh
cargo test --locked --manifest-path action/Cargo.toml --features region-tls --lib --test region_quorum distribution:: -- --test-threads=1
cargo test --locked --manifest-path action/Cargo.toml --test region_quorum a_binary_without_region_tls -- --test-threads=1
```

The [storage tests](../action/src/frontier/world/handoff/quorum/transport/voters/distribution/mirror/tests.rs)
cover interrupted writes, mismatched and damaged confirmations, time
limits, the final enrollment slot, wrong roles, conflicting snapshots
and missed updates. The [process tests](../action/tests/region_quorum/distribution.rs)
run two followers, reject the wrong publisher, recover from a restored
source, withdraw and replace voters and compare exported saves. They
also require the voters to discard failure observations while local
trust is unavailable.

A separate Windows check used one follower polling every 1,900 ms.
To reproduce it, replace a disposable source file with an incomplete
copy. Wait for a refusal, then restore the same bytes before the next
request. The publisher previously retained an old host report. With
the fix it reported one current host before the fault, none immediately
after restoration and one after a new confirmation and host report.

### Mixed operating systems

The release builds with `region-tls` had action source identifier
`592d8062384bada193d2b20d8325471221f07a56ef18ba611188e5106430fb21`. On one machine, run the
[certificate replay drill](region-certificates.md#mixed-operating-system-check)
with the following changes.

1. Place the publisher with A and B. Run one follower on Windows and
   one in a Linux VM with a 900 ms poll interval. Use seven opaque
   relay pairs, including one to reach the publisher. Give each
   process its local mirror. Repeat with A, B and the publisher on
   the other OS using fresh identities and storage.
2. At tick 901 withdraw B only at the source. Check that both
   followers confirm revision 1 and the publisher sees both reports.
   Check that C takes over without advancing the tick. At tick 902
   install B's public replacement report at the source for slot 7.
   Check both mirrors at revision 2 and B's return to the current
   head. Continue to 904 and restart B on its retained voter record.
3. Stop the publisher and wait for both confirmations to expire.
   Check that B and C report `loaded: false`, B's sync fails with
   `no_source` and a remote steward export returns `no_route`.
   Check that local observations have cleared. Restart the same
   publisher on the original port. Verify two fresh confirmations
   at the unchanged revision and export the save over the steward's
   existing control pipe.

In the first outage trial, probes that could not authenticate locally
counted as owner misses. A claimed ownership at tick 904 just after
recovery. The world digest was unchanged, but there was a fourteenth
decision. The monitor now discards those observations. With that fix
C retained ownership in both runs. Each of the six logs contained
13 decisions. An independent check validated all 78 links, the two
source files, four bound mirrors and four confirmations.

The 19 full saves from each original drill and one more export per
run after recovery matched continuous replay at their respective
ticks. The final world digest in both runs was
`f9901b4313c37abfc5bdfd2cb9923fe43192fdb6a301e5e3820a6e7303ff9b1c`. This covers
controlled loopback and relayed connections on one machine. It
does not establish behavior on a physical LAN or timing guarantees
for independent networks.
