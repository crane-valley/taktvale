# Change regional certificates during play

This protocol extends [individual access](region-players.md) in a
three-voter group. The game, four input lanes and world-save version
stay unchanged. Keep the same build on every voter and client.

## Contract

A certificate and a seat grant serve different purposes. The certificate
identifies a key holder. The current roster determines which commands
that identity can run.

* The owner's private operator pipe can replace or revoke a player or
  steward certificate. No network client can select a replacement key.
  The steward can revoke a player's certificate over the client route.
  Changes cite a prior head and use the existing two-vote rule.
* Each certificate decision advances the log without advancing game time.
  A replacement preserves current grants. Revoking a player immediately
  disables its roster entry and vacates its seat. A new certificate after
  revocation still requires a new grant.
* A certificate decision discards partial input and fences requests from
  older heads. Confirmed steps remain in the replay. A retry may cross
  physical claims. A prior decision with the same parameters is a
  historical receipt and cannot restore old access.
* Voters check the negotiated certificate against current authorization.
  An earlier handshake does not authorize a later request. A read needs
  a fresh, matching majority. An operation already ordered before a
  change can still finish. Revocation cannot recall an exported save.
* One fresh TLS 1.3 connection carries one bounded request. The client
  can authenticate again on the same command pipe. Reauthentication
  preserves the identity label and the last observed history and uses
  new proof of key possession. Never send a private key over that pipe.

## Renew a player or the steward

