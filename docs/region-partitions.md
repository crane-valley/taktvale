# Recover a regional expedition after a partition

Start all three [voters](region-quorum.md#automatic-failover-and-rejoin)
with `--auto-failover` or [watch](region-client.md). Keep each control
pipe open. To bound how long the game can use a policy without reaching
its administrators, use a [managed feed](region-trust-authority.md).
Game voters, managers and publishers have separate responsibilities.

| Broken link | What remains usable | What recovers on reconnection |
| --- | --- | --- |
| One game voter is isolated | An eligible pair can decide and transfer ownership. The isolated member cannot commit or serve a routed export. | The returning voter replays the missing decisions. It keeps the elected owner. |
| No game pair can communicate | The private supervisor can inspect the local prefix. No new game decision is possible. | A pair can complete a pending vote before considering a new claim. |
| Neither bridge reaches two agreeing managers | A previously confirmed policy works only for its remaining lifetime. Managers in contact with each other can still approve changes. | The bridges resume publication. Hosts must confirm the policy before play resumes. |
| A host cannot reach two agreeing publishers | Other hosts can keep using their own confirmations. | The affected host follows the current policy. A revoked voter needs an approved replacement to rejoin. |

Keep each latest voter file, manager record, publisher replica and host
mirror in place. Restore routes with the original identities and ports.
Do not reseed, roll back a disk, lower a quorum or issue a manual claim
to clear a timeout. A client that received `no_route` or `uncertain_input`
can retry the **same** request against its original head. A later
successful status does not settle a lost receipt. A private control
pipe can still inspect or export its local copy while disconnected.
Treat that result as a diagnostic, never as evidence of ownership.

## Read the status

Send `{"op":"status"}` on a private voter pipe. Check `local.rejoin`
or `voter.observed.rejoin` on a running watch.

| State | Meaning |
| --- | --- |
| `trust_unavailable` | Check local voter credentials, mirror confirmation, the policy position and any withdrawal before treating this as a peer failure. |
| `catching_up` | The monitor saw a longer history. `remaining` counts decisions up to `observed_slots`, the largest length seen in this process. |
| `observing` | There is no recent sample for the current head. |
| `isolated` | A recent sample found no matching peer with a working return route. |
| `matched` | At least one such peer matched the local prefix. Check the owner, head, pending votes and the other members as well. |

The length is a progress hint. It can lag a moving writer and resets
on restart. A zero backlog by itself proves nothing about connectivity.
After recovery compare the actual heads and checkpoints. The clocks,
miss counts, trust ages and progress estimates never enter a game save.

## Bound the work of rejoining

The [monitor](../action/src/frontier/world/handoff/quorum/monitor.rs)
tries the longest advertised source first, then another longer source
if needed. An observed gap takes priority over proposing a takeover in
that pass. The [receiver](../action/src/frontier/world/handoff/quorum/network.rs)
requests entries after its exact slot count and head. The sender checks
that prefix and the requested endpoint. Each reply contains at most
32 decisions. The receiver checks the target, count and unchanged
local starting point, then validates and replays the whole page before
publishing the voter file. A bad entry leaves the previous durable
prefix intact. A storage failure still requires a clean reopen.

One monitor pass or automatic notification fetches at most one
successful page. A partial notification is not acknowledged as current.
A manual `sync` can fetch several pages but fixes the target on the
first reply from each source. It cannot chase a continuously growing
log. No voter lock spans a network request. This trades extra round trips
and file replacements for bounded replay per transfer and progress
across repeated cuts. The page size is an initial choice. The existing
4,096-decision and 4 MiB voter limits still apply. Measure write
amplification before increasing them or adding checkpoint transfer.

## Bound the age of managed trust

An earlier managed deployment could lose both bridges and keep
renewing the last published policy indefinitely. A matching pair of
publishers established agreement about bytes but could miss a later
withdrawal. The managed path now spends **one 15-second budget**.

1. A bridge starts timing before contacting managers. It needs two
   matching reads. A manager with an unresolved acceptance withholds
   a public read, including a checkpoint, until the vote resolves.
2. The bridge sends elapsed time with each authenticated update.
   A publisher counts from before its handshake and keeps the age
   with the exact position in memory. A late delivery cannot replace
   fresher evidence for the same position. Restart preserves the
   policy on disk and discards permission to serve it.
3. A follower needs two matching replies. It takes the older age of
   the two freshest agreeing replies and subtracts it from the local
   poll start. Request time counts. One recent publisher cannot
   extend a stale pair. Expired, missing or divergent replies cannot
   renew a confirmation.
4. A host checks its bound confirmation on use. Renewing continuously
   at the same position preserves the connection. After a gap it
   requires a new authenticated session even if the policy is identical.
   A watch can [wait for confirmation](region-client.md#inspect-or-stop-a-watch)
   if the child crashes during this interval.

Check `authority.quorum` at the bridges, then `authority_fresh`,
`authority_age_ms` and `available` at the publishers. Check `fresh` on
each follower and `voter_trust.loaded` on each voter. The persisted
revision may be visible long after it stops authorizing traffic.
An administrator who cannot wait for the remaining interval must
isolate the affected endpoint. Already accepted work may still be
recovered by a later quorum.

Passing durations avoids comparing timestamps from different hosts.
The [age calculation](../action/src/frontier/world/handoff/quorum/transport/voters/distribution/freshness.rs)
uses the longer of local wall and monotonic elapsed time, rounds up
and rejects backward or overflowing intervals. This conservatively
charges overlapping work, following the principle of
[including delay in a forwarded age](https://www.rfc-editor.org/rfc/rfc9111.html#section-4.2.3).
[Monotonic clocks can differ over suspend](https://doc.rust-lang.org/std/time/struct.Instant.html).
Durable confirmations still require trustworthy host wall clocks and
protected storage. This model trusts each bridge and publisher and
assumes crash faults. It does not tolerate tampered clocks, compromised
roles or restored old voting disks.

The single publisher and `--redundant` file-source modes retain their
existing host-to-publisher lifetime. Only `--managed` bounds management
isolation across the entire chain.

## Upgrade a managed group

Quiesce clients and stop the old followers, watches, servers, publishers,
bridges and managers. Wait at least 15 seconds after the last old
follower stops. Upgrade the whole group before restarting. Keep the
same keys, latest records, feed IDs, mirrors and game saves. The managed
distribution and authority application protocols changed from
`taktvale-trust/3` and `taktvale-trust-authority/1` to
`taktvale-trust/3.1` and `taktvale-trust-authority/2`. Game peers also
require the same action source. Do not mix executables. Start the
[services](region-trust-authority.md#start-and-check-services), verify
fresh agreement and only then start watches and clients.

## Verify

Use the pinned toolchain in the repository root.

```sh
cargo test --locked --manifest-path action/Cargo.toml --features region-tls --lib frontier::world::handoff::quorum::
cargo test --locked --manifest-path action/Cargo.toml --features region-tls --test region_quorum -- --test-threads=1
```

The [rejoin tests](../action/src/frontier/world/handoff/quorum/tests.rs)
interrupt a transfer, reopen the learner, reject a damaged page and
finish from another member. The [process tests](../action/tests/region_quorum/management.rs)
cover disconnected live publishers, expiry, a missed withdrawal and
a crashed owner whose first restart has no confirmed mirror.

### Mixed operating systems

Use independent processes on one machine and the
[managed setup](region-trust-authority.md#start-and-check-services).
Keep TLS end to end through local byte relays. Use the sample checkpoint
and `taktvale --read-only frontier world resume TICK` to generate
reference saves for 899, 900, 901, 902, 932, 964, 970, 971 and 972.
Use the four input lanes from the last reference.

1. Put A, C, managers and publishers 1 and 3, bridge 1 and players 1
   and 3 on one OS. Put B, slot 2, bridge 2, the steward and players 2
   and 4 on the other. Run a follower on each. Use a 900 ms poll delay
   on managers and bridges and 1,000 ms on followers. Route both
   directions of game traffic and the two distribution layers through
   independently controllable links.
2. Assign seats 2, 0, 3 and 1 in player order at 899. At 901 isolate all
   three voters for 25 seconds. Check that a routed export
   fails and the three prefixes stay fixed. Restore A and C only.
   Require one claim by C at 901. Retry an earlier input and verify
   its original receipt. Reach 970 with B still at 901.
3. Keep B isolated for 180 seconds total. Restore only its
   outgoing routes. Cut them again after the first 32 decisions at
   932. Check the remaining 38 stay pending for five seconds. Restore
   those routes, then the reverse direction. Require convergence
   without a manual sync, restart or claim.
4. For at least 75 seconds let both bridges contact only manager 2.
   Keep the managers connected to each other. Withdraw B during the
   cut. Check that every publisher and mirror expires and no voter
   advances. Restore the bridges. Verify withdrawal before advancing
   to 971 with A and C. Reapprove B with its new key in slot 7 and
   verify automatic rejoin.
5. Let both followers reach only publisher 2 for at least 32 seconds.
   Keep the managers and bridges healthy. Require expiry and fresh
   sessions at the same revision after healing. Advance to 972.
   Compare complete exports against the reference, close the processes
   and compare all three durable decision logs. Swap OS placements
   with a new group and new identities.

### Observed results

Windows and Linux release builds with `region-tls` used 209 inputs
and action source
`2c71577d48c0f06b74d37ac4aa366fa7c0f1c1f21604c0853ca2965cb243cf87`.
One run per placement used 22 local relay pairs. The table reports
observer timings in milliseconds. The first delay starts when B can
fetch again after the second interruption and ends on observing the
new head. The second starts after unblocking management reads and
ends after both followers report the withdrawal. These times include
polling and scheduling. Use them only as observations of these runs.

| OS running A and C | B replayed remaining 38 decisions | Both hosts confirmed the withdrawal |
| --- | ---: | ---: |
| Linux | 748 | 2,962 |
| Windows | 1,016 | 2,682 |

Both runs paused during complete isolation. B kept its 901 checkpoint
during the three-minute cut and its 932 checkpoint through the
interrupted fetch. A repeated input returned the original receipt.
A different code against that old head was rejected. Each host acquired
a new confirmation interval at the unchanged policy after the final cut.

All 108 exported saves matched continuous replay. After shutdown, all
three durable logs agreed within each group, with no outstanding
promise or acceptance. Across groups, all 75 decisions matched on
actor, change, owner, boundary, writer and checkpoint digest. These
were one roster, 73 turns and one claim. The group-specific heads
differed as expected. Both runs ended with C at 972 and world digest
`624a74a5fdb01c601644bfe131b169ab3b84715f56a88280f07f8981a57c65c8`.

A separate Windows trial enrolled a managed group using action source
`836b1c90454f71dcea4a26df522bd2fa59fb6301967601c2c0c717943cd4a23e`.
Old services refused new readers, hosts and operator inspections.
After stopping the group and waiting 16 seconds, the new services
reopened the same management and publisher records and refused old
callers. Matching builds confirmed the same policy on all three
publishers before and after the upgrade.

These tests used one physical computer. The [Rattle proof](region-consensus.md)
covers agreement of the voting model even when replies are lost.
Physical LANs, long-running soaks, power loss and verification of the
Rust implementation against that model remain open.
