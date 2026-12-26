# Verify an edit through delivery and undo

[Foundation](engine-foundation.md#remove-dependencies-and-qualify-the-workflow) · [Replay](project-operations.md) · [Write approval and recovery](project-recovery.md) · [Build directories](artifact-retention.md#project-commands)

Run `workflow kits` on Windows x64 to test both Emberford and Alder Reach.
It builds the tools, edits copies of the two projects, diagnoses the changes,
kills a test writer during publication and checks eight freshly extracted
ZIP installations. The last pass selects the original revision. Keep the
edited worlds for comparison.

The [runner](../tools/check/src/bin/project-workflow/main.rs) calls the
existing products as subprocesses. It reaches the same parser, writer,
reader and packaging paths that developers use. Only the interrupted
writer needs a test build. Archive checks run on demand to keep the
usual [quick suite](development.md#verification-commands) small.

Use `workflow portable` on Linux or Windows for the same data, replay,
camera, process-loss and undo checks. Its report always identifies the
smaller scope. Asking for `kits` on Linux is an error.

## Run the comparison

Use a quiet, trusted checkout, the [pinned toolchain](development.md) and
a populated Cargo cache. Choose an existing private scratch directory on
a local disk. Keep the evidence and build directories outside the checkout.
Allow no other writers to this checkout or to the evidence directory.
Every invocation requires a new evidence directory name. No existing
project, store or approval can be supplied on the command line.

For Windows, build the [managed launcher](artifact-retention.md#project-commands)
to set `$Artifacts` and `$Scratch`. Set `TAKTVALE_DXC` to the Windows SDK
x64 shader compiler as for the [expedition kit](play-kit.md#cooked-expedition).
Run these commands from the repository root.

```powershell
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$env:CARGO_BUILD_JOBS = '1'
$env:TAKTVALE_BUILD_LANE = 'qualification'
$Evidence = Join-Path $Scratch ("workflow-" + [guid]::NewGuid().ToString('N'))
& $Artifacts project $Scratch . workflow kits $Evidence
$Report = Get-Content -LiteralPath (Join-Path $Evidence 'report.json') -Raw | ConvertFrom-Json
$Report.kits_verified
```

For Linux, run the portable comparison from the same revision.

```bash
set -euo pipefail
export CARGO_BUILD_JOBS=1 TAKTVALE_BUILD_LANE=qualification
parent=$(mktemp -d "$HOME/project-check.XXXXXXXX")
bash tools/check.sh workflow portable "$parent/results"
```

Keep the process exit status and the final `report.json` together.
An error stops the run. Preserve partial output for diagnosis and use a
new directory for the next run. The JSON on stdout identifies the report.
The managed `workflow` group holds the compilation target. The Windows
kit pass also uses the `playkit` build and stage groups, with the same
lane. Each archive gets a fresh stage key. The normal [retention
rules](artifact-retention.md) apply to verified installation copies and
build targets. Review retained products and evidence separately.

## Read the evidence

Each game has four cases. The camera and rule edits start independently
from the same base. Each revision stores its source and view under the
SHA-256 of their compact JSON. This local key is separate from the
replay revision and product IDs. Undo reads the first revision by ID.
The runner checks every revision's bytes again after the last case.

| Project | Camera edit | Rule edit | First observed difference |
| --- | --- | --- | --- |
| Emberford | Move the trailhead azimuth from −95° to −94° | Reduce crash damage from 35 to 34 | Input 1231 changes the first strike damage at boundary 1232. The final state can still agree. The history must differ. |
| Alder Reach | Widen the fireside field of view from 38° to 39° | Raise the hearth timber cost from 1 to 2 | The map changes at boundary 0. Receipt `[1,1,9]` first changes at input 70, from a move to a timber harvest. The plan grows from 83 to 85 inputs. |

The settlement comparison first expands the implicit map in the
[brief](../action/examples/hearthstead.json) and checks that the resulting
plan is identical. Use the 83-input project brief here. The built-in
64-input settlement sample is a separate fixture. Since the map already
differs at zero, the runner compares each transition up to boundary 71.
The expedition checks the last matching prefix and the first affected
strike. The full CLI and the two [dedicated readers](product-boundaries.md)
must return identical reports and exit codes. Since both readers share
rules, the [replay checks](../tools/check/src/bin/project-workflow/replay.rs)
also require the four reference traces.
Review the first divergence and the native control before accepting
any deliberate change to a reference trace. A new local MCP server must
return the same complete single-source check.

Compare the common product with the display product separately. Emberford
cooks and checks `journey.tvx` and `scene.tvv`, rejects a stale journey ID,
and compares editable and cooked playback plans. Alder Reach compares the
two compilers' plans and resolves the final settlement cameras. Its kit
ships editable inputs. The common plan in the evidence is a comparison
artifact. All cases use the real headless players. They require no GPU.
The resolved focal length and trailhead orientation must match the
selected inputs within `1e-5` for the floating-point projection and
basis. All comparisons of file contents, states and traces are exact.

The [range check](cooked-ranges.md) also cooks the settlement plan and
checks its map, final state and history. In both games it builds a separate
`inputs.tvspan`, checks the receipt against the actual file and reads the
input at the comparison point above. The record must match both project
readers. A camera edit and undo keep the original index ID. A rule edit
changes it, even when the selected operation happens to be identical.
Each case records the product, index, position and page size under
`measurements[game][i].measurements.range` in the report. The optional
artifacts stay outside the shipped kits and the original game comparison
digest.

## Interrupt and recover

For each case a native party or settlement process advances an uninterrupted
control. The common writer must preview exactly that target. Only this
test approves writes on the new fixture worlds. The pause points exist
in the action library's test executable. The production CLI has no fault
switch. A separate reader must report `store_busy` while the child holds
the lock. If that probe hangs, fail after 15 seconds and reap both
processes. After observing contention, kill and reap the writer before
preserving the whole directory.

* **Emberford.** Start at 900 and interrupt after the selector switches
  to 902. On reopen the encounter is active. The wildlife clock reads
  901 and combat reads 1. Reject the old grant as `stale_position`.
* **Alder Reach.** Start at input 37, publication 55. Stop after delivery
  of `[2,1,12]` at publication 56. The input cursor is still 37.
  Reject the old grant as `approval_mismatch`. Review a fresh proposal
  bound to the original directory. Only the acknowledgement is left.
  Its commit must preserve every receiver digest at publication 57.

Reopen the preserved copy without repairing it. Complete the remaining
work on the disposable original. Compare tip, ordinal, clocks, receipts,
state and trace with the control. Reread the selection in another process.
Compare every final store path and file digest against uninterrupted
play. The report records the SHA-256 of that sorted inventory.
The requester remains unknown. On undo, probe the edited world with the
older input. Require `mission_mismatch` for the expedition and `past_target`
for the settlement. Earlier case files must stay byte-identical.

## Check package changes

The normal playkit command builds, archives, extracts and exercises each
installation. It uses a fresh output directory and can reuse the managed
Cargo target. Check the ZIP and its checksum, all installed file digests,
the relevant data products and the installed playback receipt. Compare
the complete set of files against the base. An extra, missing or
unexpectedly changed file fails the run.

| Change | Emberford | Alder Reach |
| --- | --- | --- |
| Camera | `scene.json`, `scene.tvv`, `Start.cmd`, `Play.cmd`, `kit.json` | `cameras.json`, `kit.json` |
| Rule | `journey.tvx`, `Start.cmd`, `Play.cmd`, `kit.json` | `settlement.json`, `kit.json` |
| Undo | All file names and contents must match | All file names and contents must match |

Both expedition launchers pin both product IDs. Compare installed bytes
across cases. Archive metadata can vary. See `measurements` for the path
and SHA-256 of each ZIP and `files.json` for the complete kit inventory.

## Reference check

On the two fixtures from `39a9c1f`, each expedition kit had 153 files
and each settlement kit had 159. The rule edit left the expedition's
final state unchanged but changed its trace. It changed the settlement's
last publication from 124 to 127. Undo reproduced every installed byte.
The expedition's recovered store matched all three control files and the
settlement's matched all 102.

The comparison regenerated these products in each case. Only the rule
edit changed the common product. Only the camera edit changed the view.

| Product | Base bytes | Camera edit | Rule edit | Undo |
| --- | ---: | ---: | ---: | ---: |
| Emberford journey | 2,739 | 2,739 | 2,739 | 2,739 |
| Emberford view | 404 | 404 | 404 | 404 |
| Alder Reach plan | 5,227 | 5,227 | 5,292 | 5,227 |
| Alder Reach camera input | 392 | 392 | 392 | 392 |

Compare `games_sha256` between reruns for a quick check. It covers the
per-case game evidence, including the resolved camera. If hashes differ,
compare `games` by field. The host, timings, build provenance and archive
receipts are separate. Check `scope` and `kits_verified` before treating
a report as installation evidence.

## Scope of the result

The check compares source-tree contents before and after the run, excluding
Git metadata and Cargo target directories. It reruns the bounded [production
dependency policies](product-boundaries.md) and records the local packages.
The [build report](build-evidence.md#find-affected-products) lists the
conservative inputs under `workflow:projects`. An inventory alone cannot
certify a working kit.

Wall times are in milliseconds. Build times include Cargo invocation and
can reuse dependencies. `replay_pair_ms` runs the CLI and dedicated check.
`diagnosis_ms` separately measures the comparison and the reproduction of
the first changed event. Add the two for elapsed time to diagnosis.
`product_checks_ms` includes `player_query_ms`, a fresh plan or camera query.
`case_wall_ms` spans the replay through the last check in that case.
MCP startup ends at initialization and replay ends at the complete reply.
Read the open MCP process's high-water mark from Linux `VmHWM` or Windows
`PeakWorkingSet64`. This excludes the build tools, display process and
GPU. Product lengths count bytes emitted for verification. The changed
file sets describe invalidations. The runner deliberately regenerates
unchanged data to check it.

The [independent trials](agent-trials/projects/README.md) use this run
as a control. The [audit command](agent-trials/projects/reproduce.md#check-a-closed-attempt)
replays submitted inputs and recovers a fresh copy of each interrupted
world. Review the journal, decisions and archive members separately.
Power loss, live server migration and visual image quality remain
separate checks.
