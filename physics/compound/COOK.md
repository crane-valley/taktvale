# Cooked compound collision

Edit version 1 physics JSON. The action build cooks the shared Bellback
movement rig. The Bellback player separately cooks the Warden and fallen
guardian rigs for presentation. Each [Cargo build script](https://doc.rust-lang.org/cargo/reference/build-scripts.html#outputs-of-the-build-script)
writes its own outputs under `OUT_DIR`. The binaries embed the TVCP
payloads for these rigs. `EmbeddedRig` validates them with
`Rig::from_cooked` on first use, sharing each result across sessions and
threads. Only the small built-in rigs have process lifetime. Streamed data
can use the owned loader directly to retain control over unloading.
Changing the source triggers a fresh cook. The action source fingerprint
still covers the JSON, the cooking code and the build script. Saves,
replay rules, commands and stable IDs keep their existing meanings.

From `physics/compound`, choose a new file for the cooked result.

```sh
cargo run --frozen -- cook examples/ashwing.physics.json ashwing.tvcp
cargo run --frozen -- validate ashwing.tvcp
cargo run --frozen -- inspect ashwing.tvcp examples/standing.json
cargo run --frozen --release --example measure_physics -- examples/ashwing.physics.json ashwing.tvcp
```

The CLI accepts both formats for validation and queries. The cook command
requires JSON and refuses to replace an existing file. Requests and
diagnostics stay in JSON for editors and agents. The CLI output file is a
local conversion result. Use a verified manifest with its own content ID
when a [Virtual Asset](../../docs/virtual-assets.md) carries it. A structural
decoder cannot tell whether a valid coefficient was changed deliberately.

## Runtime contract

The cooker sorts the tables, resolves part, material and joint references
to slots and packs channel responses. The loader checks lengths before
allocating, decodes bounded tables directly into `Rig::indexed()` and
reuses the same semantic checks as the authoring compiler. It rejects
noncanonical tables, invalid references, cycles, invalid mass or geometry,
unknown tags, out-of-range values and trailing bytes. Names travel once
per definition. Names of bones and shapes remain available to validate
poses and order query results. Only `Rig::asset()` materializes the editable
copy with string references.

Pose publication binds bones to a fixed frame table. Placed shapes share
immutable source data and keep body and shape indices. Cell buckets and
instance membership share each ordered key. Dynamics reads
joint endpoints and material coefficients by slot. Numeric slots belong
to exactly one compiled rig. Replacing the rig requires fresh bindings.
Never persist a slot as a stable gameplay identifier.

## TVCP v1 layout

All multi-byte fields use [little-endian order](https://doc.rust-lang.org/std/primitive.u32.html#method.from_le_bytes)
without alignment padding. A name is a byte count followed by that many
ASCII bytes, subject to the [identifier rules](DESIGN.md). A point is
three signed 32-bit local coordinates in units of 1/4096 m, widened before
use. Local bounds stay at 65536 units. World coordinates stay outside the
payload. Indices and counts each take one byte.

| Record | Fields in wire order |
| --- | --- |
| Header | `TVCP`, u16 format version 1, u8 asset version 1, counts for materials, parts, bodies and joints, model name |
| Material | Name, u16 friction and u16 restitution in permille |
| Part | Name, u16 damage in permille, u32 break HP with zero for an unbreakable part |
| Body | Name, bone name, u32 grams, centre point, three u64 inertia values, shape count, then those shapes |
| Shape | Name, part index, material index, u16 channel bits, centre point, four i16 XYZW components, u8 geometry tag, geometry payload |
| Joint | Parent and child body indices, u8 collide (0 or 1), parent and child anchor points, three lower and three upper i16 limits in degrees |

Channel pairs from the low bits are movement, damage, attack, cloth and
ragdoll. Ignore, overlap and block use 0, 1 and 2. Reject 3 and any nonzero
reserved bits. Geometry tag 0 carries an i32 sphere radius. Tag 1 carries
an i32 capsule radius and i32 half length. Tag 2 carries a point of box
half extents. Tag 3 carries a count and 4 to 12 convex points. Material,
part, body and per-body shape rows are strictly ordered by ID. Joints are
ordered by child index. Convex point order is retained. The codec has no
unsafe casts, native pointer fields or platform-dependent integers.

## Choice and limits

For these small, fully consumed rigs, one bounded sequential decoder can
use the existing physics types and validation code. JSON remains useful for
diffs and human edits. Compressing JSON would still require resolving
string links at load time. [FlatBuffers](https://flatbuffers.dev/internals/)
offers offset-based access and schema evolution. Revisit a generated or
direct-access layout for larger shared tables, especially if allocation
or partial reads dominate. The current format uses owned names and vectors
and checks rest geometry when loading. It adds no new external dependency.
This is one asset payload. Container indexing, authenticated distribution,
on-demand streaming and GPU upload require separate measurements.

## Measuring a change

The example prints raw batch durations in nanoseconds. Supply one input to
measure a single path, or two equivalent inputs for alternating batches
in one executable. It checks the canonical asset before the paired run.
Keep the JSON input when measuring a prior revision. To reproduce with
the pre-cook implementation, copy the same example into its
`physics/compound/examples` directory in a disposable source copy.
Use different Cargo target directories for the two builds.

Each launch warms up twice, then takes 17 batches of 128 calls per case.
Divide by 128 for the mean cost in one batch. Load includes decoding,
validation, allocation and destruction from a resident byte slice. Placement
builds and drops a fresh world from an already loaded rig, alternating two
nontrivial poses using the real model's bone set. It excludes reading files,
request parsing, solver steps, presentation and GPU work. These repeated
loads estimate the cost of one decode under warm conditions. The built-in
rigs normally pay that cost once per process.

Use separate checks for determinism. Compare the same JSON input and
its TVCP result with `inspect` on the standing, lowered and whip requests.
Compare the shared rig and both presentation rigs byte for byte between
Windows and Linux. Keep the source fixture digest and the old action
outputs for the sample hunt, expedition and checkpoints. A gameplay
change requires a separate comparison against the same rules.

## Local verification

The comparison used the physics code in `e743705` and the same JSON on
both sides. The build used the pinned Rust toolchain. Every input was
cooked independently on Windows x64 and Linux x64 under WSL. The four
payloads matched byte for byte.

| Rig | Bodies | Shapes | Joints | JSON bytes | TVCP bytes |
| --- | ---: | ---: | ---: | ---: | ---: |
| Bellback movement | 2 | 6 | 0 | 2,314 | 404 |
| Warden | 12 | 20 | 11 | 8,082 | 2,128 |
| Fallen guardian | 21 | 48 | 20 | 17,212 | 4,586 |
| Ashwing test fixture | 11 | 20 | 10 | 9,114 | 2,297 |

Reversing the material, part, body, shape and joint tables left all four
payloads identical. Raising friction and restitution separately for each
of ten materials (20 edits) changed only the target u16 field. The three
embedded payloads total 7,118 bytes, down from 27,608 source bytes. This
comparison excludes executable code, alignment and unrelated content.

The original and cooked Windows action builds and the Linux cooked build
agreed on 20 outputs. These cover hunt and frontier runs, inspections, saves
and both HP phase transitions in [rules 3](../../docs/guardian-phases.md).
The three Ashwing inspection requests also matched.

On each OS, CPU reports for guardian collapse, Warden landing and
recovery and the two clip plans (fall and mantle) matched their own
pre-change player byte for byte. Across OSes, the plans matched and
the three reports retained the same combat states, traces and events.
Presentation floats and pose digests in those reports already differed
between Windows and Linux before the change. These checks did not
exercise a GPU.

In an isolated source copy, increasing the Warden leather friction from
720 to 721 and rebuilding changed the landing contact count from 8 to 7.
The state and trace stayed identical. Restoring 720 and rebuilding restored
the exact TVCP bytes and the entire landing report. The Windows player
contained all three TVCP payloads. The three complete source JSON byte
sequences were absent.

### Conditions

Windows x64, Core i5-13500, release profile, one worker on logical CPU 4.
Each rig used the six permutations of three separate executables with
the same benchmark source. Original used the JSON loader from `a1b7389`.
The compound sources and the four input assets were unchanged through
`e743705`. Slots is an intermediate TVCP prototype using numeric links
before the final shared placement keys. Shared is the final implementation.
Both TVCP variants used the same cooked bytes.

Each median and nearest-rank p95 uses 102 timed batch means per case.
A win compares the Shared and Original process medians in the same round.
The host remained in normal use. OS scheduling and CPU clocks varied.
The intermediate executable helps separate the two changes. Use the
Original and Shared columns for a comparison across revisions.

### Warm load in microseconds

| Rig | Original median | Slots median | Shared median | Original p95 | Shared p95 | Faster pairs |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Bellback movement | 9.49 | 2.93 | 3.03 | 13.91 | 5.73 | 6/6 |
| Warden | 38.97 | 9.48 | 9.45 | 48.47 | 11.02 | 6/6 |
| Fallen guardian | 84.86 | 22.62 | 23.16 | 109.95 | 38.59 | 6/6 |
| Ashwing | 68.39 | 31.05 | 31.15 | 96.77 | 54.16 | 6/6 |

### Placement in microseconds

| Rig | Original median | Slots median | Shared median | Original p95 | Shared p95 | Faster pairs |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Bellback movement | 6.86 | 5.66 | 4.33 | 11.24 | 7.83 | 5/6 |
| Warden | 25.96 | 19.51 | 16.21 | 47.06 | 23.09 | 6/6 |
| Fallen guardian | 71.47 | 52.17 | 42.54 | 105.51 | 60.76 | 6/6 |
| Ashwing | 58.23 | 46.46 | 44.27 | 76.48 | 78.49 | 6/6 |

TVCP removes JSON parsing and string reference resolution from loading.
Placement uses the new runtime representation and shared keys. These
measurements apply to this CPU and these operations. Resident memory,
cold I/O, GPU performance, other engines and large streamed scenes were
outside this comparison.

### Full replays on the same Windows host

The replay comparisons used the release action builds at `e743705`
before and after this change. Each round alternated which build went
first on the same logical processor. The Bellback hunt ran 3,600 ticks
and the Emberford expedition ran 3,518. Values are median milliseconds.

| Measurement | Sample | Original | Shared | Faster pairs |
| --- | --- | ---: | ---: | ---: |
| CLI | Bellback | 57.01 | 56.73 | 3/8 |
| CLI | Emberford | 48.83 | 57.99 | 3/8 |
| In process | Bellback | 42.67 | 40.36 | 4/8 |
| In process | Emberford | 36.70 | 35.48 | 6/8 |

The CLI measurement used eight launches per build and sample after one
warm-up. It covers process creation through reading stdout and exit for
`taktvale --read-only hunt run --sample` or its `frontier` counterpart.
All 36 outputs including warm-ups matched the pre-change fixtures.

A local Rust harness timed the same scripted input loops with
`Instant`, including parsing the in-memory sample, constructing the game
and updating its transcript. Each of eight process pairs ran both samples
once for warm-up and seven more times in alternating order. All 256
replays matched the baseline tick count and trace. The in-process
medians use 56 timed replays per build and sample. The pairs compare
process medians.

To isolate scheduling variation between long batches, a final run kept
both processes alive. A controller signalled one replay at a time through
stdin. The timer started inside each process after reading that signal.
Each sample used one warm-up pair and 32 adjacent timed pairs. Each
build went first 16 times. All 132 traces matched.

| Sample | Original median ms | Shared median ms | Median paired change | Faster pairs |
| --- | ---: | ---: | ---: | ---: |
| Bellback | 30.23 | 30.33 | +0.13% | 12/32 |
| Emberford | 26.68 | 26.54 | -0.64% | 22/32 |

Both paired changes were below 1% in magnitude. The larger CLI slowdown
did not recur inside the replay loop. Launch overhead and operating system
load were not independently controlled.

There was no consistent end-to-end speedup. The expedition CLI median
increased in this run and the Ashwing placement p95 also rose. The
measurement supports smaller payloads and faster warm rig loads. A
whole-game speed claim needs further evidence.
