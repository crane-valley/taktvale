# Assign players to regional seats

This optional profile uses the [regional TLS transport](region-transport.md).
One issuer creates three voters, one steward and four independent player
identities. The steward can inspect the roster, replace it and export
the save. Only a player's own certificate can supply input to its seat.
All four grants start disabled. Keep the steward identity private.
[Change or revoke a certificate](region-certificates.md) during play
without moving the party or changing a save.

## Wire and storage contract

* Use `provision NEW_DIR CLUSTER --players` instead of provisioning
  whole-party controllers. The two sets use distinct voter certificate
  names. Keep the standard voter directories and `--tls` launch options.
* Each authenticated player can discover public routes. The owner checks
  the current grant before disclosing game status, accepting one input or
  exporting a save. A grant belongs to a certificate identity. It never
  comes from a player-supplied name or seat number.
* A steward sends `roster` with the original `head` and four explicit
  grants in certificate order. A two-voter decision replaces all four
  together. It moves the log head without advancing the game clock.
  A player sends `input` with the original `head`, zero-based `seat` and
  one packed `code`. A pending response is provisional. Only a confirmed
  step or its matching duplicate is a receipt.
* The owner combines the active seats in seat order. Unassigned seats
  wait in place. No timer supplies input on behalf of an assigned seat.
  Buffered codes are local to one head. A restart or a change of owner
  can require a retry. A roster or certificate decision invalidates
  prior input heads.
* The first start with a player-profile voter upgrades its record to
  version 3 before binding, or version 4 with a managed voter
  directory. It preserves the existing cluster, seed,
  decisions and outstanding vote. A pending vote from the previous
  profile may still be recovered. Before changing profiles, stop new
  inputs and let the voters agree on a head with no accepted vote.
  Versions 3 and 4 refuse the controller profile and plaintext. Earlier
  binaries reject the new version.
  Existing plaintext and controller groups retain their original commands
  and record formats. Use one matching build across the group.
* The roster is part of the regional decision log. The world save,
  four-lane replay and simulation rules remain unchanged. A new group
  from a world save starts with no grants.

## Start with no grants

