# Build one product without its neighbours

[Engine foundation](engine-foundation.md#remove-dependencies-and-qualify-the-workflow) · [Build evidence](build-evidence.md#reject-sources-of-another-game) · [Operations](project-operations.md)

Each game has a [package of its own](adr/0010-one-crate-for-each-game.md). A
player, a check or a tool depends on the games it needs, and Cargo keeps the
others out. A smaller binary alone cannot show that another project's rules or
source assets were absent, so the build report also checks the measured files.

## Choose a boundary

| Consumer | Required | Keep outside the production build |
| --- | --- | --- |
| [Cooked pack](../formats/pack/README.md) | Versioned directory, bounded I/O and BLAKE3. Optional [release verification and decryption](release-protection.md) with `protection` | Pack writer and signing seeds, executable inspector, JSON tools, content store, game and renderer |
| [Alder Reach rules](../action/settlement/Cargo.toml) with [their check](../action/settlement/src/bin/check.rs) | Camp rules, planner and v1 adapter. Stores, sessions and observations with `host` | Expedition, wildlife and physics. Without `host` also stores and hosts |
| [Emberford rules](../action/expedition/Cargo.toml) with [their check](../action/expedition/src/bin/check.rs) | Mission, hunt, placed save, wildlife, Bellback collision and compound physics. Party, stores and observations with `host` | Camp. Without `host` also party network and stores |
| [Host library](../action/host/Cargo.toml) | [Journal and session](world-journal.md), codec, files and locks, project writes and the observation feed | Rules of any game |
| [View library](../viewer/presentation/src/lib.rs) | CPU geometry, traveller rig, poses, wind and projection | Game adapter, GPU device, reference shader and guardian mesh |
| [Game text compiler](game-localization.md) | Standard library and the consuming player's selected catalogs at build time | Runtime translation parsing, other games' catalogs and authoritative game code |
| [Dialogue layout](game-localization.md#dialogue-layout) | Optional Unicode line breaks and grapheme segmentation, caller-supplied measurements | Source catalogs, grammar parser, GPU and game state |

The [Alder Reach](../viewer/alder-reach/Cargo.toml) and
[Emberford](../viewer/emberford/Cargo.toml) players depend on their own rules
with the feature `host`. Only the [action package](../action/Cargo.toml) with the
command suite and the rooms depends on both games.

The packages share one workspace and lock.
[Features unify](https://doc.rust-lang.org/cargo/reference/features.html#feature-unification)
when several members build together, so `cargo test --workspace` enables `host` in
both games. Build one package alone to check its rules without a host. Both
entry points of a game use the same [replay loop](../action/replay/src/replay.rs).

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
when the [rules or the protocol](world-journal.md#who-may-join) change.

## Check the view

[Projection](../viewer/presentation/src/tests.rs) compares the CPU lens
with its four clip rows at off-axis points and both depth planes.
The same tests check a traveller pose and reject a missing joint. The
library has no shader source. Each game has its own HLSL.

[Audit both checks](build-evidence.md#reject-sources-of-another-game)
and run `bash tools/check.sh locks --frozen`. The production tree uses
normal and build edges. Default products exclude the optional room
dependencies `rustls`, `rcgen` and `aws-lc-rs`. The
[online packager](online-play.md) checks the server's own Cargo metadata
before combining any notices with player packages. It requires those
three dependencies, limits local crates to the action workspace and the
collision library and rejects the client window, renderer and audio packages.

Run the [managed reporter](build-evidence.md#find-affected-products) with
`dependencies ROOT` to check the production trees from an offline
cache. The [project workflow](project-workflow.md) includes the default
action tools and the Alder Reach player. A successful report lists the
local packages Cargo actually resolved for each root and target. Linux
checks both targets. On Windows the report also verifies the native shader
compiler dependency. A forbidden or missing package stops the command.

## Measured builds

These counts cover the local files that `build-report capture` measured for
Windows x64 release builds, including manifests and locks. The first column
is `26aae64`, where both players linked one library with both games.

| Product | Inputs before | Inputs after | Release before (bytes) | Release after (bytes) |
| --- | ---: | ---: | ---: | ---: |
| `taktvale-alder` | 359 | 225 | 4,341,248 | 4,441,600 |
| `taktvale-emberford` | 357 | 284 | 4,918,784 | 5,012,480 |
| `taktvale-settlement-check` | 19 | 23 | 795,648 | 932,352 |
| `taktvale-expedition-check` | 49 | 81 | 1,315,328 | 1,468,416 |

The players no longer read a rule of the other game. The checks read the whole
rule crate of their game, where they took single files before. Each
executable grew by 90 to 160 KB.

### Exercise the failure paths

Use a disposable copy and restore it between checks. Embed
`expedition/content/bellback.physics.json` with `include_bytes!` in the
settlement check. `build-report audit` must list that file under `forbidden`.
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
