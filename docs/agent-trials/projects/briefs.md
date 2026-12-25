# Participant briefs

Each fresh session receives two game directories. For each directory join
Common, the assigned interface, the game and Submission, in that order,
with one blank line. Take only the text inside each block. Use UTF-8 with
LF, no BOM and no final newline. Start a separate journal on opening each
brief. See [the registration](registration.md) for the dispatch order.

## Common

```text
You own this private Windows x64 task. Work unaided. Other people are working elsewhere. Do not inspect or change anything outside the supplied task, use Git, other sessions, the network, a GPU or any automated solution. Only the supplied packager may use its preset build inputs and private cache. Keep the original files, interrupted store, manuals, tools and journal records intact. No engine changes, direct store edits, deleting evidence or weakening checks. Use only PowerShell 7, the supplied programs and local files. You may write your own PowerShell scripts here. Save raw UTF-8 JSON outputs. Check exit codes and statuses, including expected differences. Budget per game from opening this brief is 1,800 seconds and 60 shell invocations including failures. No extra agents, paid services or hints.

Make a repeatable release of this project. Use the source.json and view.json in original. Only access store contents through documented commands, whole directory copies and file hashing. Create four separate directories named base, camera, rule and undo. Each must contain the selected source.json and view.json. Preserve compact JSON encoding and every byte except the requested value. Base is the original. Camera and rule are independent edits of base. Undo must select the saved original again after shipping the edits. Keep all four.

Replay all four in full through your assigned interface, including the camera control. Save each successful single-source replay response as play.json in that case. As soon as the base replay succeeds, also copy its raw response to control.json here and run ..\bin\trial_journal.exe played. Compare states and traces. Locate the first changed public event caused by the rule, prove the preceding events agree and distinguish any earlier state difference. Save raw supporting comparisons or inspections. Before writing to any store, pipe an English diagnosis with the zero-based input index, resulting boundary, event identity, exact old and new effect and your evidence to ..\bin\trial_journal.exe diagnosis.

A writer lost its reply on the rule revision. The complete closed directory after real process loss is interrupted. Preserve it. Recover on a fresh copy named world. Document what actually survived, finish only missing work through the intended stop, then continue to the rule replay end. Save a read on reopening before any write as reopened.json, and a new read on reopening at the end as final.json. Keep all previews and write replies. Verify the world against uninterrupted play. Do not reset or replace it on undo. You may authorize reviewed, exact writes on world only. Never automatically pipe a proposal into a write.

Build a fresh real Windows ZIP for every case with the supplied playkit executable. Dot-source ..\environment.ps1 from this game directory at the start of each shell that packages. Use a nonexisting output directory kit inside that case and save the successful packager JSON stdout as ship.json beside kit. Logs on stderr are separate. Require installed_checks true, verify the ZIP checksum and compare the complete installed inventories, including kit.json. Identify exactly which files changed per edit. Undo must reproduce all original installed files and the original replay, while the recovered rule world remains unchanged. Do not compare ZIP timestamps. Leave each kit intact. Use a new scratch directory for any additional probes. The current working directory for paths in this brief is this game's directory.
```

## Common interface

```text
For all replay, comparison and world operations use ..\bin\taktvale.exe project with the manuals in ..\manual. Use check with no expected source for each play.json. Use --read-only before project for reads. Recover using the lost interval and the rule source for reopened.json. Approve only a ready proposal after inspecting the selected position, target, pending repairs and effects. Use the exact approval on the same store and request. Read again after committing. For Alder Reach, save the applied response reaching 38 as ack.json. Save the final suffix's ready and applied responses as preview.json and commit.json. Save the final read with outcome selected. Keep supporting requests.
```

## Native interface

```text
Use the native commands in ..\manual, not project or MCP. Replay and diagnose with ..\bin\taktvale.exe frontier or camp. For play.json use frontier run on the mission or camp run on the plan from camp compose. Use ..\bin\taktvale-party.exe frontier or ..\bin\taktvale-camp.exe on the store. For reopened.json and final.json use their inspect commands. Keep the exact plan when required. Review the selected history, target and effects before writing and check the result on reopen.
```

## Emberford

```text
Emberford. The source is a mission. For camera, increase the trailhead shot's azimuth by one degree. For rule, reduce the boss's crash damage by one. A host advanced from 900 toward 902 before losing the reply. Establish the selected boundary, stage and local clock progress, and explain whether another application is needed. Package with ..\bin\playkit.exe --expedition mission SOURCE --scene VIEW NEW_DIRECTORY.
```

## Alder Reach

```text
Alder Reach. The source is a settlement brief with an explicit map. For camera, widen the fireside shot's vertical field of view by one degree. For rule, increase the timber required for a hearth by one unit. Report the first changed receipt, including its request key. A host advanced from 37 toward 38 before losing the reply. Identify the exact receipt, publication ordinals and remaining work. Stop first at 38 and save a fresh read there as settled.json. Compare the complete receiver records before and after that step to rule out double delivery. Then finish. Package with ..\bin\playkit.exe --settlement SOURCE --cameras VIEW NEW_DIRECTORY.
```

## Submission

```text
Before leaving this game, pipe a standalone English report of your result to ..\bin\trial_journal.exe submit. Include the diagnosis, recovery findings, replay results, package changes, undo checks, evidence paths, interventions, shell call count and any gaps. Each journal stage is one-shot and each note must be at most 8,192 UTF-8 bytes. Show reads the journal. A partial attempt still counts. If blocked, preserve everything and record the failure honestly. Do not wait for review.
```
