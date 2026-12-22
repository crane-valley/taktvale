# Read-only range demand

Supply absolute paths to a range manifest and an existing cache directory.

```sh
taktvale-assets plan-ranges "$MANIFEST" "$MANIFEST_DIGEST" "$CACHE" \
  fir-0-spray-color-mip-5 fir-0-lod-1
```

Supply the expected BLAKE3-256 manifest digest from a trusted source.
See [the range example](README.md#verify-selected-byte-ranges) for the
layout and digest of the four forest spans. The Rust API is
`Manifest::demand(&cache, &ids)`.

The command estimates the payload bytes a subsequent fetch would need
for the requested set. It reads the manifest and hashes selected cache
objects. It never opens a source pack or writes to the cache. The lookup
is local and sequential. Checking many large objects can itself cost I/O.

## Result

The command prints one JSON object. For a successful report `ok` is true,
`version` is 1, and `source_full_verified` is false. The report includes
`manifest_digest` and `target` from the verified manifest.

| Field | Meaning |
| --- | --- |
| `requested_ids` | Number of arguments including repeats, from 1 through 4,096 |
| `unique_ids` | Count after removing repeated IDs |
| `logical_bytes` | Sum of stored lengths once per distinct selected ID |
| `unique_objects` | Count after grouping identical payloads |
| `verified_bytes` | Sum of lengths of distinct payloads present and verified |
| `missing_bytes` | Sum of lengths of distinct payloads absent from the cache |
| `objects` | One entry per selected payload in source offset order |

Each object gives its `identity`, its state (`verified` or `missing`) and
the selected `ids` sharing that payload in offset order. The first selected
span supplies `representative_id` and `representative_offset`. An earlier
unrequested alias never becomes a fetch request. Use `fetch-range` once
per missing representative and recheck the result after fetching.
Cache contents can change between lookups.

For example, two selected names for the same four-byte payload contribute
eight logical bytes and at most four missing bytes. Repeating one name
increases only `requested_ids`. The manifest validates equal lengths for
equal digests. Version 1 supports raw ranges.

In a local check on Windows x64 and Linux x64, requesting the four forest
spans and repeating the mesh ID gave five requests, four distinct IDs
and 921,684 missing bytes. Fetching one representative at a time in
offset order reduced the estimate to 917,588, 913,492, 909,396 and
finally 0 bytes. The transferred lengths matched the estimates. Replacing
the first mip with 4,096 zero bytes produced an identity error.

Invalid requests, a wrong manifest digest, and unreadable, linked or
corrupt selected objects return `ok: false` and a nonzero exit status.
There is no partial plan. The tool ignores unselected payloads.
A zero missing count confirms only the selected cache observations.
It says nothing about a whole source, transfer overhead, or the validity
of a derived cook product.

See [the integration tests](tests/demand.rs) for cache eviction, aliases
and failure cases. Run `cargo test --locked --test demand` to repeat them.
