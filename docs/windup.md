# Edit and undo an enemy wind-up

Use the [action CLI](action.md#run-and-inspect) in a private, initially empty directory outside the checkout. This directory holds one local Crossfire history. Use a filesystem with atomic, no-replace hard links such as NTFS or ext4. Only `windup apply` writes history. The control commands `sample` and `run --sample` always use the bundled original.

## Try the edit in PowerShell

With the executable on your path, capture the current scenario and preview a two-tick wind-up for enemy `[2,1]`.

```powershell
$original = taktvale windup show | ConvertFrom-Json
$proposal = taktvale windup preview designer 2
$review = $proposal | ConvertFrom-Json
$review.change
```

Check the actor, enemy, timing change, dependency hash and before/after version IDs. To publish that exact preview, pipe the unchanged JSON with its reviewed ID. Retain the resulting revision for undo.

```powershell
$edit = $proposal | taktvale windup apply $review.id | ConvertFrom-Json
$control = taktvale windup run $original.version | ConvertFrom-Json
$changed = taktvale windup run | ConvertFrom-Json
@{expected=$control; observed=$changed} | ConvertTo-Json -Depth 24 -Compress | taktvale compare
```

The first enemy contact moves from tick 1 to tick 2. Player inputs agree. Player 0 ends with 6 HP instead of the original 3. The unchanged goal makes this visible as an expected `hp_mismatch`. The edited run and comparison both exit 3. The comparison reports `content_changed` at tick 0 and locates the first state and event differences at source tick 1.

Preview the inverse against the edit revision. Review the inverse, then authorize it by its own ID.

```powershell
$inverse = taktvale windup undo reviewer $edit.revision
$undo = $inverse | ConvertFrom-Json
$undo.change
$inverse | taktvale windup apply $undo.id
taktvale windup run
taktvale windup run $edit.version
```

The active run now matches the original trace. The last command still reproduces the edited trace and its failed goal.

## Command contract

| Command after `taktvale windup` | Behavior |
| --- | --- |
| `show` | Return the current revision, scenario version, wind-up and full scenario. Use that scenario as input to `run`, `inspect` or `reduce`. |
| `preview ACTOR TICKS` | Validate an edit of Crossfire's enemy. Accept 1–8 ticks and reject no-ops. Actor labels are 1–48 ASCII letters, digits, dots, underscores or hyphens. |
| `apply ID` | Read one preview of up to 4,096 bytes on stdin, recheck the active revision and dependencies, recompute the change and publish it only if the whole preview and ID match. |
| `undo ACTOR REVISION` | Preview reverting the latest edit. Reject an older revision, an empty history or undoing an undo. |
| `run [VERSION]` | Run the active version or an original or edited scenario retained in this history. Return the standard [run response](action.md#api-1). |

The **version** identifies scenario data. Its ID is the SHA-256 of compact, sorted-key scenario JSON. The **revision** identifies a particular edit or undo. The initial revision equals the original version. Each new revision hashes the preview's `change` object, including the previous revision, actor, operation, enemy, old and new values, version IDs and a digest of the bundled scenario and schema. Returning to the same content through undo creates a new revision. A preview prepared before the intervening edit remains stale.

The version decision is a content change under format 1 and rules 1. Legacy `content: 1` uses a one-tick wind-up. The typed alternative `{"version":2,"enemy":[2,1],"windup":2}` selects a starting enemy and a wind-up of 2–8 ticks. The trace header records that constant for the whole simulation. Each other enemy and all players retain the original timing. The CLI editor targets Crossfire only. A custom scenario may select a different starting enemy.

## Storage and conflicts

Each accepted revision adds one numbered file, starting at `taktvale-windup-01.json`. The writer flushes a temporary file and links it to the next unused number. Two writers based on the same revision compete for one name. The loser cannot replace the winner. A crash may leave an ignored temporary file. History is bounded to 64 records with the last slot reserved for undo.

Exit 4 indicates a refusal such as `revision_conflict`, `stale_undo`, `preview_mismatch`, `storage_denied` or `history_limit`. Read `show` and review a fresh preview after a conflict. Exit 2 covers malformed input, an unknown version and damaged history. A write failure returns 1.

Keep all records together and use the same bundled dependencies for replay. A gap, failed integrity check or dependency mismatch stops history loading. The history assumes a trusted directory with cooperating writers. IDs detect mismatched records. They cannot authenticate actor labels or detect someone deleting the end of the history. Keep a separate backup for long-term retention.
