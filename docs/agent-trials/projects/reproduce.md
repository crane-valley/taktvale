# Reproduce the two-project agent trials

[Registration](registration.md) · [Participant text](briefs.md) · [Control run](../../project-workflow.md)

Use this procedure to run another complete round or check a retained
submission. The deterministic commands can also run without a model.
Keep the raw data, logs and binaries on the test host. Public reports
should omit participant conversations, identities and machine paths.

## Prepare the controls

Use two clean checkouts. One supplies the registered **game revision**.
The other supplies the registered **evaluator**. Keep both outside the
submission area. Follow the [build instructions](../../development.md)
and [managed directory guide](../../artifact-retention.md#project-commands).
Choose a separate scratch directory and build lane. Make sure the Cargo
cache is populated for offline use.

1. At the game revision, run [the kit comparison](../../project-workflow.md#run-the-comparison)
   on native Windows x64. Save its new evidence directory as `REFERENCE`.
   Check the process exit, all eight installations, unchanged checkout
   and dependencies. Repeat the portable comparison on Linux x64. Compare
   both `games_sha256` values. Keep the Windows reference for both audits.
2. Retain the native release directories from the workflow build on each
   OS as `TRUSTED_BIN`. They must contain `taktvale`, `taktvale-party` and
   `taktvale-camp`. Keep a separate, read-only copy of the Windows tools.
   Obtain `release/examples/playkit.exe` from the managed Windows playkit
   target. Keep its original checkout at the same path for Cargo.
3. Build the [journal](../../../action/examples/trial_journal.rs) from the
   game revision. From the evaluator checkout build
   [project-workflow](../../../tools/check/src/bin/project-workflow/main.rs)
   for each host. For example, on Windows, use distinct generation names
   for concurrent commands.

```powershell
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
& $Artifacts run $Scratch cargo trial-tools journal -- cargo build --frozen --manifest-path (Join-Path $GameRoot 'action/Cargo.toml') --example trial_journal
& $Artifacts run $Scratch cargo trial-tools audit -- cargo build --frozen --manifest-path (Join-Path $EvaluatorRoot 'tools/check/Cargo.toml') --bin project-workflow
```

On Linux, run this from the evaluator checkout. Use an existing private
directory on a native filesystem for `SCRATCH`.

```bash
bash tools/check.sh artifacts run "$SCRATCH" cargo trial-tools audit -- \
  cargo build --frozen --manifest-path tools/check/Cargo.toml --bin project-workflow
```

The example lives in the journal target under `debug/examples`. The
audit executable lives in its own target under `debug`. Qualification
uses a new reference for the registered build. Do not mix a kit from one
engine or toolchain with another reference. A changed executable digest
is a difference even when its game output appears identical.

## Reset a participant

Use the [registered assignment](registration.md#question-and-design).
Create a new directory for each session. Populate it as follows.

| Destination | Input |
| --- | --- |
| `bin/` | Copies of the three Windows release commands, `playkit.exe` and `trial_journal.exe` |
| `manual/` | Only the assigned [line ranges](registration.md#frozen-inputs) |
| `GAME/brief.md` | The assembled brief for that interface and game |
| `GAME/original/` | `source.json` and `view.json` from `REFERENCE/GAME/base` |
| `GAME/interrupted/` | A complete ordinary copy of `REFERENCE/GAME/rule/preserved` |
| `environment.ps1` | The local build settings below |
| `cache/` | A private copy of the closed Windows playkit target, preserving timestamps |
| `temp/` | Empty directory for temporary build files |

Use both `emberford` and `alder-reach` for `GAME`. Do not give access
to answer keys, earlier attempts, the evaluator or the reference.
Keep control hashes and opening inventories outside the participant
area. Check tool, manual, prompt and input hashes after the session.
Never share live targets, writable links or services between agents.
Keep the build cache separate from evidence. Release private caches only
after the session ends and the evidence is checked.

Set the installed x64 compiler path and the registered affinity mask
for this participant. The following example uses processors 8 and 9.

```powershell
$env:CARGO_BUILD_JOBS = '1'
$env:CARGO_INCREMENTAL = '0'
$env:CARGO_NET_OFFLINE = 'true'
$env:TAKTVALE_NO_OPEN = '1'
$env:RUSTUP_TOOLCHAIN = 'nightly-2026-08-15'
$env:TAKTVALE_DXC = 'C:/Program Files (x86)/Windows Kits/10/bin/10.0.26100.0/x64/dxc.exe'
$env:CARGO_TARGET_DIR = Join-Path $PSScriptRoot 'cache'
$env:TMP = Join-Path $PSScriptRoot 'temp'
$env:TEMP = $env:TMP
[Diagnostics.Process]::GetCurrentProcess().PriorityClass = 'BelowNormal'
[Diagnostics.Process]::GetCurrentProcess().ProcessorAffinity = 0x300
```

The other mask is `0xC00`. In a separate rehearsal directory, build
each base case with the assigned commands. Verify both installations
and archive members against the corresponding reference. Start each
fresh session with only the [dispatch text](registration.md#session-instructions).
Never repair a participant submission.

## Check a closed attempt

Use a trusted local workspace, no concurrent writers and a dedicated
temporary directory. Do not execute scripts or binaries supplied by a
participant. Inspect the directory for links before copying it between
hosts. Run the evaluator from a trusted directory with the route, game,
reference, attempt and trusted binary directory.

```text
project-workflow audit common emberford REFERENCE ATTEMPT TRUSTED_BIN
project-workflow audit native alder-reach REFERENCE ATTEMPT TRUSTED_BIN
```

Substitute the assigned interface and game. `ATTEMPT` is **one game
directory** containing the journal, `original`, `interrupted`, `world`
and the four cases. The Windows and Linux auditors use the same
Windows kit reference and submission but different native executables.
Compare their JSON results. A nonzero exit means the comparison failed.

The [auditor](../../../tools/check/src/bin/project-workflow/audit.rs)
compares both source files in every case, a fresh replay of the
submitted input, the selected world and all staged and reinstalled
files. It verifies the archive receipt and sidecar, including the target
and installation flag. It [resumes](../../../tools/check/src/bin/project-workflow/audit/repeat.rs)
a separate temporary copy through the native commands and checks it
against the uninterrupted control. The output records cases, file
counts, changed paths and SHA-256 values. No result can certify who
called a tool or prove the operator reviewed an approval.

Complete the remaining review even when the machine comparison succeeds.

* From each game directory run the trusted `trial_journal show`. Require
  the assigned identifier, four records, the expected brief digest and
  matching control data. Check the first supported event difference,
  ordering, recovery explanation and submission against the raw outputs.
  Use the frozen [diagnostic checks](../../../tools/check/src/bin/project-workflow/replay.rs)
  to reproduce the first changed event independently.
* Review the shell calls for the correct interface, approvals, file
  provenance and budgets. Check that evaluation never substituted an
  answer, patched a participant script or opened a world for them.
* Open each ZIP read-only. Reject duplicate names, links and unexpected
  paths. Require the exact `Taktvale/` prefix, only known parent
  directories and the exact file names in the trusted case's
  `files.json`. Stream each regular member through SHA-256 and compare
  size and content with the kit and the trusted inventory. Avoid
  extracting an unchecked archive. Compare every edited and undone
  installation with the [allowed changes](../../project-workflow.md#check-package-changes).
* On separate throwaway copies, check the negative controls in the
  [registration](registration.md#measurement-rules). Change one fact
  at a time. Require failure for that reason. Confirm the originals
  still pass.

A missing, invalid or incomplete attempt stays in the results. Partial
evidence can locate a failure but cannot replace a complete submission.
This is a local evaluation of cooperating agents. Run no model in CI.
