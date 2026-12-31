# Settlement storage

## Contract

One local host owns a private directory. Use a filesystem with exclusive
file locks and atomic replacement within one directory. Do not edit a
world externally while it is open. Give each fork its own path. The CLI
requires a new directory for creation, upgrade and import and a new file
for export. It never resolves two divergent histories by overwriting one.

The [settlement rules](alder-reach.md) and their version 1 compact JSON
digests are unchanged. Version 2 storage adds a writer lock, committed
head, periodic snapshots, replayable changes and a receipt consumer. No
transport or account identifiers enter this format. The deployment model
is trusted local storage. SHA-256 detects accidental damage. There is no
authentication, proof of provenance or protection against a local writer
that can replace the save and recompute its checksums.

The input cursor counts successfully published input attempts including
refusals, cached requests and mode changes. A completed
[expedition exchange](#return-from-a-campaign) is also one input. Check the expected tip before
sending a new input. A lost reply requires reopening and reading the
committed cursor and state. Reuse the original operation ID when querying
or retrying a request. Never retry a relative clock advance blindly.

Before an acknowledgement advances, the built-in receiver durably
records the next receipt's key, a running count and a rolling digest for
that issuer. A separate record advances the acknowledgement and may
release queued work. Interruption between them leaves the delivery one
step ahead. Retrying the acknowledgement skips the recorded delivery.
The receiver is a local example. A remote consumer would need its own
durable deduplication and acknowledgement protocol.

## File contents and publication

All frames start with eight bytes `TVCAMP02`, a one-byte kind and three
zero bytes. The next fields are a little-endian 64-bit publication
ordinal, a 32-byte link and a little-endian 32-bit payload length.
Payload bytes are canonical compact UTF-8 JSON in the field order of
the versioned Rust types. A 32-byte SHA-256 of all preceding bytes ends
the frame. Readers require an exact size and reject unknown kinds,
alternate encodings and trailing data.

| Kind | Payload | Limit | Link |
| --- | --- | ---: | --- |
| 1 | Head with origin ordinal and image digest | 512 B | Committed tip |
| 2 | Snapshot of the world and receiver | 2 MiB | Tip at the checkpoint |
| 3 | One input, receipt notification or freight exchange with result and image digests | 4 KiB | Preceding tip |
| 4 | Closed world for transfer | 2 MiB | Tip at export |

A new world starts at ordinal zero with a tip derived from its image.
Each change advances the ordinal by one. The checksum of the change
becomes the next tip. The ordinal is the input cursor plus the number
of recorded receipt notifications. An import keeps the cursor, receipts and tip.
Its exported ordinal becomes the origin of a new local recovery log.

1. Acquire the writer lock before reading any committed state. Validate
   the expected revision and the proposed operation.
2. Apply one change in a private candidate. Write the change, then a
   snapshot if due, then the new head. For each file write a fresh
   sibling, flush, close, read it back, compare, rename and flush the
   directory on Unix. Head replacement publishes the transition.
3. After a write error discard the writer and reopen. If replacement
   succeeded before the error the new head may already be visible.
   Ignore an unpublished tail. Do not guess a head from file times.
4. On open, try the newest checkpoint and up to two predecessors. Check
   state invariants and replay every required change up to the head.
   Require matching ordinals, links, replies, state digests and tip.
   Fail closed on an invalid head or an unrecoverable gap. Rebuild
   missing checkpoints from a verified replay before further writes.

Checkpoints are 32 publications apart. Four slots leave room to prepare
a replacement while retaining the last three. A 96-slot change ring
covers up to 95 replay steps and the next uncommitted record. An import
starts with one checkpoint. History for retries lives in the snapshots
independently of file rotation.

These are process-crash guarantees under the stated filesystem
assumptions. The portable Windows implementation has no directory
flush. Power loss, failing hardware, network filesystems, simultaneous
external edits and untrusted archives are outside the contract.


## Return from a campaign

An upgraded writer can log a `freight` event. The payload carries the
storehouse ID, outgoing and incoming u8 triples in timber, stone and
fruit order, and the storage codec digest of the final delivery head.
The preceding tip binds the revision. Only the checked
[return path](#return-from-a-campaign) can create that event.
Builders cannot submit it as an `Input`. It updates the plan prefix and
cursor once. Receiver counters, settlement time and all player orders
stay in place. A version 1 input plan cannot cross this event. Resume
from the resulting world or its closed export.

Readers predating this addition cannot replay a log containing the new
event. Ordinary logs and closed export layouts retain their existing
encoding. Keep the booked campaign and finished progress if an audit
needs to replay the expedition. The settlement log only replays the
accepted exchange.

## Walk a shipment across the border

Build with `cargo build --locked --release --bin taktvale-camp` in
`action`. Put the release binary on the path. Each command below uses a
separate process. Names with a new destination must be unused. The
[agent tools](alder-reach.md) continue to run in memory. The host chooses
all filesystem paths. For offline checks and an approved plan suffix on a
closed copy, see [shared project recovery](project-recovery.md).

```sh
taktvale-camp create village --sample
taktvale-camp run village 8 --sample
taktvale-camp inspect village
taktvale-camp export village crossing.tvc
taktvale-camp import crossing.tvc camp-copy
taktvale-camp run camp-copy 9 --sample
taktvale-camp lookup camp-copy 1 1 3
taktvale-camp lookup camp-copy 1 1 4
taktvale-camp run camp-copy 13 --sample
taktvale-camp lookup camp-copy 1 1 8
taktvale-camp run camp-copy 14 --sample
taktvale-camp lookup camp-copy 2 1 1
taktvale-camp run camp-copy 64 --sample
taktvale-camp inspect camp-copy
```

The stop is an absolute **count**. After eight inputs, issuer 1 has
committed two requests and holds numbers 3 and 4. The player has one
timber and one stone at [254,254]. The ninth input loads chunk 1 at tick
125, moves the same player to [258,254] and adds one timber from source
103. At 13 the storehouse holds one stone. At 14 that stone is in player
2's pack. Check `world.ledger`, `player_chunks`, `orders`, `waiting`,
`buildings` and `players` in the world view. Lookup returns a null
receipt for an unknown, pending or expired key. Use the issuer's
generation and watermark to tell these cases apart.

Omit `--sample` to send a map to `create` or the complete plan to `run`
on stdin. A plan must match the world map and the digest of the input
prefix. An interruption can leave a committed prefix. Repeat the same
run to continue. Use `taktvale-camp upgrade settlement/content/alder-reach.json
new-world` to replay a version 1 plan into storage version 2. Version 1
had no durable world files. A failed initial creation can leave an
incomplete directory. Choose a fresh destination if it has no valid head.

To author individual inputs, get the tip from `inspect`, then pipe one
[plan input](alder-reach.md) to `taktvale-camp apply DIR TIP`. It returns
`reply` and the new `current` view. Run `taktvale-camp notify DIR TIP LIMIT`
to acknowledge up to 1–1,024 receipts in player and sequence order.
Read the result count and the new tip. A new input or acknowledgement
changes the prefix, so keep an updated plan when mixing these commands.
Inspect the status and effects even when the process exits successfully.
A stale tip, malformed input or I/O failure exits unsuccessfully with
JSON on stderr. Copy an export to the other host only after success.
A failed export can leave an incomplete file. Keep exports outside the
world directory.

## Recovery checks

Run `cargo test --locked --package taktvale-settlement --features host --lib store`
and `cargo test --locked --test camp_storage` from `action`. Repeat with
`--release`. The [fault tests](../action/settlement/src/store/tests.rs) kill a
child process before and after head replacement for a deferred crossing,
a deposit, a withdrawal and a player trade. They also kill a writer
between the notification and its acknowledgement, transfer that state
and retry. Each recovered state is checked against the corresponding
committed prefix and subsequent replay. Fault hooks exist only in the
unit test build.

The matrix injects a storage-full error after a partial write, a flush,
a readback and a rename for each of the change, checkpoint and head
files. It uses a real Windows sharing denial and Unix symlinks in
separate tests. It covers non-ASCII paths, two unavailable checkpoints,
a 95-record replay, a failed write during rotation, stale generations,
retries on both sides of the 1,024-receipt window and damaged archives.
It does not fill a physical disk. The
[CLI check](../action/tests/camp_storage.rs) pins the archive size and
digest through independent processes.

Windows x64 and Linux x86-64 release builds each exported the sample at
these cursors. Both copies matched byte for byte at all four stops.

| Inputs | State | Bytes |
| ---: | --- | ---: |
| 8 | Two pending operations | 7,671 |
| 13 | Stone deposited | 8,563 |
| 35 | 29 receipts pending | 11,707 |
| 64 | All receipts acknowledged | 11,816 |

In each direction, import all four files into separate directories,
resume each to 64, export again and compare to an uninterrupted export.
All eight continuations and both plan upgrades reproduced the final
file with SHA-256
`4942cbadef2e74a1a4b00334c787668ed47ba2d168e3c6cc3a6908786ac38331`.
The final ordinal is 93. The world and material balances match the
[settlement replay](alder-reach.md#reproduction-evidence). Both native
targets ran on one computer. [Local settlement sessions](settlement-session.md)
cover replication on loopback. External receipt consumers and independent
agent trials require separate evidence.
