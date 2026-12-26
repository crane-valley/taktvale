# Shared schemas and generated input codecs

[Engine design](design.md#shared-schemas-and-serialization) · [Roadmap](roadmap.md#serialization-and-replication) · [Online play](online-play.md)

Edit [frames.json](../action/src/schema/frames.json) to describe a fixed
input body. The [action build](../action/build.rs) runs a small
[Rust compiler](../action/src/schema/generate.rs) and writes `frames.rs`
into Cargo's `OUT_DIR`. Both senders and receivers use those private types.
A build needs the existing Serde dependencies and no separate compiler
installation. The game never parses the schema. Keep generated files out
of the source tree.

## What crosses the wire

| Body | Offsets from the first byte | Checks that stay in the adapter |
| --- | --- | --- |
| [Emberford submission](../action/src/frontier/crew.rs), 9 bytes | 0 binding, 4 tick, 8 control | Expected binding and tick, control alphabet, permission to request guidance |
| [Alder Reach operation](../action/src/camp/store/session/wire/input.rs), 24 bytes | 0 tag, 1 metadata, 2 count, 3 zero, 4 player, 8 generation, 12 number, 16 object, 20–23 zero | Legal item, structure, mode and coordinates, valid key and canonical use of each operation's fields |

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
The 56-byte response header, snapshots and the saved world keep their
existing readers.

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
4. Keep independent expected bytes in the [expedition](../action/src/frontier/crew/tests.rs)
   and [settlement](../action/src/camp/store/session/tests.rs) tests.
   Update the [schema tests](../action/tests/frame_schema.rs) for each new
   published mapping. Run the following from the repository root using
   [managed Cargo output](artifact-retention.md).

```sh
cargo test --locked --manifest-path action/Cargo.toml --test frame_schema
cargo test --locked --manifest-path action/Cargo.toml --lib -- frontier::crew camp::store::session
cargo test --locked --manifest-path action/Cargo.toml --features online-play --test online_play
bash tools/check.sh quick
bash tools/check.sh locks --frozen
```

Generation sorts frames by name and version, fields by offset and variants
by value. The tests regenerate after reordering and compare with the exact
build output. They pin version-one IDs and check a second layout alongside
the original. The game tests exercise all 256 control values, all 11 orders,
truncation, extra bytes, unknown tags and reserved fields. These checks run
inside existing jobs. Comparing arbitrary schema revisions and migrating
between them are [later steps](roadmap.md#serialization-and-replication).

The [build report](build-evidence.md) tracks the schema, compiler and
emitted code. The suite's `ACTION_SOURCE` covers the input files. The
[room identity](../action/src/online/identity.rs) still includes that
digest, so even a harmless source edit can separate two builds. Deploy a
matching set of peers. Never use byte equality alone to relax admission.
The standalone game checks have no session codecs.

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
[recording alphabet](../action/src/frontier/journal.rs). These 14,072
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
  [cook](runtime-data.md) experiment. Check offsets, alignment and lifetime
  before exposing borrowed data. Compare with decoding only the needed ranges.
* Unreal Engine's [structured archive](https://dev.epicgames.com/documentation/en-us/unreal-engine/API/Runtime/Core/FStructuredArchive)
  separates record structure from formatting. [Iris](https://dev.epicgames.com/documentation/en-us/unreal-engine/introduction-to-iris-in-unreal-engine)
  also separates the simulation from a quantized representation. Evaluate
  per-connection deltas for replaceable observations while retaining exact
  inputs, ordering and receipts for authoritative play.
