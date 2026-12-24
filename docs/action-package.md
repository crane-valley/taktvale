# Install the Crossfire sample

Use the native x64 archive for your system. The Windows ZIP and Linux tarball each contain one `taktvale` directory. Extract it into a new writable folder. No installer, elevation, editor, compiler, proof tools, service or account is needed to play the bundled encounter. These are local development packages. We do not publish or sign releases in this workflow.

## Player steps

Check the archive digest against the trusted builder's output before extraction. The adjacent checksum detects a damaged copy. It cannot authenticate the publisher.

On Windows x64, open PowerShell in the folder containing the ZIP.

```powershell
$zip = 'taktvale-action-0.1.0-x86_64-pc-windows-msvc.zip'
Get-FileHash $zip -Algorithm SHA256
tar.exe -xf $zip
.\taktvale\taktvale.exe run --sample
.\taktvale\taktvale.exe inspect 3 --sample
```

On Ubuntu 24.04 x64 with the system loader, glibc and libgcc_s, use the tarball and checksum from the same build.

```bash
file=taktvale-action-0.1.0-x86_64-unknown-linux-gnu.tar.gz
sha256sum -c "$file.sha256"
tar -xzf "$file"
./taktvale/taktvale run --sample
./taktvale/taktvale inspect 3 --sample
```

Both commands should exit successfully. The first returns six frames with final HP 3, 0, 0. The second returns just the frame at input tick 3 with the same goals. These commands need no working files. Remove the extracted directory to uninstall. If you also use the [editing](windup.md) or [reduction](failures.md) commands, keep their working files separately.

## Build and check

Use the [pinned native toolchain](action.md#run-and-inspect), a trusted checkout and the OS archive tool. From the repository root, run the [managed package command](artifact-retention.md#project-commands) for your host. It tests the [package example](../action/examples/package.rs), builds the archive and checks a new installation. On Windows, prepare `$Artifacts` and `$Scratch` as shown in the linked guide.

```bash
bash tools/check.sh package
```

```powershell
& $Artifacts project $Scratch . package
```

Use the retained package directory printed on stderr as `OUTPUT`. Successful checks move only an identical `fresh install` copy to disposable storage. For a scripted path, set `TAKTVALE_STAGE_KEY` to a fresh name before the run. A package with key `test-a` in the default lane is stored in `taktvale-stage-action/product-test-a` under the store root.

The builder targets generic x86-64 and statically links the Windows C runtime. It collects the project license and notice, dependency license texts from target-filtered Cargo metadata and the compiler's library copyright and license files. The archive's `build.json` identifies the target, compiler, flags, [action source digest](../action/build.rs) and executable SHA-256. Keep the complete archive. Only `OUTPUT/dist/` contains the distribution and its checksum. The other files are build and check evidence.

Every build extracts to a new directory with a space in its name and runs the installed program with a cleared environment. For clean OS coverage use the following additional checks. Each shares a kernel with its host and runs as an unprivileged user in a fresh filesystem. These checks cover offline startup and the two commands, not GUI behavior, a desktop installer, or separate physical machines.

### Linux

Use a Linux host with unprivileged user namespaces and util-linux `unshare`. Get [Ubuntu Base 24.04.5 amd64](https://cdimage.ubuntu.com/ubuntu-base/releases/24.04/release/) and verify the signed checksum list with the Ubuntu archive keyring. The builder also checks the pinned image SHA-256 before extraction.

```bash
bash tools/check.sh package --clean "$HOME/ubuntu-base-24.04.5-base-amd64.tar.gz"
```

The test changes root into a fresh Ubuntu Base filesystem under new user, network, mount and PID namespaces. It supplies the archive and a standalone [Rust test program](../action/package/install.rs) with a minimal path. The program checks its user ID, extracts the archive and runs both commands. It is never part of the player package. Run this check on a developer host before accepting a new package. The regular Linux CI check exercises archive creation and extraction on the runner.

### Windows

For the clean check, use a Windows Server 2025 host with a Windows container engine. Docker is a test fixture on the builder. Players only need the ZIP.

For package checks, Windows CI starts the Docker service if stopped and checks the engine before running the tests. This readiness check has a two-minute limit. The runner then downloads the [pinned image](../action/package/servercore.txt) during the native tests. The Windows job allows 15 minutes for runs with the clean install and 12 minutes otherwise.

The builder requests that same Windows Server Core LTSC 2025 image by digest and starts a disposable, process-isolated container as `ContainerUser` with networking disabled. The builder copies the ZIP and the same native Rust test program into the stopped container. The test checks its identity before extracting the archive. No source or toolchain directories are mounted.

```powershell
& $Artifacts project $Scratch . package --clean
```

## Acceptance evidence

Both targets must match the [canonical six-tick trace](../action/tests/crossfire.trace.json) byte for byte. The verifier derives the second response by retaining just frame 3, including the final LF. A nonzero exit, missing output or byte mismatch fails the check before distribution. Expected SHA-256 values for the sample at source digest `3387c06685a74b61e97c2a6ae6a5f75c2d2ab903adcd6ad4164eecdebba91f66` are below.

| Output | SHA-256 |
| --- | --- |
| Full run | `e88aaf0560a8e5def28825bf47f57a006c29532c58137001ec79b7939f576a42` |
| Tick 3 | `37909aae8984d66335f2184453797a71314ba9be09728603e2854a6c1d547761` |

The local Linux clean run passed on Ubuntu Base 24.04.5 with UID 1000 under WSL 2. An incorrect image and an existing output directory were rejected. The native Windows ZIP passed local extraction and produced both hashes. Its import table contained only KERNEL32, ntdll and the Windows synchronization API set.

For Windows clean evidence, check the **Install the Windows archive on clean Server Core** step of [Verification](../.github/workflows/ci.yml) on the introducing PR. Require the clean installation success line and both hashes. A skipped step gives no clean evidence. Package steps run in existing jobs on manual dispatch and PR changes to the packaging example, its supporting files or the workflow. They do not upload binaries or run on the scheduled job.

The archive hashes vary with toolchains and file timestamps. This milestone tests the sample on the specified userspaces. A production release still needs pinned build images, SDK and linker provenance and distribution review. The [checked combat comparison](combat.md) exercises the native arena separately from package installation.
