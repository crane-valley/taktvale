# One journal and one host for every game

A world is its start and every input since. The host crate keeps this
[journal](../action/host/src/journal.rs), saves it, and replays it at every
guest through one [session](../action/host/src/session.rs). Emberford and Alder
Reach only add their rules, their clock and the check of an input.
[ADR 0011](adr/0011-one-journal-and-one-host.md) records why.

| To do this | Read |
| --- | --- |
| Save and move a village | [Settlement storage](settlement-storage.md) |
| Save and move an expedition | [Resume an expedition](emberford-recovery.md) |
| Play on one computer | [Settlement session](settlement-session.md), [expedition party](emberford-party.md) |
| Play across computers | [Direct and relayed play](online-play.md) |
| Check and approve writes offline | [Project recovery](project-recovery.md) |

## Add a game

Implement `World` for the state of the game.

- `start` reads the bytes of a map or mission and accepts only their one
  canonical form.
- `write` and `read` turn an event into 1 to 64 bytes and back. `read` refuses
  every other form of the same event.
- `apply` runs one event. It must give the same state on every computer.
- `digest` covers the whole state.
- `FORMAT` names the game and the version of its bytes. `RULES` is the digest
  that `taktvale_host::rules::write` leaves in `OUT_DIR` from the build script.
- `CHECK` is the most events between two states that the host proves to a guest
  that keeps up. One that fell behind gets the next proof when it has caught up.

`Journal` is then the store of the host, the copy of a guest and the preview of
a tool. `Session` serves guests over the journal. The game takes their requests
from it, decides, and commits events.

## The file

A world directory holds `world.tvw` and an empty `writer.lock`. The host keeps
an exclusive lock while the world is open. Readers share it. Integers are little
endian.

| Part | Bytes | Contents |
| --- | ---: | --- |
| Preamble | 20 + start | `TVWORLD1`, `FORMAT`, u32 length of the start, the start |
| Root | 32 | SHA-256 of the preamble, then zeros up to a multiple of 4,096 |
| Two heads | 2 × 8,192 | u64 count of events, tip, u64 length of the log, state digest, u16 length of the tail, the tail, SHA-256 of the slot number, the root and these fields |
| Blocks | multiple of 4,096 | The log up to the tail |

The log is one length byte and the bytes of each event. The tip of a new world
is the root. Each event hashes the last tip, its length and its bytes into the
next one. A count and a tip are a position. A position therefore proves the
game, the start and every event before it.

An append writes one head with the end of the log inside it. Only when that end
outgrows the head do whole blocks move behind the last ones. The host then

1. writes the head that is not in use, flushes the file and reads it back,
2. clears the old head, flushes and reads back again.

No guest sees an event before the second flush. Clearing costs a flush, but
without it damage to the new head could later bring back the old one, and the
world would silently lose what players had seen.

Opening replays the whole log and compares the position and the state digest
with the head. One valid head must pass. Two valid heads mean that the last
append was never confirmed. The newer one wins if it replays, otherwise the
older one. The host then writes the world as a fresh file and renames it into
place. Allow twice the size of the file as free space.

An export is the same file with one head. Two worlds with the same history give
the same bytes on Windows and Linux.

| Limit | Value |
| --- | --- |
| Start | 256 KiB |
| Log | 256 MiB, about 55 hours of a village with four builders at the highest rate of orders or 490 hours at the measured average |
| Emberford | 4 bytes a turn, 144,000 bytes for 36,000 turns |

A full log stops the host with an error and applies nothing. There is no way yet
to cut old history. A million settlement inputs replay in 84 to 92 ms and their
tips take 49 ms on one Core i5-13500.

The guarantees cover a killed process on a private local disk with one writer.
Rust's standard library cannot ask Windows to make a rename durable. The host
flushes the renamed file and the directory instead. NTFS then orders the
rename in practice, but Windows does not promise it. Checksums find damage. They
do not stop somebody who can write to the directory.

## The session

Guests connect over IPv4 loopback. A [room](online-play.md) puts an authenticated
tunnel in front of it. TCP carries these [frames](../action/host/src/session/wire.rs).

| Guest | Contents |
| --- | --- |
| Greeting, 74 bytes | Identity, seat, and the position of the history it knows, or zeros |
| 1 Submit | u64 position or turn, u8 length, 1 to 32 bytes of the game |
| 2 Sync | Answered after everything before it |
| 3 Ready | Sent once, after the first proven state |
| 4 Ping | After 5 seconds without another message |
| 5 Receipt | The last stamp, after the end |

