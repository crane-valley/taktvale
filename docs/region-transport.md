# Protect regional servers and clients

Use mutual TLS 1.3 for [voter traffic](region-quorum.md) and the
[regional input client](region-client.md). Enable `region-tls` at build
time and pass `--tls IDENTITY_DIR` **on every process**. That one option
covers both ports of a server, every return call, owner discovery, input,
export, retries and rejoin. An identity error never selects plaintext.

This is a loopback experiment for one placed Emberford expedition. It
keeps the three fixed voters, two-vote rule and four-seat input format.
In the controller profile below, each client can operate the whole party
and export its save. For individual input and revocable permissions use
the [player profile](region-players.md) instead. Neither profile relies
on a platform account.

## Start a protected group

Use the pinned Rust toolchain, PowerShell 7.4 or newer, and a C/C++
toolchain for [Windows](https://aws.github.io/aws-lc-rs/requirements/windows.html)
or Linux. Build from the repository root. Run this once for a **new**
group. Choose a private, local working directory outside the repository
and any shared or synchronized folder. On Windows check that only the
intended account and trusted administrators can access the parent
directory. Files inherit its access controls.

```powershell
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
cargo build --locked --release --manifest-path action/Cargo.toml --features region-tls --bin taktvale --bin taktvale-party
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'action/target' }
$release = (Resolve-Path -LiteralPath (Join-Path $target 'release')).Path
$party = Join-Path $release 'taktvale-party'
$inspect = Join-Path $release 'taktvale'
$group = [guid]::NewGuid().ToString('N')
$base = if ($IsWindows) { [Environment]::GetFolderPath('LocalApplicationData') } else { $HOME }
$run = Join-Path $base "Taktvale/regions/$group"
$null = New-Item -ItemType Directory -Path $run
$seed = Join-Path $run 'start.json'
$start = & $inspect --read-only frontier world checkpoint --sample | ConvertFrom-Json
$start.world_save | ConvertTo-Json -Compress -Depth 100 |
    Out-File $seed -NoClobber -Encoding utf8NoBOM
$cluster = $null
foreach ($id in 'a','b','c') {
    $voter = & $party frontier regions bootstrap (Join-Path $run $id) $id $group $seed | ConvertFrom-Json
    if (!$voter.ok -or ($cluster -and $cluster -cne $voter.local.cluster)) { throw 'Unexpected voter' }
    $cluster = $voter.local.cluster
}
$keys = Join-Path $run 'identities'
& $party frontier regions provision $keys $cluster
```

`provision` requires a new directory. It reports only public metadata.
One local issuer signs five different certificates with a fresh key pair
for each identity. The issuer key is never written to disk. Distribute
only one subdirectory to each participant over a trusted private path.
If provisioning fails partway, discard that incomplete set and use a
fresh directory. Each participant needs `authority.der`, `identity.der`
and the private `region-key.pk8`. Never put keys in arguments, logs, version
control, game archives or saved worlds. On Unix the issuer creates
directories with mode 0700 and files with mode 0600. The reader rejects
group or other access to the identity directory or private key.

Print the following commands in that same session. Keep the launch
settings for restarts. Run the three watches in separate terminals,
then run the client in a fourth terminal. Leave their input pipes open.

```powershell
$port = 34201
foreach ($id in 'a','b','c') {
    $node = Join-Path $run $id
    $identity = Join-Path $keys $id
    Write-Output "& '$party' frontier regions watch '$node' $id $group 34101 34102 34103 $port $cluster --tls '$identity'"
    $port++
}
$identity = Join-Path $keys 'client-1'
Write-Output "& '$party' frontier regions client $cluster 34201 34202 34203 --tls '$identity'"
```

Expect `mtls-1.3` in `voter.observed.transport` on each watch, and
`route.transport` and `local.transport` on the client's `ready` line.
Use [the client commands](region-client.md#drive-the-client) to submit
inputs and export the game. A second client can use `client-2`. Put
`--restart-ms MS` before `--tls`. For manual supervision use the
[serve commands](region-quorum.md#run-the-sample) with the same final
`--tls` argument for that member. Rust callers use `serve_with` with
`ServeOptions::tls` and `RegionClient::authenticated`.

## Upgrade, rotate and recover

Stop the entire group before changing transport or replacing identities.
Keep each original voter file with its member. For an existing group use
its original public `cluster` value to provision the identities. Skip
bootstrap. Do not combine old and new builds or run a second group
from copies of live voting state.

* A fresh bootstrap writes a version 1 voter file. After the identity,
  routes and local history validate, the first protected start publishes
  a version 2 controller record or a [version 3 player record](region-players.md)
  **before binding**. Even a later port conflict
  leaves this change in place. The version and record checksum domain
  change. The game, log, outstanding vote, cluster and replay hashes stay
  intact. Public client approvals can appear in the log. Secret keys
  and TLS session state never enter the record.
* A version 2 voter refuses launch without `--tls`. Versions 3 and 4 require
  a player-profile voter even after a restart. Version 4 also requires
  [managed voter trust](region-certificates.md#rotate-a-server-during-play).
  A missing `--voters` option yields `voter_trust_required`.
  `player_profile_required`
  means the process tried to use plaintext or a controller-profile voter
  for a version 3 record. A binary built without the feature rejects
  provisioning and requests for TLS. The original commands without
  `--tls` still use `plaintext-loopback` for version 1 experiments.
  Clients are stateless across launches, so keep their identity option
  in the launch configuration too. `region_tls_required` means a voter
  already requires TLS. `region_tls_not_built` means the executable
  needs the feature. If a client reports `no_route`, check the identity,
  issuer, system clocks and the configured ports before retrying.
* Each watch verifies the child's transport on startup and heartbeat.
  It also reports `voter.observed.profile` for player groups. Restarts
  reload the same directory. A missing key cannot start a plaintext
  child. Restore the correct identity and original record before
  restarting a halted watch.
* Certificates expire 90 days after issuance. Keep system clocks correct.
  Player groups can [renew, revoke and reauthenticate](region-certificates.md)
  without stopping the game. Configure `--voters` before play to rotate
  voter keys as well. For [automatic trust updates](region-trust-distribution.md)
  pass the local mirror to each process and keep its follower running.
  The [redundant mode](region-trust-failover.md) also pins each of
  three publishers and separates forwarding and polling credentials.
  The [managed mode](region-trust-authority.md) pins three more servers
  for administrative decisions. Its separate issuer authenticates
  managers, operators and read-only bridge clients.
  Retain all current trust files and approved key slots when recovering.
  Changing the original issuer does not undo individual revocations
  or restore earlier grants.
  Controller groups still require an offline rotation. Stop all
  participants, provision a fresh set for the same cluster in a different
  directory, distribute the identities privately, update every launch
  path and retire the old set. A compromised voter or altered voting
  state requires a separate
  recovery decision.

## Trust and transport choices

[The transport](../action/src/frontier/world/handoff/quorum/transport.rs)
keeps one bounded request and reply per TCP connection. It completes
[Rustls](https://docs.rs/rustls/latest/rustls/) authentication before
decoding a frame. The client verifies the destination name against its
private trust root. The [server requires a certificate](https://docs.rs/rustls/latest/rustls/server/struct.WebPkiClientVerifier.html)
under that root. Each signed DNS name under `region.invalid` encodes
one role and the complete cluster ID in two labels. No DNS lookup or
public certificate is involved. The voter endpoint requires a voter
certificate matching the sender in the frame. The input endpoint admits
controllers or, in a player group, the steward and individual players.
Both check their negotiated application protocol
even when the other endpoint trusts the same issuer.

[The configuration](../action/src/frontier/world/handoff/quorum/transport/tls.rs)
disables tickets, resumption and [early data](https://www.rfc-editor.org/rfc/rfc8446#section-8).
The existing parent and receipt checks handle retries after a lost reply.
Deadlines cover handshake I/O and partial frames. Slow connections can
still occupy workers. Protect the host, process pipes, key directories
and storage. This does not address compromised voters, denial of service,
traffic analysis, encryption at rest or the separate seat protocols.

The optional feature uses [rcgen](https://docs.rs/rcgen/latest/rcgen/)
and the same AWS-LC provider as Rustls. This keeps certificate issuance
local and avoids separate OS certificate stores. The default game and
viewer builds omit those dependencies. For the pinned x64
`taktvale-party` release build, `cargo build -Z unstable-options --unit-graph`
selects 20 external package versions on Windows and 21 on Linux. Adding
`--features region-tls` selects 43 and 44 respectively. The native build
cost and a full handshake per request are tradeoffs. The previous plaintext
transport required trust in every process able to reach a port.
[Noise](https://docs.rs/snow/latest/snow/) would require a separate
identity and key distribution design. [QUIC](https://www.rfc-editor.org/rfc/rfc9001)
would also change transport, scheduling and loss recovery. Keep
cryptography in maintained libraries. Measure CPU time, tail latency
and memory before choosing persistent connections or a datagram
transport for a real network.

## Verify

```sh
cargo test --locked --manifest-path action/Cargo.toml --features region-tls --lib --test region_quorum region_tls
cargo test --locked --manifest-path action/Cargo.toml --test region_quorum region_tls
```

[Loopback tests](../action/src/frontier/world/handoff/quorum/tests/region_tls.rs)
check both channels, both directions, a plaintext control, mismatched
identities and an independent issuer. A startup test checks that the
wrong identity leaves the original record intact. With a valid identity,
a busy input port prevents startup but cannot undo the TLS requirement.
Further checks cover expiry, missing credentials and role mismatches
even with matching protocol negotiation.
The [process test](../action/tests/region_quorum/routing.rs)
forces owner loss, requires the returning voter for a crossing, then
retries through another controller and checks the exported world.

For the [mixed OS drill](region-client.md#check-both-operating-systems),
use a single identity set per run, swap the OS assignments and forward
opaque TCP bytes across the VM boundary. Keep TLS end to end. Verify
`mtls-1.3` after each restart and on each successful client route.
The loopback drill does not test separate machines or physical LAN links.

### Local release checks

These checks cover the controller profile. For the player profile, see
[the individual access checks](region-players.md#verify).
The Windows and Linux x64 binaries used the same action source
fingerprint, `6a0cacf56d16266877d2ffe8fb2cb60884b6f94b8d647f5596621be0f0141a87`.
These checks used one PC, a Linux VM and opaque loopback relays.

We ran both OS assignments with a restart delay of 5100 ms and again
with 5700 ms. The four runs covered 12 child restarts and 16 takeovers,
including four partitions that blocked only voter traffic. All 80 save
exports matched continuous replay. Each of the 40 repeated requests
returned a duplicate receipt. All 40 conflicting
retries against stale heads failed. After shutdown, an independent
check of the 12 voter files verified the record checksums, the two
distinct voters per decision and the chain of 14 decisions per run.
On copies of all 12 records, default debug builds without TLS refused
both plaintext startup and an explicit TLS request. The record bytes
were unchanged.

OpenSSL 3.0.13 verified the private issuer and server name, negotiated
TLS 1.3 with each OS and received both `Probe` and `Locate` responses.
The Windows chain check used a private root in memory. Both controllers
passed client validation and failed server validation in each group.
After removal of a test key on Windows, the watch exhausted its restart
budget and kept the original voter record. A coordinated offline rotation
rejected the previous controller and let its replacement export the
unchanged world.

The migration check used copies of three historical groups with 14, 39
and 39 decisions. Reopening all nine records under TLS changed only
the record version and checksum. All 84 original game requests retried
as duplicates. All three restored worlds matched the uninterrupted
world at tick 3518 with digest
`efc46c8b565ea2731f10e1c190d64464836e86d00521d4986dac933cc83dc77e`.
