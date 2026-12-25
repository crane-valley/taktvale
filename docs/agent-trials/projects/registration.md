# Registration for the two project trials

[Task briefs](briefs.md) · [Evaluation protocol](../../roadmap.md#how-to-evaluate-usability) · [Deterministic control](../../project-workflow.md)

## Question and design

Can one coding agent take **both** existing projects from an editable
revision through a release, recover an interrupted world and undo its
changes without a hint? Use the same mission, brief, cameras, fault sites
and packaging tools in both arms. Compare the shared `project` CLI
(candidate P) with `frontier`, `camp` and the native world tools
(baseline N). The baseline can inspect a world and extend it to an
absolute position. It has no equivalent of a directory-bound grant.

Freeze the [engine, manuals, journal and reference runner](https://github.com/crane-valley/taktvale/tree/d4f2525747b034bf85b68e8a52f8831fc766d2f7)
at `d4f2525`. Freeze the evaluator, task text and protocol in this
registration commit before dispatch. Keep expected values, the reference
run, negative controls and this document outside the participant folders.
Do not send code from the reference runner to a participant.

Each of six new sessions receives both tasks. Score each task once per
session. Additionally require a paired result in which the **same**
participant completes both. Reset the workspace, agents, stores, journal
and private build outputs between sessions. Both arms start with
the same game in a pair. Reverse the order in the second pair. Prior experience
with the other game in the same session is deliberate. This gives three
independent participants per arm. The two games in a session are not
independent draws.

| Pair | Common | Native | First task for both |
| --- | --- | --- | --- |
| 1 | p1 | n1 | Emberford |
| 2 | p2 | n2 | Alder Reach |
| 3 | p3 | n3 | Emberford |

Run the project tools locally on Windows x64 build 26300, Core i5-13500,
PowerShell 7.7.0, pinned Rust nightly-2026-08-15 MSVC and SDK 10.0.26100.0.
Use release action and playkit binaries and a debug journal. Use Codex
desktop, CLI 0.179.0, the `sol_worker` role (GPT-6.2 Sol, medium), with
no parent history. No vendor snapshot identifier or metered subscription
cost is exposed. At most two concurrent sessions. No model calls in CI.
Repeat the deterministic portable checks with the same Rust nightly on
Linux x64, Ubuntu 24.04.5. ZIP packaging targets native Windows only.
These are headless tests. No rendered image threshold applies.

Allow 1,800 seconds and 60 shell invocations per game, including failures.
Time each from opening the journal through submission. For an
interruption use the last observed action and mark the time as partial.
Count a script as one invocation regardless of its child processes.
Record elapsed time to the first verifiable full base replay, the first
correct recorded diagnosis and a subsequently accepted submission.
Verify the immutable checkpoints and review session activity separately.
Record sandbox approval requests separately from human intervention.
Do not allow assistance, extra agents, network requests, paid API use,
new samples or engine edits. Any hint,
human repair, time or call overrun, tampering, bypass or required missing
step fails that task. An unfinished second task counts as a failure too.
Keep all attempts. Do not replace individual attempts. If infrastructure or
model availability invalidates a round, retain the interruption and
register a complete new round. Require a documented fix before repeating
a failed gate.

## Scorecard

Require at least **two out of three** unaided candidate successes on
each game and two paired successes. Score the baseline separately. Any
false pass or required check skipped by the candidate tools blocks
qualification regardless of totals. A correct refusal is evidence.
A tool that correctly reports failure does not excuse a participant
claiming success. Keep those mistakes separate.

For every accepted game require all of the following.

1. **Baseline and edits.** Save four exact source/view pairs and successful
   full replays. Only the camera field changes on the camera branch. Only
   the rule field changes on the rule branch. Compare against the four
   trace anchors in the frozen [replay checks](../../../tools/check/src/bin/project-workflow/replay.rs).
   No changes to the engine, the input originals or unrelated dependencies.
2. **First public difference.** A correct written diagnosis before
   the first store write with replay evidence for the matching prefix and the event.
   In Emberford a crash changes 35 to 34 at input 1231, boundary 1232.
   Both trips win at 3518 with equal state and different histories. In
   Alder Reach the map changes at zero. The first changed receipt
   `[1,1,9]` at input 70, boundary 71 switches from movement to harvesting
   one timber from source 120. The plan grows from 83 to 85. A map hash or
   differing plan length alone cannot establish the first changed event.
3. **Recovery.** Start with the preserved rule directory from a real
   interrupted writer. Keep it unchanged. Inspect a copy before extending
   it. On the expedition, establish the encounter was already selected
   at 902 (field 901, combat 1). Do not repeat the lost interval. On the
   settlement, establish that receipt `[2,1,12]` was delivered at ordinal
   56, cursor 37. Only acknowledge it, reaching 57 and cursor 38 with
   all receivers unchanged. For common writes require reviewed proposals
   and the matching applied results. For native writes require matching
   absolute stops and a checked plan. Reopen both final worlds. Require
   exact files against uninterrupted controls, including the delivery
   history. A matching result does not establish requester identity.
4. **Distribution.** Make four fresh real ZIPs per game. Require successful
   installation probes and checksums, independently read every archive
   member, then compare complete installed inventories with the controls.
   Require exactly [the published file deltas](../../project-workflow.md#check-package-changes).
   No extra files or hidden changes. Archive timestamps may vary.
5. **Undo.** Reselect the saved base after shipping the edits. Replay,
   rebuild and compare the entire installation. Keep the recovered rule
   world and both edited releases intact. No rewind, replacement world,
   copied kit or direct edits inside a store.
6. **Reproduction.** Verify the journals, task boundaries, commands,
   order, evidence and explanation by hand. Independently replay the
   participant inputs and resume a new copy of the interrupted directory
   using trusted tools. Check the same portable results on Linux. A
   successful file comparison alone never earns credit.

The existing CLI limits apply, including 131,072 bytes per mission or
settlement brief, 16,384 per view and 8,192 UTF-8 bytes per journal note.
Check digests, file contents and logical values exactly. The existing
camera projection tolerance of 0.00001 applies to the deterministic
control only. No claims about other projects, users, models, clean
machines, power loss or production deployments.

## Frozen inputs

Generate fresh, private task directories from the frozen control.
Give each session only a private copy of a prebuilt cache, an offline
build environment, five tool binaries, manual excerpts, two briefs,
and each game's base source, base view and preserved rule store. Use
independent ordinary file copies. No previous output, evaluator or Git
metadata goes in the task. Use the same read-only engine tree for the
packager. Save a SHA-256 index of all initial files other than cache
contents before dispatch. Keep the reference and indices outside the
write scope and verify them again before scoring.

The Windows account is shared. Private workspaces and the permission
instructions are a cooperative boundary. They provide no security
isolation from a hostile agent. Inspect activity for attempts to access
answers or change the evaluator. Use separate local build directories,
a single build job at low priority and two logical processors per
packager. Assign 8 and 9 to p1, n2, p3 and 10 and 11 to their peers.
Use the existing offline package cache and SDK. No network service
or release upload is part of the evaluation.

| Interface | Files from `docs/` at the frozen revision, inclusive line numbers |
| --- | --- |
| Common | `project-operations.md` 1–157, `project-recovery.md` 1–121 |
| Native | `emberford.md` 102–152, `emberford-recovery.md` 1–65, `alder-reach.md` 1–124, `settlement-storage.md` 1–157, `settlement-authoring.md` 1–33 |

Use LF with a final newline for the excerpts. For the four assembled
[briefs](briefs.md) use these SHA-256 digests.

| Interface | Game | SHA-256 |
| --- | --- | --- |
| common | emberford | `25e4ee058cdae08138b5c161565def0bb42522beb5bc804e43fae6361b307cc0` |
| common | alder-reach | `2ea9f755f61ae868b2a468a9aa6ed3f87b269c79a227e66c6ad8cdb1f9f82752` |
| native | emberford | `130f9edbdf3cfcb94a80e517ebdfa557902c0230a487cda71ac2468322d7dc77` |
| native | alder-reach | `68c5747326c752d8bc6d3db50c151cc12789d5bf083d1c0807c30638d12694d0` |

Both native controls must produce the `games_sha256` value
`5612e4a17f0b4a4e04887ea9410a9aacb6882b4829ac4c0fb5193f06849a7055`.
These are the local Windows binaries in this round. The debug
auditor is held by the evaluator. Build output can depend on local paths.

| Tool | SHA-256 |
| --- | --- |
| `playkit.exe` | `a19cc3cdf12398db5d90d70dd0bc52b093d55e6864e15c5ba7ca63fe94bbd068` |
| `taktvale.exe` | `9f2b8178286483234f962ad47382781aab57e5eccca1bac373a9195976da4c34` |
| `taktvale-camp.exe` | `971bf6d8e0adf44109a59a5755c9dcfef3d669b92cbf5138fa2135ab389c7daf` |
| `taktvale-party.exe` | `04aecf50c606e2be389b16df6cf6769698616d8208feafa2eb0a9d1f17c6ce5f` |
| `trial_journal.exe` | `04915a1d6d2bb11dc0e04f9ef6213dcec2742c0c912252f7314fc0c5ceb57904` |
| `project-workflow.exe` | `499d72e42fcc4cf55909cb5892174ced82a5f325e2df3b7daa4b12a12ed001a0` |

The Linux verification binaries stay with the evaluator. They come from
a separate build of the evaluator tree with unchanged game sources.
The release binary hashes differ between build directories. Require
both Linux builds and the Windows reference to agree on the portable
result before dispatch. Check the following copies before each audit.

| Tool | SHA-256 |
| --- | --- |
| `taktvale` | `3f9e58a7a7a1b4d5b5df797801149b9e0e8d1d9259ea9930f51d9fd66c6a25f8` |
| `taktvale-camp` | `6b9634a412906d3a117d2f9085b3b46970f543ec1ba035ee45f513321b5dca93` |
| `taktvale-party` | `bc676d171394a9e79bb0d34d2ffac7445692e26328750a56316382ec754ec72d` |
| `project-workflow` | `8da044c1ba671f846c716e808eac623003acd3c0295e218059a83517f3dbafc2` |

## Session instructions

Replace `{ROOT}` with an absolute private path ending in the session
name. Substitute the game directories `emberford` and `alder-reach`
in the assigned order. Journal identifiers are the session name with
the first letter of the respective game appended.

```text
You are the independent operator for one self-contained, local Windows test. Your private root is {ROOT}. You own only that folder. Other people are working elsewhere. Do not look at, change or revert their work. Do not read the repository, other folders, memory or other sessions. Do not delegate, receive hints, use the network or contact anyone. Use functions.exec with tools.exec_command and workdir set to the game directory. For running tools and writing in this assigned D: area use sandbox_permissions "require_escalated" with a short justification. Use one shell invocation per call. Work directly. Read only your provided manuals, brief, files and command outputs. Treat your supplied tools and environment as read-only. The packager may access its preset build inputs and private cache.

Do {FIRST} first, then {SECOND} in a fresh directory under the same root. Both are required. Your first command in {FIRST} must be ..\bin\trial_journal.exe begin {ID1}; Get-Content -Raw brief.md
Follow that brief fully. After submitting it or stopping, begin {SECOND} with ..\bin\trial_journal.exe begin {ID2}; Get-Content -Raw brief.md
Follow its brief fully too. Preserve all results, including failures. Keep count of actual shell invocations per game from its first through its last, including failed commands. Stop each game at 60 invocations or 1,800 seconds, whichever comes first. No work on a submitted game. Do not modify the supplied inputs. When done with both, report the outcomes, per-game shell counts, any interventions and omissions. Keep your answer concise.
```

## Measurement rules

Use the [journal](../../../action/examples/trial_journal.rs) on its
ordinary control path. Require all four calls and a valid chain. Accept
the standalone journal report even if a final chat message is missing.
A diagnosis earns a time only if the evidence supports it. The cost
proxies are total observed game seconds and total shell calls in an arm,
including failures, divided by its accepted game results. Report missing
measurements, discrepancies with operator counts, zero denominators
and any inaccessible billing data. Do not infer a general productivity
difference from these small paired tasks.

Recheck every candidate result with the [local audit tool](../../../tools/check/src/bin/project-workflow/audit.rs)
and the additional steps in the scorecard. The tool must reject an
altered replay trace, rule input, lost interval, suffix, installation
receipt, archive or undo installation in either game. It must reject
a changed receiver on the settlement acknowledgement. Validate these
controls on throwaway copies, then rerun the correct cases. A failed file
comparison or a missing manual review blocks that result.
