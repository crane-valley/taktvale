# Indexed mesh pages

Keep complete fallback geometry and the [streaming budget](mesh-streaming.md).
Share vertices inside each independently loadable detail page. This reduces
transfers and leaves more room for nearby features. No page depends on a
dictionary in another page.

```sh
taktvale-3d mesh cook hunt original.tvm
taktvale-3d mesh cook-indexed hunt shared.tvm
taktvale-3d mesh verify original.tvm
taktvale-3d mesh verify shared.tvm
taktvale-3d mesh tour original.tvm 128 15
taktvale-3d mesh tour shared.tvm 128 15
taktvale-3d mesh tour shared.tvm 24 2
taktvale-3d --mesh shared.tvm --cache-mib 24 --light dusk hunt demo
```

Use new output paths. Substitute `camp` or `tor` for the other two scenes.
The [play kit](play-kit.md) uses indexed pages when cooking terrain.
The base, coarse shadows, lighting cells, collision shapes, rules and
replay inputs have the same roles in both versions.

## Layout

`TVMESH02` keeps the original prefix, base mesh, lights and patch table.
Each page descriptor contains three little-endian u32 values (triangle
count, distinct vertex count, payload bytes) followed by the SHA-256 of
that payload. Its offset follows from the base and preceding sizes.
Check the counts and length before reserving space. For at most 16,384
triangles there are at most 49,152 distinct vertices and 1,087,494 bytes
per encoded page.

1. Intern complete [22-byte vertices](mesh-streaming.md#archive-contract)
   in first-use order. Coincident positions with different normals,
   materials or colours remain distinct. The compiler preserves triangle
   order and winding. It never enumerates a hash table to assign IDs.
2. Write three columns in order. Positions take 12 bytes, normal and
   material four, and colour six per value. Each column starts with a
   little-endian u16. Zero means literal values for every distinct
   vertex. A positive count gives a dictionary of that many values
   and one reference per vertex. Choose the dictionary only when
   strictly smaller. For a single entry omit the references. For
   two to 256 entries use one byte each, otherwise a little-endian u16.
3. Encode the original triangle corners in groups of up to eight.
   Each group starts with a mask, low bit first. Zero introduces the next
   vertex. One uses an earlier vertex ID, with the same reference widths
   based on the page's distinct vertex count. Require unused mask bits
   to be zero. Check every reference, every vertex and its bounds before
   uploading. Reject unused vertices and trailing bytes.
4. For verification, hash the base digest followed by each page's
   little-endian triangle count and SHA-256 of the expanded 22-byte
   vertices in draw order. Compare `ordered_geometry` between versions
   cooked from the same scene on the same host. It excludes materials
   outside the vertex records, lights, bounds, cache state and directory
   metadata. The archive identifier still covers the actual directory.
   Copy a single archive to compare rendered captures on different hosts.

The GPU reads a 24-byte vertex with two padding bytes, signed integer
attributes and binary32 positions. The vertex shader restores the normal
and colour scales before running the regular transform. A single arena
holds disjoint 3,072-byte slots of vertices and 32-bit indices. The
upload step maps local indices to the assigned vertex slots, including
fragmented runs. Adjacent index slots can share a draw. Each triangle
lies entirely in one index slot. Both tables count against the budget,
including the unused portion of their last slots. The largest possible
page uses 448 slots, or 1,376,256 bytes. As in the first version, base
storage, staging, the CPU reader and driver allocations are separate.

## Local measurements

Using the player based on `b10beb2`, we cooked and verified both formats
on Windows and Linux. Each local pair matched in expanded order for the
entire base and all 4,258 detail pages across the three scenes. Both
players also verified all three indexed files from the other host.
The Windows files and sum of one upload per detail page were as follows.
These totals include both detail levels. During play a camera selects
only part of this data.

| Scene | Original file | Indexed file | Original upload | Indexed upload |
| --- | ---: | ---: | ---: | ---: |
| Bellback | 201,252,994 | 94,212,565 | 317,903,280 | 116,979,648 |
| Lantern Tor | 189,056,926 | 85,579,738 | 300,354,720 | 108,554,064 |
| Alder Reach | 231,753,292 | 121,751,040 | 381,231,360 | 156,051,408 |
| Total bytes | 622,063,212 | 301,543,343 | 999,489,360 | 381,585,120 |

The terrain files shrank 51.5% and the combined detail upload shrank
61.8%. Outer archive compression also removes some redundancy. After
rebuilding and checking the full kit with these pages and the current
player, the Windows ZIP was 178,672,086 bytes and the Linux tarball was
181,079,213 bytes. These builds include other player changes since the
[earlier kit](play-kit.md#local-exercise).

### Same geometry

On an RTX 4070 Ti, run the [eight-stop tour](mesh-streaming.md#camera-test)
three times per case. With a 128 MiB detail limit and 15 px threshold,
both versions selected the same levels at every settled stop. Nine
separate 1080p dusk views produced identical PNGs on that adapter using
the bundled camera plans, turn 62, traversal input 152 and fair input
155. The table compares version 1 and version 2 using decimal MB and
the median of the three runs. Reads count bytes returned to the reader,
including stale requests. The filesystem cache was warm.

| Scene | Read MB | Uploaded MB | Peak resident MB | Async frame p50, ms |
| --- | ---: | ---: | ---: | ---: |
| Bellback | 28.91 → 13.00 | 46.53 → 20.14 | 48.17 → 20.62 | 4.09 → 4.09 |
| Lantern Tor | 18.75 → 7.81 | 28.96 → 11.76 | 30.50 → 12.19 | 3.56 → 3.54 |
| Alder Reach | 27.12 → 14.38 | 43.92 → 19.59 | 45.47 → 20.09 | 3.23 → 3.24 |

### Same memory budget

With a 24 MiB limit and 2 px threshold, more detail fits. The triangle
column sums submissions over the eight settled views, including revisits.
The last column times the blocking update after eight asynchronous
updates. The interactive player polls the reader.

| Scene | Triangles, millions | Read MB | Async p95, ms | Blocking p50, ms |
| --- | ---: | ---: | ---: | ---: |
| Bellback | 3.22 → 5.19 | 97.12 → 70.86 | 5.21 → 5.02 | 13.09 → 11.54 |
| Lantern Tor | 3.05 → 4.85 | 99.30 → 66.10 | 4.45 → 4.34 | 14.85 → 11.43 |
| Alder Reach | 2.53 → 4.59 | 98.49 → 103.81 | 4.08 → 4.31 | 13.79 → 16.74 |

The settlement fetched more data and took longer to settle under this
budget. Treat increased density, loading cost and frame time separately.
All 36 tours stayed within budget, with no reader errors. Windows also
exercised all scenes with zero and 1 MiB limits. Two hidden windows
ran for nine frames each. The Windows and Linux repeats and all 45
portable image pairs passed for a mix of budgets and archive origins.

### Damage checks

A copy truncated 137 bytes into the first detail page failed verification.
The eight-stop tour recorded 961 read errors, zero uploaded bytes and a
working reader. All six combat images matched a zero-budget capture from
the complete file. Removing one byte from the base instead prevented
opening the archive. Tests also exercise bad counts, truncated columns,
out-of-range indices, invalid bounds, interrupted reads, fragmented slots
and the largest legal page.
