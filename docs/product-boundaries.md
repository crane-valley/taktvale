# Build one product without its neighbours

[Engine foundation](engine-foundation.md#remove-dependencies-and-qualify-the-workflow) · [Build evidence](build-evidence.md#rebuild-from-measured-inputs) · [Operations](project-operations.md)

Ridgewater used to build Bellback to reuse camera, rig and landscape code.
A settlement check also went through the full command suite. We need to
know which inputs each product actually consumes. A smaller binary alone
cannot show that another project's rules or source assets were absent.

## Choose a boundary

| Consumer | Required | Keep outside the production build |
| --- | --- | --- |
| [Cooked pack](../formats/pack/README.md) | Versioned directory, bounded I/O and BLAKE3. Optional [release verification and decryption](release-protection.md) with `protection` | Pack writer and signing seeds, executable inspector, JSON tools, content store, game and renderer |
| [Encounter index](../formats/encounter-index/src/lib.rs) | Fixed TVENCT01 layout, range checks and BLAKE3 | Rules, JSON authoring, playback and publication |
| [Encounter codec](../formats/encounter/src/lib.rs) | Encounter index, full rules and collision data for admission | Player applications, rendering and audio |
| [Settlement check](../action/src/settlement_check.rs) | Camp rules, planner and v1 adapter | Expedition, wildlife, physics, stores and hosts |
| [Expedition check](../action/src/expedition_check.rs) | Mission, hunt, placed save, wildlife, Bellback collision and compound physics | Camp, live voting, party network and stores |
| [Observer](../action/src/observer.rs) | Wildlife plans, views and recorded RWV1 receipts | Live socket code, campaign, hunt and settlement |
| [View library](../viewer/presentation/src/lib.rs) | CPU geometry, traveller rig, poses, wind and projection | Game adapter, GPU device, reference shader and guardian mesh |
| [Game text compiler](game-localization.md) | Standard library and the consuming player's selected catalogs at build time | Runtime translation parsing, other games' catalogs and authoritative game code |
| [Dialogue layout](game-localization.md#dialogue-layout) | Optional Unicode line breaks and grapheme segmentation, caller-supplied measurements | Source catalogs, grammar parser, GPU and game state |
| [Ridgewater](../viewer/ridgewater/Cargo.toml) | Observer, view library and the native stage on Windows | Bellback application, guardian and campaign assets, combat physics and both gameplay codecs |
| [Bellback](../viewer/bellback/src/lib.rs) | View library, game rules, encounter and expedition reads, player-specific rig and dynamics | Ridgewater application and reference renderer |

Bellback and the encounter codec still depend on the full action library.
Their builds can still see camp and network sources. Use the dedicated
checks for replay isolation and the index for structural reads.

The products have separate Cargo roots and share source modules. A
single additive feature set can [unify dependencies](https://doc.rust-lang.org/cargo/reference/features.html#feature-unification)
when consumers build together. Copying the rules into separate programs
would instead make replay agreement depend on parallel maintenance. Keep
the existing CLI and the two narrow entry points on the same [replay
loop](../action/src/scenario/project/replay.rs). This costs extra locks
and some duplicate compilation. Review changed dependencies across all
roots and measure build costs before regrouping them.

### Read an encounter directory

Use `Index::read` on exactly 352 bytes and a trusted directory digest.
`read_index` also checks the length of a seekable input. A successful
range fetch checks just that range. `tables` verifies all seven ranges
and the full length. Never use the identity computed from an untrusted
file as its expected digest. Only the [encounter codec](../formats/encounter/src/lib.rs)
decodes the rules and admits a hunt. The [negative control](../formats/encounter/tests/cook.rs)
passes structural checks with recalculated digests and still fails
admission. Keep content, replay and dependency validation on playable
paths. The existing wire format and cooker entry points are unchanged.

## Check one game

With the [pinned toolchain](development.md#prepare-a-fresh-environment)
and a populated cache, run these commands from the repository root.
Use a private native build lane.

```bash
set -euo pipefail
export CARGO_BUILD_JOBS=1
base="$HOME/taktvale-phase1"
check_product() {
  local package=$1 game=$2
  printf '{"version":1,"game":"%s","observed":{"sample":true}}\n' "$game" |
    bash tools/check.sh artifacts run "$base" cargo readers local -- \
      cargo run --quiet --frozen --manifest-path "action/$package/Cargo.toml" -- inspect 9
}
check_product settlement alder-reach
check_product expedition emberford
```

Each executable reads one v1 document on standard input. Use `check`
for the end or `inspect BOUNDARY` for a position. Compare stdout and
exit status to `taktvale --read-only project` with the same operation and
[document](project-operations.md). The limit is 566,528 bytes. A different
game, a duplicate field and a write command must all fail. Even `inspect 0`
validates a supplied save through its end. Keep the suite for schema,
storage, recovery, live services and MCP. Rebuild all live peers together
when the suite source ID changes. No new compatibility exception applies.

The regional server source list grew from 203 to 208 inputs. The
[regional comparison](build-evidence.md) reported changed rule and
storage sources, no wire or common content changes and an `unknown`
verdict because build inputs changed. Those groups describe source
files. Matching replay bytes do not authorize a rolling upgrade.

## Check the view

[Projection](../viewer/presentation/src/tests.rs) compares the CPU lens
with the four stage rows at off-axis points and both depth planes.
The same tests check a traveller pose and reject a missing encounter
joint. Ridgewater loads only the traveller book. Bellback adds the
guardian through its [own wrapper](../viewer/bellback/src/rig.rs).
That wrapper retains the public reference shader string. The CPU library
and Ridgewater omit the WGSL source. The native stage uses its own HLSL.
Both views use the same basin and meadow functions. They feed a shared
[fauna builder](../viewer/src/expedition/wilds/fauna.rs) from their own
terrain and coat data. Each player owns its camera cues, game clock and
device lifetime.

Check all three [isolated builds](build-evidence.md#rebuild-from-measured-inputs)
and run `bash tools/check.sh locks --frozen`. The production tree uses
normal and build edges. Default products exclude the optional room and
regional TLS dependencies `rustls`, `rcgen` and `aws-lc-rs`. The
[online packager](online-play.md) checks the server's own Cargo metadata
before combining any notices with player packages. It requires those
three dependencies, limits local crates to the action and collision
libraries and rejects the client window, renderer and audio packages.

Ridgewater's lock still includes the action suite
for the multi-game packaging example. Cargo needs that manifest and its
physics manifest to resolve the graph, even with the example omitted.
The isolated player has neither source tree. On Linux, Cargo also needs the manifests
for the D3D12 backend, [Windows process limits](warm-startup.md) and
shader builder to resolve the stage. Check the actual Windows
[kit](ridgewater-kit.md#build-and-exercise-the-archive) independently.

Run the [managed reporter](build-evidence.md#find-affected-products) with
`dependencies ROOT` to check eleven production trees from an offline
cache. The [project workflow](project-workflow.md) includes the default
action tools, the expedition compiler and the Alder Reach player in
addition to the eight earlier checks. The compiler needs the encounter
reader. The settlement player must omit both expedition and encounter
packages. A successful report lists the local packages Cargo actually resolved
for each root and target. Linux checks both targets. On Windows the report
also verifies the native shader compiler dependency. For Ridgewater the
six local packages on Windows are the player, observer, view library,
D3D12 backend, Windows process helper and shader builder. A forbidden or
missing package stops the command.

## Read the change impact

Using `build-report inputs` on both snapshots, Ridgewater went from 854
potentially relevant files to 164. Removing the two edges for the action
and physics manifests made the isolated audit fail on exactly those paths.
The kit went from 893 to 498 files because its packaging example still
depends on the suite. Bellback went from 830 to 847 as it retained its own
rules and adopted the shared library. These are conservative counts of
files whose changes might affect a build. The compiler reads a subset
for any one platform and configuration.

## Measured builds

The table compares the parent `20b4033` with the product split. Input
counts cover measured local files, including manifests and locks,
plus any extra manifests Cargo needs for resolution. Each narrow root
built again with only those files and the external toolchain and package
cache. Linux produced the same input and generated file hashes in
debug and release. The Windows stage reproduced all 15 DXIL entries.

| Product | Linux inputs | Windows inputs | Windows before (bytes) | Windows after (bytes) |
| --- | ---: | ---: | ---: | ---: |
| `taktvale-settlement-check` | 17 | 17 | New | 642,048 |
| `taktvale-expedition-check` | 47 | 47 | New | 1,156,608 |
| `taktvale-ridgewater` | 51 + 4 | 86 + 2 | 3,869,184 | 2,728,448 |
| `taktvale-bellback` | Full rules | Full rules | 8,016,384 | 8,056,320 |

For sizes, use the same Windows x64 toolchain in each package with
`cargo build --release --frozen --bin NAME`. Each player was also
built with the kit flags and checked against its unpacked archive.
The table excludes those static CRT builds. Ridgewater no longer needs
the Bellback player, encounter reader or combat physics. Bellback
uses the shared view library and retains the combat rules.

Use the Windows [Ridgewater](ridgewater-kit.md#build-and-exercise-the-archive),
[cooked Bellback](bellback-stage.md) and [Alder Reach](alder-direct.md)
packaging commands with separate stage keys. Compare every file in each
ZIP with the installation by name, size and SHA-256. The three archives
contained 157, 188 and 159 files respectively, counting `kit.json`.
Run [capture and audit](build-evidence.md) for each installed executable,
including `taktvale-expedition` and `taktvale-camp`. All five matched
their builds. A check of the player alone leaves the other program
in each two-program kit unverified.

### Exercise the failure paths

In a copy of the isolated Linux player inputs, run `cargo tree --frozen
-e normal,build --manifest-path viewer/ridgewater/Cargo.toml`. Remove
one extra manifest at a time. At the product split, restoring all four
manifests restored the same tree. With the shared startup check, repeat
the test with the five current paths in [the isolation list](../tools/check/src/bin/build-report/isolate.rs).
Omitting any one of them stopped resolution, including the Windows process
helper on Linux.

Use a disposable copy and restore it between checks. In Ridgewater's
manifest, first make the packaging dependency on the action suite a
build dependency. Then try it only in the Windows target dependencies.
Both mutations failed `dependencies` on Linux with the action and
compound packages listed as unexpected. The second case needs the
Windows target query even on a Linux host.

Leave the Cargo graph alone for the next two checks. Embed
`hunt/bellback.physics.json` with `include_bytes!` in the settlement
entry point or `../../art/bellback.tvr` in Ridgewater's `src/main.rs`.
Each `isolate` run rejected the corresponding file in the compiler
inputs. Restoring the clean source gave the original dependency report.
These checks cover direct inclusion. They do not trace arbitrary
filesystem access by build scripts.

## Reproduce the comparison

The first baseline was `c767711`. We repeated the checks on `20b4033`.
Use two checkouts with separate artifact keys, the same compiler and
matching inputs. Make edits in a scratch copy so the original documents
stay intact. Run these checks before adopting a release requirement.

1. Compare the original suite, the rebuilt suite and the two dedicated
   programs. Use the samples at 0, 9 and the end, a matching pair,
   malformed and duplicate keys, a past-end position and the first
   changed command in [settlement](../action/settlement/tests/check.rs)
   and [expedition](../action/expedition/tests/check.rs). Reuse the
   [brief and save cases](../action/tests/cli/mcp/projects.rs) with a
   16-input checkpoint. Check the stage transitions at 900, 901, 3251,
   3252 and 3518. Compare two placements one tick apart at and above
   9,007,199,254,740,991. Corrupt the world clock and the save trace.
   All 37 comparisons on Windows matched, including exit statuses
   0, 2, 3 and 5. The changed inputs first differed at boundaries 2
   and 5. The placement change was visible at boundary 0. Linux reproduced
   all 37 Windows results in both the suite and the dedicated programs,
   in debug and release builds.
2. On Windows use Ridgewater `reference action/examples/ridgewater.json 0 0 205 sample.rwv`,
   then `verify`, `compose`, `check`, `shoot` and `audit` with the
   [three-moment brief](../viewer/ridgewater/examples/three-moments.json).
   Use Bellback `plan`, `inspect` and `shot` at `flare` in the default
   scene and `hearth` with `--scene viewer/bellback/examples/trail.json`.
   On an RTX 4070 Ti, the recording, eight JSON outputs and five D3D12
   PNGs matched byte for byte. This sample covers both combat and travel.
   It does not establish frame time, cold startup or cross-device equality.
   Linux reproduced the recording, the four Ridgewater reports, the
   album audit and both shot plans. Each system preserved its own
   `inspect` output. Cross-system joint digests differed in both shots.
   At `flare` the largest mantle angle difference was under 0.0001
   degrees. Both differences were present before the split.
3. On Windows use the [Alder Reach cameras](alder-direct.md) with
   `--lean --light dusk shots end` and the Hearthstead brief. Both players
   produced the same plan, resolved cameras and PNGs of the mill and
   fireside at boundary 83. Each verified both albums. The Windows-only
   village renderer now selects the original traveller model explicitly.
   Its model digest and drawing code use the same bytes. The only field
   that changed in `capture.json` was `binary`, which matched the SHA-256
   of the corresponding executable.
4. Cook [Bellback](../action/examples/bellback.json), the
   [Emberford mission](../action/examples/emberford.json) and the
   [dusk view](../viewer/bellback/examples/dusk.json). Lower health
   from 2600 to 2599 and compare a full cook, `recook` and `update`.
   All three produced the same 636-byte edited encounter. The encounter
   table changed and the other six were reused. Separately, change the
   flare azimuth from −35 to −34 degrees. The view bytes and camera
   changed, while state and trace stayed equal. All 22 files, including
   the original and edited cooks and their run or check receipts, matched
   between revisions.

Use the [project workflow](project-workflow.md) to check edit, replay,
recovery, clean packaging and undo across both games. Keep the
[independent trials](roadmap.md#how-to-evaluate-usability) separate.
