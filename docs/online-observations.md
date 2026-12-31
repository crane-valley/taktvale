# Invited observation over a network

[Online play](online-play.md) · [Projection and wire format](observation-deltas.md) · [Roadmap](roadmap.md#serialization-and-replication)

Follow a single invited viewpoint in Emberford, an Alder Reach village
or a two-builder race. The observer receives a bounded, replaceable view.
The host and players still exchange every game command, settlement delivery
and expedition receipt. Use the normal player protocol to play and the
saved history to recover. Inviting readers enables extra relay reservations.
Connecting a reader adds traffic even when its view stays still.

## Invite a reader

Use the same build of `taktvale-online` on every machine. Check `info`
for the same action source, room versions 1 and 2 and observation greeting
`TVR1`. Create an empty private parent directory outside the kit. Keep
invitation directories and captured data private.

```sh
./taktvale-online provision emberford 2 ../private/emberford --observers
./taktvale-online host ../private/emberford/host ../world-1 --listen 192.168.1.20:42423
```

Substitute the actual interface and TCP port. Privately send each player
only their `player-N` directory. Give a reader only their `observer-N`
directory via a separate authenticated channel. Possession of this key
allows viewing the selected player's private warmth or energy when present.
Never forward a local `--observe` port or share an entire invitation tree.

Start the reader with its invitation. The last two numbers are the payload
ceiling in bytes (64–512) and reply limit (1–36,000). One reader can be
connected per invited seat independently of its player. A reader can
observe the lobby without starting a game.

```sh
./taktvale-online observe ../private/emberford/observer-1 --direct 192.168.1.20:42423 256 120
```

For a relay, substitute the following commands for the direct host and
reader. Run each on its own machine or terminal. Use the relay operator's
actual listening address and reachable endpoint. Only expose the authorized
port to the participating machines. The host and players dial out.

```sh
./taktvale-online relay ../private/emberford/relay --listen 192.168.1.40:42423
./taktvale-online host ../private/emberford/host ../world-2 --relay relay.example.org:42423
./taktvale-online observe ../private/emberford/observer-1 --relay relay.example.org:42423 256 120
```

Use [the player instructions](../viewer/alder-reach/examples/playkit/ONLINE.md) to
join the two seats, or `taktvale-online join` for a client of your own.
Repeat with `alder` or `race` and fresh directories
for the other modes. A race shares the village projection. The exact
session reports the winner. Use the usual `stop` and `resume` procedure
for the host. Observer state never enters a save.

## Authorization and recovery

* Provisioning without the option keeps the original player-only roster
  (version 1). Version 2 appends one separately generated observer
  certificate per player after the host, relay and player entries. The
  issuer is discarded. Treat keys like [player credentials](online-play.md).
  Matching roster versions alone cannot authorize mixed builds.
* The room reserves route zero for host control at the relay. With `n`
  seats, routes 1 through `n` carry players. The next `n` carry observers
  in the same seat order. The verified certificate, requested route and
  room and build digest must agree. A relayed host checks the reserved
  route again inside the end-to-end TLS session. The relay sees timing
  and byte counts but cannot read the inner view.
* Player and observer admissions use separate bounded queues. The host
  checks the game and seat again in the observation greeting. A reader
  cannot use its key to submit commands or fetch the game history. The
  incoming TLS listener, handshake limits and host CPU are shared. Idle
  reservations renew at staggered intervals so the eight routes of a
  four-player relay room do not all compete for admission at once.
* A fresh connection starts with a new channel and a full image.
  [The online reader](../action/src/online/observe.rs) and local reader
  share framing, baseline checks and refresh behavior. Call
  `Observer::request_full` before the next poll for an explicit refresh.
  If a poll fails, keep the last verified display and reconnect. Release
  the previous connection first. A second session cannot displace an
  active reader. If a path silently disappears, allow the 30-second idle
  timeout and tunnel teardown before retrying the same invitation. A
  relay must also renew the route.
* The host polls the feed during normal play. It spaces regular replies
  by at least 50 ms per reader. A two-byte idle reply means that the last
  confirmed projection is still usable. Its displayed `at` stays at the
  previous visible change. At shutdown the host gives established readers
  one final poll within a shared one-second window. The explicit end flag
  is distinct from a disconnect or a local reply limit. The `stopped`
  event reports player `drained` and `transport_errors` separately from
  `observation_delivery`. A lost reader does not invalidate a game receipt.

## Why a separate invitation

Giving a reader a player directory would also grant authority to play.
Forwarding the [local feed](observation-deltas.md) would let the recipient
pick another seat. The online path reuses the room's
[mutual TLS and certificate checks](online-play.md#authority-and-transport).
It admits the reader on a separate stream to avoid queuing a player's
orders behind snapshots. This costs a second handshake for someone who
both plays and watches, plus one relay reservation per invited view.
It keeps the headless build on the same Rust dependencies. Each active
view uses its own bounded history and a forwarding task. Account for
CPU and memory separately before enabling this by default.

## Count the traffic

Each `observation` line contains the reconstructed view, update, payload
size, elapsed microseconds and cumulative client-side transport counters.
The first duration includes connection and authentication. Later durations
time a poll through verification, including any wait for the next host
pass. They exclude printing. They do not estimate one-way latency or
input-to-display delay.

The final `observed` line reports full images, patches, idle replies and
skipped updates. Compare `payload_bytes` with `full_view_bytes` for sending
a full image of each returned view at the same sampling instants. Count
22 additional framing bytes per exchange (20 for the greeting or ACK,
two for the reply length). Use `--full` after the reply limit to request
a fresh full image on every poll for a live control run.

`transport.sent` and `transport.received` count TCP payload at the reader's
outermost socket, including TLS records, authentication and any relay
encapsulation through the last reply. Subtract the corresponding `setup`
counts to start at the first observation request. Do not add framing or
view bytes to these totals. An alert read together with the final reply
counts. Later teardown traffic, IP and TCP headers, retransmissions,
the relay's other leg and all player traffic are outside the counter.

## Repeat the comparison

Use the [measurement example](../action/examples/measure_online.rs) with
a matched release build. On both platforms use the [managed build steps](artifact-retention.md)
with the following Cargo arguments. Use the two files under the same
release output directory. The example is for verification only.

```sh
cargo build --locked --release --manifest-path action/Cargo.toml \
  --features online-play --bin taktvale-online --example measure_online
```

Use a fresh two-seat room with `--observers` as above, named for the game
under `../private`. On the client machine place just `player-1`, `player-2`,
`observer-1` and `observer-2` under `../private/emberford`. Run the
following from the release directory. The host needs only its own role.
Create the results directory first. Use a separate name for every run.

```sh
# Host
./taktvale-online host ../private/emberford/host ../trial-1 \
  --listen 192.168.1.20:42423 --until 480

# Client
./examples/measure_online ./taktvale-online ../private ../results first \
  emberford direct 192.168.1.20:42423 delta 480
```

For a relay, change the host option to `--relay` and the client's
`direct` to `relay`. Use the relay address in both commands. Repeat using
`full`, a fresh world and a new result name. Alternate the order. Compare
the client's `controls` with the host's `stopped` event. Require the same
cursor and state, a matching tip for a settlement, zero transport errors
and a drained host for both players and `observation_delivery`. Check
for zero lost players and two receipts on an expedition.

| Room | Host option | Last client argument | Script |
| --- | --- | --- | --- |
| `emberford` | `--until 480` | 480 turns | Two guests that send ahead follow the guide. Both save records must agree and verify by replay. |
| `alder` | Omit `--until` | 160 replies per reader | Alternate 32 walks, nominally 110 ms apart, turning on the last pair. Reapply every delivered action and clock advance. |
| `race` | Omit `--until` | 90 replies per reader | Gather and craft with ten orders, nominally 150 ms apart. Builder two must win with an axe and two boards. |

Use the matching game name for all invitations and paths. Type `stop`
on a settlement host after the example returns. The last argument for a
settlement must leave time for play and the last visible change. The
example accepts 71–1,200 replies for `alder` and 29–1,200 for `race`.
Increase the count on slower connections. Expedition runs end on the
host signal and fail if a reader exhausts 4,096 replies first.
Each observer starts before the players and
uses a 512 or 160 byte ceiling in seat order. The example compares each
returned view with the filtered state reconstructed from the exact player
history at its displayed turn or cursor. It also requires the final
visible actors and phase. For settlements, at least one change must be
seen and the observer must cover the last visible change in the log.
The final two walks lead to a new position so a slow reader can catch
up even after missing a complete round trip. The example
checks byte totals and writes both per-seat JSON logs and a summary.
A failed assertion invalidates the run.

## Measurements

The Windows and Linux release builds shared action source
`994b35b3064a6f97836fadcddf9ee62946da4f1cef3cf95eb5d6eeb8cbcabec0`.
Two games supplied three workloads. Each route ran three pairs per
workload, in delta/full, full/delta, delta/full order, using new worlds.
The two readers started before the two players. The 90 sessions checked
24,916 replies across 180 streams against player histories. No reader
reported a stale update or a missing baseline. Every reader reached the
last visible state. Both readers and players drained without transport
errors. Both expedition recordings verified and gave the same save digest
across runs. Builder two won all races.

The test covered five routes.

* **Virtual LAN.** Windows clients and a Linux guest on one PC, using
  the private IPv4 interface.
* **VPC direct.** Two Linux c7i.large instances in the same Tokyo
  subnet. Host on one machine, both players and readers on the other.
* **VPC relay.** Same pair, with the relay on the host machine.
  Only the client-to-relay leg crossed the subnet. Both VPC tests timed
  game traffic on the instances. The workstation only controlled runs.
* **Internet direct.** Windows clients reached a Linux host at its
  public IPv4 address in Tokyo.
* **Internet relay.** Windows clients and the same PC's Linux guest
  host both connected out to a public relay in Tokyo. The two ends
  shared an access network.

The table compares full / delta. **Bytes** are combined send and receive
TCP payload per observation reply, including setup and TLS. Each cell
uses the total bytes divided by replies across both seats and three runs.
**Saved** uses the unrounded byte counts. **View saved** compares the delta
payload alone with full images at the exact same instants. **Idle** is
the fraction of delta replies without a changed projection. **First**
is the median time to the first verified image. **Poll** is the 95th
percentile of subsequent poll times, including the host's pacing.
Pool the two seats and three runs within each mode. Sort each timing
series from fastest to slowest and take rank `ceil(p * count)` starting
at one, with `p` of 0.5 or 0.95. This selects the third of six first-image
times for the median. Round only for display.

| Route | Session | Bytes | Saved | View saved | Idle | First (ms) | Poll p95 (ms) |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Virtual LAN | Expedition | 345.6 / 172.4 | 50.1% | 68.2% | 2.0% | 51.5 / 55.3 | 56.0 / 51.8 |
| Virtual LAN | Village | 365.7 / 104.0 | 71.6% | 95.9% | 79.4% | 63.7 / 57.7 | 60.7 / 61.3 |
| Virtual LAN | Race | 386.4 / 119.5 | 69.1% | 97.8% | 92.8% | 64.9 / 75.1 | 55.1 / 57.5 |
| VPC direct | Expedition | 346.2 / 173.9 | 49.8% | 67.8% | 0.9% | 29.9 / 30.2 | 50.7 / 50.9 |
| VPC direct | Village | 365.7 / 104.0 | 71.6% | 95.9% | 79.4% | 49.9 / 49.4 | 58.9 / 58.8 |
| VPC direct | Race | 386.4 / 119.5 | 69.1% | 97.8% | 92.8% | 49.9 / 50.2 | 58.0 / 54.3 |
| VPC relay | Expedition | 417.2 / 244.7 | 41.4% | 67.9% | 0.9% | 36.6 / 38.0 | 51.5 / 51.5 |
| VPC relay | Village | 437.3 / 175.6 | 59.8% | 95.9% | 79.4% | 48.7 / 49.4 | 59.4 / 59.1 |
| VPC relay | Race | 479.5 / 212.6 | 55.7% | 97.8% | 92.8% | 41.7 / 40.4 | 55.7 / 57.8 |
| Internet direct | Expedition | 345.4 / 171.0 | 50.5% | 68.7% | 3.5% | 84.6 / 99.8 | 58.1 / 54.8 |
| Internet direct | Village | 365.7 / 104.0 | 71.6% | 95.9% | 79.4% | 108.5 / 117.6 | 62.7 / 63.1 |
| Internet direct | Race | 386.4 / 119.5 | 69.1% | 97.8% | 92.8% | 117.2 / 109.0 | 58.9 / 68.4 |
| Internet relay | Expedition | 415.5 / 240.3 | 42.2% | 68.9% | 4.1% | 92.9 / 96.6 | 54.1 / 52.8 |
| Internet relay | Village | 437.3 / 175.5 | 59.9% | 95.9% | 79.6% | 107.0 / 132.6 | 59.2 / 60.7 |
| Internet relay | Race | 479.6 / 212.6 | 55.7% | 97.8% | 92.8% | 114.0 / 109.9 | 57.3 / 58.1 |

Counting only replies with view data, the expedition, village and race
used 67.6%, 79.9% and 70.4% fewer payload bytes respectively
than full images of those same views. This excludes idle replies and
includes the initial image. A fresh baseline can cost the full budget.

Sending deltas used fewer encrypted bytes per reply in all 45 pairs.
The framing, acknowledgements and encryption still cost bytes on
an idle reply. Frequent updates on the expedition and long idle stretches
in the settlement scripts produce different ratios. The client counter
covers one relay leg. It cannot predict the relay operator's total bill.

System-wide CPU use over the local run windows averaged
64.6% on the virtual LAN, 67.7% with Internet direct and
57.1% with Internet relay. The public and guest timings include that
workstation load. Keep them separate from the two-instance results.
These small traffic samples do not establish a latency guarantee.
They do not cover two residential networks, a physical LAN or long outages.
First-image and poll times sometimes increased even when the byte count
fell. For example, the Internet direct race saved 69.1% of bytes but its
poll p95 rose from 58.9 to 68.4 ms.

### Recovering an observer

In separate Alder Reach lobbies, reject another room's invitation and
a duplicate while the original reader remains live. Terminate only the
seat-two reader process after an idle reply. Immediately start another
reader with the same invitation and retry after 100 ms on refusal.
Time from terminating the process through receipt of its replacement's
first verified line on Windows, including process startup. Check for
sequence one, a 64-byte full view with the same single actor, then a
zero-payload reply. The lobby must stay at cursor zero and record no
player errors.

| Route | Recovery times (ms) | Attempts per run |
| --- | ---: | ---: |
| Virtual LAN | 203 / 177 / 130 | 1 / 1 / 1 |
| Internet direct | 175 / 170 / 210 | 1 / 1 / 1 |
| Internet relay | 370 / 371 / 356 | 1 / 1 / 1 |

All nine replacements recovered. A terminated process can signal the
disconnect immediately. A silent link failure can still require the
idle timeout. The automated live-game tests also cover an intervening
commit after losing a reader and resumption after losing the relay.

### Timing and control checks

The longest virtual LAN run lasted 17.30 s for an expedition. Its
slowest individual poll took under 69 ms. One village control run
lasted 16.54 s with polls under 105 ms. The end-to-end script timer
includes player work, local verification and process waits. It is
unsuitable as a network round-trip timer.

During the first full village run on VPC direct, the SSH control
channel stayed open after the host reported a clean stop. The original
run met the same game and transport checks as the other trials. A
separate repeat matched its cursor, state, history tip and 87,360 view
bytes across 320 replies. The table includes the original run only.
Subsequent stops closed the channel's input immediately.
