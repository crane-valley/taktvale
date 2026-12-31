# Per-connection observation deltas

[Design](design.md#shared-schemas-and-serialization) · [Roadmap](roadmap.md#serialization-and-replication) · [Rust API](../action/host/src/replication.rs)

Use this optional feed to follow one viewpoint without replaying the whole
world. A late sample can replace an earlier one. Keep sending every accepted
input, delivery and receipt through the existing [expedition](emberford-party.md)
or [settlement](settlement-session.md) protocol. The observation receiver
cannot submit an order, claim a seat, advance a clock or acknowledge delivery
of an item. A view is insufficient to restore a save or to verify a replay.

To follow over a LAN or the Internet, use an
[observer invitation](online-observations.md). The instructions below
are for trusted loopback only.

## Follow a running game

Build the two headless tools from the same revision. In the `action`
directory run `cargo build --locked --release --bin taktvale-party --bin taktvale-camp`
with a [managed target](artifact-retention.md). Put the binaries on the path.

**Use a trusted machine.** The server opens a separate IPv4 loopback listener
only with `--observe PORT`. Any local process can request any of the four
viewpoints. A subscription filters data for transport and conveys no identity.
Keep this port local and unforwarded. [Authenticated rooms](online-play.md)
refuse the extra listener and authenticate observers on the room endpoint.
Older game clients on local sockets keep their
existing greetings. Rooms and regional servers still require matching build
identities. Update those peers together when the action source changes.

For Emberford, choose a new directory for the server report.

```sh
taktvale-party frontier serve 4253 2 ridge --observe 4254
```

Start a reader in another terminal. The last three numbers select **seat 1**,
a **256-byte payload budget** and **200 samples**. Observation seats are
one-based in both games. The existing expedition bots use zero-based slots.

```sh
taktvale-party observe emberford 4254 1 256 200
```

Start each bot in its own terminal. The server still waits for both players.
A reader can join before or after departure.

```sh
taktvale-party frontier bot 4253 0
taktvale-party frontier bot 4253 1
```

For Alder Reach, create a new world and start a guided server.

```sh
taktvale-camp create village --hearthstead
taktvale-camp serve village 127.0.0.1:42730 --guided --observe 42732
```

Run the reader and the tour in separate terminals. Close the server with
`stop` after the reader finishes. A slower viewer can skip intermediate
orders even though the tour still commits and checks each one.

```sh
taktvale-party observe alder 42732 4 128 200
taktvale-camp tour 127.0.0.1:42730 end --hearthstead
```

Use port 0 to let the OS choose an observation port. Read the expedition
server's standard error or the settlement's `observations_port` field.
The reader reconstructs `view` locally and prints one JSON line per sample,
then the actual sample count and byte total. A zero-length payload prints
a null update and view. Keep the previous display. The sample limit is a
ceiling. A final reply sets `ended` to true in the last sample and summary.
An abrupt close or a partial frame is an error. Reconnect to a running host
with a new subscription.

## Choose a view

[Projection](../action/host/src/replication/projection.rs) fixes the game, seat
and payload limit for the life of a connection. The host selects from
committed state. Rank the owner first, then an in-range boss, other players
and nearby objects. Break ties by squared horizontal distance, kind and ID.
Bound selection during the scan, then sort the survivors by kind and ID.
A limit of 64 to 512 bytes admits `floor((limit - 42) / 22)` complete rows,
from one to 21. Small budgets can omit distant objects indefinitely.

* Emberford floors each horizontal coordinate to eighths of a metre before
  filtering and comparison, including negative coordinates. Each component
  differs by less than 0.125 m at the sampling instant. Keep a radius of
  24 m and visit only the selected traveler's wildlife cells. Use arena
  coordinates during encounters. A phase change requires a full view.
* Alder Reach uses exact cells and a radius of 24 cells. Skip resource nodes
  and buildings in sleeping or unloaded chunks. No view contains a pack,
  stored goods, job queue, ledger, control input or receipt.

| Kind | ID | Value | Tag |
| --- | --- | --- | --- |
| 0 Player | Seat 1–4 | Owner warmth or energy, zero for others. In combat show each member's HP | Swing active in combat, otherwise zero |
| 1 Boss | 1 | Boss HP | Cast active |
| 2 Site | Zero-based mission site | Available | 0–7 for timber, stone, berries, forge, hearth, den, beacon, post |
| 3 Animal | Persistent herd ID | 0–2 for rest, walk, flee | 1–3 for hart, hare, boar |
| 4 Node | Resource source ID | Units remaining | 0–2 for timber, stone, fruit |
| 5 Building | Building ID | Zero | 0–2 for hearth, storehouse, cabin |

## Delivery and recovery

For a different transport, bind a trusted `Subscription` to a fresh nonzero
`Channel` ID at both ends. Keep one `Publisher` and one `Receiver` per
connection. Send the bytes from `publish` when present. Apply a packet with
`receive` and return `acknowledgement()` to `acknowledge` on the same
channel. `NeedFull` requests a refresh. For local TCP, `Subscriber::connect`
checks the first full image. Each `poll` acknowledges the last good image
or asks for a full image after `request_full`.

1. Both endpoints retain at most eight sorted images, at most 168 actor
   rows apiece, per connection. The publisher checks channel, sequence
   and digest against a retained send. A late acknowledgement cannot
   move the baseline backwards. Unconfirmed sends never become references.
2. Skip a confirmed, unchanged view. If a possibly displayed change was
   never acknowledged, a return to the baseline still needs a newer
   sequence. A zero-edit patch replaces that unconfirmed change.
3. Use a full image for the first sample, a new phase, a missing or expired
   baseline, a requested refresh or a patch that would cost at
   least as much. A refresh clears the publisher's old references without
   reusing sequences. Rotate the channel on reconnect, rewind or exhaustion.
4. Apply edits to a private candidate. Require an exact baseline, valid
   rows, complete consumption and a matching reconstructed digest before
   publication. Ignore stale sequences. If the baseline is unavailable,
   keep the last display and request a full image. The image timestamp
   identifies a sample, never the current input or delivery tip.

The [loopback feed](../action/host/src/replication/live.rs) admits at most eight observers
apart from the game peers. Each has one pending reply. The nonblocking
host processes at most one read and one write per peer per pass, with
at least 50 ms between serviced requests. An unfinished request or write
has an eight-second deadline. An idle reader expires after 30 seconds.
During play, only regular host polls and turns service the feed. A slow
reader cannot block the game or grow an output queue. After expedition
receipts or a settlement stop, the host waives the interval for one last
reply to each established viewer. The two command-line hosts share one
250 ms shutdown window across all readers. Rust hosts choose the window
with `enable_observations(port, grace)`. Zero allows one nonblocking pass.
The maximum is two seconds. A stalled or disconnected peer can miss the
final reply. A subscriber allows 30 seconds for a read while the host
might be waiting for game receipts.

## Wire format

[The codec](../action/host/src/replication/wire.rs) uses the same
[bounded fields](wire-schema.md#checked-binary-io) as the command codecs.
The variable observation body has its own version. No command schema,
save, cooked data, exact session frame or game receipt format changes.
All integers are little endian.

* Request 1 is 20 bytes. Send `TVR1`, game (1 Emberford or 2 Alder Reach),
  seat, budget as u16 and 12 zero bytes. Subsequent requests contain only
  the u64 channel ID, a u32 sequence and eight digest bytes. Use a zero
  sequence and zero digest for a full refresh.
* A u16 precedes the observation. Bit 15 marks the final reply. The low
  15 bits give the payload length. Zero length means no update.
  Enforce the negotiated bound before allocation. The length prefix and
  request are separate from the observation payload limit.
* The 42-byte header is `TVO1`, game and seat as bytes, u16 budget,
  u64 channel, u32 sequence, u32 baseline (zero for full), u64 source
  tick or settlement input cursor, phase and edit count as bytes, and
  an eight-byte digest. Phases 0–5 are explore, encounter, return, won,
  frozen and settlement. Hash the first 34 bytes and the complete
  reconstructed row bytes with SHA-256. Take the first eight bytes for
  divergence detection. This does not authenticate a sender.
* A full row is a kind byte, u64 ID, i32 X, i32 Z, u32 value and tag byte.
  A full image contains only these rows. Patch edits start with ascending
  byte indices into the **original** baseline. A zero mask removes a row.
  For masks 1, 2, 4 and 8 send only the indicated fields in X, Z, value,
  tag order. Combine bits for simultaneous changes. Append each new actor
  with marker 255 and a complete row, in ascending key order.

## Repeat the comparison

Run from the repository root with a managed target on Windows and Linux.

```sh
cargo test --locked --manifest-path action/host/Cargo.toml --lib replication:: -- --nocapture
cargo test --locked --manifest-path action/Cargo.toml --test observations
cargo test --locked --manifest-path action/host/Cargo.toml --features online --lib replication::
```

The [replay test](../action/tests/observation_replay.rs) samples seats
1 and 4 with 512-byte budgets. Sample at zero, every third tick and the
last of 3,518 expedition turns. For the settlement sample at zero and after
each of 83 inputs, including acknowledgements. A third viewer with a
160-byte budget drops updates and acknowledgements, receives duplicates,
reconnects and resynchronizes. Exclude that viewer from the size comparison.
The original expedition save, settlement state and input-and-reply history
are checked separately. The tests pin the SHA-256 of the ordered nonempty
length-prefixed packets on both systems.

| Game | Polls | Full each poll | Full on visible change | Masked payload | Images / patches / idle |
| --- | ---: | ---: | ---: | ---: | ---: |
| Emberford | 2,348 | 468,788 B | 373,940 B | 114,665 B | 8 / 1,716 / 624 |
| Alder Reach | 168 | 51,980 B | 20,030 B | 4,237 B | 2 / 59 / 107 |

Full sizes use the same selected rows and header. The last payload column
counts encoded bytes. Adding the 20-byte request and two-byte length to
each poll gives 520,444 → 166,321 B and 55,676 → 7,933 B respectively.
These totals model application traffic for the fixed schedule. They exclude
TCP/IP, retransmission, authentication and the separate gameplay protocol.
An optional observer adds traffic to a room without observers.
[Socket tests](../action/tests/observations.rs) cover live host progress,
slow or invalid readers, reconnect, explicit refresh and durable reopening.

## Why a separate feed

The [wildlife observer](wildlife-observers.md) already uses immutable
baseline indices and whole pose records. It serves one world. Extending it
to these games would change its fixed identity and movement representation.
Full filtered images simplify recovery but repeatedly send static rows.
Suppressing only idle images helps the settlement, yet costs 20,030 B here.
Field masks retain a small bounded history and spend CPU selecting,
comparing and checking rows. They need no new library, GPU or worker thread.
No speedup is inferred from packet size. The
[online comparison](online-observations.md#measurements) counts encrypted
traffic. Compare CPU, allocations, peak memory, end-to-end staleness and
recovery on the target network before changing defaults.

The separation of quantization, [filtering](https://dev.epicgames.com/documentation/en-us/unreal-engine/iris-filtering-in-unreal-engine)
and [prioritization](https://dev.epicgames.com/documentation/en-us/unreal-engine/iris-prioritization-in-unreal-engine)
follows the design questions in [Epic's Iris overview](https://dev.epicgames.com/documentation/en-us/unreal-engine/introduction-to-iris-in-unreal-engine).
Using a confirmed reference follows the loss model in Glenn Fiedler's
[Snapshot Compression](https://gafferongames.com/post/snapshot_compression/).
The local reader polls over TCP. The separate codec tests inject
message loss and reordering directly and make no claim about public networks.
