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

To supply your own changes, [pass an edit file](#verify-your-own-edits).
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
$Report = $null
& $Artifacts project $Scratch . workflow kits $Evidence
if ($LASTEXITCODE -eq 0) {
    $Report = Get-Content -LiteralPath (Join-Path $Evidence 'report.json') -Raw | ConvertFrom-Json
    $Report.kits_verified
} else {
    throw "Workflow failed with exit code $LASTEXITCODE"
}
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

## Verify your own edits

Use `--edits FILE` to try your changes together on one or both projects.
Each selected game gets a fresh base, a single edited revision and an undo.
Start with [the example](workflow-edits.json). It changes a strike and the
second camera in Emberford, then the last wait and the second camera in
Alder Reach. Keep your copy outside the checkout. Commands below use
the setup in [Run the comparison](#run-the-comparison).

On Windows, copy the example once and edit the copy as needed.

```powershell
$Changes = Join-Path $Scratch ("changes-" + [guid]::NewGuid().ToString('N') + ".json")
Copy-Item -LiteralPath docs/workflow-edits.json -Destination $Changes
```

Run this block for each attempt. Use `portable` in place of `kits` for
a faster check before building ZIPs.

```powershell
$Run = Join-Path $Scratch ("check-" + [guid]::NewGuid().ToString('N'))
$Check = $null
& $Artifacts project $Scratch . workflow kits $Run --edits $Changes
if ($LASTEXITCODE -eq 0) {
    $Check = Get-Content -LiteralPath (Join-Path $Run 'report.json') -Raw | ConvertFrom-Json
    $Check.summary | ConvertTo-Json -Depth 32
} else {
    throw "Workflow failed with exit code $LASTEXITCODE"
}
```

On Linux, run the same example without packaging.

```bash
set -euo pipefail
parent=$(mktemp -d "$HOME/edit-check.XXXXXXXX")
cp docs/workflow-edits.json "$parent/edits.json"
bash tools/check.sh workflow portable "$parent/results" --edits "$parent/edits.json"
```

### Describe a change

Supply a UTF-8 JSON object of at most 64 KiB with `version` set to `1`.
List each selected game once in `projects`. A project contains `game`,
`changes` and optionally `expect` and `expect_event`. Omit both expectations
on the first run if you need to review the differences. The runner
rejects duplicate keys, missing paths and stale values before creating
the output directory or building the game tools. It repeats the baseline
check after the native compilers have prepared the inputs.

```json
{
  "version": 1,
  "projects": [{
    "game": "alder-reach",
    "changes": [{"path": "/view/shots/1/fov_y", "from": 46, "to": 50}]
  }]
}
```

* Choose 1–64 distinct fields per game. Use slash-separated object keys
  and zero-based array indices. Keys use ASCII letters, digits, `_` and
  `-`. Each path must already exist. A replacement checks the exact
  `from` value before assigning a different `to` value of the same
  JSON type (number, string or boolean). Unknown fields and stale edits
  stop the run. The game readers still enforce their own formats.
* `/source` selects the [mission](../action/examples/emberford.json) or
  [brief](../action/examples/hearthstead.json). `/view` selects the
  [scene](../viewer/bellback/examples/trail.json) or
  [cameras](../viewer/cameras/hearthstead.json). For the expanded
  settlement map, read `alder-reach/base/source.json` from a previous
  run. These paths address JSON fields. The request cannot name a
  store, executable, approval or list of files to ignore.
* To use an authored mission or brief, replace the entire `/source`
  object in one change. Put the original object in `from` and the full
  proposed object in `to`. Keep each object inline. This permits edits
  such as appending a brief step. An omitted settlement map selects the
  original map. Do not mix this replacement with other source edits.
  View edits can accompany it. Both sources count toward the 64 KiB
  request limit and the recorded digest covers both.
* Source changes must finish the expedition with a win or replay the
  settlement plan and change the trace. For each source replacement, the
  runner restores just that field and compares this control with the
  edited replay using both readers. It requires a changed input, event,
  visible first state difference, visible final field or completed
  length. A map, wildlife or state digest alone is insufficient.
  `visible_field_at_end` names a differing field in the final views.
  It does not identify when that field changed. If restoring one field
  alone would invalidate the source, replace the whole `/source` object
  in one change. The runner then verifies its combined effect.
  All shots must resolve. The runner interrupts the first
  encounter transition or an intermediate settlement delivery. Keep
  enough play on both sides for recovery. An unchanged map can still
  have different inputs. A view-only edit must preserve play and recovery.
* Each shot camera field must affect the resolved camera. The runner
  reverts just that field with the other edits still applied and asks
  the player to resolve the shot again. Each such control must be valid.
  This catches edits that disappear at player precision.
* To pin the first replay difference, copy `boundary`, `kind`
  (`input`, `events` or `state`) and `path` into `expect` on a project
  with a source change. This path is relative to the reported transition
  input, event set or state view. It can differ from the edited field.
  Optionally supply both non-null values as `expected` and `observed`
  to check the direction and size. Use `expect_event` with the same
  fields and `kind: "events"` to check the first event independently.
  The runner also inspects the affected boundaries and their predecessors.
  A difference at boundary zero has no input index.

For example, the following project entry pins the first changed receipt
even though the map differs from boundary zero.

```json
{
  "game": "alder-reach",
  "changes": [{"path": "/source/map/recipes/hearth/0", "from": 1, "to": 2}],
  "expect": {"boundary": 0, "kind": "state", "path": "/map"},
  "expect_event": {
    "boundary": 71, "kind": "events", "path": "/receipts/0/effect",
    "expected": "moved",
    "observed": {"harvested": {"count": 1, "item": "timber", "source": 120}}
  }
}
```

### Read a custom result

Require exit status zero and `report.json` version 2. The runner stores
the normalized request in `edits.json` and its SHA-256 in `edits_sha256`.
Read `summary[game]` before inspecting the full `games` and `measurements`
arrays in `base`, `edited`, `undo` order.

| Field | Meaning |
| --- | --- |
| `paths` | Requested fields in order |
| `effects` | One entry per path. `replay_changed` includes the control and edited end positions. `camera_changed` confirms the resolved camera changed. Other view fields are `unchecked` for visual effect. |
| `first_difference` | First change with both values, or `null` for an unchanged shared prefix |
| `first_input_difference`, `first_event_difference`, `first_state_difference`, `first_placement_difference` | First change of each kind in the shared prefix, otherwise `null` |
| `unavailable` | Short side and first missing boundary when lengths differ, otherwise `null` |
| `changed_products` | Common or display products invalidated by the edit |
| `changed_cameras` | Zero-based indices of shots with a different resolved camera, including effects of source changes |
| `changed_files` | Sorted paths added, removed or changed under the edited case relative to its base, including recovery evidence |
| `kit` | Edited ZIP path relative to the artifact root (`$Scratch` above), SHA-256 and changed installation files, or `null` in portable mode |
| `undo` | Empty `changed_files` and, for kits, empty `kit_changed_files`. Portable runs report `null` for the latter. |

For the example, expect strike damage 35 → 33 at boundary 1232 and
a wait of 600 → 720 at boundary 83. A Windows kit run verifies six
installations for two games or three for one game. Combined edits must
change exactly the union of the two [package sets](#check-package-changes).
Undo compares every case file and installed file by name and digest.
Before publishing a report the runner checks retained kits, archives
and checksums again.

Version 2 records the number of shots checked in the game evidence.
Read each case's `cameras.json` or `measurements.resolved_cameras` for
the actual values. Floating-point results can vary slightly by host.
The runner keeps them in the exact undo check and excludes them from
the cross-host `games_sha256` comparison.

Keep local requests, outputs, logs and absolute paths private. Share only
reviewed summaries. Use a fresh output directory after a failure.

## Read the evidence

Without `--edits`, the version 1 report remains the reference for the
independent trials. Only the fixed eight-installation run qualifies.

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
64-input settlement sample is a separate fixture. The runner verifies
the initial map difference and the independently reported input and event
changes by inspecting the last matching transition at 70 and the new
receipt at 71.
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

The fixed reference uses these interruption points.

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
older input. The fixed runs require `mission_mismatch` for the expedition
and `past_target` for the settlement. Other edits can also produce
`map_mismatch` or `history_mismatch` when the stored boundary is in range. Earlier case files must stay byte-identical.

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
per-case game evidence, including the first resolved camera in version 1.
If hashes differ,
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
