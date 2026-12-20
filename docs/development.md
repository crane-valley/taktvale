# Phase 1 development on x86-64 Linux

Use a trusted, dedicated Linux environment with AVX2, about 32 GiB of RAM, network access, and at least 10 GB free for the bootstrap. Allow substantially more space for the full test suite. The initial setup uses Ubuntu 24.04 under WSL 2. It has access to mounted Windows files and is unsuitable for running hostile inputs.

## Daily use

From the Taktvale feature worktree in PowerShell, run the following commands individually.

```powershell
wsl -d Ubuntu-24.04 -- bash tools/phase1.sh check
wsl -d Ubuntu-24.04 -- bash tools/phase1.sh status
wsl -d Ubuntu-24.04 -- bash tools/phase1.sh shell
```

The shell opens in the pinned Rattle source directory. Use `build/rattle` there after the bootstrap succeeds. The wrapper sets the tool paths only for the current process. Exit the shell to return to PowerShell.

## Prepare a fresh environment

Install Git, curl, CA certificates, build-essential, musl-tools, pkg-config, libssl-dev and util-linux in Ubuntu. The following commands assume the fork is already cloned under `E:\wktr\rattle`. On Linux, omit the WSL prefix and supply the path to the bare repository.

```powershell
wsl -d Ubuntu-24.04 -- bash tools/phase1.sh prepare /mnt/e/wktr/rattle/.bare
wsl -d Ubuntu-24.04 -- bash tools/phase1.sh build
```

The [lock file](../toolchain.lock) records the fork revision, host details, compiler versions and dependency hashes. Preparation reads the exact Git tree into `~/taktvale-phase1/<revision>` on the Linux filesystem. This preserves executable bits, symlinks and names reserved by Windows. Changes in a Windows worktree do not propagate to this snapshot. Use a separate clean environment when comparing revisions.

The first bootstrap can run for hours with long quiet periods. Keep the host awake. Check `~/taktvale-phase1/logs/latest.log` for progress. If interrupted, run `build` again. An incomplete bootstrap restarts from the first stage. If a compiler is already present, the script compares the last two stages and the installed binary, tests exact output from the stream-copy example, and runs the stack test.

`check` covers the host tools and dependency locks. A passing smoke test does not establish any engine proofs or verify the compiler itself. See the [roadmap](roadmap.md) for the remaining evidence.

## Verification commands

Run these commands from the worktree in PowerShell. [The Rust runner](../tools/check/src/main.rs) uses the compiler pinned in [toolchain.lock](../toolchain.lock) and a [Cargo lockfile](../tools/check/Cargo.lock). The first run downloads crates. It stores Cargo outputs in `~/taktvale-phase1/check-target`. No project test command invokes Python.

| Command after `wsl -d Ubuntu-24.04 -- bash` | Checks |
| --- | --- |
| `tools/check.sh quick` | Formatting, Clippy, contact, dependency rejection and a live Linux pipe control |
| `tools/phase1.sh probes` | [Bootstrap witnesses](probes.md), including two independent builds |
| `tools/contact.sh` | [Core isolation and short transfers](contact.md) |
| `tools/movement.sh` | [Paired motion](movement.md) against literal unit steps |
| `tools/room.sh` | [Streaming worker, replay and history](replay.md) and the completion witness |
| `tools/viewer.sh WORKER` | [Play, edit and replay](viewer.md) on WSLg or Linux with X11 and Vulkan |
| `tools/check.sh accept WORKER` | [Fixed-seed comparisons and timing](viewer.md#latency) on an idle machine |
| `tools/check.sh all` | All eight executables, two fresh builds, identical artifacts and proof settings, all negative controls |

For an existing executable, use `tools/check.sh test-worker WORKER` or [edit a replay](replay.md#try-successive-corrections) with `tools/check.sh replay WORKER LOG [TICK=HEX ...]`.

The single-suite entry points call the same runner. The first three historical JSON reports describe their original revisions. Their input lists predate the Rust migration. The current runner uses a different fixed-seed generator for arbitrary boards while keeping the deterministic movement fixtures, movement case counts and a separate unit-walk implementation. Compare the recorded input hashes before treating runs as the same corpus.

Historical reports identify the original commit and report blob. In `input_sha256`, a key of the form `git-blob:<id>` refers to the exact bytes of a retired source path. Use `git cat-file blob <id> | sha256sum` in Linux to check the digest. For other keys, resolve the path at the recorded commit. The original report remains available with `git cat-file blob <original_report_blob>`.

A complete run prints its evidence path. For `all`, look in `run-1` and `run-2` for the individual artifacts and in the parent for `passed.json`. A single-build suite keeps them together. Each build writes logs and rule metadata before running checks. Only a successful run writes `passed.json`. Use `tools/check.sh demo /absolute/path/to/worker` to run the [two-event fixture](room.md) against a specific archived worker. The bootstrap `status` command only reports bootstrap and smoke checks.

## Inspect the fork from Windows

At this revision, Git for Windows rejects two reserved names and interprets two literal asterisks differently from WSL. It may report apparent modifications or deletions in a freshly populated worktree. Avoid staging or restoring those paths based on Windows status. Use Linux Git with explicit paths because the linked worktree points to a Windows drive letter. For the local bare layout, run the following from PowerShell.

```powershell
wsl -d Ubuntu-24.04 -- git --no-optional-locks --git-dir=/mnt/e/wktr/rattle/.bare/worktrees/main --work-tree=/mnt/e/wktr/rattle/main -c core.filemode=false -c core.symlinks=false -c core.autocrlf=false status --short --branch
```

The Windows worktree represents symlinks as text. Build on the native Linux filesystem using the archive from the bare repository.

## Pull request checks

Every pull request into `main` runs **Taktvale CI** against the proposed merge. The fast checks validate shell syntax, formatting, Clippy, historical verdicts, core dependency rejection and the live pipe harness. Run `bash tools/check.sh quick` locally and `bash -n` on each changed shell script.

Pull requests that change the viewer, host or viewer launcher also run viewer formatting and compilation checks in the same job. Run graphical tests and latency trials locally.

Only changes confined to README.md and Markdown under docs/ stop there. Other changes, scheduled audits and manual runs check all eight executables in one workspace with a single Bazel job. With the pinned Rust toolchain, Cargo, Bazel and the bootstrapped compiler available, use the following command in Linux. Set `RATTLE_ROOT` to the absolute path to the pinned revision's rattle directory.

```bash
cargo run --release --locked --manifest-path tools/check/Cargo.toml -- ci "$PWD" "$RATTLE_ROOT" 1
```

Pull requests use the [checked Linux release](https://github.com/crane-valley/rattle/releases/tag/cv-rattle-3237c1496bb7-1).
CI verifies the GitHub release attestation and the pinned SHA-256 digests in
`toolchain.lock` before using any records. A missing or mismatched record fails
the build. There are no partial cache matches or PR-writable proof stores.

Rattle's `checked=take` trusts the producer of the logic and standard library
records. It does not recheck them. The root module and all project code,
program theorems, verdicts and negative controls run on every code change.
See the [threat model](https://github.com/crane-valley/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/docs/THREAT_MODEL.md).

Manual runs and the Sunday 03:17 UTC audit use only the authenticated bootstrap
compiler and rebuild without records. Run this path against the exact release
commit before shipping. During an upgrade, independently regenerate and compare
the proof archive, then review the release names, source and recipe commits,
and digests together. Neither path repeats the compiler bootstrap. Its final
stages must match, but the compiler itself remains a trusted input.
