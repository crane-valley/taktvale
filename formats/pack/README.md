# Ship cooked data and load it by ID

[Reader](src/lib.rs) · [Staging tool](../../tools/assets/src/pack.rs) · [Example client](../../tests/consumer/src/models.rs) · [Runtime contract](../../docs/runtime-data.md)

Use a TVPACK01 file when several cooked products need to travel together.
For smaller files with verified windows, opt in to
[TVPACK02](../../docs/pack-compression.md).
A game selects a target and pins the small binary directory separately.
A request names product IDs. The reader resolves dependencies, groups
adjacent reads and returns verified bytes in dependency order. Existing
loose files, editable kits and product codecs retain their own contracts.

For [publisher verification, optional encryption and a separate mod authority](../../docs/release-protection.md),
enable `protection` and use `release::Release`. For [incremental releases](../../docs/release-updates.md),
open each group through `release::Catalog`. Choose this at the game
boundary and keep the same cooked inputs. The plain reader below stays
available to games that manage their own trust policy.

## Build a release

1. Cook and validate the individual products. Keep a separate object
   store for release candidates. Register the **cooked outputs** with
   [the asset tool](../../tools/assets/README.md). Registration alone
   checks bytes, not suitability for release.
2. Author a version 1 packing list. Assign stable nonzero 32-bit numbers
   for target, product ID, type (`kind`) and schema version. Choose the
   target for the whole file, for example one for portable rules and
   another for device-specific resources. Bind it to a single cook
   configuration. Reuse IDs when updating contents. List every dependency
   explicitly. Never renumber products by sorting filenames. The JSON
   input limit is 4 MiB. Use compact JSON for large lists.
3. Run `build-pack` to a **new file in a private staging directory**. The
   tool reads only listed objects from the store, verifies each source
   against its exact identity, writes a temporary file and reads the
   complete result back through the loader. A hard link publishes the
   checked file without replacing an existing name. Use an existing local
   directory outside the store, a filesystem supporting hard links and a
   trusted writer. Use absolute paths for every command. An interrupted
   process can leave a pending file. If staging cleanup or directory sync
   fails after linking, the error reports the published index digest.
   Inspect the destination before retrying.
4. Keep the returned `index_blake3_256` and target in a trusted release
   reference, such as a constant in the separately distributed game build.
   Test the staged bytes with `check-pack` and the product's own reader.
   Ship the runtime, required notices and selected packs. Retain the
   packing list, symbols and source associations privately. Switch the
   runtime and its references as one revision. Keep the previous revision
   until no player or save needs it.

