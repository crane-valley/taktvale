# Direct and relayed play

Use the [player guide](../viewer/alder-reach/examples/playkit/ONLINE.md) for invitations,
joining, controls and restarts. The [dedicated server guide](../viewer/alder-reach/examples/playkit/ONLINE-SERVER.md)
covers deployment without a client. Both guides ship as `START-HERE.md` in
their respective archives.

| Existing game | Room | Invited players | Result |
| --- | --- | --- | --- |
| Emberford | `emberford` | 2 to 4 | A 3,518-turn expedition, a durable world and a matching recording on each client |
| Alder Reach | `alder` | 2 to 4 | One live village with each builder's actions committed by the host |
| Alder Reach | `race` | 2 | The first builder holding an axe and two boards wins |

The room uses the shipping sample mission or map. Edited projects can
still use the [local expedition](emberford-party.md) and [settlement](alder-player.md)
tools. Cross-machine invitations for arbitrary edited data would also need
an agreed content identity and a bounded distribution path.

The [generated input layouts](wire-schema.md) cover expedition submissions
and village operations. Their wire bytes are unchanged. Room identity also
includes the action source digest. Rebuild and distribute matching clients
and servers together when that digest changes.

For a read-only view of an invited seat, use
[online observations](online-observations.md). Add `--observers` at
provisioning time. The default room issues player invitations only.

## Install and invite