| Host | Contents |
| --- | --- |
| 0 Refused | One byte with the reason: build, seat, taken, history, full or ended |
| 1 Welcome | One byte with the settings of the game |
| 2 Start | u32 length and the start, for a guest without a history |
| 3 Commit | Flags for the end and a stamp, seats in play, u32 length, up to 64 KiB of the log, the stamp |
| 4 Answer | u32 number of the request, outcome. Follows everything committed before it and the seats in play |

A guest replays every commit. A stamp hashes the tip and the state digest. A guest
whose own stamp differs stops and reports it. The host's world is the authority
and never follows a guest.

A guest that returns with its history gets only what it missed. A guest without
one gets the start and everything since. Nothing is too old to send.

Each peer has a place in the log. Its next frame is made when the last one is
written, so a slow guest costs one frame of memory, gets larger commits later and
holds up nobody. The host accepts 8 greetings of at most 2 seconds, 4 watchers
apart from the seats, and 16 waiting requests for each peer. It drops a peer that
takes no byte for 5 seconds or sends none for 30. When a session ends, every
guest gets the end and has 8 seconds to confirm it.

### Who may join

The identity of a session is SHA-256 over the protocol number, `FORMAT` and
`RULES`. `RULES` is a digest of the path and bytes of every file that the rules of
one game compile, with the shared crates that they use. Host code in `src/host`,
tools, the other game, the player and the documents do not take part. A
[test](../action/tests/build_source.rs) compares the list with the files that the
compiler read.

Raise `PROTOCOL` with every change of a frame, a body, an outcome or its meaning.
Pinned digests over an example of each fail until you do.

The identity leaves out the manifests, the versions of dependencies and the
compiler. The player has a lock file of its own, and two builds with equal rules
should meet. The stamps find a build that computes something else, after each
settlement commit and once a second in an expedition.

### Waiting

A busy computer wakes a thread late from a sleep but at once for its data. A
guest and the turn of an expedition therefore wait on the socket with a blocking
peek of about 10 ms. On a loaded Windows PC the p95 of a turn was 61 ms with sleeps
and 0.6 ms with the blocking sockets of the older host. The wake-up after data
took 0.14 ms at the median and 0.23 ms at p95. A sleep of 1 ms took 1.25 ms and
5.8 ms.

`taktvale-party frontier lab dedicated 4 NEW_DIR --paced --world DIR` measures
the turns of your own computer. Four guest processes and 3,518 turns gave these
times on Windows x64. The older numbers are from `2fac89a`, which had a host for
each game.

| Run | p50 ms | p95 ms | p99 ms |
| --- | ---: | ---: | ---: |
| 60 Hz, in memory, before | 0.151 | 0.419 | 0.582 |
| 60 Hz, in memory, now | 0.189 | 0.539 | 0.787 |
| 60 Hz, stored, before | 0.841 | 1.585 | 1.870 |
| 60 Hz, stored, now | 0.852 | 1.572 | 1.877 |

A turn has 16.67 ms. The first turn of a run took 11 to 21 ms, before and now.
One flush of this disk takes 0.43 ms.

## Checked fields

The [binary module](../action/host/src/binary.rs) reads and writes the fields of
every frame, event and file. Readers borrow a slice, take bytes from the front
and leave the cursor where it was after a failed field. Writers check the room
for a whole field before they copy. Check a count from outside against the limit
of the protocol and against the bytes that are there before you reserve memory.

## Checks

Run these in `action`.

```sh
cargo test --locked -p taktvale-host --all-features
cargo test --locked -p taktvale-expedition --all-features
cargo test --locked -p taktvale-settlement --all-features
cargo test --locked --features online-play --test build_source --test placed_hosts --test camp_storage
```

The [journal tests](../action/host/src/journal/tests.rs) fail and kill every step
of an append, tear and damage heads, lose blocks after a power loss and reopen a
world under other rules. The [session tests](../action/host/src/session/tests.rs)
cover slow, silent and malformed peers, long histories, seats and the end of a
session. Fault points exist only behind the feature `faults`, which no product may
enable. The tests do not cut power, fill a disk or cross a physical network.
