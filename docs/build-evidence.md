# Explain a build and compare two releases offline

[Foundation](engine-foundation.md#build-inputs-and-dependents) · [Toolchain and locks](development.md#check-cargo-dependencies) · [Combat witness](combat.md)

Use [build-report](../tools/check/src/bin/build-report/main.rs) to answer three questions.
Which products might a change affect? Which local packages does each
bounded product need? What evidence distinguishes two
builds of the regional server? A source ID, an executable and a world save
answer different questions. Keep the original binaries, saves, build
records and proof outputs.

The report is advisory. It never selects CI jobs, changes a save, admits
a peer or runs an installed player. Build and inspect trusted source
snapshots only. Cargo executes local build scripts during capture.
Use a stable, clean snapshot, an isolated native target directory and the
pinned toolchain on each host. Populate the dependency cache first.
Keep outputs outside the source tree. One job is sufficient.

## Find affected products

Run the [managed reporter](artifact-retention.md#project-commands) from
one fixed checkout against both revisions. Keep the evidence directory
outside the managed build. The wrapper leaves stdout for the report.
Set `before` and `after` to paths. The shell examples use a populated
Linux development environment and two checkouts with native Git metadata.

```bash
set -euo pipefail
export CARGO_BUILD_JOBS=1
out=$(mktemp -d "$HOME/build-evidence.XXXXXXXX")
report_build() { bash tools/check.sh build-report "$@"; }
report_build inventory "$before" > "$out/before.json"
report_build inventory "$after" > "$out/after.json"
report_build dependencies "$after" > "$out/dependencies.json"
report_build inputs "$out/after.json" crate:action > "$out/server-inputs.json"
report_build impact "$out/before.json" "$out/after.json" > "$out/impact.json"
```

Each inventory reads the **current bytes** of indexed paths. A staged
deletion removes a path from the index. A listed but missing file is an
error. To use an older revision without checking it out, pair its
[Git path list](https://git-scm.com/docs/git-ls-tree) with an archive of
that exact tree. Use a shell that preserves binary output. The list option
also works when only the source snapshot is visible to the build host.

```bash
mkdir "$out/snapshot"
git archive "$rev" | tar -xf - -C "$out/snapshot"
git ls-tree -rz --name-only "$rev" > "$out/names.nul"
report_build inventory "$out/snapshot" "$out/names.nul" > "$out/snapshot.json"
```

* Cargo metadata supplies manifests, target roots, build and development
  dependencies, features and platform conditions. The inventory takes
  the union of local edges. For a workspace each package owns its targets
  and shares the workspace manifest, lockfile and all member manifests.
  Each `checks:` root includes examples and tests.
  Resolving a package also reads manifests for development dependencies
  and siblings' path dependencies, including their transitive normal and
  build dependencies. The package tracks these definitions without
  taking ownership of unrelated source files.
  Declare cross-project fixtures on the consuming check. For example,
  `checks:formats/expedition` reads the Bellback campaign and trail,
  and `checks:tools/assets` reads the shader and action locks. Changing these
  files reaches the tests without making them production inputs of
  the tested crate.
  Keep running [locked resolution](development.md#check-cargo-dependencies)
  separately.
* [Product recipes](../tools/check/src/bin/build-report/products.json)
  add shared paths, generators, offline shader compilation, proof staging
  and packaging. `needs` points from a consumer to prerequisites. A trailing
  slash includes a subtree. External inputs such as the compiler, raw art
  and distribution tools need separate evidence. The reporter uses its
  embedded recipes for revisions that predate this file and labels them
  with `embedded_recipes` and a recipe digest.
* `inputs` lists the selected consumer, its transitive prerequisites, the
  external requirements and the expected hash of each repository file.
  Try `shader:stage`, `kit:passage` or `proof:combat`. For an independent
  check, copy only the listed files from the trusted revision into an
  empty tree, preserving paths and checking hashes. Use fresh target
  directories to capture the binary there and in the complete tree.
  Check both against the same inventory. Investigate any differences,
  including optional inputs whose absence changed a default.
* `impact` walks both graphs. Inspect `changes`, `changed_consumers`,
  `affected`, `unknown` and `unmatched_patterns`. A move contributes a
  removal and an addition. An edge can disappear while the input bytes
  remain unchanged. Keep an old owner in the review. The broad shared
  viewer and example edges intentionally overestimate impact. A Markdown
  file can supply [installed credits](forest-pack.md#credits-and-terms).

All records use format 1. The inventory and capture envelopes include
a SHA-256 of the serialized data for detecting accidental changes. Store
the full record. A checksum alone cannot establish who produced it.

## Check actual builds

Choose a fresh `TAKTVALE_BUILD_KEY` for each source revision you capture,
even when the reporter checkout stays the same. The capture command builds
one binary for the native x86-64 host, with locked offline dependencies,
an explicit target, no default features and the baseline release flags
for that OS. Add `--release` for an optimized build and `--region-tls`
for the optional regional transport. For a [private play kit](online-play.md),
capture `taktvale-online`, `taktvale-camp --online-play`, `taktvale-bellback`
and `taktvale-alder` separately against the same installation. For the
dedicated `--online-server` archive, capture just `taktvale-online`.
The check rejects the scene, a player binary or another payload outside
the server inventory. The
[product list](../tools/check/src/bin/build-report/capture.rs) selects the
room service feature automatically and specifies the forest and room viewers.
Use the same settings as the artifact under review.

```bash
(
  revision=$(git rev-parse --verify HEAD)
  export TAKTVALE_BUILD_KEY="capture-$revision"
  report_build inventory . > "$out/tree.json"
  report_build capture . taktvale-party > "$out/party.json"
  report_build audit "$out/tree.json" "$out/party.json"
  report_build capture . taktvale > "$out/cli.json"
  report_build audit "$out/tree.json" "$out/cli.json"
)
```

In PowerShell 7.4 or newer, use the Windows toolchain, configure the
[shader compiler](direct-forest.md) and prepare `$Artifacts` and `$Scratch`
using the [launcher setup](artifact-retention.md#project-commands).
Set `$Evidence` to an existing private directory outside the managed
build. Set `$kit` to the directory **containing** a pristine
`kit.json`. Use a matching [Bellback kit](cooked-views.md) for this example.

```powershell
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$env:CARGO_BUILD_JOBS = '1'
$previousKey = $env:TAKTVALE_BUILD_KEY
try {
    $env:TAKTVALE_BUILD_KEY = "capture-$(git rev-parse --verify HEAD)"
    & $Artifacts project $Scratch . build-report inventory . > "$Evidence/tree.json"
    & $Artifacts project $Scratch . build-report dependencies . > "$Evidence/dependencies.json"
    & $Artifacts project $Scratch . build-report capture . taktvale-bellback --release --kit $kit > "$Evidence/client.json"
    & $Artifacts project $Scratch . build-report audit "$Evidence/tree.json" "$Evidence/client.json"
} finally {
    $env:TAKTVALE_BUILD_KEY = $previousKey
}
```

Capture includes the compiler and Cargo versions, dependency units and
features, profile, requested flags, target, local manifests, root lock,
toolchain pin, source hashes, generated bytes and executable SHA-256.
Distinguish these levels of evidence.

| Source of evidence | What to inspect |
| --- | --- |
| Declared | Product graph, [build script watches](https://doc.rust-lang.org/cargo/reference/build-scripts.html#change-detection), external requirements and the legacy ordered list. A watch can cover a file the compiler never opened. |
| Compiler and generator records | [Cargo messages](https://doc.rust-lang.org/cargo/reference/external-tools.html#build-script-executed), [dependency files](https://doc.rust-lang.org/cargo/reference/build-cache.html#dep-info-files) and compiler-unit inputs. The binary unit must match the promoted executable by digest. Library inputs include host and target units. |
| Measured bytes | Hash local inputs, consumed generated files, the executable, SDK and installed files. Review `declared_but_unobserved`, including inactive paths. |
| Independent controls | Alter one input on a copy. Remove an edge, compare actual outputs or cross-check a separately generated proof record. |

`audit` returns a failing status for stale inputs, missing required
artifacts, unmapped measured inputs, forbidden dependencies or unmatched
recipe patterns. It checks for graphics dependencies in the headless build
and the reference renderer in native players. A clean result covers one
configuration. The compiler layout is specific to the pinned Cargo.
Ambiguous binary dependency files, unknown external build paths and
unsupported layouts require investigation. There is no general file-open
trace. Linker and SDK internals, ambient configuration and arbitrary
build-script reads can escape this view.

### Rebuild from measured inputs

For the [narrow products](product-boundaries.md), run the following from
the trusted checkout. Keep `out` and the managed target outside the source.
Use the same checkout for the inventory and both builds. Add `--release`
after the binary name to compare release builds.

```bash
report_build inventory . > "$out/local.json"
for bin in taktvale-settlement-check taktvale-expedition-check taktvale-ridgewater; do
  report_build isolate . "$bin" > "$out/$bin.json"
  report_build audit "$out/local.json" "$out/$bin.json"
done
```

`isolate` builds the named binary, checks required and forbidden source
inputs and copies the measured local files into an empty temporary tree.
It includes five additional manifest paths for Ridgewater's development
and native dependencies, counting overlaps once. The Linux build needs
`rhi/windows/Cargo.toml` to resolve the stage dependency even though it
compiles no Windows helper code. The second build starts with an empty
target directory. Both builds use the same host tools and frozen registry.
A difference in source hashes, compilation units, generated payloads or
SDK evidence fails the command. The stage Rust wrapper uses a per-build
directory name. Check each include against the verified manifest and
compare every DXIL payload before ignoring that directory name.
The executable digest in the report belongs to the second build. Executable
byte equality is a separate question.

`audit` checks every file in `isolated_inputs` for a matching hash and a
path to the product in the inventory, including manifests used only for
resolution. The temporary directory is removed after the check. This is
an input test for trusted sources. A program could still use an external
absolute path or access the network. Keep ordinary captures and installed
kit checks for the other products.

### Generated data, proof and distribution

* `generated` lists consumed outputs relative to each producer's output
  directory. The common collision rig comes from the action build. The
  Bellback player also requires both client rigs. A shader build records
  generated Rust, the manifest, bytecode and tools. Check the stage HLSL
  separately from the ordered forest WGSL parts, joined source, translated
  HLSL and DXIL. The [shader check](../tools/check/src/bin/build-report/shaders.rs)
  reconciles the SDK files and the DXIL set in compiler inputs with the
  manifest and verifies its content identities. It does not independently
  reimplement translation or measure pixels.
* Use `--kit` on **each** executable that needs attribution. The full
  extracted file list must agree with the kit manifest. Compare the same
  package ID across binaries. Match each selected executable to the file
  built from source. The [packaging check](../tools/check/src/bin/build-report/package.rs)
  also checks notices, selected guide and scene inputs, forest credits,
  and the standalone action archive's compiler and dependency licenses.
  For a cooked forest it checks the pack directory, binding to the site and
  each site section. For cooked Bellback it checks the common product and
  the four view receipts against their authoring files. For a passage kit,
  check the combined game sections, editable scene and settlement transfer
  seal and recorded tip. Keep the packer's own archive and installed
  checks. A staged inventory cannot show which files a particular play
  session read or prove how an external asset was produced.
* On the pinned Linux host run the independent suite, then pass the
  directory printed after `Evidence` to the reporter. Leave its
  `workspace`, logs, inputs and outputs intact.

```bash
bash tools/check.sh combat
report_build proof "$out/tree.json" "$evidence"
```

The [proof reader](../tools/check/src/bin/build-report/graph/proof.rs)
checks the exact staged input set and bytes against `proof:combat`, the
producer record, executable, theorem and verdict, input framing, complete
Rust and Rattle output streams, and both negative diagnostics. The
[existing runner](../tools/check/src/main.rs) builds the proof, checks
for unexpected axioms and runs the programs. The reader checks the
retained files without executing them. Other proof suites have declared
staging edges only.

## Compare two party builds

```bash
report_build compare "$out/party-a.json" "$out/party-b.json"
```

Use two `taktvale-party` captures. Check each against its own inventory
first. Inspect `candidate`, `differences`, `tool_changes`,
`evidence_gaps` and `follow_up` in the JSON. A successful comparison
command means the comparison ran. **Every result has
`can_authorize: false`.** The original [voter](../action/src/frontier/world/handoff/quorum/network.rs)
and [client](../action/src/frontier/world/handoff/quorum/route.rs)
predicates stay in force. Continue deploying verified matching builds.

| Identity | Scope |
| --- | --- |
| `source` | Existing `ACTION_SOURCE`. Recompute SHA-256 over each little-endian u64 length and file bytes in that revision's [build order](../action/build.rs). Compare the watches, Cargo environment and embedded value. `legacy_source_equal` tests only this part of admission. |
| `build`, `binary` | Domain-separated build record and the actual executable hash. A fresh build can differ in generated directory names or other build metadata. |
| `portable` | Conservative rule and common-content fingerprints for the party server. Include the cooked collision bytes. Keep the mission, commands, clocks and save digest with each replay. |
| `wire`, `storage` | Separate fingerprints for protocol and persistence implementations. They flag changes for review, including changes within a version. Reader and protocol versions still require their own tests. |
| `presentation`, `package` | Client-side inputs, cooked client data and shader receipts, and a separate inventory of installed files. Compare the packaged views when assessing camera changes. |

The action suite generates [two wire codecs](wire-schema.md) in
`$OUT_DIR/frames.rs`. The capture names this file `action/frames.rs`.
The graph records
`generated:frames.rs` and the audit checks the build script, definition,
generator and emitted file. The wire fingerprint includes the schema,
generator and generated bytes. Older captures have none of these inputs.
The separate expedition and settlement checks do not compile the codecs.

The [offline classifier](../tools/check/src/bin/build-report/region.rs)
uses a narrow exception for reviewed tooling that is absent from the
server's compiled units. Mixed inputs remain relevant. Content and
implementation fingerprints can change even for a harmless edit.
Missing evidence, unknown generated data, changes of compiler, host,
flags, features, dependency selection or build recipe require investigation
(`unknown`). A `match` calls for replay. A `mismatch` keeps the
pair separate. No result overrides protocol, member, cluster, transport,
storage or world checks. A released profile still needs a reviewed mapping
from trusted build records and independent replay evidence.

## Review observations

### Dependency changes

The review at [1c4b615](https://github.com/crane-valley/taktvale/tree/1c4b6153bd91625dc56fc854bd318153d27744cc)
found 20 manifests, 36 local dependency declarations and 75 consumers
including generators and checks. The following first-parent comparisons
used Git archives, the matching path lists and the same embedded recipes
on both sides. Counts include additions. The unclassified changes were
documentation and one ignore file. A broad hit invites inspection.
It does not establish that a binary changed.

| Before | After | Paths changed | Unknown | Potential consumers |
| --- | --- | ---: | ---: | ---: |
| c1a4ce9 | 6193b57 | 9 | 4 | 20 |
| 6193b57 | 11b21db | 38 | 6 | 37 |
| 11b21db | 07c29da | 21 | 2 | 30 |
| 07c29da | 77eee55 | 32 | 7 | 42 |
| 77eee55 | 1c4b615 | 36 | 8 | 20 |
| 1c4b615 | 280229a | 26 | 6 | 40 |

At `c1a4ce9` and `6193b57` the forest compatibility tool used
`viewer/src/forest_pack.rs`. The embedded recipe also looks for the
`viewer/src/forest_pack/` subtree added in [the forest cook](https://github.com/crane-valley/taktvale/pull/207).
Those two archives report that missing pattern. The other five match
all patterns.

An earlier [move](https://github.com/crane-valley/taktvale/pull/63)
from `action/src/camp/store/files.rs` to `action/src/publication.rs`
registered as a removal and an addition, both owned by `crate:action`.
Many current inputs were absent at that point. Inspect the unmatched
patterns before drawing conclusions from old snapshots.

On a separate copy, remove `packer:playkit` from the needs of
`kit:ridgewater`. The actual kit still exists. Its audit lost the
connection to four source files, the three notices and license inputs
and `viewer/examples/playkit/RIDGEWATER.md`. In another copy remove
`viewer/src/expedition/wind.wgsl` from `crate:tools/forest-shaders`,
a prerequisite of `shader:forest`. The same file remained visible
through `shared:view`. Auditing the captured forest
player identified the missing shader edge with no stale files. The
[graph tests](../tools/check/src/bin/build-report/graph/tests.rs)
exercise the same distinction for generated data.

The Windows release checks at `1c4b615` covered Ridgewater (157
installed files), cooked Bellback (188, including both executables) and
cooked Fir Creek (210). All four binaries from [Copper Wake](passage-kit.md)
matched the same 178-file kit. There were 15 stage and 24 forest DXIL entries.
The forest cook carried 36,266 placements. The separate action archives
had 39 files on Windows and 40 on Linux. Keep counts as observations.
Verify the manifest contents on the next build.

For the same revision, `inputs` selected 263 repository files for
`crate:action`. On Windows and Linux a clean target built the default
debug party server from that selection. The full tree and the selected
files yielded the same 194 captured inputs per OS. The common cooked
rig matched across all four builds. Each pair differed in executable
bytes (`unknown`). Windows binaries contained different source paths
and PE timestamps. Those observations do not account for every byte.

A local combat run during this change matched 355 staged inputs. The
two implementations produced identical 2,050,880-byte output streams
for 7,848 cases and 102,544 ticks. Both negative controls failed at the
expected checks. The staging set contains the checker itself. Changes
to the checker require fresh evidence for the new revision. The reader
refused to attribute that run to a later inventory.

### Compare the old source predicate with the candidate

The following controls use [77eee55](https://github.com/crane-valley/taktvale/tree/77eee55c9e57f47916c7bf2e76e59f1e7017ccef)
in isolated source copies. Reproduce A by extracting `action`,
`physics/compound` and `toolchain.lock` from that revision. Start each
variation from A and rebuild the same debug target. The unchanged list
contains 180 ordered inputs. In the default party build on both systems,
13 compiler inputs were outside the hash. See
`action.compiler_inputs_outside_hash` in the capture.

* Three embedded examples were absent from the list, the cedar task,
  crossing hearth and frostbank relay JSON files.
* The executable includes `src/bin/party/lobby.rs`. Its action library also
  compiles seven crossing sources (audit, compose, orders, path, lobby,
  handshake and survey) and both frontier contact and evasion sources.
* The inverse set, `hashed_outside_compiler`, contained 37 files, including
  CLI and MCP code, inactive TLS sources, manifests, a lock, schemas,
  examples and the input to the collision cooker. An indirect generator
  input can be essential. Do not prune this list by subtraction.

| Change from A | Legacy source equal | Candidate | Reason to inspect |
| --- | --- | --- | --- |
| Same capture | Yes | match | Replay baseline |
| B, change only the leading comment in `action/src/mcp.rs` | No | match | Tooling outside the party compiler units |
| In `crossing/lobby/handshake.rs`, change `PENDING` from 8 to 7 | Yes | mismatch | Compiled wire input outside the legacy list |
| In `space3.rs`, change `STEP` from 1280 to 1281 | No | mismatch | Movement rules |
| Change plate friction from 360 to 361 in `bellback.physics.json` | No | mismatch | Both source and cooked common bytes changed |
| In regional `route.rs`, emit version 99 | No | mismatch | Wire |
| In world `record.rs`, set `VERSION` to 99 | No | mismatch | Storage |
| Change host or enable `region-tls` | Yes | unknown | Different build evidence |

The edits in the table were compiled on Windows. The A and B pair was
also compiled on Linux. With A and B as receivers on both systems, the
seven default source tags in the table gave the predicted results for
both voter `Probe` and client `Locate` (56 local checks). These tests used
the existing loopback test listeners with a fixed cluster and valid
endpoints. They submitted no inputs or votes. The crossing lobby
difference establishes a coverage gap. Its effect on an actual
expedition would need a separate behavioral test.

With [individual region players](https://github.com/crane-valley/taktvale/pull/211)
at `280229a`, the ordered list grew to 182. The two new entries were
`quorum/roster.rs` and `quorum/route/players.rs`. The same 13 inputs
remained outside the legacy list. In the Windows and Linux party builds,
38 listed files were outside direct compiler inputs by default and 35 with
`region-tls`. Both feature choices emitted the same legacy source tag.
The report calls the pairing `unknown`. A comparison across the merge
also reports changes to the build recipe, wire and storage inputs.

### Roll back on disposable copies

The A and B builds based on `77eee55` shared the mission digest
`6e69cd28ef8bcb0ceb01b524f8a6612f9fc3bb4ee39e7ea183fee724edcc21d2`.
For each build use the [world checkpoint commands](world-checkpoint.md#stop-during-combat-and-resume).
Keep an uninterrupted A run and export the checkpoint at 900. Resume
that file with B to 1801. Return B's save to A and finish at 3518.
Use both same-host paths and both round trips across Windows and Linux.
The final world digest was
`efc46c8b565ea2731f10e1c190d64464836e86d00521d4986dac933cc83dc77e`
in all four cases. Truncation and a version-99 copy were refused.
An independent trace printed the boundary, `Game::digest()` and
`Game::trace()` separated by spaces with LF after each line, starting at
zero. The four 3,519-line streams had SHA-256
`5146d0f56a6c5f50f0777ab2be61f3f72670b5e79c6b5dfe7212c025b2323449`.

A separate test-only harness split the [interrupted publication test](../action/src/frontier/world/handoff/store/tests.rs)
between three invocations in each OS. Use its `circuit(42, false)`
fixture and an isolated directory per case. Keep each directory across
all three invocations.

1. Create the seed with A. For a commit interruption, prepare the transfer
   with A as well.
2. With B, arm the existing `regions.json` write fault before preparing or
   confirming. Repeat for `partial`, `flushed`, `verified` and `replaced`.
   Expect a storage error at each point.
3. Reopen with A. A prepared step is pending only after replacement.
   A confirmation advances from 0 to 1 only after replacement. Retry
   missing work and confirm twice. Require the same receipt and unchanged
   record bytes on the second confirmation.

All sixteen exports agreed at boundary 1 without a duplicate effect.
These were simulated write errors in the single-writer coordinator.
Physical power loss, a distributed upgrade, an authenticated mixed-version
session and independent machine recovery remain open. Never roll back
a live voter log.
