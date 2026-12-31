# Build one product without its neighbours

[Engine foundation](engine-foundation.md#remove-dependencies-and-qualify-the-workflow) · [Build evidence](build-evidence.md#rebuild-from-measured-inputs) · [Operations](project-operations.md)

A settlement check used to go through the full command suite. We need to
know which inputs each product actually consumes. A smaller binary alone
cannot show that another project's rules or source assets were absent.

## Choose a boundary

| Consumer | Required | Keep outside the production build |
| --- | --- | --- |
| [Cooked pack](../formats/pack/README.md) | Versioned directory, bounded I/O and BLAKE3. Optional [release verification and decryption](release-protection.md) with `protection` | Pack writer and signing seeds, executable inspector, JSON tools, content store, game and renderer |
| [Settlement check](../action/src/settlement_check.rs) | Camp rules, planner and v1 adapter | Expedition, wildlife, physics, stores and hosts |
| [Expedition check](../action/src/expedition_check.rs) | Mission, hunt, placed save, wildlife, Bellback collision and compound physics | Camp, party network and stores |
| [Observer](../action/src/observer.rs) | Wildlife plans, views and recorded RWV1 receipts | Live socket code, campaign, hunt and settlement |
| [View library](../viewer/presentation/src/lib.rs) | CPU geometry, traveller rig, poses, wind and projection | Game adapter, GPU device, reference shader and guardian mesh |
| [Game text compiler](game-localization.md) | Standard library and the consuming player's selected catalogs at build time | Runtime translation parsing, other games' catalogs and authoritative game code |
| [Dialogue layout](game-localization.md#dialogue-layout) | Optional Unicode line breaks and grapheme segmentation, caller-supplied measurements | Source catalogs, grammar parser, GPU and game state |

The [Alder Reach](../viewer/alder-reach/Cargo.toml) and
[Emberford](../viewer/emberford/Cargo.toml) players still depend on the
full action library. Their builds can see each other's rules and network
sources. Use the dedicated checks for replay isolation.

The products have separate Cargo roots and share source modules. A
single additive feature set can [unify dependencies](https://doc.rust-lang.org/cargo/reference/features.html#feature-unification)
when consumers build together. Copying the rules into separate programs
would instead make replay agreement depend on parallel maintenance. Keep
the existing CLI and the two narrow entry points on the same [replay
loop](../action/src/scenario/project/replay.rs). This costs extra locks
and some duplicate compilation. Review changed dependencies across all
roots and measure build costs before regrouping them.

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

## Check the view

[Projection](../viewer/presentation/src/tests.rs) compares the CPU lens
with its four clip rows at off-axis points and both depth planes.
The same tests check a traveller pose and reject a missing joint. The
library has no shader source. Each game has its own HLSL.

Check both [isolated builds](build-evidence.md#rebuild-from-measured-inputs)
and run `bash tools/check.sh locks --frozen`. The production tree uses
normal and build edges. Default products exclude the optional room
dependencies `rustls`, `rcgen` and `aws-lc-rs`. The
[online packager](online-play.md) checks the server's own Cargo metadata
before combining any notices with player packages. It requires those
three dependencies, limits local crates to the action and collision
libraries and rejects the client window, renderer and audio packages.

Run the [managed reporter](build-evidence.md#find-affected-products) with
`dependencies ROOT` to check the production trees from an offline
cache. The [project workflow](project-workflow.md) includes the default
action tools and the Alder Reach player. A successful report lists the
local packages Cargo actually resolved for each root and target. Linux
checks both targets. On Windows the report also verifies the native shader
compiler dependency. A forbidden or missing package stops the command.

## Measured builds

Input counts cover measured local files, including manifests and locks,
plus any extra manifests Cargo needs for resolution. Each narrow root
built again with only those files and the external toolchain and package
cache. Linux produced the same input and generated file hashes in
debug and release. The parent of the split was `20b4033`.

| Product | Linux inputs | Windows inputs | Windows release (bytes) |
| --- | ---: | ---: | ---: |
| `taktvale-settlement-check` | 17 | 17 | 642,048 |
| `taktvale-expedition-check` | 47 | 47 | 1,156,608 |

For sizes, use the same Windows x64 toolchain in each package with
`cargo build --release --frozen --bin NAME`.

### Exercise the failure paths

Use a disposable copy and restore it between checks. Embed
`hunt/bellback.physics.json` with `include_bytes!` in the settlement
entry point. The `isolate` run must reject that file in the compiler
inputs. Restoring the clean source gives the original dependency report.
This covers direct inclusion. It does not trace arbitrary filesystem
access by build scripts.

## Reproduce the comparison

Use two checkouts with separate artifact keys, the same compiler and
matching inputs. Make edits in a scratch copy so the original documents
stay intact. Compare the original suite, the rebuilt suite and the two
dedicated programs. Use the samples at 0, 9 and the end, a matching pair,
malformed and duplicate keys, a past-end position and the first
changed command in [settlement](../action/settlement/tests/check.rs)
and [expedition](../action/expedition/tests/check.rs). Reuse the
[brief and save cases](../action/tests/cli/mcp/projects.rs) with a
16-input checkpoint. Check the stage transitions at 900, 901, 3251,
3252 and 3518. Compare two placements one tick apart at and above
9,007,199,254,740,991. Corrupt the world clock and the save trace.

At the split, all 37 comparisons on Windows matched, including exit
statuses 0, 2, 3 and 5. The changed inputs first differed at boundaries 2
and 5. The placement change was visible at boundary 0. Linux reproduced
all 37 Windows results in both the suite and the dedicated programs,
in debug and release builds.

Use the [project workflow](project-workflow.md) to check edit, replay,
recovery, clean packaging and undo. Keep the
[independent trials](roadmap.md#how-to-evaluate-usability) separate.
