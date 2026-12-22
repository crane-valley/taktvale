# Compressed mesh pages

Keep raw `TVFIR001` as the default for local iteration. A separate
`TVFIR002` pack can reduce transfer and storage for mesh-heavy content.
Old readers reject its new footer. Both formats use the same vertex and
index layout. Neither changes the simulation, replay or network protocol.

## Make and use a pack

Use the [pinned Rust toolchain](development.md) and a native C compiler
for the bundled Zstandard build. Run from the repository root with a
[verified local library](forest-pack.md). Pick an unused destination.

```sh
cargo run --release --locked --manifest-path tools/forest-compat/Cargo.toml -- compress "$HOME/fir-creek.tvf" "$HOME/fir-creek-mesh.tvf"
cargo run --release --locked --manifest-path tools/forest-compat/Cargo.toml -- cpu "$HOME/fir-creek-mesh.tvf"
```

The first command reads ranges from the original, verifies the result
and prints both directory hashes and the byte counts. The second checks
the CPU reference probes. Neither needs graphics hardware. A failed
conversion can leave an incomplete output. Use a new path for each retry.

To cook directly from a source cache, use `cook-compressed CACHE NEW_PACK`
in place of `cook` in the [packer instructions](forest-pack.md#prepare-the-pack).
The packer also accepts `compress PACK NEW_PACK`. Both read paths accept
either version. Supply the new file in place of the old one to the
[Windows player](fir-creek.md) or the [native kit builder](direct-forest.md).
The kit builder checks the full file against the two
[release pins](forest-pack.md#local-checks). It records the actual pin
in `kit.json`. Keep captures and caches keyed by the corresponding
directory digest.

## Compatibility contract

Materials and environments stay raw. Region start, length and SHA-256
always describe the bytes on disk. A version 2 mesh page with a
`decoded_digest` also records the SHA-256 of its complete original
geometry. Without this field the page is raw. Group counts determine the
decoded size and the existing 64 MiB per-page limit still applies.
Use decoded bytes when budgeting resident geometry. Check the directory,
stored bytes, decoded bytes and draw ranges before submitting geometry.
The checksums detect corruption. Distribution must authenticate a pack
separately.

### Block layout

All integers are little-endian. A compressed page starts with `PZT1`,
the constant 65,536 and the decoded byte count as two u32 values. For
*n* blocks, store *n + 1* absolute u32 offsets from the start of the
page. The first points just past the index. The last equals the stored
length. A record holds one selector byte, one reserved zero byte, the
decoded length minus one as a u16, then the payload. Only the last
block may be short.

Selector 0 stores original bytes. Selectors 5 and 7 store one independent
Zstandard frame after grouping bytes by position modulo 4 or 36,
respectively. Subtract the previous original byte in each group modulo
256, starting from zero. Reset all state at block boundaries. Reject
unknown selectors, extra frames, padding and inconsistent lengths.
Require one [single-segment frame](https://www.rfc-editor.org/rfc/rfc8878#section-3.1.1.1)
with no dictionary ID field and an exact content size. Its window
therefore fits the block. A compressed frame must be shorter than the
decoded block.

Each encoded record must end at or before the end of its decoded block.
The whole encoded page must be smaller than the original. These bounds
let the runtime read into the final allocation and expand blocks from
last to first without overwriting a pending record. Use a reusable
64 KiB buffer for the intermediate bytes. A page that cannot meet the
constraints stays raw.

## Implementation and trade-offs

The [codec](../viewer/mesh-codec/src/lib.rs) uses the same 64 KiB block
bound for both directions. The encoder selects stride 36 when at least
half a block is vertex data, otherwise 4. A block can span a draw
boundary. The selector is sufficient to reverse the transform. The
encoder reuses its compression context, filter buffer, frame buffer and
page storage. A raw record carries no transform.

The [player](../viewer/src/forest_pack.rs) reads the stored prefix
directly into the final geometry allocation. It releases the file lock
before hashing and expanding the page. Each thread that first encounters
compressed geometry creates a decoder with one 64 KiB scratch buffer
and a Zstandard context. Both survive subsequent loads on that thread.
Verification and conversion also recycle previously consumed page
allocations. Pages passed to the renderer retain independent ownership.
The 64 KiB figure excludes the context and the output. The streaming
budget counts the full decoded geometry, including fallback levels.
The aggregate decoded payload is limited to 768 MiB.

For each page accepted in a frame, `read_bytes` counts the stored payload
and `accepted_bytes` counts the geometry added to the cache. A worker
can read the data earlier. These counters cannot measure physical disk
traffic or its exact timing.

The [x86-64 path](../viewer/mesh-codec/src/filter/sse2.rs) operates on
sixteen rows at a time. SSE2 transposes two 16-byte groups per vertex
and handles the four remaining bytes or a complete index. Every unaligned
load and store has a checked 16-byte span. The player checks the CPU
feature before dispatch. Short inputs, remainder rows and other
architectures use the scalar path. The differential test compares both
directions at tile and block boundaries, including misaligned slices.

Choose this variant for smaller transferable packs. Plain independent
Zstandard frames need no mesh transform. A single whole-library stream
would give up independent seeks. Raw pages remain useful for warm local
loads, since they skip expansion and the second hash. Restrict this
format to meshes until separate workloads justify changing already
block-compressed texture data. The codec uses a pinned, statically built
[Zstandard](https://github.com/facebook/zstd/tree/v1.6.0) via a safe Rust
binding. Keep the [dependency notices](../THIRD_PARTY_NOTICES.md)
with distributed builds.

## Reproduce the checks

```sh
cargo test --release --locked --manifest-path viewer/mesh-codec/Cargo.toml
cargo test --release --locked --manifest-path tools/forest-compat/Cargo.toml
cargo run --release --locked --manifest-path tools/forest-compat/Cargo.toml --example mesh_cost -- "$HOME/fir-creek.tvf" "$HOME/fir-creek-mesh.tvf"
```

The [comparison](../tools/forest-compat/examples/mesh_cost.rs) selects
level 1 or the last available level of each model, verifies a warm-up
round trip and alternates the execution order over ten timed pairs.
Both use one thread, Zstandard 1.6.0 at level 3, independent 64 KiB
blocks and reusable buffers. Plain Zstandard counts only frame bytes
and decodes directly from resident frames. The mesh path includes
its block directory and record headers, a copy of the stored prefix
and reverse expansion. Neither side times file I/O, page digests,
draw validation or GPU transfers. Times are medians per complete set.

The benchmark supports an optional second pack for a separate warm
read comparison. It pairs matching decoded page identities, alternates
pack order and times the player's allocation, seek, read, hashes, decode
and draw checks. The directory opens before the timer starts.

On one x86-64 Windows machine with an Intel Core i5-13500 and the
pinned release toolchain, the 81 pages contained 12,652,764 raw bytes.

| In-memory path | Stored bytes | Encode (ms) | Decode (ms) |
| --- | ---: | ---: | ---: |
| Independent Zstandard frames | 7,135,894 | 36.42 | 11.81 |
| Filtered mesh pages | 5,695,508 | 17.70 | 9.04 |

Warm reads of these same 81 pages took 9.42 ms raw and 20.40 ms
compressed. This is why the default cook stays raw. These measurements
cover one machine and one dataset. Cold storage, other CPU families,
installation time and frame pacing need separate measurements.

On the [reference library](forest-pack.md#local-checks), all 141 pages
used compression. Geometry fell from 149,030,208 to 51,294,423 bytes
and the whole file from 540,542,528 to 442,818,532 bytes. Windows and
Linux x86-64 on one computer produced the same file. Repacking it on
Linux preserved every byte. The CPU probes matched after excluding the
directory identity.
