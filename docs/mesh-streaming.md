# Streaming geometry

Build the [native viewer](lantern-player.md#play-and-record). Use a
new path in a local scratch directory for each archive. All three players
keep their procedural scenery if the mesh option is absent.
Use the [landmark importer](scenery-import.md) to add static OBJ
geometry and generate levels of detail from a JSON plan.

```sh
taktvale-3d mesh cook-indexed hunt compact.tvm
taktvale-3d mesh cook hunt hollow.tvm
taktvale-3d mesh cook tor island.tvm
taktvale-3d mesh cook camp meadow.tvm
taktvale-3d mesh inspect hollow.tvm
taktvale-3d mesh verify hollow.tvm
taktvale-3d --mesh hollow.tvm --cache-mib 24 --error-px 2 --light dusk hunt demo
taktvale-3d --mesh island.tvm --quality lean play
taktvale-3d --mesh hollow.tvm --cache-mib 0 --clean hunt capture 62 base
taktvale-3d mesh tour hollow.tvm 24 2
taktvale-3d mesh tour compact.tvm 24 2
```

Use [indexed pages](indexed-pages.md) to share identical vertices on
disk and on the GPU. The current player reads both versions. The original
`cook` command retains its original file format. Use `cook-indexed` for
version 2. Both commands accept `hunt`, `tor`, `camp` and `lotus`.

Put the archive first, then any cache and error options, then the
[display options](rendering.md#presentation-options). The defaults are
24 MiB and two pixels. The accepted ranges are 0 through 128 MiB and
0.25 through 256 pixels. The camera, vertical resolution and distance
to the near side of a patch determine its estimated screen error.
Lower thresholds ask for more detail. A strict memory budget takes
priority over the requested error. These estimates guide selection and
do not bound the final pixel difference.

## Residency

A complete coarse layer covers ridges, architecture and vegetation.
Each replaceable patch has one entry in the base and two independent
refinements. Terrain subdivision leaves the rim of the parent triangle
in place. Each tree owns a whole crown and trunk. The sun shadow
and [indirect light](bounce.md) passes use the stable base along with
moving actors. Fine detail may extend beyond that shadow.

For each camera, cull bounding spheres outside the frustum. Rank
improvements by projected error and reserve space for complete pages.
Charge only the extra blocks when upgrading a selection from medium to
fine. A single background reader accepts at most six outstanding page
requests including completed replies. It seeks to the payload, checks
its digest and bounds and decodes it. The interactive renderer polls
without waiting for disk. It discards stale replies and evicts the
least recently drawn pages outside the current reservation first.
Show a resident sibling during a switch, or fall back to the base.
A failed page stays unavailable until the archive is reopened.

The original detail vertex buffer uses 30,720-byte blocks, each holding
256 triangles. Version 2 uses 3,072-byte slots for either 128 distinct
vertices or 768 indices. A page can span non-adjacent blocks. There is no second
copy during replacement in this arena. The budget excludes the resident
base, CPU copies, directory, in-flight data, driver staging, moving
actors, lighting and render targets. A page has at most 16,384 triangles,
at most 1,081,344 bytes on disk and 1,966,080 decoded bytes in version 1.
See the [indexed layout](indexed-pages.md#layout) for version 2. Limit the archive
to 8,192 pages, 800,000 base triangles, a 1 MiB directory and 768 MiB
overall. The offline compiler holds the scene and the packed pages in
memory while building the file.

## Archive contract

An opt-in local archive replaces static presentation geometry for one
bundled scene. The archive stores a complete base mesh and a table of
independently addressable detail levels. No archive data enters the host,
colliders or recorded commands. A uniform shift of the entire island or
garden keeps the matching archive in local coordinates. A traversal
layout with different relative geometry uses its own solid boxes and
cannot use the bundled traversal archives.
The scene tags are 1 for the encounter, 2 for the island, 3 for the
[settlement](alder-player.md#stream-the-meadow) and 4 for the
[garden](lotus-crossing.md). Older readers reject tag 4. Existing tags
and page layouts have not changed. All settlement maps
share the meadow. A change to a player, tree stock or building does
not require rebuilding the terrain file.

The first version uses the eight-byte signature `TVMESH01`, a little-endian
32-bit directory size, the directory SHA-256 and the directory. The
directory gives the scene, counts, base digest, local lights, ordered
non-overlapping replacement ranges, bounding spheres, two geometric
error estimates per patch and the count and digest of every page.
Every triangle owns its three vertices. Positions stay binary32 in
all levels. Each 22-byte vertex has three little-endian position floats, three
signed bytes for the normal scaled by 127, an unsigned surface byte
and three signed little-endian 16-bit channels scaled by 4096.

The base follows immediately. Each patch then has one medium and one
fine replacement page in directory order. All offsets follow from the
validated sizes. Reject a corrupt base, inconsistent directory, different
scene or unknown signature before drawing. An unavailable or invalid
child leaves its complete base in place. Checksums identify accidental
changes. Only load trusted artwork.

Both operating systems can use the same archive. Its identity covers
the directory including the expected payload digests. Changing the
schema requires a different signature. Rebuilding art is independent of
the game and save formats.

Both cooking commands verify the new file. `inspect` checks the directory and base
only. `verify` additionally checks all the pages. A capture waits for
the final selection for its camera. Its manifest includes the archive
identifier, budget, threshold and a digest of displayed levels. Transfer
the same archive for like-for-like comparisons across machines.
Floating-point procedural builds on different hosts can produce different
archives even when their triangle counts agree.

## Camera test

The tour uses eight stops with eight asynchronous updates at each stop
and a separate blocking update to settle each view. It includes an
immediate reversal during the first load, jumps, a high overview and
repeated views. The camera returns to its starting point and checks
its settled selection when all reads succeed. Every stop checks the
peak occupancy and pending count. The timer covers frame construction
on the GPU path through synchronized submission and completion. It
excludes opening the archive and starting the device. This test uses a
single moving-mesh marker and no player input. It measures cold detail
residency with an uncontrolled filesystem cache.

A local run used the release build at 1280 by 720 with full lighting
on a Windows Vulkan adapter (RTX 4070 Ti). Both files were cooked on
Windows. The encounter file held 302,605 base triangles and 1,666,689
triangles with all patches at full detail. The island had 247,629
and 1,455,779 respectively. The table reports 64 asynchronous frames
per row. The 99th percentile is the maximum for this sample size.

| Scene | MiB | Pixels | Requests | Payload bytes read | Peak detail bytes | Evictions | Frame p50 / p95 / p99 in ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Encounter | 0 | 2 | 0 | 0 | 0 | 0 | 1.41 / 1.58 / 5.39 |
| Encounter | 1 | 2 | 72 | 5,363,688 | 1,044,480 | 53 | 1.39 / 1.76 / 4.96 |
| Encounter | 24 | 2 | 699 | 97,164,936 | 25,159,680 | 593 | 1.79 / 2.38 / 5.82 |
| Encounter | 96 | 2 | 627 | 115,086,312 | 100,638,720 | 279 | 1.82 / 2.15 / 6.54 |
| Encounter | 24 | 16 | 188 | 28,014,756 | 25,159,680 | 89 | 1.45 / 1.99 / 5.74 |
| Island | 24 | 2 | 687 | 99,190,212 | 25,159,680 | 583 | 1.56 / 2.11 / 4.36 |

Counts include the settling updates and stale transfers. At 24 MiB and
two pixels the encounter dropped 12 stale replies. Its eight blocking
updates took 12.37 ms at the median and up to 16.78 ms. Deliberate
settling can take longer than a frame, especially with larger budgets.

The directory digests started with `af3cc00bf33df63d` (encounter) and
`6211874843e72e54` (island). Windows and Linux each verified all 980
encounter pages and 904 island pages from both producers. Five capture
settings covered both scenes, both producers, zero and nonzero budgets
and three lighting conditions. All 36 image pairs passed the portable
comparison and local repeats. Encounter command prefixes matched byte
for byte. The software Vulkan reader checks portability only.

As a negative control, truncate the encounter file immediately after
the base in a separate copy. Full verification then fails on page zero.
The tour recorded 650 failed reads, zero uploaded detail and a 20.19 ms
worst asynchronous frame. The six clean images at tick 62 and their
command history matched the original file at zero budget byte for byte.
A different scene was rejected on open.

Larger worlds still need a region index, independent base loading and
a policy for crossing between regions. The current compiler handles three
bundled static scenes. Moving models have a separate rendering path.

## Garden and cascade revision

Rebuild both archives with the same commands after changing the scenery.
The viewer validates the archive identity and the requested scene. It does
not check for newer procedural content. An earlier archive keeps its own
scenery and uses the running viewer's shaders and moving characters.

The garden uses two-metre cells. A shared sequence of roots keeps the
first plants in place while closer levels add shoots, petals and fern
leaves. Paving and solid footprints exclude roots on the island. Water
sheets, rock faces, tree crowns and carved blocks also have independent
pages. The shadow and indirect passes still use the base.

A Windows cook from the garden change based on `9b763d7` produced these
sizes. The fine column counts all replacements selected at once plus
non-replaceable scenery. The base column counts decoded vertex data.
Neither describes total process or graphics memory.

| Scene | Pages | File bytes | Base bytes | Base triangles | Fine triangles |
| --- | ---: | ---: | ---: | ---: | ---: |
| Encounter | 1,482 | 201,252,994 | 47,870,040 | 398,917 | 2,241,925 |
| Island | 1,426 | 189,056,926 | 43,250,040 | 360,417 | 2,124,321 |

At 24 MiB and two pixels, each Windows tour reached 25,159,680 resident
detail bytes with zero read errors. The encounter read 97,116,756 bytes
and evicted 656 pages. The island read 99,303,072 bytes and evicted 738
pages. Each dropped 12 stale responses. These are individual observations
from asynchronous runs. Repeating the camera path can change the counts.
