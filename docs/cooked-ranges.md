# Read selected cooked data

[Runtime contract](runtime-data.md) · [Serialization](wire-schema.md) · [Portable game](portable-games.md)

An editor can ask for one four-seat turn in Emberford or one operation
in Alder Reach. A server can extract a campaign without reading its
scene. A client can fetch the scene for a particular campaign. None
of these queries grants admission, resumes a save or commits a turn.

Keep the original TVTRIP01 and TVGAME01 files and their whole-file IDs.
Build a separate TVSPAN01 index **once**, from a fully checked file.
Publish the index ID through the same trusted channel as the product ID.
On a query, verify the index against that independent ID, check its
structure, then verify just the selected range against its entry.
An index read from the same untrusted location without a trusted digest
cannot establish identity.

A successful query says nothing about untouched payload bytes. For example,
an undamaged scene can still be recovered if a separate mission was damaged.
Use the existing full verification before activation. Fail closed on old
or unknown versions. Recovery consists of retrying the selected read from
another copy or using the original complete product. No query updates it.

## Layouts

Numbers are unsigned little-endian. All offsets are byte offsets from
the start of the product. Digests in the index are raw BLAKE3-256.
An ID supplied to a command is 64 lowercase hex digits.

TVSPAN01 starts with an eight-byte magic and the eight-byte product
format. Four u32 fields give the product length, logical input count,
encoding and directory entry count. The final 32 bytes of this 64-byte
header hold the ID verified during indexing. Each 48-byte entry holds
the offset, size, first logical input and logical count as four u32s,
then the digest of exactly that stored range. Ranges cover the product
in order. The first is its prefix. Non-input entries have zero first
input and count.

* TVTRIP01 retains the header, placement and mission as its prefix.
  Encoding 0 stores packed three-byte turns. Encoding 1 stores five-byte
  runs. Select by logical turn even inside a long run.
* TVPLAN01 holds an Alder Reach map followed by the same validated
  24-byte operations used by the [settlement adapter](wire-schema.md).
  Its encoding is 0. Authoring JSON, checkpoints, live traffic and
  installed players retain their existing contracts.
* TVGAME01 has no inputs and encoding 0. Its 80-byte header, common
  TVBOOK01 and opaque client scene form three entries. The scene
  requires the expected **common product ID**. It still needs validation
  by its player before use.

Pages hold 32 stored records except for a possible short final page.
One run can represent multiple logical turns. Alignment
is relative to the start of the table. A packed turn can start at an odd
address. Never cast it to a native Rust struct.

## Optional settlement plan

TVPLAN01 stores the magic, input count (u32), final camp and history
digests (32 bytes each, using the existing simulation algorithms).
Then come the map format and rules (u16 each), content (u32), four
spawn points (two u16 coordinates each), five five-byte recipes
(board, axe, hearth, storehouse, cabin), the source count (u8) and two
zero bytes. This fixed part is 128 bytes. Each 16-byte source contains
the ID (u32), point, item (1 timber, 2 stone, 3 fruit), capacity (u8),
two zero bytes and period (u32). The map accepts at most 96 sources.
The operation table accepts at most 2,048 entries. The complete reader
validates the map, each operation, exact length, state and history.

## Try a lookup

