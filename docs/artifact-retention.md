# Build artifact retention

Keep source trees, saved games, captures, logs, proof records and published kits outside disposable build directories. Use a private local filesystem and trusted programs that finish all their writes before exiting. No service, scheduled task or machine-wide scan is involved.

## Proof runs

After a successful local round, the checker calls Bazel's synchronous `clean --expunge` in that round's newly created workspace. Bazel owns the [output base and convenience links](https://bazel.build/remote/output-directories). Each round already uses a fresh workspace, so keeping the old output base would consume space without warming the next round. Rounds that compare combat or [consensus](region-consensus.md) decisions with Rust also release their private `action-target` after comparison and controls. A cleanup error fails the run before publication of `passed.json`.

The checker retains staged inputs, binaries, theorems, verdicts, rule metadata, logs and comparison data. An unsuccessful proof round requests server shutdown and keeps that round's build files for diagnosis. Setting `TAKTVALE_KEEP_PROOF_BUILD` to any value also retains intermediate files on success. Unset it to restore cleanup. The CI suite continues to use shutdown on the disposable runner. Bootstrap outputs, shared dependency caches and previous runs are outside this cleanup.

## Project commands

`tools/check.sh`, the proof wrappers and `tools/viewer.sh` use the Rust
`artifacts` CLI automatically. On Linux, keep using the [pinned environment](development.md).
The small launcher builds in `~/taktvale-phase1/artifact-tool` outside the
generations it inspects. The store root defaults to `~/taktvale-phase1`.
Set `TAKTVALE_ARTIFACT_ROOT` to another existing private Linux directory
to relocate the managed outputs. Neither the old `check-target` and
`viewer-target` directories nor an inherited Cargo target are adopted.

| Linux entry point | Cargo group | Additional stage group |
| --- | --- | --- |
| `bash tools/check.sh quick`, locks, worker and proof commands | `check` | |
| `bash tools/viewer.sh WORKER` | `viewer` | |
| `bash tools/check.sh build-report ...` | `report` | |
| [`bash tools/check.sh workflow portable NEW_DIRECTORY [--edits FILE]`](project-workflow.md#verify-your-own-edits) | `workflow` | |
| `bash tools/check.sh package [--clean UBUNTU_BASE]` | `action` | `action` |
| [`bash tools/check.sh package --release PROFILE PLAN [--previous REVISION INSTALL]`](release-updates.md) | `release` | `release` |
| `bash tools/check.sh playkit CRATE [OPTIONS]` | `playkit` | `playkit` |

For a Windows build, use PowerShell from the repository root. Set
`$Scratch` to an existing private local directory with room for the build.
Keep the launcher outside the managed groups. Run the build command again
after changing the launcher or switching source revisions.

```powershell
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$env:RUSTUP_TOOLCHAIN = 'nightly-2026-08-15'
$ToolTarget = Join-Path $Scratch 'artifact-tool'
cargo build --locked --manifest-path tools/check/Cargo.toml --bin artifacts --target-dir $ToolTarget
$Artifacts = Join-Path $ToolTarget 'debug/artifacts.exe'
```

The Windows [workflow kit pass](project-workflow.md#run-the-comparison)
uses the `workflow` Cargo group plus the `playkit` Cargo and stage groups.
Keep its evidence directory outside those groups.

For example, to build and check the action package and inspect its stage,
run the following commands after setup.

```powershell
& $Artifacts project $Scratch . package
& $Artifacts plan $Scratch stage action
```

The native form is `artifacts project ROOT CHECKOUT TASK [ARG...]`.
Use `package`, `playkit`, `workflow portable` or `build-report` on either host.
Paths in arguments
are relative to the calling directory. Use the Linux scripts for the
pinned proof environment, build lock and viewer runtime. `quick` holds one
generation through format, lint and test. `locks --frozen` also freezes
the launcher. A failed step stops the sequence. Diagnostics go to stderr,
leaving stdout available for the program's JSON or checksums.

* The default Cargo key is derived from the canonical checkout path.
  It survives edits and commits without requiring Git on the build host.
  If the launcher stops before it can record an exit, the next automatic
  run leaves the unfinished directory alone and uses a numbered suffix.
  This avoids reusing files that a surviving child may still be writing.
  Pinned or changed builds still block reuse. Explicit keys never roll over.
  See [interrupted builds](#interrupted-builds) to reuse that cache.
  Set `TAKTVALE_BUILD_KEY` to rotate it within the same checkout, for
  example before measuring a new revision. Use a fresh key for cold builds.
* To run the same group concurrently, set `TAKTVALE_BUILD_LANE` to a
  short suffix. For example, `second` selects `action-second` for both
  groups. Use that full name with `plan` or `prune`. A busy group fails
  immediately. Prefer a small set of reusable lanes.
* The sample packagers test the example and run its installation checks.
  The protected release command builds and inspects the selected player,
  verifies every group and, on update, checks a reconstructed installation.
  Each run reuses the Cargo generation and reserves a separate, single-use
  stage. Supply the original options without the output directory.
  A fresh stage key is generated by default. Set `TAKTVALE_STAGE_KEY` for
  a predictable destination such as `ROOT/taktvale-stage-action/product-demo`
  with key `demo`. Repeating the key fails even after cleanup if the product
  still exists. The CLI prints the retained path on stderr.
* For `playkit`, choose `viewer` for the portable kit or the matching
  `alder-reach`, `bellback`, `fir-creek`, `ridgewater` or `timber-crossing`
  crate for a Windows kit. Populate the dependency cache before running
  the frozen playkit and report commands.

CI builds the package example in the action tests' target directory.
It runs that executable through a single-use `stage` on each disposable
runner. This keeps the native release build and test extraction together
without a second host build of the packager. The regular Windows package
check still requires the clean container test.

## Run other commands

Use `bash tools/check.sh artifacts` on Linux or the `$Artifacts` executable above on Windows.

```text
artifacts run ROOT cargo|stage GROUP KEY -- PROGRAM [ARG...]
artifacts plan ROOT cargo|stage GROUP
artifacts prune ROOT cargo|stage GROUP
artifacts retire ROOT cargo GROUP KEY COMPLETION_ID [--unused]
```

Choose an existing private `ROOT` with no redirected components and no `..`. Use a local disk, including when a drive letter could map to a network share. A group is a set of related builds such as one product on one platform. Group names and keys use 1 to 64 lowercase ASCII letters, digits or hyphens. Store paths are `ROOT/taktvale-KIND-GROUP/g-KEY/data`. The first run creates the group and its ownership file. The tool refuses to adopt existing unmarked directories. If Windows stops between creating a group and publishing its marker, use a new group name and inspect the empty directory manually. One nonblocking file lock covers the command, completion record and cleanup in that group. Use different groups for parallel work.

### Reuse a Cargo target

```bash
scratch="$HOME/taktvale-phase1"
bash tools/check.sh artifacts run "$scratch" cargo action-linux rev-a -- \
  cargo test --locked --manifest-path action/Cargo.toml --lib
bash tools/check.sh artifacts plan "$scratch" cargo action-linux
```

`cargo` sets `CARGO_TARGET_DIR` to the generation's data directory. Start each task with a fresh key. Reuse it while iterating on that task. Routine sweeps and `prune` keep at least the two newest successful, unchanged generations, including ties at the cutoff, and everything younger than 24 hours. The tool treats a Cargo tree as one unit, so it does not depend on Cargo's internal layout. A single repeatedly reused generation can still grow. Avoid target or build directory overrides that redirect writes elsewhere.

### Verify a disposable Windows package

For an intentionally cold run, use a single-use target instead of the reusable project build. Run these commands in PowerShell from the repository root with the pinned toolchain active.

```powershell
& $Artifacts run $Scratch stage action-windows check-01 -- cargo run --locked --manifest-path action/Cargo.toml --example package -- '{stage}'
& $Artifacts plan $Scratch stage action-windows
```

`stage` uses a fresh key for each verification. The child receives a private Cargo target and a new package destination via `TAKTVALE_STAGE`. Each standalone `{stage}` argument becomes that destination without shell expansion. The package directory is `ROOT/taktvale-stage-GROUP/product-KEY`. Keep the original kit, distribution archives, checksums and probe reports there. They have no automatic expiry.

After a successful command the wrapper compares the extracted installation with its original. It recognizes the action packager's `fresh install/taktvale` and `install test/Taktvale` from the viewer and protected release packagers. Only a matching tree with identical BLAKE3 file digests, matching Unix permission bits where applicable and no extra entries moves to disposable storage. A comparison or move error leaves the extraction with the product and does not prevent cleanup of the private build target. That target and any verified extraction expire after 24 hours, even for the newest successful stage. Review retained products separately when they are no longer needed.

## Inspect and reclaim

`run` and `project` sweep their groups after a successful command. `plan` only reports current candidates. `prune` recalculates eligibility under the lock and applies it immediately. No expiry work runs in the background. Use the same root, kind and group as the original command.

```bash
bash tools/check.sh artifacts plan "$HOME/taktvale-phase1" cargo action-linux
bash tools/check.sh artifacts prune "$HOME/taktvale-phase1" cargo action-linux
```

The plan and prune commands write JSON to stdout. A run leaves stdout for the child and logs the directory and JSON result on stderr. `logical_bytes` counts file lengths and may overstate reclaimable storage for hard links or sparse files. Measure free space separately inside the build environment and on the host.

A file named `KEEP` alongside `data` protects a generation from cleanup and reuse. A failed command never triggers cleanup or counts toward the two successful Cargo generations. If the wrapper observes a launch failure, a nonzero exit or a child terminated by a signal, it records the failure. Retry an unchanged Cargo generation with the same key. Failed stages never expire and remain single use.

The JSON includes a reason for each `protected` entry. Unexpected files, unreadable metadata, redirects, special files and mismatched inventories all protect a generation. The inventory tracks UTF-8 names, file types, sizes and modification times. It does not authenticate file contents. A command that leaves unsupported entries such as symlinks cannot be sealed and the wrapper returns an error. Use only private local storage and cooperative writers. Never mount filesystems inside the store or put persistent storage there. Use the same wrapper for every access to live builds.

If removal fails, the report marks that entry `cleanup-failed` and the sweep continues. An explicit `prune` returns a failing status after reporting all results. A successful build stays successful if an earlier generation cannot be removed. Retry an unchanged generation after closing open files. If deletion stops partway through a tree, `removing.json` keeps the failure visible. Inspect that generation manually before removal. The wrapper cannot assume that every remaining file belonged to the original tree.

Existing unmanaged outputs require a separate review of ownership, active processes, locks, hard links and retained evidence. No command migrates them or selects a machine's general Cargo or Bazel cache.

## Retire a merged PR's build cache

When removing a verified merged PR's worktree, retire its unused, dedicated
Cargo generations immediately. This exception covers one identified build at
a time, even within 24 hours or among the two newest builds. It never runs as
part of a normal sweep. Leave shared caches, package stages, installed products,
evidence and the launcher alone.

1. Start with a fresh key per task. For project commands set
   `TAKTVALE_BUILD_KEY` and record the full group including any lane suffix.
   Keep the worktree, revision, host, root and group with the build record.
   Keep the `taktvale.cargo-created.v1` line on stderr when the tool creates
   the directory, even if the first command fails. The successful Cargo report
   includes `completion.key`, `completion.created` and `completion.id`.
   Keep the final successful ID for this work, including after a retry.
   Track each store separately. A path or branch name alone cannot prove ownership.
2. Verify the PR merge and match its head to the worktree being removed.
   Confirm the task is finished and no other worktree, job, editor, watcher
   or process uses the target or needs its contents. Check open files and
   mounts on the host that owns the cache. Keep anything shared, pre-existing,
   pinned, failed, interrupted, changed or uncertain. Report the reason.
3. From a surviving checkout or launcher, preview the exact generation, then
   pass `--unused` only after the checks above. Use the original absolute store
   path with the same spelling and the saved ID from the build.
   A later run under the same key needs fresh evidence.

```bash
bash tools/check.sh artifacts retire "$scratch" cargo "$group" "$key" "$id"
bash tools/check.sh artifacts retire "$scratch" cargo "$group" "$key" "$id" --unused
bash tools/check.sh artifacts plan "$scratch" cargo "$group"
```

The preview reports `ready`. Applying takes the group lock again, checks
the store, receipt and inventory, rejects external hard links and rechecks
the completion ID immediately before removal. Unix holds the receipt lock
through inspection and removal. Linux also checks mount IDs.

The caller verifies merge status, task ownership and other users. On Unix
the tool does not check open data files. On Windows it probes regular files
for sharing conflicts one at a time. Neither check detects all directory
users or prevents independent writers from starting after inspection.
Keep the store private and use the same wrapper for all writers.

The Windows check uses `winapi-util` for link counts and `file-id` for
128-bit file IDs. A 64-bit file index can collide on some local volumes.
Both dependencies stay in the development tools. This avoids maintaining
raw system calls in the checker.

Verify `removed` and the absence of the selected key. Confirm unrelated
generations remain. On a mismatch or a busy group, preserve it and report
the skip. Avoid a group-wide prune or manual deletion as a fallback.
Measure free space on each host separately. Virtual disk compaction requires
separate coordination.

## Interrupted builds

Press Ctrl+C once in the foreground terminal to interrupt a build.
The launcher waits for the current command to exit. A command that misses
or ignores the signal can take longer. On Linux, the launcher allows up to
two additional seconds for descendants to release their build lock. If a
writer still holds it, the build stays unfinished. Otherwise the launcher
records a failure so the next run can reuse that cache. The development tool uses
[ctrlc](https://docs.rs/ctrlc/3.5.4/ctrlc/) to handle terminal interrupts
on both hosts without platform-specific unsafe code in the checker.
The dependency stays out of the players and servers.

A second Ctrl+C, killing the launcher alone or a crash can leave an
unfinished Cargo generation. The pending marker and the completion record
share one file, `complete.json`. The writer prepares and syncs the next
record outside the generation before replacing the previous one.
Use `plan` to identify the exact key of an interrupted build. Before recovering
it, verify that **all writers have stopped**, including surviving children,
and inspect the build directory for unrelated files. If unsure, leave it
protected and use a fresh key.

```text
artifacts recover ROOT cargo GROUP KEY --writers-stopped
```

Recovery takes the group lock and checks the pending marker against the
group and key. On Linux a child that still holds the inherited read lock
also blocks recovery. A child can close that handle, so the operator must
still check for writers. Recovery records a failure. It never deletes
build outputs, runs cleanup or makes the build eligible for expiry.
Retry with the same key to reuse the cache. Only a successful run can
make it eligible again. For a package retry, choose a fresh stage key.

Stages, pinned builds, completed builds and older generations without a
pending marker cannot be recovered this way. For manual cleanup, stop
all users of the group, preserve evidence and check ownership and
redirects before removing only the disposable generation.