Build with `--features region-tls` and use the
[protected setup](region-transport.md#start-a-protected-group) with
`provision ... --players`. In the examples `$keys` is the initial
identity tree on the test host. In a split deployment each participant
holds only its own private directory. Use a private parent with correct
access controls on Windows. Use the issuer's original public
`authority.der` in a trusted directory, even for subsequent renewals.
Keep that authority public file available when retiring an old secret.

1. On the key holder's machine, generate a fresh identity inside a
   **new** numeric subdirectory of the client's current `--tls`
   directory. The number must be a nonzero unsigned 32-bit integer
   written in decimal without leading zeroes.

   ```powershell
   $base = Join-Path $keys 'player-1'
   $issue = & $party frontier regions renew (Join-Path $base 1) $cluster player-1 $base | ConvertFrom-Json
   if (!$issue.ok -or $issue.cluster -cne $cluster) { throw 'Check the renewal' }
   $issue.fingerprint
   ```

   The new directory contains `region-key.pk8`, `identity.der`,
   `authority.der` and `voters.der`. Give the operator only the JSON
   result. Never move the key into the game or voter
   directory. Never reuse a slot or overwrite live files. Issuance
   alone gives no access. Loss of a previous key does not prevent
   generation.

2. Authenticate the request out of band. Check the intended holder,
   cluster, subject and SHA-256 fingerprint of the leaf through a
   trusted channel. The operator is responsible for this decision.
   An applicant can generate its own issuer. A valid chain alone
   cannot authorize an installation.

   On the current owner's **private** `watch` or `serve` pipe, send
   `{"op":"status"}`. Read `voter.observed.head` from the watch or
   `local.head` from the server. Use that value for `$head`. Send the
   single line produced below to the same pipe.

   ```powershell
   @{ op='certificate'; head=$head; update=$issue.update } | ConvertTo-Json -Compress -Depth 10
   ```

   Expect `ok` and `applied` to be true. Compare
   `local.certificates.identities.player-1` with the fingerprint.
   The public pair, its signed role, cluster, validity interval and TLS
   client usage are checked before a new vote. The watch forwards only
   this command to the current generation and separates the reply
   from heartbeat traffic. Its status can trail a decision.

3. On the existing **client** pipe send this command.

   ```json
   {"op":"reauthenticate","slot":1}
   ```

   Check `ok`, `slot`, `local.player`, `local.grant` and `local.head`.
   A steward instead sees the roster and public certificate status.
   The client proves possession of the replacement key on fresh
   connections. The path is local. The operation cannot arrive over
   the network, change roles, switch the original voter authority or
   lower the client's last observed position. After a failed switch
   the client requires explicit reauthentication. A process restarted
   with `--tls` pointing directly at the replacement directory can
   also join. Future slots are relative to that launch directory.

Use `steward` or `player-1` through `player-4` as the subject. A running
client with an inactive certificate can report `no_route` after the
normal retry budget. The command pipe stays usable. Handle failed
authentication, expired keys, unavailability and invalid paths locally.
Never retry with plaintext or a different identity.

## Revoke access

A steward can send the first line on its client pipe. Only the private
owner pipe can send the second line. Replace the sample head with the
latest confirmed head for each operation.

```jsonl
{"op":"revoke","head":"HEAD","subject":"player-1"}
{"op":"certificate","head":"HEAD","update":{"subject":"steward","credential":"revoke"}}
```

The second form also accepts any player label. A player cannot
revoke anyone. The steward cannot revoke itself, install credentials or
grant a revoked player a seat. To restore a revoked player, install a
**fresh** certificate, obtain a new [roster decision](region-players.md),
then reauthenticate. A revoked steward can be replaced through the
private pipe without the old key. Review grants and exports made before
revocation, especially after losing a steward key.

Use the same head and update when retrying an uncertain decision.
A crossing or different game decision can make it stale. Check
`local.certificates` even after a duplicate receipt. A recovered
decision may differ from the requested one. Never silently retarget an
old request at a new head. On an owner change send the original bytes
to the new owner. An expired or retired leaf cannot start a new
authorized session. Approval history remains replayable without keys
or a live clock.

## Voter identity contract

The administrator can start a player group with a local, protected
public voter directory. Every participant must use it, including clients.
This directory identifies keys for the same three physical participants.
It cannot change cluster membership, replace lost durable voting state,
issue player grants or install client certificates.

A local administrator selects each replacement or withdrawal.
Distribute updates through [one publisher](region-trust-distribution.md)
or [three publishers](region-trust-failover.md). Use [three managers](region-trust-authority.md)
to keep authorizing changes when the administrative host fails.
Manual distribution to independent directories is also possible. Only the
affected voter needs a new private key. Change one at a time and keep
two healthy voters available. A lagging host can still accept a
withdrawn identity until it learns the change or its last automatic
confirmation expires. With three publishers, verify propagation to at
least two stores and check each host before relying on a withdrawal.

## Rotate a server during play

Opt in before starting the group. For manual distribution create a
protected directory on each host using the **original** trusted
authority. For automatic distribution create only the source directory
and follow the [single](region-trust-distribution.md#start-the-services),
[redundant](region-trust-failover.md#enroll-a-group) or
[managed](region-trust-authority.md#enroll-once) setup. The managed
group uses the directory only for enrollment. Use its quorum for
subsequent changes instead of the manual commands below.
One administrator can share a local directory among test processes.
Give participants read access only. Guard the writer and backups like
other durable administrative state. A running process rejects older
revisions it has already superseded. After restart the local file is the
source of voter trust. Keep its latest revision and digest with the
operator records and compare both before resuming. Never restore an
older trust directory alongside a save.

```powershell
$trust = Join-Path $run 'voter-trust'
$a = Join-Path $keys 'a'
& $party frontier regions trust $trust $cluster $a
```

Append `--voters TRUST_DIR` immediately after `--tls IDENTITY_DIR` in
every `serve`, `watch` and `client` launch. Use the local trust path.
The feature requires the player profile. Version 4 voter files require
this mode on every restart, even when no key has changed. The two TLS
application protocols use separate version 2 names to exclude clients
and voters that did not opt in. The three voters and original cluster
ID are fixed.

For example, generate a new key for A in a new slot under A's original
`--tls` directory. Copy only the public JSON report to the other
administrators. Check the leaf fingerprint, intended member, cluster
and original authority through a trusted channel before installation.

```powershell
$report = Join-Path $run 'a-1.json'
& $party frontier regions renew (Join-Path $a 1) $cluster a $a |
    Out-File -FilePath $report -NoClobber -Encoding utf8NoBOM
& $party frontier regions voter $trust 0 a 1 $report
```

Run the last command once per manual directory or once at the source
for all automatic mirrors. Supply the expected revision, member,
slot and public report.
The first revision is 0. Compare the returned revision, directory
digest and member fingerprints in A, B, C order on all hosts.
A stale revision, reused leaf, wrong profile or wrong member fails.
After the next exchange inspect `local.voter_trust` (private server),
`voter.observed.voter_trust` (watch) and `route.voter_trust` (client).
Compare `digest` and `revision`. The `loaded` field describes the local
configuration cache. Verify peer reachability separately.
Only A needs the new private key in slot 1. Retain that slot at the
same path on restart. Never run a second A with a different voting log.

To withdraw C at revision 1, use the same administrative directories.

```powershell
& $party frontier regions voter $trust 1 c revoke
```

Once applied locally, C cannot be used for new peer exchanges or
client requests at that host. Keep A and B healthy. To restore C, issue
a new C key, then select its new slot and report at revision 2. Check
that C catches up before changing another voter. A running process
reloads its selected identity on demand. A watch that has already
halted requires manual restart.

The checksummed file `voters.json` is published under an exclusive writer lock.
Each exchange checks its snapshot at setup and at frame boundaries.
Missing or unreadable state blocks the exchange. Installation does
not wait for remote acknowledgments. A request admitted before a
change may already be ordered. Operators must finish distribution,
verify matching evidence and retain the latest trust state. The network
can carry public updates. It cannot select a physical participant.
Loss of a voting log or compromise of a voter process requires a
separate recovery decision.

## Why this protocol

The original local issuer key is never retained. A short-lived issuer
for a single replacement preserves that property. The supplied tools
issue certificates for 90 days with five minutes of allowance at the
start. Approval checks current validity and records the exact leaf.
It cannot prove that a key holder erased a previous private key. A distinct
signed name and exact leaf pin bind the approved certificate. An
additional issuer never gains authority over an original role. The
client route only admits authorized client identities. A voter uses
the issuer for its configured destination and verifies that member's
certificate. Voter and player updates cannot substitute for each other.

A fresh mutually authenticated handshake fits the existing
one-request connection. [TLS 1.3 KeyUpdate](https://www.rfc-editor.org/rfc/rfc9846.html#section-4.7.2)
changes traffic secrets. Reauthentication also requires proof of the
current identity. This design keeps session resumption, tickets and
early data disabled. It uses existing [rustls verification](https://docs.rs/rustls/latest/rustls/server/struct.WebPkiClientVerifier.html)
and [rcgen issuance](https://docs.rs/rcgen/latest/rcgen/struct.Issuer.html).
Issuer-managed [revocation lists](https://docs.rs/rustls/latest/rustls/server/struct.ClientCertVerifierBuilder.html#method.with_crls)
would require a trusted signer and distribution policy. Here a
two-voter decision orders client changes with gameplay. Voter keys
use a separate operator channel so a remote game administrator cannot
appoint an elector.

The experiment uses fixed bounds. Each client change takes one of
4096 decision slots. A group accepts up to 128 client installations.
A voter directory separately accepts up to 128 voter installations.
Within the decision budget, revocation remains available after the
installation cap. Plan a new group before exhaustion. Retain the old
voter logs for recovery. Each public DER object is limited to 640 bytes.
Keep private commands within 4096 bytes including the line ending.
The public voter file is limited to 32 KiB. Server configuration is
cached until authorization changes. Fresh handshakes, quorum reads
and file checks cost CPU and local I/O. No additional dependency,
engine clock, GPU or issuer service is required. This loopback
experiment does not establish production throughput, multi-machine
synchronization or platform account ownership.

## Compatibility

Certificate decisions require player groups (versions 3 and 4).
Older records retain their original checksums under the same profile.
Enabling managed voters upgrades the record and checksum to version 4.
Earlier readers reject the unknown decision or version. Keep the voter
files when upgrading or recovering. A world save alone carries no
authorization history. Controller groups and plaintext commands keep
their older contract.

## Mixed operating system check

The release builds with `region-tls` shared action source identifier
`fe1a53ff45f9bba4ba565d43b816fc1ebddcbacf1c156c7970762fcab6c5638e`.
Both runs used one Windows PC, a Linux VM, two independent voter trust
directories and six [opaque relays](region-client.md#check-both-operating-systems).
TLS terminated in the participating processes. Use fresh keys and a fresh
group each time. Run A under `watch` and B and C under `serve` with automatic
failover and client ports. Put A, B and players 1 and 3 on one OS. Put C,
the steward and players 2 and 4 on the other. Repeat with the OS assignments
reversed.

1. Resume the sample at tick 899 and grant seats `[2,0,3,1]` in player
   order. Give player 3 export access. Buffer player 1's code 13 at seat 2.
   Renew this player through A, retry the installation on the original
   head and reauthenticate on the existing pipe. Check that the grant
   survives and the old input returns `stale_head`.
2. Have player 1 attempt to revoke player 2 and check `access_denied`.
   Perform the revocation as steward. Install a new player 2 certificate.
   Authentication for gameplay still fails until a new roster grants
   seat 0. Check that a failed login blocks the old session. Restore
   the roster and reauthenticate player 2. The world is still at 899.
3. Send `[13,13,13,5]` in seat order for two turns to cross from A to B.
   At tick 901 revoke B on both hosts at revision 0, leaving the process
   alive. Check that C takes over at 901 and B cannot synchronize.
   Play to 902 with `[1,5,7,3]`. Use these codes again for each remaining
   turn.
4. At revision 1, select a replacement for B on both hosts. Check that B
   catches up with the current head in place. Through C's private pipe
   revoke and replace the steward, then reauthenticate on its existing
   pipe. Play to tick 904. Restart B against its original voter record
   and the current trust directory.

Compare the steward and player 3 exports at the start, after restoring
player 2, after each turn and after restoring the steward. Compare B
and C at the end and B once more after restart. All 19 exports per run
matched the full save from independent continuous replay at the same
tick. The rejoined voter and the reauthenticated steward reported the
same voter trust digest at revision 2. The final world digest in both runs was
`f9901b4313c37abfc5bdfd2cb9923fe43192fdb6a301e5e3820a6e7303ff9b1c`.

After shutdown, each group's three logs agreed on all 13 decisions.
There were two rosters, five certificate changes, five game steps and
one claim. An independent check verified all six record checksums,
all 78 entry links and both trust files in each run. The authorization
decisions and claim preserved the world digest and tick. The two
groups had distinct log heads because the group IDs and certificates
were fresh. These checks cover loopback and relayed traffic on one
machine. Physical LAN links remain untested.
