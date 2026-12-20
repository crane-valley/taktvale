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

## Check the first programs

After the bootstrap, run `wsl -d Ubuntu-24.04 -- bash tools/phase1.sh week1` from PowerShell. This requires Python 3.12 in Ubuntu. See [Week 1 verification](week1.md) for the tests and the location of per-run evidence. The `status` command reports the bootstrap and smoke tests only.

## Inspect the fork from Windows

At this revision, Git for Windows rejects two reserved names and interprets two literal asterisks differently from WSL. It may report apparent modifications or deletions in a freshly populated worktree. Avoid staging or restoring those paths based on Windows status. Use Linux Git with explicit paths because the linked worktree points to a Windows drive letter. For the local bare layout, run the following from PowerShell.

```powershell
wsl -d Ubuntu-24.04 -- git --no-optional-locks --git-dir=/mnt/e/wktr/rattle/.bare/worktrees/main --work-tree=/mnt/e/wktr/rattle/main -c core.filemode=false -c core.symlinks=false -c core.autocrlf=false status --short --branch
```

The Windows worktree represents symlinks as text. Build on the native Linux filesystem using the archive from the bare repository.

## Pull request checks

Every pull request into `main` runs **Taktvale CI** against the proposed merge.
The fast checks validate shell and Python syntax, compare recorded verdicts
with executable hashes, test the core dependency guard, and exercise the pipe
harness against Linux `cat`. Run them with `python3 -B tools/ci.py` on Linux.

Only changes confined to README.md and Markdown under docs/ stop there.
Other changes and manual runs build motion, room, cat and echo together,
check proof settings and verdicts, run the binaries, and require the deliberate
proof and dependency failures. Run `python3 -B -u tools/ci.py /absolute/path/to/rattle`
with the bootstrapped compiler and pinned Bazel on PATH to reproduce this step.
Update the CI targets and negative controls with changes to the fixtures.

CI trusts the private [compiler snapshot](https://github.com/crane-valley/taktvale/releases/tag/ci-rattle-3237c1496bb7).
It checks the archive, executable and Bazel digests and fetches the source
revision pinned in the workflow. It does not repeat the compiler bootstrap
or the two independent clean builds. Repeat those locally when upgrading
the toolchain, then rotate the release asset and workflow pins together.
Review the release and repository history before making the project public.