Build the Windows x64 play kit with the [managed launcher](artifact-retention.md)
and the [Windows shader toolchain](native-stage.md#build-and-check). Use a new key for
each archive. The Windows packaging tool uses the SDK. The extracted server does not.

```powershell
$env:TAKTVALE_BUILD_LANE = "online"
$env:TAKTVALE_STAGE_KEY = "players-01"
& $tool project $base . playkit alder-reach --online
$env:TAKTVALE_STAGE_KEY = "host-01"
& $tool project $base . playkit alder-reach --online-server
```

On Linux x86-64 use the native headless artifact for a dedicated server
or a reachable relay.

```sh
TAKTVALE_BUILD_LANE=online TAKTVALE_STAGE_KEY=host-01 \
  bash tools/check.sh artifacts project "$HOME/taktvale-phase1" . playkit alder-reach --online-server
```

The server payload contains one executable, notices, license texts, the
guide and the inventory. Its only Rust application root is `action` with
`online-play` enabled. The Linux `--online` combination is a test fixture
with headless reference clients. Ship the separate server archive on Linux.
Keep the private directory apart from the installation, build tree, backups
of publicly distributed files and recordings.

Check the archive digest, extract into a fresh location and run
`taktvale-online info` from each installation. Use `./taktvale-online` in
a Unix shell or `.\taktvale-online.exe` in PowerShell. Confirm the same
source identifier. On Windows, `Start.cmd` opens a menu. To control the
same processes from a shell, run one command per process. Substitute the
actual listening IP, reachable endpoint and private paths. Distribute each
identity separately before use.

```sh
./taktvale-online provision alder 2 ../private/team
./taktvale-online host ../private/team/host ../private/save --listen 192.168.1.20:42423
./taktvale-online play ../private/team/player-1 --direct 192.168.1.20:42423
./taktvale-online play ../private/team/player-2 --direct 192.168.1.20:42423
```

Emberford has no window in this revision. Its rooms still provision, host,
relay and observe. `play` refuses them. Use `join` with the same identity
and route, then connect your own client to the loopback port it reports.

For an Internet game put the relay on an operator-controlled host with
one reachable TCP port. Run it first. The world stays on the game host.
Clients and the game host make outbound connections. The relay address
may be a name or an IP and port. Use brackets around an IPv6 address.
The example name is a placeholder. Do not forward the local game ports.

```sh
./taktvale-online provision race 2 ../private/sprint
./taktvale-online relay ../private/sprint/relay --listen 192.168.1.40:42423
./taktvale-online host ../private/sprint/host ../private/race --relay relay.example.org:42423
./taktvale-online play ../private/sprint/player-1 --relay relay.example.org:42423
./taktvale-online play ../private/sprint/player-2 --relay relay.example.org:42423
```

Use `alder` in place of `race` for a cooperative village. The play kit runs
a separate host even if one player is on that computer. Join from another
menu. There is no public matchmaking service, hosted relay or automatic
router configuration.

## What happens on a disconnect

* **Expedition.** Wait for every invited seat at the initial departure.
  The guide fills uninvited seats and takes over a lost seat during play.
  A replacement joins from the immutable departure, replays the missing
  turns and verifies the host's state before acting. When no one remains
  the host waits for the party. Supply a fresh output file for each join.
* **Shared village.** The host keeps the settlement and sends committed
  updates. A reconnect gets a new view. Check the state before retrying a
  request whose reply was lost.
* **Race.** Both builders must be connected to act or run the clock.
  Host order breaks ties. Walking, gathering timber or stone and crafting
  boards or an axe are the only orders. A per-player limit of six timber
  equivalents and one stone keeps enough material for the other player.
  Gather loose timber in pairs before taking the double harvest bonus.
  That bonus lasts only while the builder still has energy.
  The host checks the map, packs, available stock and possible winner on
  reopen. The score comes from the packs after every commit. A finished
  race retains its result. Keep the world private and use its original
  mode. A compatible inventory alone cannot attest to how an operator
  prepared a local store.
* **Stop or restart.** Type `stop` and wait for the host's `stopped` event.
  A lost relay control connection also ends the host session. After a
  failure restore the relay first if needed. Choose Resume or substitute
  `resume` for `host`, with the same directory and game. A new set of
  invitations can reopen the same world. Reconnect each player. Do not
  run two authorities on copies of a save. The relay never holds a save.
  `drained` reports whether active tunnels finished within the stop
  budget with the relay still available. `transport_errors` counts
  forwarding errors over the full session. Check the expedition receipts
  and terminal state to establish delivery.

## Authority and transport

The [online module](../action/src/online.rs) is optional. It uses
the same gameplay and storage implementations as the local host. The game and relay authenticate
both ends using [rustls](https://docs.rs/rustls/latest/rustls/server/struct.WebPkiClientVerifier.html)
and [TLS 1.3](https://www.rfc-editor.org/rfc/rfc8446). The organizer creates
one issuer for the room and a distinct identity for each role with
[rcgen](https://docs.rs/rcgen/latest/rcgen/struct.CertificateParams.html).
The issuer key is discarded. Each directory carries the public roster and
its own private key. Keep that directory private and deliver it over a
separate authenticated channel. On Windows choose a private parent directory
with restricted permissions. On Unix the issuer requests mode 0700 for
directories and 0600 for keys. The lifetime is seven days for new
connections. Existing connections have no live revocation channel. Stop the
room and issue a new set to change membership.

Every new connection checks its protocol, verified leaf certificate against
the original roster, assigned role and a digest of the exact action source
and room. This identifies compatible stock builds. It cannot attest to
the code running on another machine. The trusted host validates and orders
the assigned player's requests. A relay can observe endpoints, sizes and
timing or disrupt service. It receives only the relay key. The host and
each participant authenticate again inside the relay connections. The
relay pairs one fixed route at a time per player or observer. It has no
request to dial an arbitrary address.

The host reserves a control connection with a fresh session identifier
before announcing a relayed game. A two-second heartbeat holds that
reservation across individual seat renewals. A second authority cannot
replace an active reservation. A lost control channel stops the host.
Wait for the previous host to stop before resuming. An idle TCP stream
can outlive its control session. Once the session expires, reclaiming
that seat interrupts the old stream. This mechanism does
not provide replicated storage or distributed host election.

The original player protocols stay on loopback. The host passes the
authenticated seat and exact socket together to the game. The game checks
the seat again before admitting a local greeting. On the player side
one short-lived listener waits for the local client. Use a trusted
computer. Other processes on that machine can reach this listener.
The combined launcher authenticates before starting the player and
allows 20 seconds for its local connection. The diagnostic `join`
subcommand waits for a local client before dialing. Its first game
handshake is consequently more sensitive to path latency.

Each listener bounds active workers at 24 and simultaneous handshakes
at 12, including at most eight per IPv4 address or IPv6 /64. Handshakes
have six-second deadlines. Each forwarding direction has a 16 KiB buffer
and applies backpressure to its input. There is no promise of availability
under flooding. Use a restricted operator-managed endpoint. Certificate
distribution, updates and endpoint abuse protection remain operator tasks.

## Play and replay

Settlement replies reserve clock 2 for a race. Two low bits of the next
header byte carry the active builders. Other clocks leave that byte zero.
Old settlement clients reject an unknown clock. Save bytes use the same
settlement representation. Reopening checks the race assumptions before
accepting inputs.

The direct expedition path follows the existing per-turn exchange. Over
a relay the player requests `TVQ1` only on an authenticated seat. It sends
manual inputs five turns ahead. The first five manual turns are neutral.
The guide asks the host to resolve the scripted input at its due turn
and checks the same input after replaying all preceding turns. The client
checks its own committed command and the periodic state digest. A stop
drains the uncommitted tail and requests a receipt at the last durable
boundary. Scheduled inputs never enter a save until committed. Neither
the live village nor a race uses expedition prediction.

Direct connections avoid an intermediate hop and extra encryption. A
self-hosted relay adds forwarding, a second TLS layer and operator work
but lets both private networks dial out without a public listener on
either player's PC. This design keeps ordered delivery and reuses the
locked Rust dependencies. It spends a bounded number of CPU threads
on a small party and requires no GPU in the server. UDP prediction,
loss recovery, a simulator rewrite and a commercial matchmaking service
would introduce different trust, replay and deployment costs. Reassess
the transport after measuring real jitter, loss, latency and service load.
The ordered stream can still stall and added input lead can be felt.


## Verification

Windows x64 and a Linux x86-64 guest ran as separate processes on one
PC. The connections used the guest's private IPv4 interface. The direct
host ran on Linux. For the outbound route the game host ran on Windows
and the relay on Linux. Seats alternated between operating systems.
Use disposable room directories. Keep the two game saves and recordings
separate and use the same builds throughout a run.

| Check | Procedure and observed result |
| --- | --- |
| Expedition | Invite two seats directly or four by relay. Guide to 902, stop, resume and finish at 3,518. All six recordings at each boundary matched byte for byte across routes. The host matched the clients and received all twelve receipts. No invited seat was lost in those four runs. |
| Rejoin | Lose a seat after departure. Keep another player connected and advancing. Reclaim the seat on a new connection, replay the missing turns and compare both recordings with the authority at the end. The process test covers both paths. |
| Village | Have four builders gather, two per OS. Compare the committed position and tip seen by all four, stop the host, reopen the same save and rejoin. Both paths agreed. |
| Race | Refuse input with only one builder. Gather, stop mid-race and reopen. Finish as player two, reject further input, open again and confirm the winner and final tip. Both paths agreed. A separate two-keyboard test drives player one to victory. |
| Windows presentation | Start the extracted clients with a hidden D3D12 window. Check a shared village, a race and manual and guided expedition controls over each route. Read back the race guide, score and result in a separate hardware test. |
| Server | Extract a separate host-only archive on each OS. Issue invitations, run a room and reopen it. Compare the one executable to its counterpart in the combined kit and check the dependency inventory. |

For the race, leave the two builders connected long enough to run down
their energy. The automated case advances 60,000 ticks after crafting an
axe. With no energy, each harvest adds just one log. An earlier version
rejected the odd count on reopen. Test each order through the last board
and the resulting win.

Two separate tests cover interrupted acknowledgements and lost relay
ownership. Stop a race commit after the receiver has recorded its first
delivery but before the acknowledgement is saved. Reopen the store and
submit the same order. It must return a duplicate with one log in the
pack. In the second test, keep the relay ends of the seat connections
open, kill the host and close only the control connection. Restart the
host on the saved world and reclaim the same seat. The original player
must disconnect. An earlier relay rejected the replacement host while
the stale TCP pair was open on both Windows and Linux.

### Added delay

In a separate development test a local TCP forwarder delayed each
direction of the relay path by 40 ms. The synchronous and queued
prototypes had action source prefixes `1445e4beddf4` and `c341cbd4ae15`.
Both predate the final receipt check. Two guided players stopped at turn
77 and resumed to 240. We alternated which prototype ran first.
Times include startup and both sessions. Compare the recordings at each
boundary, independent of the arrival order.

| Pair | Synchronous (ms) | Queued (ms) |
| --- | ---: | ---: |
| 1 | 33,752 | 6,515 |
| 2 | 22,988 | 6,363 |
| 3 | 22,831 | 6,315 |

All 24 recordings from the three complete pairs agreed at their
respective boundaries. An earlier incomplete attempt exposed a lost
final reply. It was excluded from timing and led to checking the
receipt and draining the last requests before closing. These are local
completion times for guided play. They do not measure manual input lag.

A second exercise delayed each read on one Windows player's connection
in a local forwarding queue. In each direction use a cycle of 25, 41, 29,
56, 33, 48, 36, 31, 61, 46, 27 and 38 ms. Every 47th read uses 185 ms
instead. Preserve byte order. Run a race across a restart and join both
settlement modes with a hidden Windows client. Pair the interactive expedition
client with a guided guest, first through turn 168, then in a fresh room
until a host pause. Both direct and relay routes retained the winner
and produced matching recordings with both receipts at each stop.

Those delays were artificial. See the [online observation trials](online-observations.md#measurements)
for a separate public relay and private network comparison. Test the
target physical LAN, NAT configuration and loss conditions before
promising latency or availability.

### Regression commands

Run from the repository root. Keep Cargo output in a managed build
directory. The process tests need only loopback and use fresh test
identities. The hardware test needs a Windows D3D12 adapter.

```sh
cargo test --locked --manifest-path action/Cargo.toml --features online-play --test online_play
cargo test --locked --manifest-path action/Cargo.toml --lib camp::store::session::tests
cargo test --locked --manifest-path viewer/alder-reach/Cargo.toml --bin taktvale-alder two_keyboards
cargo test --locked --manifest-path viewer/alder-reach/Cargo.toml --bin taktvale-alder race_readback -- --ignored
```
