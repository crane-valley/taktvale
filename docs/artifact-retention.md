# Build artifact retention

Keep source trees, saved games, captures, logs, proof records and published kits outside disposable build directories. Use a private local filesystem and trusted programs that finish all their writes before exiting. No service, scheduled task or machine-wide scan is involved.

## Proof runs

After a successful local round, the checker calls Bazel's synchronous `clean --expunge` in that round's newly created workspace. Bazel owns the [output base and convenience links](https://bazel.build/remote/output-directories). Each round already uses a fresh workspace, so keeping the old output base would consume space without warming the next round. The combat runner also releases its private `action-target` after comparison and controls. A cleanup error fails the run before publication of `passed.json`.

The checker retains staged inputs, binaries, theorems, verdicts, rule metadata, logs and comparison data. An unsuccessful proof round requests server shutdown and keeps that round's build files for diagnosis. Setting `TAKTVALE_KEEP_PROOF_BUILD` to any value also retains intermediate files on success. Unset it to restore cleanup. The CI suite continues to use shutdown on the disposable runner. Bootstrap outputs, shared dependency caches and previous runs are outside this cleanup.

## Managed Cargo and packaging runs

Use the `artifacts` binary in `tools/check`. On Linux the pinned wrapper selects it with `bash tools/check.sh artifacts`. On Windows build it once using the project's [pinned Rust toolchain](development.md) and a dedicated target directory. Keep the tool itself outside the groups it manages.

```text
artifacts run ROOT cargo|stage GROUP KEY -- PROGRAM [ARG...]
artifacts plan ROOT cargo|stage GROUP
artifacts prune ROOT cargo|stage GROUP
```

Choose an existing private `ROOT` with no redirected components and no `..`. Use a local disk, including when a drive letter could map to a network share. A group is a set of related builds such as one product on one platform. Group names and keys use 1 to 64 lowercase ASCII letters, digits or hyphens. Store paths are `ROOT/taktvale-KIND-GROUP/g-KEY/data`. The first run creates the group and its ownership file. The tool refuses to adopt existing unmarked directories. If Windows stops between creating a group and publishing its marker, use a new group name and inspect the empty directory manually. One nonblocking file lock covers the command, completion record and cleanup in that group. Use different groups for parallel work.

### Reuse a Cargo target

```bash
scratch="$HOME/taktvale-phase1"
bash tools/check.sh artifacts run "$scratch" cargo action-linux rev-a -- \
  cargo test --locked --manifest-path action/Cargo.toml --lib
bash tools/check.sh artifacts plan "$scratch" cargo action-linux
```

`cargo` sets `CARGO_TARGET_DIR` to the generation's data directory. Reuse a key while iterating, then rotate it at a revision or feature boundary. Keep at least the two newest successful, unchanged generations, including ties at the cutoff, and everything younger than 24 hours. The tool treats a Cargo tree as one unit, so it does not depend on Cargo's internal layout. A single repeatedly reused generation can still grow. Avoid target or build directory overrides that redirect writes elsewhere.

### Verify a disposable Windows package

Run these commands in PowerShell from the repository root with the pinned toolchain active. Set `$Scratch` to an existing private directory on a drive with room for a build.

```powershell
$ToolTarget = Join-Path $Scratch 'lifecycle-tool'
cargo build --locked --manifest-path tools/check/Cargo.toml --bin artifacts --target-dir $ToolTarget
$Artifacts = Join-Path $ToolTarget 'debug/artifacts.exe'
& $Artifacts run $Scratch stage action-windows check-01 -- cargo run --locked --manifest-path action/Cargo.toml --example package -- '{stage}'
& $Artifacts plan $Scratch stage action-windows
```

`stage` uses a fresh key for each verification. The child receives a private Cargo target and a new package destination via `TAKTVALE_STAGE`. Each standalone `{stage}` argument becomes that destination without shell expansion. The package directory is `ROOT/taktvale-stage-GROUP/product-KEY`. Keep the original kit, distribution archives, checksums and probe reports there. They have no automatic expiry.

After a successful command the wrapper compares the extracted installation with its original. It recognizes the action packager's `fresh install/taktvale` and the viewer packager's `install test/Taktvale`. Only a matching tree with identical BLAKE3 file digests, matching Unix permission bits where applicable and no extra entries moves to disposable storage. A comparison or move error leaves the extraction with the product and does not prevent cleanup of the private build target. That target and any verified extraction expire after 24 hours, even for the newest successful stage. Review retained products separately when they are no longer needed.

## Inspect and reclaim

`run` sweeps the same group after a successful command. `plan` only reports current candidates. `prune` recalculates eligibility under the lock and applies it immediately. No expiry work runs in the background. Use the same root, kind and group as the original command.

```bash
bash tools/check.sh artifacts plan "$HOME/taktvale-phase1" cargo action-linux
bash tools/check.sh artifacts prune "$HOME/taktvale-phase1" cargo action-linux
```

The plan and prune commands write JSON to stdout. A run leaves stdout for the child and logs the directory and JSON result on stderr. `logical_bytes` counts file lengths and may overstate reclaimable storage for hard links or sparse files. Measure free space separately inside the build environment and on the host.

A file named `KEEP` alongside `data` protects a generation from cleanup and reuse. A failed command never triggers cleanup or counts toward the two successful Cargo generations. If the wrapper observes a launch failure, a nonzero exit or a child terminated by a signal, it records the failure. Retry an unchanged Cargo generation with the same key. Failed stages never expire and remain single use. An interrupted wrapper can leave a generation without a valid record. For manual recovery, stop all users of that group, inspect the exact generation, copy out any evidence and remove only that disposable generation after checking ownership and redirects.

The JSON includes a reason for each `protected` entry. Unexpected files, unreadable metadata, redirects, special files and mismatched inventories all protect a generation. The inventory tracks UTF-8 names, file types, sizes and modification times. It does not authenticate file contents. A command that leaves unsupported entries such as symlinks cannot be sealed and the wrapper returns an error. Use only private local storage and cooperative writers. Never mount filesystems inside the store or put persistent storage there. Use the same wrapper for every access to live builds.

If removal fails, the report marks that entry `cleanup-failed` and the sweep continues. An explicit `prune` returns a failing status after reporting all results. A successful build stays successful if an earlier generation cannot be removed. Retry an unchanged generation after closing open files. If deletion stops partway through a tree, `removing.json` keeps the failure visible. Inspect that generation manually before removal. The wrapper cannot assume that every remaining file belonged to the original tree.

Existing unmanaged outputs require a separate review of ownership, active processes, locks, hard links and retained evidence. No command migrates them or selects a machine's general Cargo or Bazel cache.
