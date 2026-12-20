# Reduce, save and replay a combat failure

Use the [action CLI](action.md#run-and-inspect) to turn a failing scenario into a portable regression case. Choose a private working directory outside the checkout for saved cases. The CLI uses that directory as the storage root. Run the commands below there with the executable on your path.

## Try a failing check

This PowerShell example deliberately changes the first HP expectation from 3 to 4. The combat rules stay unchanged.

```powershell
$case = (taktvale sample | ConvertFrom-Json).sample
$case.goals[0].hp = 4
$report = $case | ConvertTo-Json -Depth 12 -Compress | taktvale reduce 128
$review = $report | ConvertFrom-Json
$review.artifact | ConvertTo-Json -Depth 20
$id = $review.id
```

Review the original, reduced case, signature, search and producer. Reduction removes the dodge while retaining both attacks. Both cases observe 3 HP for actor `[0,1]`, and both other goals still pass. Reduction writes only to stdout.

To authorize saving that exact artifact, pass the ID you reviewed and pipe the original report unchanged.

```powershell
$report | taktvale save $id
taktvale replay $id
taktvale replay $id --original
```

Each replay exits 3 and returns `reproduced: true` while the same check fails. For Bash, use `taktvale reduce 128 < failing.json` with a [scenario](action.md#api-1), retain the one-line report, then pass it on stdin to `taktvale save ID`. Copy the resulting `taktvale-<id>.json` file byte for byte to replay on another supported target.

## What the reducer preserves

The reducer runs a complete legal scenario before searching. Its first failure determines the signature. At each tick it checks repeated hits first, then damage in slot order. Final goals follow in actor order.

| Code | Field | Required match |
| --- | --- | --- |
| `duplicate_hit` | `events.hit` | Source tick, attacker, attack start, target and hit window. The check spans frames. |
| `damage_mismatch` | `fighter.hp` | Source tick, target, ordered incoming hits and expected and observed HP. Each distinct hit costs three HP under rules 1. |
| `hp_mismatch` | `goals.hp` | Goal actor, expected HP and observed HP. |

Every candidate starts with a fresh arena. Keep the versions, goals, retained actors' IDs and starting attributes unchanged. Require the same signature and **all** original goal outcomes. Reject illegal schedules, including commands for actors that now die earlier.

Try shorter prefixes first, then drop fighters without goals and their inputs, then remove blocks of commands in tick and actor order down to individual commands. After each successful deletion restart the search. Each accepted edit strictly reduces ticks, fighters or commands without increasing the others. The result is the smallest case visited on this path. Other deletion orders may find smaller cases.

`reduce [LIMIT]` accepts 1–1,024 candidate attempts, default 1,024. The initial run is separate. Invalid candidates consume an attempt. `search` records the limit, attempts and whether the budget stopped the search. Even an exhausted search returns a checked reproducer, possibly the original case. A passing scenario returns `no_failure`. The reducer does not search for new bugs or execute arbitrary checks.

## Artifact and result contract

- Input to `reduce` uses the same scenario schema and 65,536-byte limit as `run`. The response contains `api`, `status`, `id` and `artifact`. The v1 artifact includes the original and reduced scenarios, field, signature, search and producer. The original preserves data and array order. JSON whitespace and key order are normalized.
- The ID is the lowercase SHA-256 of the compact UTF-8 artifact object with sorted keys and no trailing newline. The producer records package version, target, profile, compiler and a digest of the [listed build inputs](../action/build.rs). This identifies the inputs used for debugging. It does not authenticate the publisher or attest to the executable. Different builds can produce different IDs for the same logical case.
- `save ID` consumes the whole report. It checks the requested ID and creates one new file with the artifact bytes. `save` input and stored files are capped at 196,608 bytes each. No overwrite, directory traversal or path argument is supported. Manage retention in the chosen directory. An interrupted write may leave a partial file. Replay checks the digest before decoding. Inspect any damaged file before removing it or save again in a new directory.
- `replay ID` runs the reduced case under the current binary. Add `--original` for the original. The result includes current goal outcomes, recorded and observed signatures, producer and runner. Check `reproduced` along with the exit code. A different failure also exits 3 and reports `reproduced: false`. A passing run exits 0 with a null observation. An invalid schedule returns an error instead of a verdict.
- Exit 0 indicates successful reduction, storage or passing replay. Exit 1 indicates an I/O failure on output, 2 an invalid request or missing case, 3 a failed check and 4 a refusal such as an invalid ID, access denial, content mismatch or existing file.

These checks diagnose the current headless combat sample. They do not establish that a failing goal is an engine defect or extend the [Room proof](io-history.md).
