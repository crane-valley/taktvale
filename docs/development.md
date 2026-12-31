# Phase 1 development on x86-64 Linux

To change a mission, replay it and produce a verified ZIP, start with
[Edit a game on Windows](game-editing.md). You can skip the compiler
bootstrap below for that workflow.

Use a trusted, dedicated x86-64-v3 Linux environment with GCC 12 or newer, about 32 GiB of RAM, network access, and at least 10 GB free for the bootstrap. Allow substantially more space for the full test suite. The initial setup uses Ubuntu 24.04 under WSL 2. It has access to mounted Windows files and is unsuitable for running hostile inputs.

## Prepare a fresh environment

Use a Linux terminal, either on Linux itself or inside WSL 2. Install Git, curl, CA certificates, build-essential, musl-tools, pkg-config, libssl-dev and util-linux on Ubuntu. Start in a directory on the Linux filesystem. The first clone below is a normal working copy. The second stores Rattle history so setup can extract the pinned revision on Linux.

```bash
git clone https://github.com/crane-valley/taktvale.git
git clone --bare https://github.com/crane-valley/rattle.git rattle.git
cd taktvale
bash tools/phase1.sh prepare ../rattle.git
bash tools/phase1.sh build
bash tools/check.sh quick
```

With an existing full Rattle clone, pass its absolute Git directory instead of `../rattle.git`. For example, use `git -C /path/to/rattle rev-parse --absolute-git-dir` to locate it. A shallow clone may lack the pinned revision.

The [lock file](../toolchain.lock) records the fork revision, host details, compiler versions and dependency hashes. Preparation reads the exact Git tree into `~/taktvale-phase1/<revision>` on the Linux filesystem. This preserves executable bits, symlinks and names reserved by Windows. Changes in a Windows worktree do not propagate to this snapshot. Use a separate clean environment when comparing revisions.

The first bootstrap can run for hours with long quiet periods. Keep the host awake. Check `~/taktvale-phase1/logs/latest.log` for progress. If interrupted, run `build` again. An incomplete bootstrap restarts from the first stage. If a compiler is already present, the script compares the last two stages and the installed binary, tests exact output from the stream-copy example, and runs the stack test.

`check` covers the host tools and dependency locks. A passing smoke test does not establish any engine proofs or verify the compiler itself. See the [roadmap](roadmap.md) for the remaining evidence.

## Daily use

From the Taktvale repository root in Linux, run the commands individually.

```bash
bash tools/phase1.sh check
bash tools/phase1.sh status
bash tools/phase1.sh shell
```

The shell opens in the pinned Rattle source directory. Use `build/rattle` there after the bootstrap succeeds. Exit the shell to return to PowerShell or your Linux terminal.

### Select a WSL distribution in PowerShell

From the root of a Windows working copy, list the registered distributions. Replace the placeholder with the exact name of the development distribution where you prepared the pinned toolchain.

```powershell
wsl.exe --list --verbose
$Distro = '<your-development-distribution>'
wsl.exe -d $Distro -- bash tools/check.sh quick
```

Set `$Distro` once per PowerShell session. Prefix each Bash command with `wsl.exe -d $Distro --` and use Linux paths for arguments. This keeps builds and caches in the selected distribution even if the WSL default changes. If your development distribution is missing, check the setup before continuing. Keep the CI environment separate.

## Verification commands

