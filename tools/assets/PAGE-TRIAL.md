# Independent page compression trial

Run this CPU experiment from `tools/assets`. It measures one binary page
of 1 byte to 8 MiB from standard input. Select a block size of 4096,
16384 or 65536 bytes.

```sh
for size in 4096 16384 65536; do
  cargo run --locked --release --example page_trial -- "$size" < page.bin
done
```

Use a binary pipe or redirection. For a local copy of the forest pack,
the following command reads the mesh range in the
[example layout](examples/fir-creek-ranges.json) with GNU dd.

```sh
dd status=none if="$SOURCE" bs=65536 iflag=skip_bytes,count_bytes \
  skip=181640824 count=909396 |
  cargo run --locked --release --example page_trial -- 16384
```

Check `decoded.bytes` and `decoded.blake3` against a trusted manifest
before comparing runs. The tool has no access to the manifest or
surrounding file. It prints a single JSON object and writes no files.
Errors return a nonzero exit status and `"status": "error"`.

## Method

A block predicts each byte from the byte 1, 2, 3, 4, 6, 8, 12, 16,
24, 32 or 36 positions earlier in that block. Offsets before the start
predict zero. The last choice covers the
[packed forest vertex](https://github.com/crane-valley/taktvale/blob/dad65e3/viewer/src/forest_pack.rs) stride.

The encoder folds signed differences modulo 256 into unsigned residuals,
mapping 0, -1, 1, -2 to 0, 1, 2, 3. For each lag it counts residuals
and compares exact byte costs for Rice parameters from 0 to 6. A quotient
below 12 uses that many one bits, a zero and the low parameter-sized
bits. Otherwise twelve ones precede the full eight-bit residual. This
bounds a code at 20 bits. The final byte has zero padding. Ties favor
stored bytes, then the smaller lag, then the smaller Rice parameter.

All integers are little-endian and bits fill each byte from the least
significant bit. The layout is local to this experiment.

| Component | Contents |
| --- | --- |
| Page header | Four bytes `PGT1`, block size and decoded page size as u32 |
| Index | One absolute u32 byte offset per block and a final end offset |
| Block record | One lag byte (0 for stored), one parameter byte (0 for stored), decoded length minus one as u16, then the payload |

An indexed block uses two adjacent offsets and no earlier decoded data.
The overhead for *n* blocks is `16 + 8n` bytes. Even a page with smaller
coded payloads can grow overall. The command compares against a plain raw
page without an index.

## Reading the report

`decoded` and `encoded` contain byte counts and BLAKE3 digests.
`blocks` gives the total and stored and coded counts. `predictors`
counts each selected lag and parameter pair. `accounting` separates
stored and coded payloads, the raw bytes represented by the latter,
and all headers and index bytes. A negative `encoded_minus_raw_bytes`
indicates a net saving. `roundtrip_verified` confirms that every block
decoded independently in reverse order and matched the input.

The Rust tests include a fixed record with signed wraparound and escapes,
damaged input, isolated blocks, and maximum block sizes. Run
`cargo test --locked --example page_trial` to include the example tests.

## Local comparison

The four selected spans match the [recorded range manifest](../../docs/virtual-assets.md#local-range-checks).
The trial checked those spans independently. The raw range contract, the
pack and the renderer are unchanged.

All totals include a serialized header, index and block records. Raw
bytes are the original size. The Rust example produces the Rice column.
The two Zstandard columns are separate offline reference measurements.
Each block was decoded in reverse index order and checked byte-for-byte.

| Range | Block bytes | Raw bytes | Rice | Zstandard | Filtered Zstandard | Overhead in each total |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Color mip 5 | 4,096 | 4,096 | 4,096 | 3,140 | 3,140 | 24 |
| Normal mip 5 | 4,096 | 4,096 | 4,100 | 3,285 | 3,285 | 24 |
| Surface mip 5 | 4,096 | 4,096 | 3,770 | 1,791 | 1,681 | 24 |
| Mesh LOD 1 | 4,096 | 909,396 | 732,506 | 452,026 | 371,961 | 1,800 |
| Mesh LOD 1 | 16,384 | 909,396 | 743,574 | 434,322 | 333,436 | 464 |
| Mesh LOD 1 | 65,536 | 909,396 | 764,835 | 434,901 | 321,864 | 128 |

The 36-byte lag reduced the 4,096-byte block mesh result from 776,971
to 732,506 bytes. The Rice output digests, decoded digests and size
reports matched on Windows x64 and Linux x64 across all six rows.

### Reproducing the reference

The reference used Windows x64 and the .NET 11 `ZstandardStream` API
with `Quality = 3` and other options at their defaults. It is external
to the Rust tool and adds no runtime dependency. Use one independent
frame per block, one write of the entire block, and dispose the stream
to finish each frame.

Use the same index and length fields as above with magic `PZT1`.
The block header starts with a selector byte and a reserved zero byte,
followed by the decoded length minus one. Select the shortest actual
payload, breaking ties in the order below.

| Selector | Input |
| --- | --- |
| 0 | Raw bytes, no frame |
| 1 | Original bytes in a frame |
| 2, 3, 4 | Group bytes by position modulo 4, 16 or 36, then compress |
| 5, 6, 7 | Group as above, then take byte differences within each group before compression |

The plain reference tries selectors 0 and 1. The filtered reference
tries all eight. For a stride `s`, emit the bytes at offsets `j`,
`j + s`, `j + 2s` and so on below the block length, for each `j` from
0 through `s - 1`. Do not pad a partial group. With differencing,
keep the first byte of each group and subtract the previous original
byte modulo 256 from each subsequent byte. Invert by adding modulo 256
and scattering back to the original offsets. All state resets per block.

For the 65,536-byte mesh case, two blocks selected stride 4 with
differencing and twelve selected stride 36 with differencing. The
filtered frames occupied 321,736 bytes plus 128 bytes of metadata.
Both color and normal mips favored the unfiltered frame.

### Additional meshes

Use the same TVF as above. Its index SHA-256, as stored in the TVF footer,
was `b237561523f721c710bda2a4491b82d4dacde587ceb08708d4a78d0f98e175cf`.
Select every model ending in `-0` except `fir-0`. Take level 1 if present
and level 0 otherwise. Verify each region digest before measuring.
At a fixed 65,536 bytes per block, these 18 additional pages contained
6,323,292 raw bytes across 106 blocks. Plain frames with indexes totaled
3,726,549 bytes. Filtered frames with indexes totaled 3,004,666 bytes,
a 19.37% reduction. Both totals include 1,136 metadata bytes. All 18
pages shrank relative to the plain frames. All came from one pack.

### Choosing one filter before compression

For each mesh block, sum the bytes overlapping vertex records according
to the ordered [mesh groups](https://github.com/crane-valley/taktvale/blob/dad65e3/viewer/src/forest_pack.rs). Each group
contains `36 * vertices` vertex bytes followed by `4 * indices` index
bytes. Choose selector 7 if vertex bytes occupy at least half the actual
block length and selector 5 otherwise. Try that frame once and keep
the raw block if it is no larger. Decode using only the stored selector.

The [mesh filter example](examples/mesh_filter.rs) reproduces the
one-candidate transform. From `tools/assets`, pass the ordered
`VERTICES:INDICES` counts for up to 16 groups and the exact binary page
(up to 8 MiB) on standard input. For the original fir mesh, run

```sh
dd status=none if="$SOURCE" bs=65536 iflag=skip_bytes,count_bytes \
  skip=181640824 count=909396 |
  cargo run --locked --example mesh_filter -- 3874:14517 1998:9144 536:1872 13728:20592
```

The JSON report includes the input and filtered BLAKE3 digests, a
selector per block, and the result of decoding in reverse order. Check
the input digest against the trusted range manifest. The example checks
the layout length and reversibility. It cannot establish that the group
counts match a particular mesh or validate its indices.

For external compression experiments, put `--emit` before the first group
and redirect standard output. This writes the verified intermediate
stream as one selector byte followed by up to 65,536 filtered bytes per
block. All blocks except the last are full. Remove each selector before
compressing its block and store it in the block header. Binary mode
reports errors on standard error. Neither mode runs a compressor.

On the fir example, the 909,396 input bytes produced 909,410 bytes
with fourteen selectors and a filtered BLAKE3-256 digest of
`b2699edb28954f08e63316a9718ff6b411c5991437bb2e632d7dde7b5e326eae`.
The Windows and Linux emitters matched the independent reference on
all 120 blocks across the original fir and 18 additional meshes.

For the additional 18 meshes this rule picked stride 36 for 64 blocks
and stride 4 for 42 blocks. All frames decoded exactly. The total was
3,030,684 bytes, 18.67% below the plain reference and 0.87% above
trying all seven frames. It took 106 frame encodes instead of 742.
The original fir mesh took 324,989 bytes at 65,536 bytes per block.
These are byte and call counts. Elapsed time was not measured.

## Decision

Keep the Rice predictor as a baseline. Test single-pass layout selection
first on independent packs. A learned predictor needs to include model
bytes, tables and restart state in the same budget. A shared model also
needs an explicit identity and a cold-cache measurement.

These measurements cover size and exact reconstruction only. They do
not establish throughput, peak memory, storage alignment, cache behavior
or frame-time impact. Structural checks cannot detect every changed byte.
Verify integrity against an independently trusted digest before reuse.
