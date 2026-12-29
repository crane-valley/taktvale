# Runtime data and binary cooking

[Design](design.md#runtime-data-contract) · [Implementation order](roadmap.md#runtime-data-and-binary-cooking) · [Virtual Assets](virtual-assets.md)

A designer edits a guardian's attack in JSON. A cook checks the references
and builds the records the game will actually use. The same accepted inputs
must produce the same fight on a player host and a headless server. A client
can replace a cloak or stream a finer tree without changing that fight.

This is a product goal. The sections below specify acceptance for new work.
The repository currently has several independent formats and experiments.
The [runtime JSON inventory](runtime-json.md) traces the remaining reads
and separates startup, progress and live traffic.

| Available now | What it establishes | What remains open |
| --- | --- | --- |
| [Cook keys](../tools/assets/COOK-KEY.md), [impact](../tools/assets/COOK-IMPACT.md) and [range planning](../tools/assets/README.md#verify-selected-byte-ranges) | Identity, invalidation and selective verified retrieval | A key is a recipe identity. It cannot prove that a product exists, is valid or runs. |
| [Fir Creek pages](mesh-compression.md) and [direct queue measurements](forest-timing.md#streaming-on-the-direct-queue) | Real meshes, texture mips, portable decoding, bounded uploads and a measured size versus latency trade-off | Keep the TVF contracts. They do not define the layout of a simulation product. |
| [Fir Creek client](forest-cook.md) | Binary pack tables, scene and effects, precomputed layout and terrain. A paired command checks upload bytes and measures CPU preparation on the same scene. | A larger local product. Independent site cooks can differ across targets. Ship one verified site with its library. |
| [Compound physics](../physics/compound/COOK.md) | Cook the shared movement rig and two presentation rigs at build time. Resolve parts, materials and joints to numeric slots. | The executable embeds these small rigs. A standalone encounter or expedition cannot replace them independently. |
| [Encounter cook](../formats/encounter/README.md) | A four-seat hunt from checked binary tables, incremental rebuild, selective retrieval and per-input comparison with JSON on both hosts | A local headless product. Campaign packages, host negotiation and production delivery are separate steps. |
| [Cooked expedition](../formats/expedition/README.md) | A complete four-seat journey or a saved prefix. One portable product supports a standalone verifier and the native player. Both save formats and the binary path index events during verification. | A bounded whole file. Each edit to shared data recooks the expedition. Presentation edits only need a new [view](cooked-views.md). |
| [Cooked ranges](cooked-ranges.md) | A pinned directory for selected Emberford turns, Alder Reach operations and common or display sections of a portable game | Local read-only queries. Admission still checks the complete product. Asynchronous streaming, residency and GPU upload require separate evidence. |
| [Cooked campaign](../formats/expedition/CAMPAIGN.md) | A branching route graph, shared mission ranges, delta updates and progress exchange with the native player | Bounded whole-file validation. Presentation stays outside the shared product. |
| [Portable game](portable-games.md) | A single file binds the shared campaign and client scene by independent full digests. A headless tool can recover the exact shared bytes. | The player accepts JSON or [TVVIEW01](cooked-views.md). Older players need the JSON section. Assets and executable code come from a compatible player. |
| [Emberford](../action/src/frontier.rs) and [Bellback](../action/src/hunt/transcript.rs) | Deterministic commands, events and versioned replay evidence | History encoding still uses JSON. Asset cooking and changing history encodings are separate decisions. |

The [recording example](../formats/encounter/README.md#use-a-recording-in-existing-tools)
takes a binary encounter through a mid-fight save, a four-seat loopback
session and a visual check. It deliberately exports the existing recording
format so today's tools can replay the same accepted inputs.

## Author once, build by use

- Keep a versioned JSON document with stable IDs and source references.
  Keep bulk source bytes, disposable caches and output packages separate.
  Resolve UUIDs, names, paths, material slots and symbols in a headless
  Rust cook. Reject missing, ambiguous, cyclic and wrong-kind references.
  Diagnostics identify the object, field, expected kind and offending value.
  Emit an optional reverse map for inspection and editing at source.
- Build separate dependency closures for **common** and **Windows x64
  D3D12**. Common data must run without the client directory. Include
  collision, gameplay material parameters, navigation, attack timing,
  sampled hit tracks, AI and world rules. Keep render meshes, cosmetic
  joints, texture mips, shaders, sounds and effects on the client. Split
  shared sources by meaning. An audio cue for AI belongs in common data.
  Its waveform belongs on the client.
- Give a published client manifest the compatible common content identity.
  Match simulation identity, rules and versions before play or restore.
  Cosmetic variants can share a common product. Prevent reverse references
  from the common closure into client data.
- Assign dense IDs deterministically within a typed table or page. Define
  ordering for unordered inputs and preserve meaningful list order. Check
  each index against its own table. Limit renumbering to the dependency
  scope. References across products use stable identities or a checked
  mapping bound to that exact dependency revision. Never persist a transient
  slot as a gameplay identity.
- Derive the [cook key](virtual-assets.md#three-different-identities) from
  normalized inputs, dependency roles and content, importer, tool, format
  and target. Include compiler options and transitive shader includes when
  relevant. Keep driver caches local. Use full [BLAKE3-256](https://github.com/BLAKE3-team/BLAKE3)
  for new payload IDs. Distinguish a key, a logical product digest and
  the digest of each stored range. A change of compression alone keeps the
  logical digest and changes the stored ranges and manifest. Preserve existing SHA-256 identities.
- Cook changed dependencies into private outputs. Verify the complete
  closure before publishing a revision atomically. A cancelled or failed
  cook leaves the previous manifest usable. Retain pinned revisions for
  saves and replays. A clean rebuild and an incremental cook with the same
  normalized inputs must agree.

## Stored representation and validation

The [cooked pack](../formats/pack/README.md) implements this boundary
for raw products and [independent pages](pack-compression.md).
Use a trusted index pin and keep validation
of individual product semantics in the corresponding codec.
For a [protected release](release-protection.md), pin the game policy
and publisher outside the pack. The signed header authenticates the
directory pin. A game can also require encrypted pages and delegate
eligible data replacements to a separate signer.

Use a versioned envelope and fixed-width little-endian records. Choose
widths from the documented limits of each product. Encode variable
collections as checked ranges into typed tables. Keep record counts,
strides and lengths explicit. Put detailed names and source maps outside
the fields used in a tick. A cooker can group a frequently scanned field
into its own array or pack fields read together. Compare those choices at
the intended entity count.

| Part | Required information |
| --- | --- |
| Header | Magic, schema version, product kind, target, lengths, directory location, entry size and count, defined flags |
| Dependency table | Kind, stable identity, compatible revision and content identity for each external reference |
| Range index | Unique page key, type, offset, alignment, stored and decoded sizes, codec, stored digest and decoded identity when separately addressable |
| Record table | Fixed-width integers, explicit discriminants, bounded IDs and counts, defined units, rounding, absent values and reserved bytes |

These are logical requirements. A trusted manifest may carry the index,
dependencies and hashes outside a small payload. Document the exact bytes
and limits with each implementation. Do not serialize pointers, native
struct layout, platform-sized integers, compiler padding or live handles.
Default to safe Rust readers over validated slices. Compare in-place access
with a single conversion to cache-friendly arrays. Mapping a file does not
establish validity, lifetime or immutability.

1. Establish trust in the expected manifest separately from the payload.
   Reject unknown formats, unsupported capabilities, bad dependencies,
   ambiguous entries, out-of-bounds counts and invalid reservations.
   Check offset plus length and count times stride before conversion,
   allocation, slicing, decompression or GPU submission. Bound the total
   decoded bytes and concurrent staging space as well as each item.
2. Verify exactly the requested stored bytes before decoding untrusted
   ranges. Validate decoded length, identity, indices, invariants and
   complete coverage for that product. Reject forbidden overlaps, gaps,
   truncation and trailing data. A valid digest alone cannot make a
   malformed table safe. Verify mutable cache hits under the same policy.
3. Publish only a complete validated revision. On failure keep the old
   revision or fail the load with a bounded error. Test stale dependency
   swaps, validly hashed invalid records and interrupted publication.
   Keep referenced bytes alive through the last reader and GPU fence.

## Runtime paths

The simulation reads resolved tables. Separate a fixed tick from the work
to checkpoint, inspect or report it. Preserve integer state, stable tie
breaks and [deterministic activation](design.md#chunk-scheduling). Request
tiles in advance. Set an activation boundary and a defined action if data
is missing, such as withholding the dependent step until the verified
revision is ready. Record decisions that affect play. Worker completion
order cannot resolve a gameplay tie.

Maintain an asynchronous queue with budgets for requests, stored bytes,
decoded bytes, CPU work, staging memory and GPU residency. Coalesce verified
demand, carry revision and generation through each completion, and discard
obsolete results safely. Schedule read, verification, decode and upload
independently. A client may draw a verified coarser level while a finer
page is pending. Missing visual detail cannot remove collision.

For the Windows client, compare cooking into the final vertex, index and
block-compressed texture formats with conversion during upload. Respect
[D3D12 copy footprints](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-id3d12device-getcopyablefootprints)
including row bytes, padded pitch and subresource alignment. Measure any
extra disk padding against repacking and copy costs. Compare ordinary
asynchronous I/O with [DirectStorage](https://github.com/microsoft/DirectStorage/blob/main/Docs/DeveloperGuidance.md)
using the same verified page requests. Record OS, device, driver, runtime,
queue format and actual decode path. Try plain bytes, CPU decoding and
supported GPU paths for Zstd and GDeflate. Include verification and resource
transitions in time to first use. Keep a portable reader. Compare GPU
readback in correctness trials separately from normal delivery.

## History and compatibility

The [shared schema](wire-schema.md) first describes two fixed network inputs.
Use the same stable field identities when projecting a record into another
format. Specify range ownership and reference validation in the cook itself.
A generated network record alone cannot describe a save or a mapped asset.

Keep authoring schema, cook format, gameplay rules, save, trace and network
versions independent. For an old replay preserve its canonical input bytes,
event order, numeric rules, framing, hash domains and content dependencies.
A new cooker may reuse an old ruleset only when the logical data matches.
A migration needs an explicit reader and fixtures for its original version.

For existing JSON histories, reuse storage where practical and check the
exact historical transcript. For a binary history trial, specify its own
version, integer widths, event tags, bounds, framing and identity domain.
Replay both paths from the same accepted commands. Compare decoded fields,
states, events and checkpoints after every tick. Only compare digest bytes
when both sides implement the same encoding. Retain command-line JSON
inspection and explain the first divergent tick, field and asset revision.

## Emberford history trial

Run the [source example](../action/examples/history_cost.rs) from the
repository root with the [pinned toolchain](development.md).

```sh
cargo run --quiet --release --locked --manifest-path action/Cargo.toml --example history_cost
```

Pass `-- MISSION.json` to test an edit. For rules 1 change just `rules` in
[Emberford](../action/examples/emberford.json) to 1. For rules 3 change
it to 3 and add this [plan](guardian-phases.md) at `boss.phases`.

```json
{"opening":[0,1],"shifts":[{"at_hp":1800,"cycle":[2,0,1]},{"at_hp":800,"cycle":[1,2,1]}]}
```

The example captures the actual commands and events once. It compares
each row byte for byte, then times fresh and reused JSON serialization
plus the same SHA-256 updates in alternating order. Both must reproduce
the game's trace. `step_ns` measures a second pass through the full
simulation using recorded inputs, including production history. It
excludes input selection, loading and the final digest checks. The
example retains rows for measurement. The production history writer uses one
scratch buffer per game.

Local release builds on an i5-13500, Windows x64 and Linux x64 under
WSL on the same machine. The measurement processes used one logical processor
(index 4 in each OS). Six process pairs per rule alternated the old and
new implementations of `Game::step`. Both binaries used the same
example with ten encoding pairs per process after warm-up. Values are
medians in **milliseconds per complete route**. Wins count faster reused
encodings within a pair. The last two columns are separate samples of
60 passes per build.

| Host | Rules | Ticks | Fresh | Reuse | Wins | Old step loop | New step loop |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Windows | 1 | 3,791 | 2.314 | 1.767 | 112/120 | 7.10 | 6.66 |
| Windows | 2 | 3,518 | 2.140 | 1.644 | 114/120 | 34.39 | 35.70 |
| Windows | 3 | 3,522 | 2.150 | 1.659 | 114/120 | 39.65 | 35.01 |
| Linux | 1 | 3,791 | 2.007 | 1.665 | 115/120 | 6.56 | 6.34 |
| Linux | 2 | 3,518 | 1.791 | 1.503 | 115/120 | 24.99 | 24.83 |
| Linux | 3 | 3,522 | 1.704 | 1.432 | 116/120 | 24.13 | 23.50 |

For rules 2 the game fed 1,028,774 bytes to the history hash. The
largest row was 584 bytes. The reusable vector started at 512 bytes
and grew on one row to a capacity of 1,024 bytes in each of the three
missions. The example reports vector capacity. Process memory and allocator
calls were outside the measurement. Final state and trace matched across both builds and hosts for
each rule. An earlier unpinned four-pair run also favored reuse for
encoding but the relative step times varied, including a slower rules 3
loop on Windows.

The pinned Windows rules 2 result above prompted a separate follow-up.
Twelve more process pairs on the same logical processor with the same
executables gave 27.27 ms old and 26.81 ms new across 120 passes per
build. All twelve paired process medians favored reuse. The earlier
reversal and the spread across runs limit the conclusion to the cost
of encoding. These runs do not establish a whole-game speedup.

## Decision record for each workload

Use paired runs in alternating order. Pin revisions, inputs, hardware,
toolchain, optimization, worker budgets, graphics settings and camera.
Keep cold, warm and already resident cases separate. State which caches
were actually reset. Publish sample counts and distributions, including
tail latencies where there are enough samples.

| Exercise | Observe |
| --- | --- |
| Reformat, rename, edit a cosmetic field, change a collision shape, interrupt and retry | Affected IDs and reasons, clean and incremental cook time, bytes fetched and patched, build dependencies, agent commands and elapsed edit-to-replay time |
| Restore an old save, play through a guardian phase, disconnect and rejoin | Parsing, verification, time to first usable state, tick CPU time, allocation traffic, retained bytes, peak working set, first behavioral difference on each host |
| Traverse a forest and revisit a page under pressure | Physical and decoded bytes, queue delays, first useful mip, CPU and GPU time, p50/p95/p99 frame time, VRAM, peak staging, stalls, pop-in, reference images and motion |
| Load a damaged range or incompatible product | Stable nonzero error, no partial activation or unbounded allocation, previous revision usable, retry from a verified copy |

A smaller archive can take longer to use. In the [81-page mesh exercise](mesh-compression.md#reproduce-the-checks)
warm reads took 9.42 ms raw and 20.40 ms compressed on the measured system.
Keep capacity and latency decisions separate. Change defaults only when the
target workload improves within its memory, quality, compatibility and
maintenance limits. Record alternatives, cost, unsupported paths and how
to return to the previous product. Revisit the choice on new evidence.