Follow the [protected group setup](region-transport.md#start-a-protected-group).
For a new group, stop at the line that sets `$keys` and replace the
provision command with the following. For an existing stopped group,
keep its original cluster and files and choose a fresh private directory
for `$keys`. Never repeat bootstrap to change access.

```powershell
& $party frontier regions provision $keys $cluster --players
```

Distribute one directory per participant on a private channel. The three
voters use `a`, `b`, `c`. Start their watches as in the TLS guide.
Check `voter.observed.profile` is `players` and the transport is
`mtls-1.3`. Use these commands to print the five client launch lines.
Run the steward first. Launch a player only after granting access.
A disabled identity cannot complete the client's initial status request.

```powershell
foreach ($name in 'steward','player-1','player-2','player-3','player-4') {
    $identity = Join-Path $keys $name
    Write-Output "& '$party' frontier regions client $cluster 34201 34202 34203 --tls '$identity'"
}
```

The Rust entry points are `provision_players`, `serve_with` and
`RegionClient::authenticated`. No launch option on a client can select
another role. The signed name in its verified certificate determines the
identity. Giving two people the same identity gives them the same rights.

## Replace the roster

Send one JSON object per line. In the steward process, inspect
`{"op":"status"}` and copy `local.head` into `HEAD`. The array positions
always correspond to `player-1` through `player-4` in that order.

```json
{"op":"roster","head":"HEAD","grants":[{"role":"player","seat":1,"export":false},{"role":"player","seat":0,"export":false},{"role":"observer","export":true},{"role":"disabled"}]}
```

| Identity in this example | Status | Input | Full save | Replace grants |
| --- | --- | --- | --- | --- |
| Steward | Includes grants and voter state | No | Yes | Yes |
| Player 1 | Own grant and game progress | Seat 1 | No | No |
| Player 2 | Own grant and game progress | Seat 0 | No | No |
| Player 3 | Own grant and game progress | No | Yes | No |
| Player 4 | No | No | No | No |

The only roles are `player`, `observer` and `disabled`. Players and
observers require an explicit boolean `export`. Give it only to someone
who may obtain the **entire** save, including prior inputs for every
seat. A player needs one unique seat from 0 through 3. To remove access
during play, replace that grant with `{"role":"disabled"}` in a complete
new roster using the latest head. This takes effect on the next request
ordered after the decision, even on the same open command pipe. It cannot
recall exports already delivered. Resending the original change against
its original parent can return a historical `duplicate`. Check
`local.grants` for the current assignments.

Players can use `status` and, with permission, `export`. Each player
sees only its own `local.player` and `local.grant`. No client in this
profile can use `propose`, submit a batch or claim ownership. The
private voter pipe retains status, export and sync for operators.
The owner's operator can submit a certificate change on that pipe.
It refuses manual game proposals in this profile.

## Submit one turn

In the example, send the first line to player 1 and the second to
player 2 with the **same** head from the roster decision. Code 4 means
wait in place. Code 14 moves east and requests use. The [input
codec](../action/src/frontier/journal.rs) accepts 0 through 62.

```json
{"op":"input","head":"HEAD","seat":1,"code":14}
{"op":"input","head":"HEAD","seat":0,"code":14}
```

1. Player 1 receives `pending` with `applied:false`. Keep the request.
   Repeating it is safe. A different code for that occupied slot returns
   `conflicting_input`. No partial turn enters the save.
2. Player 2 completes the turn. The voters decide a single step with
   codes `[14,14,4,4]`. Check `applied:true` and `outcome:committed`.
3. Resend the unchanged first line to player 1. Expect `duplicate` with
   the same decision `head`. The reply identifies just the caller's input.
   Use `local.head` for the next turn, even after a transfer.

Retry a pending or uncertain input with the same bytes, including after
restart or owner loss. Only physical ownership claims may intervene.
The first step after the supplied parent must contain that seat's code.
A conflicting decided input returns `stale_head`. Every roster or
certificate decision discards pending lanes and fences old requests, including
requests from a player who subsequently regains the seat. Recheck status
and choose the next action explicitly. Never move an old input to a new
head automatically. A disconnected seat blocks a turn until it returns
or the steward changes the roster.

## Trust, recovery and limits

The [listener](../action/src/frontier/world/handoff/quorum/route/players.rs)
checks the authenticated identity on every operation. A valid certificate
still permits public discovery of the owner, head and decision count.
Disabled players get no game state. Before releasing a player's status,
input receipt or save, the owner needs a second voter at the same head
with no outstanding acceptance. It rechecks its own head and vote after
that call. An isolated former owner cannot keep serving an old grant to
a direct client. Loss of a quorum can therefore delay reads as well as
writes. An operation already in flight may finish under the prior grant.

A certificate identifies the holder of its private key. Platform account
verification remains separate.
The roster controls access, while the [TLS configuration](region-transport.md)
authenticates each connection. Assigning seats in the certificate itself
would require reissuing credentials for a seat swap. Independent local
permission files could disagree after a handoff. The replicated roster
uses the current decision and replay machinery. This follows the
[authorization guidance](https://cheatsheetseries.owasp.org/cheatsheets/Authorization_Cheat_Sheet.html)
on default denial and checking every request. It adds a peer check for
player operations and one of the 4096 log slots per roster decision.
This is a bounded loopback experiment. Real-time throughput, separate
machines and storefront identity remain untested.

Grants follow the stable identity labels across a planned replacement.
Revoke a lost or reassigned certificate before authorizing a new holder.
A revoked player's seat stays vacant until the steward explicitly grants
access again. Recover a lost steward through the owner's private pipe.
See [renewal and reauthentication](region-certificates.md) for the
exact commands. This policy covers the regional expedition
client only. The separate [party protocol](emberford-party.md) retains
its existing trust model.

## Verify

```sh
cargo test --locked --manifest-path action/Cargo.toml --features region-tls --lib --test region_quorum region_tls
cargo test --locked --manifest-path action/Cargo.toml --test region_quorum
```

The [transport tests](../action/src/frontier/world/handoff/quorum/tests/region_tls/players.rs)
exercise direct requests, isolation, undecided votes and upgrades. The
[process tests](../action/tests/region_quorum/players.rs) run actual
clients and compare their saves with a separate simulation.

### Local release checks

The Windows and Linux x64 builds carried the action source fingerprint
`e06498fad462a315197a1015de04c0c30058673c4512e4a9a532fca5f302b465`.
We used one PC, a Linux VM and [opaque relays](region-client.md#check-both-operating-systems)
with end-to-end TLS. To repeat the drill, put A, B and players 1 and 3
on one OS. Put C, the steward and players 2 and 4 on the other. Swap
the OS assignments for a second run. Use fresh identities for each run.
Set `--restart-ms` to 6700 when A runs on Windows and 7000 when it
runs on Linux to leave time for takeover.

1. Resume the sample world at tick 899 before bootstrap. Assign seats
   `[2,0,3,1]` in player order. Give player 3 export access. For each of two
   turns, send the codes `[13,13,13,5]` indexed by seat. Verify the
   crossing to B at tick 901.
2. Use `[1,5,7,3]` in seat order for the remaining three turns. After
   player 1 submits its first pending input to B, stop B's child.
   Finish the turn on C with the other inputs and the original retry.
   Wait for B to rejoin.
3. Buffer another input from player 1. Isolate C's voter links only.
   Let A take over. Disable player 1, assign seat 1 to player 2,
   change player 3 to an observer without export and give player 4
   seat 0 with export. Check the revoked permissions on the open pipes.
   Restore C's links and wait for agreement.
4. Assign seats `[2,3,1,0]` and keep export with player 4. Retry the
   buffered request against its old head and expect `stale_head`.
   Finish both turns with fresh requests. Compare exports to a separate
   continuous replay and check the three logs after shutdown.

Request a save from the steward and the authorized player after each
of the first two roster changes and after each completed turn. Retry
all four inputs after each turn, then change player 1's code against
its original head and check for rejection.

Across the two runs, all 28 exports matched and all 40 matching retries
returned duplicate receipts. The clients saw 20 permission denials and
12 stale input rejections. Independent checks of six voter files
verified checksums, decision links, distinct voters, grants and lane
codes. Each file had three roster changes, two claims and five steps.
The world at tick 904 had digest
`f9901b4313c37abfc5bdfd2cb9923fe43192fdb6a301e5e3820a6e7303ff9b1c`.
Default debug binaries without TLS refused plaintext and explicit TLS
startup on copies of all six records without changing them.

On Windows, copies from one version 1 group and one version 2 group
retained all 14 decisions per group and the same world at tick 3518.
Only the record versions and checksums changed during upgrade. The
steward retried 20 old whole-party requests. All were denied.
After an offline issuer change in the second group, the old observer
could no longer connect. Its replacement could export the same save.
All three voter records stayed unchanged through that rotation.
