# Edit a multiplayer encounter across a restart

Run two to four controlled TCP clients against a local [action host](world-recovery.md) for 64 ticks. The host closes at boundary 17, releases the world lock and restarts from disk. Each client reconnects and deliberately retries an old-session command before sending its current input. The example fails on unexpected admission, a stale or mismatched snapshot, a wrong event sequence or a difference from uninterrupted local play.

## Compare a control and an edit

Build from a checkout. The first argument names a **new** world directory under an existing parent. Choose different paths for subsequent runs. The example keeps the resulting files for inspection.

```sh
cd action
cargo run --locked --release --example loopback_join -- control 2
```

Save the following as `edits.json` and send it to the example on standard input with `--script`.

```json
{"version":1,"overrides":[{"tick":16,"slot":0,"action":"left"},{"tick":17,"slot":0,"action":"down"}]}
```

```sh
cargo run --locked --release --example loopback_join -- edited 2 --script < edits.json
```

In PowerShell, use `Get-Content -Raw edits.json | cargo run --locked --release --example loopback_join -- edited 2 --script` for the second run. Save stdout to compare the two JSON documents. A successful run returns one object. Failures exit nonzero and may leave a checkpoint if play already started.

Each edit replaces one attempted action in the default schedule. Use zero-based player slots and ticks 0–63, with at most one edit per slot and tick. Actions are `left`, `right`, `up`, `down`, `dodge` and `attack`. The script limit is 16 KiB. Invalid edits fail before world creation.

1. Compare `frames` in order. Each row includes the session, tick, attempted actions by slot, accepted player commands and ordered events. Busy players can attempt an action that never enters the accepted log.
2. The first difference is tick 16. Slot 0 moves left instead of starting an attack. At tick 17 the new session accepts a downward move. In the control, both players are still busy and the enemy hits them both. In the edit the enemy only hits slot 1 at that tick.
3. Compare `state`, the final [arena save](saves.md), and `events`, the total number of confirmed events. The control records 92 events and the edit records 56.

## Transport boundary

The [wire module](../action/src/wire.rs) uses a two-byte little-endian payload length followed by a [binary message](../action/src/wire/codec.rs). Scripts and reports still use JSON. The request limit is 256 bytes including the prefix. The response limit is 4,096 bytes. Read into fixed storage and check the complete payload length. Reject unknown tags, invalid IDs, excessive counts, inconsistent snapshot boundaries and trailing bytes. Require a matching protocol, rules version and fixture content ID before binding input. The server supplies the actor and connection generation. The packet sequence is echoed for correlation. Admission still keys on session, player and target tick.

Requests use tag 1 for join (protocol and rules as two u16 values followed by a u32 fixture ID) and tag 2 for input (session, sequence and target as u32 values followed by an action byte). Integers are little-endian. The action byte is 0 for `left`, 1 for `right`, 2 for `up`, 3 for `down`, 4 for `attack` and 5 for `dodge`. Responses use tags 3 through 6 for refusal, stale session, joined state and committed state. A commit includes the accepted player commands as well as the event stream. Clients compare both lists and the complete arena against offline play.

The [example](../action/examples/loopback_join.rs) pairs both ends of each IPv4 loopback connection itself. The listener closes before parsing any requests. The host runs on a thread with one blocking input per seat per tick and a full response after each publication. This exercises framed I/O and rejoin with a trusted controller. It does not authenticate remote users or measure real-time network capacity. Never expose this fixture as a public listener.

## Buffer ownership

Keep the exact little-endian frame, including its two-byte length, across
stream and message adapters. A caller can supply writable space to
`encode_into` and use the returned prefix as one message. The bytes after
the prefix are outside the message. Discard the buffer contents on error.
`decode` requires exactly one complete frame. `receive` still consumes just
the next frame from a stream. `send` submits a complete encoded frame in
one `write_all` call and flushes it. The writer may still need several
system calls on a short write. The existing size limits, accepted inputs,
version checks and commit validation apply on both paths.

## Measure the codec

Run `cargo run --release --locked --example measure_wire` from `action`.
The native executable reads no files and opens no sockets. It uses the
same request and response encoder as the TCP example. The 16-byte request
contains one attack input. The 189-byte response contains a previously
serialized 140-byte checkpoint, two accepted commands and two hit events.
State serialization and validation have their own `save` and `load`
measurements. Decoding a commit validates its checkpoint, including the
checksum, and allocates owned command and event lists.

- `send` writes a complete length-prefixed message into a reused vector.
  `receive` reads from an in-memory slice as a stream.
- `encode` writes directly to the caller's buffer. Reserve
  `Request::MAX_ENCODED` or `Response::MAX_ENCODED` bytes for the largest
  frame in this version. Publish only the returned slice. `decode` reads
  the exact supplied message.
- Each measurement discards four warm-up batches, then times 51 batches
  of 25,000 operations with the same hot input. The output reports the
  median and 95th percentile of batch averages in nanoseconds per operation.
  These figures exclude connection handling, queueing, congestion control,
  encryption, retransmission and the actual network. Do not use them to
  rank transports or estimate end-to-end player latency.

## Evidence and limits

The Windows and Linux x64 debug and release builds returned matching bytes for each player count and the two-player edit. The edited JSON had SHA-256 `2fd4765129c418ab23b994fb3847661e8a00f9c63a9acc141f6a28d2cd460346`. Windows release also repeated the default runs eight times per player count. The three-player control recorded 145 events. Four players fill every slot, so that case exercises movement and timers without combat. Run `cargo test --locked --example loopback_join` for interrupted handshakes and invalid edits.

The [fault lab](session-lab.md) and [process termination checks](world-recovery.md) are separate. Combining faults with live clients, handling unacknowledged commits, testing independent machines, real invites, relay-only transport and minimum host hardware remain [Phase 3 gates](hosting.md#acceptance-gates).

After introducing caller-owned buffers, the Windows and Linux release
builds again matched on all three player counts and reproduced the same
edit digest. The [wire tests](../action/src/wire.rs) cover exact frame
boundaries, truncated storage, the maximum commit, stream short writes
and validation failures before publication.
