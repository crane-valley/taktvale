# Compress a release without losing verified range reads

Use independent 64 KiB pages for products that benefit from compression.
Keep the raw format for latency-sensitive data or readers without the codec.
Group boundaries still control [file updates](release-updates.md).

## Enable it

1. Add `compression` and `protection` to the player's `taktvale-pack`
   dependency. Build the release tool with `release`. Both use the pinned
   native library and need a C toolchain. Include the [license texts](../THIRD_PARTY_NOTICES.md)
   for the actual build in the approved notices.
2. In the trusted [release plan](release-updates.md#publish) set
   `"compression": "paged"`. The tool checks the target library features
   in [Cargo build messages](https://doc.rust-lang.org/cargo/reference/external-tools.html#json-messages)
   before reading publishing keys. A host build dependency alone is
   insufficient. This check cannot prove the executable calls the reader.
   Rehearse the exact player and loader before distribution. Upgrade
   readers before sending paged content to an existing installation.
3. Inspect `paged`, `sealed` and `reused` in the receipt. An unchanged group
   keeps its existing bytes even when first enabling compression. Start
   without a previous installation to repack everything. Omitting the
   option or selecting `"none"` requires raw packs and replaces paged
   groups. Old players reject the new magic. Never infer support from
   a successful inspection by the publisher alone.

The [writer](../formats/pack/src/build.rs) compresses each page
independently at level 1, keeping raw bytes whenever a frame would be
as large or larger. It compares the complete candidate against the raw
file, including all directory bytes. If the candidate does not shrink,
discard it and write a fresh raw file. Reserve temporary space for the
candidate and time for a second pass over the cook store in this case.
[Planned group sizes](asset-grouping.md) remain a safe upper bound.

Compression precedes signing and encryption. The seal, key policy,
catalog and update formats are unchanged. A one-byte edit can leave
the other encoded pages identical, yet move later offsets and change
the index. A changed encrypted group gets a fresh seal, so the file
update still replaces the entire group. Use [delivery observations](delivery-measurements.md)
to measure a distribution service.

## TVPACK02 contract

Start from the [raw contract](../formats/pack/README.md#file-contract).
Preserve row fields, dependency order, logical offsets, product lengths
and product digests. Enforce the same 4 GiB ceiling on logically aligned
products. Use unsigned little-endian integers.

- Split each product from its own byte zero into consecutive pages of
  65,536 bytes with a possibly shorter final page. Concatenate their
  stored bytes in row order without alignment or gaps.
- Append the rows and dependency links, then one 68-byte record per
  page, including single-page products. Store a nonzero 32-bit byte
  length, the 32-byte BLAKE3 digest of those stored bytes and the
  32-byte BLAKE3 digest of the decoded page. The physical offset is
  the sum of preceding stored lengths.
- Use the 32-byte footer with magic `TVPACK02`, target, product count,
  edge count, page record count and 64-bit stored payload length.
  Pin BLAKE3 over rows through footer. Bound the directory before
  allocation, verify its pin, require exact coverage and reject a
  file as large as the corresponding raw layout.
- A stored length equal to the decoded length means raw. Reject any
  larger value. A shorter page must be one [Zstandard frame](https://www.rfc-editor.org/rfc/rfc8878.html#section-3.1.1)
  with a single segment, no dictionary ID and an exact content size.
  Verify the stored digest before decoding. Reject skipped, concatenated
  or trailing data and verify the decoded digest before exposing bytes.
- A window touches only intersecting inner pages. Full loads also check
  product digests. Full verification rereads the directory and checks
  EOF. Mod limits apply to the physical file and equivalent raw pack.
  Each layer can be raw or paged independently.

Budget decoded bytes for batches and windows. `stored_bytes` counts
encoded input to the pack reader, excluding directory reads, outer
authentication and buffering. Reserve a 64 KiB input buffer and a
decoder context per paged layer, plus the directory and retained
batches. The outer encrypted stream reads whole authentication pages.
A paged batch uses one input read per page. Neighboring raw products
can still share a read.

## Reproduce the decision

Run from the pack crate in a managed build directory, with one build job.

```sh
cargo run --release --locked --features build,compression --example page_cost
cargo run --release --locked --features build,compression --example page_cost -- --layout
```

The [comparison](../formats/pack/examples/page_cost.rs) uses the public
mission and scene files as two products, then 1 MiB of repeated structured
records and 1 MiB of deterministic noise. It checks every decode and
changes one byte on the middle page. Each method must preserve all other
frames. The first command reports payload bytes and timings, the second
runs the production writer, full verifier, batch and one-byte window.

| Input | Raw payload | DEFLATE 1 | Zstandard 1 | Raw pack | Selected pack | Window input / decoded |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Mission and scene | 1,887 | 764 | 807 | 2,080 | 1,103 | 351 / 567 |
| Records | 1,048,576 | 156,044 | 46,686 | 1,049,184 | 47,870 | 7,017 / 65,536 |
| Noise | 1,048,576 | 1,048,576 | 1,048,576 | 1,049,184 | 1,049,184 | 65,536 / 65,536 |

The comparison reuses encoder and decoder state with independent
resets and one output copy per page. It rotates order and takes the
median of seven measurements after a warm-up. Decode includes a byte
comparison. No disk, seal, product hash or transport is timed here.
The JSON files in the measurement use their repository bytes. The
[protected rehearsal](protected-crossing.md) cooks a compact scene
and keeps each product in a separate group.

Representative records run, in microseconds for the full 1 MiB input
and a single warm middle page. Times include the comparison described
above. Payload sizes in the first table agreed on both systems.

| Method | Windows encode / decode / one page | Linux encode / decode / one page |
| --- | ---: | ---: |
| Raw | 388.1 / 88.5 / 3.8 | 457.1 / 111.5 / 3.3 |
| DEFLATE | 1957.9 / 1261.6 / 81.4 | 2771.4 / 1880.2 / 122.5 |
| Zstandard | 1693.3 / 865.7 / 49.6 | 1852.1 / 855.0 / 44.0 |

[DEFLATE](https://www.rfc-editor.org/rfc/rfc1951.html) via
[miniz_oxide](https://docs.rs/miniz_oxide/latest/miniz_oxide/) is a
portable alternative and wins on byte count for the small JSON pair.
The selected [binding](https://docs.rs/zstd-safe/latest/zstd_safe/)
reuses the native dependency already in the [mesh codec](mesh-compression.md)
and reduced the records further. A custom codec would add a decoder
and validation surface. Whole-stream compression would couple distant
reads. Retain raw storage as the default. Check the actual game mix,
memory, binary size and cold read latency before opting in. This CPU
comparison establishes no GPU, network or device-wide advantage.

## Local protected update

Two local builds of Timber Crossing on each target used the same
public inputs, the same camera edit and fresh test keys. The raw
baseline predates the paged reader. The second build links the codec
and includes the revised notices. Each update reuses the player and
two groups from its own baseline, replaces group 2 and the catalog,
and resumes the same save through tick 180.

| Target | Raw installation | Paged installation | Raw update | Paged update |
| --- | ---: | ---: | ---: | ---: |
| Windows x64 | 3,836,717 | 4,182,504 | 1,116 | 1,049 |
| Linux x64 | 2,378,770 | 2,530,448 | 1,116 | 1,049 |

All values are local file bytes. These small assets save 67 bytes on
the update while the complete installation grows. The comparison
includes changes to the executable and notices. It does not isolate
the cost of the decoder or measure a migration between formats.
No upload or client download took place.