Build the [portable tool](../formats/expedition/README.md#build-and-check-a-journey)
in release mode. Start at the repository root. This PowerShell example
uses a fresh private folder and the default Cargo output directory. Point
`$trip` at the managed release binary if using a separate target.

```powershell
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$trip = "formats/expedition/target/release/taktvale-expedition.exe"
$dir = New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid().ToString('N')))
$e = & $trip cook mission action/examples/emberford.json "$dir/e.tvx" | ConvertFrom-Json
$a = & $trip ranges cook-plan action/tests/frame_schema/published/hearthstead.json "$dir/a.tvplan" | ConvertFrom-Json
& $trip ranges run-plan "$dir/a.tvplan" $a.file_blake3_256
$ei = & $trip ranges index "$dir/e.tvx" $e.file_blake3_256 "$dir/e.tvspan" | ConvertFrom-Json
$ai = & $trip ranges index "$dir/a.tvplan" $a.file_blake3_256 "$dir/a.tvspan" | ConvertFrom-Json
& $trip ranges input "$dir/e.tvx" "$dir/e.tvspan" $ei.index_blake3_256 1729
& $trip ranges input "$dir/a.tvplan" "$dir/a.tvspan" $ai.index_blake3_256 70
```

The receipts above come from the trusted local cook. Keep the expected
index ID with the revision selected by the application. Never derive it
from the file being opened on an untrusted peer. A position is a zero-based
index into recorded inputs, independent of wall clock, world placement or
the duration of an Advance operation. For example, input 70 is the
operation leading to boundary 71. The command reads the index, seeks to
the requested page and reports its offset, length, digest and logical
interval. It reports `whole_product_verified: false` even if the range
happens to contain all the inputs.

For a [portable game](portable-games.md), use the same index command
with the game and its complete file ID. With a trusted index ID in
`$pin`, use either command independently.

```powershell
& $trip ranges book River.tvg River.tvspan $pin "$dir/common.tvb"
& $trip ranges scene River.tvg River.tvspan $pin $expectedBookId "$dir/scene.bin"
```

Use the expected TVBOOK01 **file** ID, distinct from the campaign ID.
The server checks the extracted book with the existing book reader.
The scene command only authenticates and extracts bytes. JSON and
TVVIEW01 remain the player's responsibility. All outputs use the existing
create-new publication protocol. A failed check returns exit 2. Use
`schema` to discover the command arguments.

## Programming contract

`ranges::build` is an offline pass. It runs the corresponding complete
reader, including replay, before it emits a directory. TVGAME01 keeps
the existing ownership split. The reader authenticates both sections and
the book, leaving all scene interpretation to the client.

[Open the directory](../formats/expedition/src/ranges/directory.rs) once
with `Index::open`. It borrows the directory bytes and validates every
entry before use. The maximum directory is 54,112 bytes for 36,000 dense
turns. The maximum plan is 50,816 bytes. Reject unknown encodings, gaps,
overlaps, short middle pages, excessive counts, partial records, and
unclaimed trailing bytes. An empty input table has only its prefix.
For a game, reconstruct the header from the section descriptors and check
its digest so the book and scene identities cannot be silently permuted.

* `index.page(position)` addresses fixed records arithmetically. For runs
  it searches the logical intervals by binary search. A page holds up to
  96 bytes of dense turns, 160 bytes of runs or 768 bytes of orders.
  Check the run lengths and their sum locally. Maximality across page
  boundaries and the global encoding choice belong to the complete pass.
* `page.view(product)` borrows the selected bytes after checking the file
  length and their digest. `page.read(source, scratch)` checks length and
  seek position on one open handle and fills the requested slice with
  [read_exact](https://doc.rust-lang.org/std/io/trait.Read.html#method.read_exact).
  Supply at least `page.span().size()` bytes or use `ranges::MAX_PAGE`.
  Scratch can contain partial data on failure. Only use the returned view.
  Closing the file after a successful read leaves the checked view valid.
* The returned `Inputs` borrows the resident slice or scratch, so no mutable
  reuse can occur through safe Rust while the view remains live. Call
  `get(position)` with an absolute position within that page. Only the
  requested turn or order becomes a typed value. Invalid seat codes,
  operation tags and padding fail the lookup. Repeat verification on
  every new binding. A changed, unused page or a same-size replacement
  with the identical selected bytes can still answer the original query.
* `index.book()` and `index.scene(expected_book_id)` return authenticated
  spans. Allocate only after checking the index. Both support `view` and
  `read`. Neither requires reading the other section or the product header.

The [existing encounter tables](../formats/encounter/README.md) and
[asset range checks](../tools/assets/README.md#verify-selected-byte-ranges)
already address bounded retrieval. Here the caller needs a logical position
inside variable-length runs and independently authenticated sections of
existing products. A detached index keeps old readers and file IDs usable.
A [FlatBuffers table](https://flatbuffers.dev/languages/rust/) would need
a separate schema and conversion for these records. File-backed
[mapping](https://docs.rs/memmap2/latest/memmap2/struct.MmapOptions.html#safety)
would require controlling external mutation and lifetime. Borrowed Rust
slices and ordinary seeks fit these small local files without unsafe code
or a new dependency. Compare larger pages, mapping or asynchronous reads
separately for streaming workloads.

## Cost of a single lookup

Run the [release example](../formats/expedition/examples/range_cost.rs)
with the files and trusted receipts from the lookup example.

```powershell
cargo run --release --locked --manifest-path formats/expedition/Cargo.toml --example range_cost -- "$dir/e.tvx" $e.file_blake3_256 "$dir/e.tvspan" $ei.index_blake3_256 1729
cargo run --release --locked --manifest-path formats/expedition/Cargo.toml --example range_cost -- "$dir/a.tvplan" $a.file_blake3_256 "$dir/a.tvspan" $ai.index_blake3_256 70
```

These are warm wall times in microseconds on one Core i5-13500 PC,
using native Windows x64 and a Linux x64 guest with its own filesystem.
Ranges show the two run medians. Run order was Windows, Linux, Linux,
Windows. Each run warms both orders and alternates them for 16 measured
rounds. Every lookup must equal the original full reader's result. File
handles stay open. The directory, whole-file and page read buffers are
preallocated. Cook, directory creation and process startup are excluded.

| Game and OS | Full file and replay | Read index and page | Reuse index, read page | Reuse index, read all |
| --- | ---: | ---: | ---: | ---: |
| Emberford, Windows | 12,720–14,162 | 5.291–5.506 | 2.306–2.338 | 2.406–2.525 |
| Emberford, Linux | 12,614–13,074 | 1.682–1.699 | 0.580–0.585 | 0.615–0.640 |
| Alder Reach, Windows | 62.378–62.737 | 5.193–5.194 | 2.599–2.601 | 2.643–2.668 |
| Alder Reach, Linux | 58.847–65.324 | 1.505–1.666 | 0.824–0.915 | 0.834–0.964 |

Only the first column verifies the whole product and reconstructs state
and history. The last two do identical page verification and decoding.
On these small, warm files their difference is small. Reading the index
again costs more than reading all the payload with an index already
available. Reuse the index for multiple queries. No cold storage,
startup, physical disk traffic or network speedup is established.

| Query | Product bytes | Index bytes | Selected bytes | Expanded input array bytes |
| --- | ---: | ---: | ---: | ---: |
| Emberford, index 1,729 (3,518 turns) | 2,739 | 592 | 160 | 70,360 |
| Alder Reach, index 70 (83 orders) | 2,632 | 256 | 456 | 1,660 |

The first query reads 752 or 712 bytes including the index. Subsequent
queries need only the selected bytes when the index stays resident.
The expanded column measures just the example's typed array. With the
whole product resident, checking and looking up a page took 221–239 ns
for Emberford and 460–549 ns for Alder Reach. An already decoded array
took about 2–3 ns per lookup. Keep that option for repeated random access
after a full load. None of these array sizes measures peak process memory.

The Reedglass Run used a 208-byte index for either TVGAME01 product.
The existing player built an 8,751-byte game with an editable scene and
a 4,678-byte game with a cooked scene. In both, the common 3,829 bytes
matched complete extraction. The respective 4,842 and 769 client bytes
also matched the original inputs.

## Verification and rollback

```sh
cargo test --locked --manifest-path formats/expedition/Cargo.toml --all-targets
```

The [page tests](../formats/expedition/tests/ranges.rs) run every input
from the published Emberford and Hearthstead fixtures. They use misaligned
slices and a reader that checks the seek and byte count, interrupts once,
then returns short chunks. They compare inputs, final states and histories,
reject rehashed invalid data and exercise recovery with a clean copy.
[CLI tests](../formats/expedition/tests/range_cli.rs) also cover a missing
source, a damaged product and existing destinations. The
[project workflow](project-workflow.md) checks the edited games and undo.

Keep using `run` and `book part` with the original file IDs for complete
verification. Dropping the optional index leaves both legacy products
unchanged. Keep the editable Alder Reach plan or brief for an older player.
TVPLAN01 pins the V1 settlement operation layout. A new incompatible body,
page geometry or meaning needs a new format and its own migration checks.
The session's existing wire bytes do not change. Exposing its codec changes
the action source fingerprint, so services that pin that fingerprint
still require matching builds.