Run these commands from the Taktvale repository root in Linux. [The Rust runner](../tools/check/src/main.rs) uses the compiler pinned in [toolchain.lock](../toolchain.lock) and a [Cargo lockfile](../tools/check/Cargo.lock). Run `quick` and `locks` to populate the cache before offline use. The scripts use [managed build directories](artifact-retention.md#project-commands) under `~/taktvale-phase1` by default. Set `CARGO_BUILD_JOBS=1` for a light build or `TAKTVALE_BUILD_LANE=second` for an independent concurrent run.

| Command after `bash` | Checks |
| --- | --- |
| `tools/check.sh quick` | Formatting, Clippy, [comments](#source-comments), contact, dependency rejection, stale lock regression and a live Linux pipe control |
| `tools/check.sh consumer portable` | [Build an independent client at the current Git commit](external-consumer.md) and verify input and restart |
| `tools/check.sh locks [--frozen]` | [Resolve the independent Cargo roots](#check-cargo-dependencies) |
| `tools/check.sh build-report ...` | [Inventory, capture and audit builds](build-evidence.md) |
| `cargo test --manifest-path render/Cargo.toml` | [Rendering layers](#check-the-rendering-layers) without a GPU |
| `tools/check.sh localize ...` | [Export translation work, render grammar and page previews, and validate catalogs](game-localization.md#translate-with-a-coding-agent) |
| `tools/check.sh workflow portable NEW_DIRECTORY [--edits FILE]` | [Edit, replay, recover and undo on two projects](project-workflow.md). Run `workflow kits` on Windows x64 for the eight reference installations or [verify your own edits](project-workflow.md#verify-your-own-edits) with three installations per selected game. |
| `tools/check.sh package [--clean UBUNTU_BASE]` | [Build the action archive and verify its installation](action-package.md#build-and-check) |
| `tools/check.sh playkit alder-reach [OPTIONS]` | [Build and verify a playable kit](alder-player.md#make-a-kit) |
| `tools/phase1.sh probes` | [Bootstrap witnesses](probes.md), including two independent builds |
| `tools/contact.sh` | [Core isolation and short transfers](contact.md) |
| `tools/movement.sh` | [Paired motion](movement.md) against literal unit steps |
| `tools/room.sh` | [Streaming worker, replay and history](replay.md) and the completion witness |
| `tools/check.sh accept WORKER` | Fixed-seed comparisons and timing on an idle machine |
| `tools/check.sh combat` | [Stationary combat](combat.md), Rust replay comparison and two proof regressions |
| `tools/check.sh fast [BUNDLE]` | One build of all nine executables with pinned library records, all program proofs and negative controls |
| `tools/check.sh all` | All nine executables, two fresh builds, identical artifacts and proof settings, all negative controls |

### Reuse library proofs locally

After `tools/phase1.sh prepare`, run `bash tools/check.sh fast` to download
the pinned Linux bundle into `~/taktvale-phase1/downloads`. You can also pass
the path to a previously downloaded bundle as the last argument. This works
without a local compiler bootstrap. Budget about 5 GiB for temporary files
in addition to the Bazel build. Run this only when you trust the release
producer and the pins in this checkout.

The local check verifies the bundle digest before extraction, checks the
source, recipe, compiler and proof archive against `toolchain.lock`, and
unpacks the records in a private directory for one run. Retained builds keep
this directory for inspection. The PR workflow
also verifies the release attestation. A mismatch stops the run. The
`proofs` entry in `passed.json` records the mode and, for `take`, the
recipe and both archive digests. Only the logic and library proofs are
reused. Run `tools/check.sh all` for two independent builds after a local
bootstrap. That command, `probes` and the individual suites always use
`checked=off`.

A single proof can use several threads. To run one Bazel action at a time
and keep the runner and its children on the same eight logical CPUs, use
`TAKTVALE_BAZEL_JOBS=1 TAKTVALE_CPU_LIST=0-7 bash tools/check.sh fast`.
The same settings work with `all`. Choose CPU IDs available to your shell.
The CPU list uses Linux `taskset`. Without these settings the runner inherits
its CPU affinity and uses the job count in `toolchain.lock`.

Run `bash tools/phase1.sh prepare <bare-repo>` after a pin change, including before `accept`, `test-worker`, `demo` or `replay` with an archived worker. These commands require the pinned host probe, a working GCC 12 or newer with 64-bit Linux support and an executable temporary directory. Set `TMPDIR` to an executable filesystem if necessary. Test just the probe with `bash tools/phase1.sh host`. You can use an archived worker without rebuilding the compiler.

For an existing executable, use `tools/check.sh test-worker WORKER` or [edit a replay](replay.md#try-successive-corrections) with `tools/check.sh replay WORKER LOG [TICK=HEX ...]`.

The single-suite entry points call the same runner. The first three historical JSON reports describe their original revisions. Their input lists predate the Rust migration. The current runner uses a different fixed-seed generator for arbitrary boards while keeping the deterministic movement fixtures, movement case counts and a separate unit-walk implementation. Compare the recorded input hashes before treating runs as the same corpus.

Historical reports identify the original commit and report blob. In `input_sha256`, a key of the form `git-blob:<id>` refers to the exact bytes of a retired source path. Use `git cat-file blob <id> | sha256sum` in Linux to check the digest. For other keys, resolve the path at the recorded commit. The original report remains available with `git cat-file blob <original_report_blob>`.

A complete run prints its evidence path. For `all`, look in `run-1` and `run-2` for the individual artifacts and in the parent for `passed.json`. A single-build suite keeps them together. Each build writes logs and rule metadata before running checks. Only a successful run writes `passed.json`. Use `tools/check.sh demo /absolute/path/to/worker` to run the [two-event fixture](room.md) against a specific archived worker. The bootstrap `status` command only reports bootstrap and smoke checks.

The checker requests `--define=proof_diagnostics=json` for project proofs.
Each proof control requires a failed build and a single `rattle.proof.v1`
record with the expected failure code and source path. Function checks
match all required clauses on that record. AnTT checks validate the UTF-8
range, line and column, then match the start of the rejected expression and
its context. They identify the expression, without parsing the rejection message. The `rendered` field
retains the text for reading. Historical text logs remain evidence for
their original revisions and cannot satisfy the new controls.

Successful local proof rounds release their private build directories. See
[build artifact retention](artifact-retention.md) to keep diagnostic builds,
rotate local Cargo targets and expire disposable package checks.

### Check Cargo dependencies

Run these from the repository root on the pinned Linux toolchain. The first form can populate the registry cache. Use the second with a populated cache for offline verification.

```bash
bash tools/check.sh locks
bash tools/check.sh locks --frozen
```

The [checker](../tools/check/src/locks.rs) runs [Cargo tree](https://doc.rust-lang.org/cargo/commands/cargo-tree.html#manifest-options) for each independent lockfile. For the [bounded products](product-boundaries.md) and the [project workflow](project-workflow.md), it checks the exact set of local production and build packages, including transitive path dependencies. It resolves the rule crates of the action workspace separately and the action tools with and without `online-play`. No product may enable the `faults` of the [host library](../action/host/Cargo.toml). The Linux host resolves both native Linux and Windows MSVC targets. Build tools follow the host. Other roots use display depth zero, which still resolves dependencies. This catches a change in a path dependency that invalidates a different, untouched consumer. It builds no players. The two host libraries use the verification package's lock and must be selectable from that graph. A missing cached dependency can also fail a frozen check. Inspect Cargo's diagnostic before changing a lock.

In a native checkout, inspect a failing root with the same toolchain. For example, with a populated Windows cache run the following commands.

```powershell
cargo tree --frozen --manifest-path viewer/alder-reach/Cargo.toml --depth 0
cargo test --frozen --manifest-path viewer/alder-reach/Cargo.toml --all-targets
```

For an intended dependency change, update each affected consumer with `cargo tree --offline --manifest-path PATH --depth 0` when the cache permits. Review each lock diff, check the [third-party inventory](../THIRD_PARTY_NOTICES.md) and rerun the frozen checks. Register new or moved roots in the checker. Test the product on its actual target and features, including the [kit](alder-player.md#make-a-kit) where applicable.

The existing Linux `ci` command compares the proposed merge's tracked Cargo manifests and lockfiles with the reviewed inventory. On a pull request it resolves all roots when a manifest, lock, Cargo configuration, toolchain selection, checker or verification workflow changes. It uses both sides of renames. Scheduled and manual verification resolve all roots. Documentation-only pull requests keep the fast path. The local command uses the reviewed list so it also works on source snapshots without a usable Git index.

The same Linux job runs [focused tests](../tools/check/src/locks/products.rs) for both games without a host, the host library, view library, procedural materials and the [game text compiler](game-localization.md). The localization suite enables layout, builds and runs both catalog combinations and compares generated grammar with offline previews. It selects suites by direct or shared source changes and runs the full list on lock inputs or full verification. The `locks` command itself only checks resolution.

An unrelated lockfile refresh still checks all dependency trees. Desktop
checks stay local.

Dependency resolution does not check Rust inclusions, generated files, target-specific compilation, packaging or runtime behavior. The [build boundary](engine-foundation.md#build-inputs-and-dependents) describes the remaining checks.

### Check the rendering layers

[Rendering layers](adr/0002-rendering-layers.md) are portable crates in [render](../render/Cargo.toml) with one backend for each graphics API. Their unit tests need no GPU and run on Linux and Windows.

```bash
cargo test --locked --manifest-path render/Cargo.toml
cargo test --locked --manifest-path rhi/vulkan/Cargo.toml
cargo test --locked --manifest-path client/Cargo.toml
```

On Windows x64, `--workspace` adds the picture of the [smallest game](../client/first) on the software adapter to the last command.

Every backend also passes one [shared test](../tools/conformance/src/lib.rs) that compares bytes and pixels. It needs a device with its debug or validation layer, and a desktop for the cases in a window. CI runs the Direct3D 12 test on the software adapter without the debug layer, on Windows Server 2025 and on the [older runtime](adr/0012-draw-on-older-direct3d-runtimes.md) of Windows Server 2022. Run both backends on Windows x64 with a GPU when you change the contract, a backend or the shader tool.

Set `TAKTVALE_SHADERS_DXC` to a `dxc.exe`. Vulkan and `tools/shaders` need one that also writes SPIR-V, such as the one in the Vulkan SDK. Without the variable, a game build and the Direct3D 12 test use the compiler of the newest installed Windows SDK.

The Direct3D 12 test plays every case four times: with what the device offers, without enhanced barriers, without render passes, and without both and mixed heaps. Set `TAKTVALE_D3D12_ADAPTER` to `warp` for the software adapter. Set `TAKTVALE_D3D12_DEBUG` to `0` where the debug layer is not installed. The test then compares pictures and finds no misuse of the API.

```powershell
$env:TAKTVALE_SHADERS_DXC = Join-Path $env:VULKAN_SDK 'Bin\dxc.exe'
cargo test --locked --manifest-path tools/shaders/Cargo.toml
cargo test --locked --manifest-path rhi/d3d12/Cargo.toml --test conformance -- --include-ignored
cargo test --locked --manifest-path rhi/vulkan/Cargo.toml --test conformance -- --include-ignored --test-threads=1
```

The [mapping](../render/MAPPING.md) says what each part of the contract becomes on Direct3D 12, Vulkan and Metal, what was verified on which device and what was not. Update it with the contract.

### Trace build inputs and compare releases

Use the [offline build report](build-evidence.md) to follow a change
through Cargo, generated files, shader compilation, verification and
installed kits. Start with `inventory` and `impact` on the old and new
trees. List prerequisites with `inputs`. Use `capture` and `audit` for
one actual build, `proof` for a retained combat run and `compare` for two
party builds. Keep running the existing checks for every affected product.

## Source comments

Write a comment only where the code differs from the usual way to do it and a reader could not learn the reason from the code. State the requirement, the measured result or the verified failure behind it, in at most three lines. Everything else goes without a comment, tests included. Describe background and design under `docs/`.

The public API of the engine's libraries is the exception. A doc comment there tells a caller what the signature does not show, such as an order of calls, a unit, a limit or an error. The rules of the sample games, players, tools and private items are not part of it.

Keep what a tool or the law reads: license notices, compiler and linter directives, `// SAFETY:` before an `unsafe` block, `# Safety` on an unsafe function and doctests.

[A test](../tools/check/src/comments.rs) runs with `tools/check.sh quick` and in CI. It reads the Rust, HLSL, Rattle and AnTT sources and rejects other doc comments, longer comments, and more comments than the size of a file or of the whole tree allows. Its `ENGINE` list names the libraries with a public API, whose descriptions count toward no limit. To run it alone on Linux or Windows:

```bash
cargo test --locked --manifest-path tools/check/Cargo.toml --lib comments
```

The test cannot tell whether a comment is needed. Judge that in review. When the test fails, delete the comments that this section does not call for. Do not split or relabel a comment, or raise a limit, to keep it.

## Inspect the fork from Windows

The pinned Rattle fork supports a normal Git for Windows clone. Historical snapshots at the original upstream baseline still contain reserved Windows filenames. Inspect those with `git show` or a Linux checkout. Build on the Linux filesystem so symlinks and executable bits are preserved.

## Pull request checks

Every pull request into `main` runs the **Verification** workflow against the proposed merge. A first job reads the changed paths and selects the others, which run side by side. The last job, **Taktvale CI**, is the check that `main` requires. It fails unless the Linux job and every selected Windows job succeed. CI uses the [DCO policy](../CONTRIBUTING.md#developer-certificate-of-origin) on the base branch to check sign-offs before building. In a full clone, run `cargo run --locked --manifest-path tools/check/Cargo.toml --bin dco -- origin/main HEAD` after fetching the base. The fast checks validate shell syntax, formatting, Clippy, historical verdicts, core dependency rejection and the live pipe harness. Run `bash tools/check.sh quick` locally and `bash -n` on each changed shell script.

Pull requests that change `viewer/`, the action sources or a crate that the player builds on also run formatting and Clippy for both players, the part they share and the view library in the Linux job. A Windows job builds the players and runs the tests that need no graphics device. Weekly and manual runs include both. Run graphical tests and latency trials locally.

The [external consumer](external-consumer.md) runs on Linux and Windows when its fixture, engine inputs, verification entry points or toolchain change. Weekly and manual runs include it. Its Windows job also lints the crates that a Windows game links and runs their tests, apart from the action tests and the Server Core image.

The [portable action suite](action.md#reproduce-the-checks) runs in debug and release on Linux and Windows when a pull request touches `action/`, `physics/compound/`, `.github/workflows/ci.yml`, `toolchain.lock` or `.gitattributes`. Scheduled and manual runs include it too. The standalone sample has its own [build instructions](action.md#run-and-inspect).

Windows CI disables [incremental compilation](https://doc.rust-lang.org/cargo/reference/profiles.html#incremental) on the disposable runner. To reproduce the full native suite, run `cargo test --locked --workspace --features online-play` followed by `cargo test --locked --workspace --release` in `action/`. The two profiles never run socket tests at the same time.

During the debug tests, an [idle-priority](https://learn.microsoft.com/en-us/windows/win32/procthread/scheduling-priorities#priority-class) [`--no-run` build](https://doc.rust-lang.org/cargo/commands/cargo-test.html#test-options) compiles the release tests. They run after the debug tests.

The optional [room server](online-play.md) requires `online-play`. Both suites enable it for debug tests and check the default feature set in release.

The [Windows package check](action-package.md#windows) builds a separate executable with a statically linked C runtime and verifies a clean installation on Server Core. It runs on manual dispatch and on pull requests that change `action/package/`, `action/examples/package.rs` or `.github/workflows/ci.yml`.

Only changes confined to README.md and Markdown under docs/ stop there. Other changes, scheduled audits and manual runs check all nine executables in one workspace with a single Bazel job. With the pinned Rust toolchain, Cargo, Bazel and the bootstrapped compiler available, use the following command in Linux. Set `RATTLE_ROOT` to the absolute path to the pinned revision's rattle directory. The runner invokes the pinned host probe before building the checked programs, including when you call Cargo directly. The probe needs GCC 12 or newer and an executable temporary directory. It checks the OS and the x86-64-v3 feature level. It cannot check all CPU-model, ABI or kernel assumptions.

```bash
cargo run --release --locked --manifest-path tools/check/Cargo.toml -- ci "$PWD" "$RATTLE_ROOT" 1
```

Pull requests use the [checked Linux release](https://github.com/crane-valley/rattle/releases/tag/cv-rattle-75d8fe92eedc-1).
CI verifies the GitHub release attestation and the pinned SHA-256 digests in
`toolchain.lock` before using any records. A missing or mismatched record fails
the build. There are no partial cache matches or PR-writable proof stores.

Rattle's `checked=take` trusts the producer of the logic and standard library
records. It does not recheck them. The root module and all project code,
program theorems, verdicts and negative controls run on every code change.
See the [threat model](https://github.com/crane-valley/rattle/blob/75d8fe92eedc398af420475882a6702f9f5031f2/rattle/docs/THREAT_MODEL.md).

Manual runs and the Sunday 03:17 UTC audit use only the authenticated bootstrap
compiler and rebuild without records. Run this path against the exact release
commit before shipping. During an upgrade, independently regenerate and compare
the proof archive, then review the release names, source and recipe commits,
and digests together. Neither path repeats the compiler bootstrap. Its final
stages must match, but the compiler itself remains a trusted input.