The following PowerShell uses the two public products from the
[cooked ranges exercise](../../docs/cooked-ranges.md#try-a-lookup).
Set `$trip` to the expedition tool, `$assets` to the asset tool and
`$work` to a new private directory on local storage. Run from the checkout.

```powershell
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$store = (New-Item -ItemType Directory -Path "$work/cooked").FullName
$dist = (New-Item -ItemType Directory -Path "$work/dist").FullName
& $trip cook mission action/examples/emberford.json "$work/e.tvx"
& $trip ranges cook-plan action/tests/frame_schema/published/hearthstead.json "$work/h.tvplan"
$e = (& $assets register $store "$work/e.tvx" | ConvertFrom-Json).source
$h = (& $assets register $store "$work/h.tvplan" | ConvertFrom-Json).source
$list = @{
    version = 1
    target = 1
    products = @(
        @{ id = 10; kind = 1; version = 1; cooked = $e; dependencies = @() }
        @{ id = 20; kind = 2; version = 1; cooked = $h; dependencies = @() }
    )
}
$list | ConvertTo-Json -Compress -Depth 8 | Set-Content -Encoding utf8NoBOM "$work/list.json"
$file = "$dist/route.tvpack"
$result = & $assets build-pack $store "$work/list.json" $file | ConvertFrom-Json
$pin = $result.index_blake3_256
& $assets check-pack $file $pin 1
& $assets load-pack $file $pin 1 2750 10
& $assets load-pack $file $pin 1 5500 20 10
& $assets window-pack $file $pin 1 2750 20 0 8
```

`load-pack FILE PIN TARGET BUDGET [--mod FILE PIN] ID...` reports the
products in load order, their identities, batch bytes and contiguous
read count. `window-pack FILE PIN TARGET BUDGET ID OFFSET LENGTH`
reports the digest of the exact requested slice and the number of bytes
read to verify it. Both commands leave `full_verified` false. Budgets
are bytes, up to 256 MiB for the CLI. The CLI separately caps an entire
mod file at 256 MiB. Batch counters exclude reading the index and the
separate full mod check. Check the process exit code
and `ok` before using the JSON. The tool never scans a source tree or
extracts files by names supplied in an archive.

## Use the reader

Depend on `taktvale-pack` from this directory with default features.
It requires only `anyhow` and `blake3` directly. Enable the separate
`build` feature for tools writing a pack to an empty staging stream.
Add `compression` to read either format. With both features,
`build::try_write_paged` yields a pin only when the file shrinks.
Discard its entire output on error or `None`. On `None`, call
`build::write` on a fresh stream to get the raw pack.
The [external test client](../../docs/external-consumer.md) enables it
to generate its own synthetic inputs.

```rust
use anyhow::{Result, ensure};
use std::fs::File;
use taktvale_pack::{Hash, Pack};

fn load_mission(file: File, trusted_index: Hash) -> Result<taktvale_pack::Batch> {
    let pack = Pack::open(file, trusted_index, 1)?;
    let mut worker = pack.worker(8 << 20)?;
    worker.request(&[10])?;
    let batch = worker.wait()?;
    for (product, bytes) in batch.iter() {
        ensure!((product.id, product.kind, product.version) == (10, 1, 1));
        ensure!(bytes.starts_with(b"TVTRIP01"));
    }
    Ok(batch)
}
```

Keep a worker between requests. Use `poll` once per update or `wait` at
a loading boundary. `poll` returns `None` when idle or waiting. Use
`is_pending` to distinguish them. `wait` requires an outstanding request.
A second request before pickup fails immediately. Dropping the worker
waits for its current I/O. The worker keeps the same revision and overlay
for its lifetime. The caller owns completed batches. Gate their use by
revision, cancel obsolete work in the game and keep backing memory alive
through the last user. Check every returned kind and version and run
the full product decoder before activating a revision. A magic check as
above only identifies the candidate.

For a caller-owned scheduler use `plan` to inspect demand and `load`
for blocking I/O. Duplicate roots and shared dependencies are read once.
The loader rejects a request exceeding its staging budget before reading
payloads. One contiguous run can include alignment bytes between adjacent
requested products. The returned slices omit them. Counts describe logical
reads. A stream implementation can make several system calls per run.
Budget the index, returned batches, decoding and GPU resources separately.
For paged data a read covers one independently verified page.
`Plan::bytes` and `Window::read_bytes` bound the decoded staging buffer.
Their `stored_bytes` methods count input bytes before any outer seal.

`window(id, offset, length, budget)` checks a nonempty product-relative
range. It reads only the intersecting verification pages, including their
edges. The last page ends at the product boundary. A small product uses
its full digest. No dependencies are loaded. Corruption elsewhere may
remain undetected until a full `verify`. Keep using the product-specific
[range rules](../../docs/cooked-ranges.md) for semantic lookups.

## Mod policy and release boundaries

A game can omit mod support entirely. Every product defaults to
`replaceable: false`. To allow a data mod, set `"replaceable": true`
only on selected leaves, such as a color table without dependencies.
Build a separate pack with the same target and only the approved IDs.
The replacements must match the base kinds and schema versions, have
empty dependency lists and leave `replaceable` false. They can change
size. The game supplies its own byte limit and the expected mod index
to `mount_mod`. No directory search, native plugin, script execution or
executable patching is provided. Do not dispatch executable content or
security-sensitive rules through a mod slot.

Mounting checks the entire overlay before installing it. Invalid mounts
keep the previous layer selected. Loading rechecks selected bytes and
reports corrupted replacements without silently falling back. Use
`unmount_mod` for an explicit return to the base layer. Decode and check
the proposed revision in isolation before replacing live state. Apply
application limits to expansion, nesting, references, scriptability and
GPU uploads even when the pack passes every check. Record both pins for
replays that depend on mods.

A digest obtained beside untrusted data can detect accidental corruption.
It cannot identify the publisher. Validate release and mod authorization
through an independent trust channel. The container includes no paths,
UUIDs from the source graph, timestamps, editor recipes or symbol maps
in its directory. It copies each selected payload verbatim. Strip private
metadata in the product cooker and audit the release allowlist. Keep
editable kits separate and keep debug symbols available for private crash
diagnosis. Check [Cargo's profile options](https://doc.rust-lang.org/cargo/reference/profiles.html)
and verify the actual staged binaries on each target.

TVPACK01 provides integrity under a trusted pin. It does not encrypt data,
sign a build, conceal program logic or prevent extraction from a running
game. A mod policy controls the supported loader. It cannot prevent a
user from replacing their executable.

An [expansion or language pack](../../docs/optional-content.md) is a separate
data catalog. Open it against an authenticated base with `AddonCatalog::open`.
Use `open_group` on that catalog for partial reads and keep its product
namespace separate. The game owns entitlement and activation decisions.

## File contract

This section specifies TVPACK01. All integers are unsigned little endian.
This representation stores raw bytes.
An offset is relative to the start of this file. No compression flags,
native struct dumps or implicit conversions are permitted.

1. Write a nonempty product at offset zero, then the rest in dependency
   order, each followed by zeroes up to the next multiple of 64 bytes.
   Include the last product's padding. The total data area is at most
   4 GiB. Break up larger revisions by feature.
2. Append the rows, edge array, page digest array and 32-byte footer.
   The expected pin is BLAKE3-256 over this entire suffix. The loader
   bounds all counts and checks the exact file size before allocating
   the directory. It verifies the pin before interpreting any rows.
3. Validate the complete payload, every verification page and all
   padding on publication. Check full coverage and the exact end again
   with `verify`. Treat the file as immutable while in use.

| Row offset | Field |
| ---: | --- |
| 0, 4, 8 | Product ID, kind and version (three u32 values) |
| 12, 14 | Direct dependency count and flags (two u16 values). Only flag 1 allows a data replacement |
| 16, 24 | Offset and unpadded byte count (two u64 values) |
| 32 | 32-byte BLAKE3 digest of the exact unpadded product |

The writer selects the smallest ready ID at each step. Rows have unique
IDs and cover the data area exactly once. In row order, append the
zero-based u32 indices of each row's direct dependencies in strictly
increasing order. Each must precede its user. Products longer than
65,536 bytes contribute one 32-byte BLAKE3 digest per 65,536-byte page,
in order, with a short final page when needed. All other products reuse
their row digest. The footer consists of `TVPACK01`, target, row count,
edge count and page digest count (four u32 values), then the u64 padded
data length. There are 1 to 4,096 rows and at most 64 dependencies per
row. Unknown flags, dangling edges, repeated dependencies, cycles,
unexpected gaps, overlaps and trailing bytes are errors.

## Measurements and trade-offs

In the example above, separate Windows x64 and Linux x64 builds produced
identical 2,739-byte TVTRIP01 and 2,632-byte TVPLAN01 files and a
byte-identical 5,600-byte pack. Its index was 160 bytes. The pin was
`cc90febd0a745a010f4087d56214398f8046445de6377af2428cafb46b86492d`.
Reading either ID requested exactly its payload size. Reading both
used one 5,384-byte run with 13 alignment bytes between the products.

For a synthetic paging check, use target 1, a 32 MiB zero-filled
product (ID 1, kind 3) and the same plan (ID 2, kind 2), both version 1
with no dependencies. Change byte 17,825,929 of the first product from
zero to one (offsets start at zero), register it again and rebuild.
The pack remained 33,573,664 bytes with a 16,544-byte index. Comparing
the files found 65 changed bytes in two 1 MiB regions, one payload
byte and two digest fields. A 32-byte window starting at 17,825,920
read 65,536 bytes and matched the updated source range. Two bytes at offset
65,535 required 131,072 bytes. A budget one byte smaller failed.
These are byte counts. No Steam download size or latency is inferred.

[Zen Loader](https://dev.epicgames.com/documentation/en-us/unreal-engine/zen-loader-in-unreal-engine)
motivates preparing the graph offline and grouping reads. One file
with a trailing directory keeps publication local and avoids shifting
the first payload when the directory grows. The portable seek reader
uses no platform-specific mapping or device queue. A loose object store
remains useful for editing and incremental cooks. Keep the existing
[range index](../../docs/cooked-ranges.md) for fine semantic lookups.
Small products pay for a row and alignment. Growing through a 64-byte
boundary or changing the graph can still move later products. Follow
[SteamPipe guidance](https://partner.steamgames.com/doc/sdk/uploading)
on stable ordering and packs grouped by feature. Measure actual patches,
cold reads, decoder costs and live memory before making compression,
encryption or a platform I/O backend the default for a game.
