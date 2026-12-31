# Shared schemas and generated input codecs

[Engine design](design.md#shared-schemas-and-serialization) · [Roadmap](roadmap.md#serialization-and-replication) · [Online play](online-play.md)

Edit the `frames.json` of [Emberford](../action/expedition/src/frames.json)
or [Alder Reach](../action/settlement/src/frames.json) to describe a fixed
input body. The build script of that game runs a small
[Rust compiler](../action/host/src/schema.rs) and writes `frames.rs`
into Cargo's `OUT_DIR`. Both senders and receivers use those private types.
A build needs the existing Serde dependencies and no separate compiler
installation. The game never parses the schema. Keep generated files out
of the source tree.

## What crosses the wire

| Body | Offsets from the first byte | Checks that stay in the adapter |
| --- | --- | --- |
| [Emberford submission](../action/expedition/src/frontier/crew.rs), 9 bytes | 0 binding, 4 tick, 8 control | Expected binding and tick, control alphabet, permission to request guidance |
| [Alder Reach operation](../action/settlement/src/store/session/wire/input.rs), 24 bytes | 0 tag, 1 metadata, 2 count, 3 zero, 4 player, 8 generation, 12 number, 16 object, 20–23 zero | Legal item, structure, mode and coordinates, valid key and canonical use of each operation's fields |

The generated types use fixed arrays and explicit little-endian operations.
They read exactly one complete body. They check the size before indexing,
reject unknown operation tags and nonzero padding, and write all reserved
bytes as zero. The adapters keep the existing public entry points. An
explicit tag value sets the byte, so rearranging variants is harmless.
The settlement adapter re-encodes each accepted input to reject junk in
fields unused by its particular operation. Authority, duplicate suppression,
time limits and transaction recovery remain with the sessions.

For example, the submission `01 00 00 00 78 00 00 00 1f` carries binding 1,
tick 120 and control 31. Zero is a real movement. Stationary wait is 4.
The schema preserves the full control byte so the host can check the binding
and turn first. Codes 0 through 62 are manual commands. Only the authenticated
buffered path (`TVQ1`) may send 255 to ask the host to resolve a future
scripted command. Plain `TVF1` rejects it. Turn packing and receipts keep
their [existing formats](emberford-party.md).

The settlement body is the last 24 bytes of a `TVJOIN01` submission and
also the element of a [retained delta](settlement-session.md#replication-and-recovery).
The request stays 80 bytes. Polls and joins have their own empty-body rules.
The 56-byte response header carries a bounded byte length. The host checks
it before publication and the client checks it before reading a payload.
Snapshots and saved worlds keep their existing codecs.

## Checked binary I/O

The [shared module](../action/host/src/binary.rs) borrows a slice. Readers take
bytes from the front, resolve byte indices through a supplied table and
require an empty remainder at the end of a record. A failed field leaves
the cursor where it was. Check an incoming count against both its protocol
limit and the space for the smallest legal entries before reserving memory.
Multiplication must fit `usize`. Validate each variable-width entry too.

Writers check room for a complete field before copying. A fixed record
stays private until every byte is present. For variable packets, send only
the slice returned on success. A failed encode can leave earlier fields in
scratch space. The arena writer updates the length prefix last. A stream
can still have sent bytes when it fails. Its owner handles deadlines,
disconnects and recovery. Retrying the entire frame on the same stream
could duplicate a prefix.

| Boundary | Checks owned by the adapter |
| --- | --- |
| [Expedition](../action/expedition/src/frontier/crew.rs) | The 73-byte greeting binds the mission and history. An accepted seat returns 41 bytes before catch-up. A turn reply uses 8 bytes, or 40 with a stamp. The host validates the seat before indexing it. |
| [Settlement](../action/settlement/src/store/session/wire.rs) | Validate seat, command and unused fields. Require zero bytes for current state, 1–96 whole inputs for recent history or a nonempty snapshot within the transfer limit. Reject a size that cannot fit the header. |
| [Arena](../action/src/wire/codec.rs) | Bound the two-byte length and the complete packet. Check command and event counts before allocating, actor slots and generations, action codes, command order and hit windows. |

We use Rust's [checked slice splits](https://doc.rust-lang.org/std/primitive.slice.html#method.split_at_checked)
and little-endian conversions. Existing blocking streams use
[`read_exact`](https://doc.rust-lang.org/std/io/trait.Read.html#method.read_exact)
and [`write_all`](https://doc.rust-lang.org/std/io/trait.Write.html#method.write_all).
The nonblocking settlement server retains its own progress between polls.
The [bytes reader](https://docs.rs/bytes/latest/bytes/buf/trait.Buf.html#method.try_get_u32_le)
also supports fallible reads and segmented data. Its
[integer writes](https://docs.rs/bytes/latest/bytes/buf/trait.BufMut.html#method.put_u32_le)
still need a capacity check for short fixed slices. Our records are
contiguous, and a small private helper keeps both directions fallible
without a new dependency. Revisit that choice for segmented transport.
Keep simulation rules, authorization, snapshot parsing and replay policy
out of the field helpers.

## Edit and verify a layout

1. Use schema format 1 and `little` byte order. Name a record in ASCII
   starting with an uppercase letter and assign a positive 16-bit version.
   Give every field a positive, unique 16-bit ID within the record, a
   lowercase name, an explicit byte offset and a type. IDs identify fields
   across edits. They add no bytes. Never assign an old ID to a new meaning.
2. Use `u8`, `u32`, `zero8`, `zero32` or a closed `enum8` list of unique
   named byte values. Give unused bytes explicit zero fields. Cover the
   entire record exactly once. The compiler rejects gaps, overlaps, size
   discrepancies, invalid identifiers and duplicate names or numbers.
   It limits source to 64 KiB, 32 frames, 64 fields and 256 bytes per
   frame, and 255 entries per enum. These bounds apply to this first
   compiler. Larger payloads need their own framing and resource limits.
3. Keep every published layout intact. For an incompatible layout add a
   new version and a separate reader, then specify how the enclosing
   protocol selects it. Compiling a second type alone enables no new
   traffic. Define presence and unknown-field behavior before adding
   optional data. An absent control must never silently become control 0.
4. Keep independent expected bytes in the [expedition](../action/expedition/src/frontier/crew/tests.rs)
   and [settlement](../action/settlement/src/store/session/tests.rs) tests.
   Update the [schema tests](../action/tests/frame_schema.rs) for each new
   published mapping. Run the following from the repository root using
   [managed Cargo output](artifact-retention.md).

```sh
cargo test --locked --manifest-path action/Cargo.toml --test frame_schema
cargo test --locked --manifest-path action/Cargo.toml --lib wire::tests
cargo test --locked --manifest-path action/host/Cargo.toml --lib binary::
cargo test --locked --manifest-path action/expedition/Cargo.toml --features host --lib frontier::crew
cargo test --locked --manifest-path action/settlement/Cargo.toml --features host --lib store::session
cargo test --locked --manifest-path action/Cargo.toml --features online-play --test online_play
cargo run --locked --manifest-path action/Cargo.toml --release --example measure_wire
bash tools/check.sh quick
bash tools/check.sh locks --frozen
```

Generation sorts frames by name and version, fields by offset and variants
by value. The tests regenerate after reordering and compare with the exact
build output. They pin version-one IDs and check a second layout alongside
the original. The game tests exercise all 256 control values, all 11 orders,
truncation, extra bytes, unknown tags and reserved fields. These checks run
inside existing jobs. See [Check a schema change](#check-a-schema-change)
for the release policy and the migration exercise.

The [build report](build-evidence.md) tracks the schema, compiler and
emitted code. The suite's `ACTION_SOURCE` covers the input files. The
[room identity](../action/src/online/identity.rs) still includes that
digest, so even a harmless source edit can separate two builds. Deploy a
matching set of peers. Never use byte equality alone to relax admission.
The standalone game checks have no session codecs.

## Check a schema change

The [comparison](../action/tests/frame_schema/compat.rs) runs inside the
existing action suite. It validates both inputs with the build compiler
before checking history. In a Linux pull request run it also reads
the `frames.json` files of `HEAD^1` from the local merge checkout. This
catches edits to a published record even when the proposed change replaces
the reference file too. Windows and offline tests use the same
[release snapshots](../action/tests/frame_schema/evolution.rs) with pinned
SHA-256 digests. No check downloads a schema.

To try a proposal before editing the build input, give the test an absolute
path. Cargo runs the test in the action directory. By default the reference
is the latest snapshot and the candidate is the product schema. Set
`TAKTVALE_SCHEMA_BASE` to compare against another file.

```sh
TAKTVALE_SCHEMA_CANDIDATE="$PWD/proposal.json" \
  cargo test --locked --manifest-path action/Cargo.toml --test frame_schema \
  -- evolution::compare_layouts --exact --nocapture
```

* A published name and version must still identify exactly the same layout.
  Even a free tag added to an existing closed enum would break old readers.
  Whitespace, object key order and declaration order do not matter.
* Append versions above the highest published version of the same name.
  Within a family, keep each field ID, name and encoding tied together.
  The same rule binds names and values inside a particular enum field.
  Omitting a symbol in a later declared version reserves both its number
  and its name permanently. Skipping a version number retires nothing.
* A successful comparison reports the count of additional layouts.
  To publish one, retain all earlier declarations, append a complete
  snapshot and digest to `RELEASES`, and add independent byte vectors
  and a migration test. The product check rejects unrecorded additions.
  Review the meaning of each field separately. A semantic change can
  leave the schema identical.

The regression suite mutates each of the 12 V1 fields by ID, name and
same-width representation and each of the 11 tags by name and value.
It tries each edit both in place and in a new version beside the original.
All 116 cases must compile as valid schemas and fail the history check.
This separates structural compatibility from syntax validation.

### Cross-version exercise

The [trial](../action/tests/frame_schema/trial.rs) generates two sets of
Rust codecs from the frozen V1 schema and a test-only extension. It
compiles the [exchange](../action/tests/frame_schema/exchange.rs) with
the host `rustc` in a temporary directory under Cargo's `OUT_DIR`.
User-supplied comparison files are data only. Both codecs use today's
compiler. Independent V1 byte examples and the following saved inputs
guard against the same mistake in both implementations.

For each game, an explicit version selects the reader. The extension
adds a presence byte and a little-endian `u32`. Upgrading V1 supplies
absence with a zero payload. Explicit zero and a nonzero value both
survive an edit to another field. Unknown versions and tags, extra
bytes and hidden data under an absent flag fail. The old reader
rejects the wider record. Only absence permits lossless downgrade.
A two-order upgrade fails on the retired `Renew` tag and both original
orders still replay through the V1 codecs.

The saved inputs of [Emberford](../action/expedition/tests/published/) and
[Alder Reach](../action/settlement/tests/published/) come from
`c91c028`. Preserve the `save` from
`taktvale --read-only frontier checkpoint 3518 --sample` and the `plan`
from `taktvale --read-only camp compose < action/settlement/content/hearthstead.json`.
From `action`, run `cargo test --locked --workspace --lib published_`.

| V1 replay | Bytes checked before replay | Required result |
| --- | --- | --- |
| Emberford | 3,518 turns × 4 submissions, binding 1 | The full save matches, including the history. |
| Alder Reach | 83 Hearthstead operations | All operations, cursor 83, revision 124, final history tip and state digest match. |

Both hosts verify the same pinned wire digests. Neither game ships V2.
A real upgrade needs its own version selector, semantic checks, rollback
evidence and a separate admission decision.

## Cost of the checked fields

The baseline is the fixed-array implementation at `95a2709`. We used the
pinned Rust toolchain on an i5-13500 running x86-64 Windows and Linux on
the same machine. The following are local comparisons, outside CI.

**Compatibility.** We rebuilt the four submissions at each of 3,518 turns
with binding 1. Both builds and systems produced the same 126,648 bytes
(SHA-256 `2ef40549164700abbd0a4454b86b507e3c1c8ff344dceb76ae458859cd8a724d`).
For settlement we compared the two generated readers on 67,584 single-byte
replacements (11 tags × 24 positions × 256 values) and 8,192 combinations
of tags and reserved bytes. We tried lengths 0 through 512 for both
records. Decoded fields, re-encoded bytes and rejection categories agreed.
The adapters still decide whether a command makes sense in the game.

For the arena we linked the same test program against each Windows
release library. We changed each byte to every possible value in two
requests and four replies. We tried every truncation, with and without
fixing the length if possible, then tested an extra byte after each
frame. Both builds accepted 13,155 of 98,034 cases, wrote the accepted
frames back unchanged and returned `InvalidData` on the rest. We tried
392 output capacities, from zero through one beyond each message.
Short writes preserved the length prefix and the guard bytes outside
the supplied slice. The checked Linux library matched the Windows output.

We ran the unencrypted local protocols on one machine with Windows
clients and either a Windows or Linux host, swapping old and new builds
in both configurations. One expedition client disconnected at turn 901
and rejoined while the other stayed connected. The final saves at
turn 3,518 matched byte for byte.
We restarted the guided settlement host at step 37 and continued to
step 83. All four runs agreed on revision 124 and the contents of all
102 files in the settlement store.
This does not establish room admission across builds or test an external
network.

**Allocation.** We compiled four small Rust wrappers per revision with
`rustc -C opt-level=3 -C codegen-units=1 -C panic=abort --emit=llvm-ir`.
They encoded and decoded one submission and one settlement order, passing
values, slices and fixed arrays. None of the optimized functions on either
target contained a call or an LLVM `alloca` instruction. This is a
code inspection of those wrappers only. The arena still owns vectors
of commands and events. Snapshot buffers and transport costs are separate.

**Timing.** We alternated old and new generated code in one process,
passing inputs and results through `std::hint::black_box`. The expedition
used binding 1, tick 120 and code 31. The settlement used Give with key
(2, 3, 4), recipient 1, item 2 and count 7. Each run discarded four
warm-up batches and took the median of 51 batches of 100,000 calls.
The table shows the median across two series of six runs per platform,
in nanoseconds per operation. Host load varied and reached saturation
during the first series. Both series are included.

| Generated fields, ns | Windows baseline → checked | Linux baseline → checked |
| --- | ---: | ---: |
| 9 B submission, write | 0.93 → 0.92 | 0.81 → 0.80 |
| 9 B submission, read | 0.92 → 0.92 | 1.00 → 1.00 |
| 24 B order, write | 6.56 → 6.62 | 5.94 → 6.01 |
| 24 B order, read | 1.58 → 1.72 | 1.69 → 1.88 |

We also ran the release `measure_wire` example on Windows in two series
of eight pairs. Each pair ran on one logical CPU. We alternated which
revision ran first. After four warm-up batches we took the median of
51 batches of 25,000 calls, then the median across all 16 runs per build.

| Public APIs, ns | Write, baseline → checked | Read, baseline → checked |
| --- | ---: | ---: |
| Expedition input (9 B) | 4.25 → 7.91 | 4.11 → 4.55 |
| Arena input (16 B) | 2.55 → 2.63 | 8.24 → 8.44 |
| Arena commit (189 B) | 37.61 → 37.68 | 422.54 → 430.29 |

The cost depends on the caller. The generated submission writer stayed
within 0.02 ns of the baseline median on each system. The public
`crew::submission` path also validates and packs the game input and
returns an I/O result. It took longer in all 16 pairs. The median of
the paired increases was 3.72 ns per call. For generated settlement
reads the corresponding increases were 0.13 ns on Windows and 0.18 ns
on Linux. We kept the shared checks for consistent failure handling.

The median paired CPU time change for the entire example was −1.25%.
The two series differed in direction (+1.25% and −5.66%). That process
also benchmarks saves and other protocols. These samples establish no
overall speedup or network latency improvement.

## Why start with these records

The handwritten layouts are the compatibility baseline. A shared description
removes duplicate byte positions and keeps tags reviewable. It also adds a
compiler to maintain. Limiting the first projection to fixed records keeps
the code small enough to inspect. The generated operations require no heap
allocation, reflection, graphics API or persistent schema tables. They run
on the CPU beside the command checks. Encoding a few integers needs no GPU
dispatch or background task.

A local comparison at `190f03e` reconstructed one manual submission for
each of four seats over 3,518 confirmed ticks. Binding was fixed at 1 and
ticks started at 0. Control values came from the
[recording alphabet](../action/expedition/src/frontier/journal.rs). These 14,072
bodies exclude TCP, TLS, relay traffic, guidance requests and length prefixes.
The original save does not store the live connection generations.

| Independent body | Total bytes | Mean bytes |
| --- | ---: | ---: |
| Fixed fields | 126,648 | 9.00 |
| MessagePack indexed array | 82,896 | 5.89 |
| MessagePack named map | 336,192 | 23.89 |
| Protobuf, three implicit `uint32` fields | 97,740 | 6.95 |
| FlatBuffers, standalone table | 449,312 | 31.93 |
| Compact JSON | 479,536 | 34.08 |

The comparison used .NET 10.0.16, MessagePack 4.1.2, Google.Protobuf
3.37.1 and Google.FlatBuffers 25.2.10. The FlatBuffers table had no file
identifier or size prefix. The small binding and tick values favor variable
integers. A table per input says little about a mapped range of cooked
assets. These observations establish payload sizes only. Measure CPU time,
allocation, memory residency, full traffic and recovery on identical inputs
before changing defaults.

* [MessagePack-CSharp](https://github.com/Cysharp/MessagePack-CSharp)
  shows the size advantage of indexed arrays in this case. In a separate
  four-field trial an older C# reader accepted the extra value and dropped
  it on rewrite. The three-field Rust tuple reader in `rmp-serde` 1.3.1
  rejected the longer array. Test the actual bindings in both directions.
* [Protobuf field numbers](https://protobuf.dev/programming-guides/proto3/#assigning)
  and [explicit presence](https://protobuf.dev/programming-guides/field_presence/)
  inform the ID and evolution rules. The older binary Protobuf reader
  preserved the extra value in that trial. Implicit zero and absence
  encoded alike. Keep deterministic transcripts on a specified
  [canonical encoding](https://protobuf.dev/programming-guides/serialization-not-canonical/).
* [FlatBuffers verification](https://flatbuffers.dev/languages/rust/) and
  [schema evolution](https://flatbuffers.dev/evolution/) guide the
  cooked range reader. It validates the directory before
  exposing any ranges, supports unaligned slices and keeps a borrowed view
  tied to its storage. The optional settlement cook reuses the V1 body.
* Unreal Engine's [structured archive](https://dev.epicgames.com/documentation/en-us/unreal-engine/API/Runtime/Core/FStructuredArchive)
  separates record structure from formatting. [Iris](https://dev.epicgames.com/documentation/en-us/unreal-engine/introduction-to-iris-in-unreal-engine)
  also separates the simulation from a quantized representation. The
  [observation feed](observation-deltas.md#wire-format) sends per-connection
  changes for two games. Authoritative play retains exact inputs, ordering
  and receipts.
