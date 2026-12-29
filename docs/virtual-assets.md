# Virtual Assets

New assets have a small editable description and a separate immutable
payload. This decision defines identity and integrity. The local tools,
backend protocols and distribution format can evolve independently.
Keep [the existing forest pack](forest-pack.md), provider checksums,
previous evidence, saves and replays readable under their original
versions.

Start with the [local CLI](../tools/assets/README.md) or the
[cross-platform exercise](#local-acceptance).

## Three different identities

| Question | Identity | When it changes |
| --- | --- | --- |
| Which object does the level refer to? | A stable [UUID](https://www.rfc-editor.org/rfc/rfc9562.html) | On duplication or replacement by another logical object. Keep it on rename, move, reimport and normal edits. |
| Which exact bytes are required? | The algorithm, full BLAKE3-256 digest and byte length of the raw payload | When any source byte changes. Identical bytes may serve many UUIDs. |
| Which derived result can be reused? | A versioned cook key over normalized inputs and the target | When a relevant source, dependency, setting, tool, format or target changes. Hash the output bytes separately. |

Keep one versioned JSON document per object in version control.
Include the UUID, type, dependency UUIDs, bounded import settings and
source identity. A source location may be useful for provenance. A
path, URL, timestamp or checkout root must never stand in for content.
Reject conflicting logical IDs, missing dependencies, duplicate fields,
unknown versions, invalid types, excessive depth or sizes and cycles
before scheduling work. Emit errors with the object ID and field path.
Sort results and give cycles a reproducible trace. Keep the search
index disposable. A source tree and its verified objects are sufficient
to reconstruct it.

### Source digest decision

Use the full 32-byte output of the
[official BLAKE3 implementation](https://github.com/BLAKE3-team/BLAKE3)
for new payload identities. Record the algorithm explicitly. A canonical
text digest has 64 lowercase hexadecimal characters. The selected
implementation supports incremental reads and CPU feature detection.
Start with a bounded worker pool across independent chunks and the
[ordinary Rust API](https://docs.rs/blake3/latest/blake3/).
Avoid competing parallel pools. Reserve CPU headroom for a player host.

Compare against [SHA-256](https://www.nist.gov/publications/secure-hash-standard)
using the existing implementation on the same buffers. Retaining SHA-256
everywhere would save a dependency and keep a single path for external
digests. BLAKE3 gives new content a parallel tree implementation with a
maintained SIMD path. Prefer upstream code to maintaining a private
digest implementation and its target-specific dispatch. Measure cold
disk, memory-resident, small edits, large contiguous inputs and mixed
jobs on each target CPU before claiming a performance advantage.
A digest establishes a byte comparison against a trusted reference.
It carries no authority to publish an object.

## Local first

- Store durable original objects by digest in a private store outside
  the source tree. Keep transient files, local caches, cook products
  and search indexes separate from that store. A cache cleanup can
  never remove the only original. Protect references in released builds
  and saved worlds before considering collection of durable data.
- Request a missing object explicitly. Derive paths from validated
  identifiers. Resolve storage endpoints from trusted configuration.
  Never follow a document-supplied local path, network endpoint or
  executable. Enforce bounds before allocating. Stream a new temporary
  file, count and hash it, then publish without overwriting an existing
  object. Verify an existing winner after a racing publication. Fail
  closed on truncation, corruption, links outside the store or an
  interrupted write. Do not expose partial objects.
- Start with local directories and one trusted writer domain. Keep
  listing descriptions, looking up a digest and reading a byte range
  independent of the store implementation. A future object store or
  version-control integration can implement those operations without
  changing UUIDs. Keep credentials and backend state outside assets.
- Version the binary encoding used for keys. Include a domain tag,
  typed fields with unambiguous lengths and fixed endianness, sorted
  setting keys and a specified numeric representation. Define whether
  each dependency collection is a set or an ordered list. Include
  semantic roles and the complete dependency content closure. A
  material whose texture changed must miss even if the texture UUID
  stayed the same. Reformatting JSON or moving files must hit.
- Include importer and cooker versions, format revision, target profile
  and all relevant switches. For shaders include entry point, stage,
  defines, transitive includes, compiler and library identities and
  flags. Put driver-specific pipeline caches in another namespace.
  A change to a presentation-only dependency cannot invalidate world
  saves or the common [server content](engine-targets.md).

## Local acceptance

The [Rust CLI](../tools/assets/README.md) implements local registration,
verification, closure materialization and [non-shader cook keys](../tools/assets/COOK-KEY.md).
Its dependencies are independent of the renderer and the game server.
Keep the editable documents, durable originals and disposable cache in
three separate directories. Descriptions never select a storage path.
The CLI verifies complete raw objects, including on cache hits. It can
also [index and fetch selected ranges](#local-range-checks) from local
files. Remote delivery remains open.

Use a [version 2 mesh or scene description](../tools/assets/SPACE.md) to
separate the authoring frame from the exported payload. Inspect either
convention offline. The optional evaluated fixture checks transforms,
mirrors, joints and integer markers before placing a playable room.
An edit to either frame changes the declared key for each dependent
product. Existing descriptions and range manifests stay at version 1.

### Windows and Linux replay

Use clean directories on each platform. With the CLI example as a
template, register these raw inputs and write three version 1 descriptions
with empty settings. The two client IDs deliberately share bytes to
exercise deduplication. Preserve the original line endings of the
[mission](../action/examples/emberford.json).

| UUID | Type | Source | Dependencies |
| --- | --- | --- | --- |
| `11111111-1111-4111-8111-111111111111` | scene | Emberford mission | none |
| `22222222-2222-4222-8222-222222222222` | binary | [Fir Creek TVF](forest-pack.md) | none |
| `33333333-3333-4333-8333-333333333333` | scene | same TVF | second UUID |

The client source was 540,542,528 bytes with SHA-256
`b359a80a04db5ecd42e587828d23e5ec1d4af96bf3c4ca985ccfbbad5b9a3860`.
Windows x64 and Linux x64 under WSL each returned BLAKE3-256
`90126c499fa51d35d9ef7e6504d2e3306673b7ebf88271578d0216d4728517f1`.
The first client request transferred 540,542,528 and 0 bytes in
dependency order. Repeating with a separate empty originals directory
returned two hits and transferred zero bytes. The materialized files
matched their inputs. The common request transferred just the 3,437
mission bytes.

For a key comparison, use the first and last UUIDs as roots. Use
`version` and `format_version` 1. For both tools use version `fixture-1`
and the identity of the exact UTF-8 bytes `asset-graph-interop-fixture-v1`.
Use the identity of `{}` for configuration. Both inputs have no trailing
newline. Supply no edges for the common recipe. Give the client edge
the role `forest`. Both hosts returned the following key digests after
the `taktvale-cook-v1:blake3-256:` prefix.

| Platform / profile / product | Digest |
| --- | --- |
| common / portable / common-data | `981cc8dcffa1138e3f50da32ae649eb0bd7d6d17acf0c2e8ffbfc97932a1ca3d` |
| windows-x64-d3d12 / full / client-data | `c53c3d8fe2b33a0c7c8102ba6ffe04bd6b9c3592df29787e480f7d8da387744d` |

For playback, create separate stores and caches with only the mission
description. Register the Windows cache object on both hosts, materialize
the first UUID and point `MISSION` to the file under the local cache
with the digest `7e3640cb7e4cf5d354f3f612997606196f3bccfee8801f583c54be1603d9a693`.
Run the [party lab](emberford-party.md) in fresh directories.

```text
taktvale-party frontier lab player 4 crew --gap 3 901 3425 --mission MISSION
taktvale-party frontier lab dedicated 4 crew --gap 3 901 3425 --mission MISSION
```

The Windows player host and Linux dedicated server each ran a separate
loopback session without client assets in their respective stores.
Both recovered the fourth seat, matched offline execution and replay,
and won at tick 3,791. The 18,081-byte `crew/save.json` files compared
equal with SHA-256
`69ea188b216c2d163a0e545a586800a390af66bf779ff9690af7ea7d20f3eecc`.
These checks cover a raw mission and synthetic tool identities. They
leave cooked simulation products and communication between hosts untested.

In a separate Linux interruption check, stopping registration of the
TVF left a 58,720,256-byte staging file and no final digest name.
A new request verified and published the correct bytes. The
[local tests](../tools/assets/tests/local.rs) cover concurrent requests,
corruption, root separation and invalid graphs. Power loss and hostile
concurrent replacement of parent directories are outside this test.

## Distribution and partial verification

Design for range reads before fixing the on-disk layout. A trusted
manifest maps a version and logical product to a bounded list of mesh
pages, material mips or common simulation tiles. Each record identifies
the pack, kind, offset, stored and decoded sizes, codec and digest of
the **stored** bytes. Track the decoded identity separately when an
individual decoded chunk is addressable. Retain the identity of the
complete logical payload independently of compression.

Authenticate the manifest through the distribution channel. Check
versions, expected identities, arithmetic, alignment, coverage and
limits on counts and expansion before requesting bytes. Reject ambiguous
overlap, malformed ranges and a substituted chunk. Verify the exact
stored bytes before exposing external input to a decoder. Reuse a
verified local copy only under the cache's trust and mutation rules.
Invalidate it on a change. Validate decoded size and structure. Use
controlled samples to compare CPU and GPU output. Avoid a routine
GPU-to-CPU readback for every subsequent use of trusted resident data.
An overall file digest alone cannot validate a partial fetch.

### Local range checks

Follow the [range CLI example](../tools/assets/README.md#verify-selected-byte-ranges)
on Windows and Linux. A trusted [layout](../tools/assets/examples/fir-creek-ranges.json)
names four spans of the same 540,542,528-byte TVF used in the replay
check above. The indexing step covers the full source once. The fetch
step checks the manifest and each requested span independently.

| ID | Offset | Stored bytes |
| --- | ---: | ---: |
| `fir-0-spray-color-mip-5` | 149,591,256 | 4,096 |
| `fir-0-spray-normal-mip-5` | 155,183,656 | 4,096 |
| `fir-0-spray-surface-mip-5` | 160,776,056 | 4,096 |
| `fir-0-lod-1` | 181,640,824 | 909,396 |

The 1,101-byte manifests matched exactly on Windows x64 and Linux x64
under WSL. Both produced BLAKE3-256
`6c5dc125b484494d0027ab540bf009768187ff4dbc33516464490bcbe5109a3c`.
Fetching all four entries into empty caches read 921,684 source bytes
per system. All four payloads matched across systems and matched
independent SHA-256 checks of the original spans. Repeat with a missing
source to check four verified hits and zero transferred bytes.
[Tests](../tools/assets/tests/range.rs) cover concurrent publication,
failure during indexing, corruption, a changed gap, a changed selected
span and an unavailable source.

This experiment can index a subset of a file. It does not check the
semantic structure of mesh or texture data. The renderer still uses
the TVF directory and its original checksums.

### Ship cooked products

[TVPACK01](../formats/pack/README.md) groups an explicit list of cooked
objects into one checked file. A separate runtime crate resolves requests
by ID, verifies exact products or pages and supports opt-in leaf
replacements. Keep original objects in the authoring store. Product
decoders and authentication of the release reference remain separate.
The optional [release envelope](release-protection.md) checks a publisher
signature and supports encrypted range reads without changing the cook.
The [release packager](release-updates.md) consumes the same object
identities, skips rebuilding unchanged groups and tests the update
against a verified previous installation.

### Storage trial

Replay the same page demand from Fir Creek. Hold scene, camera,
device, requested detail and cache state constant. Compare ordinary
file reads, existing compressed GPU texture data, CPU decompression
and supported CPU and GPU paths in
[DirectStorage 1.4](https://devblogs.microsoft.com/directx/directstorage-1-4-and-the-game-asset-conditioning-library-1-2-are-now-available/).
Try Zstd and GDeflate. Include a plain uncompressed control. Compare
decoded bytes, physical bytes on disk, hash and cook time, delta
transfer, time to first usable mip, pop-in, p99 frame time under load,
CPU and GPU contention, memory peaks and deployment cost. Repeat on
different storage and memory architectures. Retain the ordinary path
for headless tools and unsupported devices. Choose chunk sizes, codecs
and packaging only after the trial.

## Agent acceptance

1. Import two names with identical bytes. Show two logical IDs and one
   durable object. Rename one description and recover its dependent
   references without downloading the object.
2. Materialize only a requested closure into an empty cache. Repeat
   offline. Report per-object cache status, logical and transferred
   bytes, digest, target and failure reason in bounded JSON.
3. Change one dependency, rebuild and show the exact affected products.
   Change a shader include and prove the common cook stays usable.
   Restore the original bytes and recover the old result.
4. Interrupt publication, race two requests, remove the index, corrupt
   a range and supply a bad dependency graph. Verify deterministic
   diagnostics, preserved originals and no partially accepted content.
5. Exchange a common cook between Windows and Linux, start the
   dedicated server with the client store absent and replay the
   [four-player scene](engine-targets.md#cross-platform-acceptance-scene).
