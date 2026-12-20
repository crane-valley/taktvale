# Round B registration

This is a full new qualifying round after the [interruption investigation and preflight](diagnostics.md). Freeze the sample, evaluator and journal at [ca6c020](https://github.com/crane-valley/taktvale/commit/ca6c020791d93a9692ce51f0e2363309a271630b). Keep [Round A](../README.md) unchanged.

Use the [Round A protocol](../registration.md) for hardware, OS, Rust toolchain, model and role, version information, task and baseline allocation, permissions, planted defect, limits, cost accounting, evidence requirements, independent verification and thresholds. Three new isolated attempts per group, at most two concurrent, 900 seconds and 30 shell invocations each. No hints or individual replacements. The candidate must complete at least two attempts in each of Room, MCP repair and MCP edit with no tool false passes or skipped checks. Clean-machine packaging and the checked combat reference remain separate gates.

## Changes fixed before dispatch

- Start a fresh journal on opening the brief in each detached worktree. The first command in the assigned worktree is `Set-Location trial; .\trial_journal.exe begin ID; Get-Content -Raw brief.md` with the attempt ID substituted. Use the [original brief assembly](../briefs.md) with the Common block below. In Repair replace `named for this worktree` with `named round-b- followed by this worktree name` to isolate compiler outputs.
- Measure elapsed time from begin to the recorded play, diagnosis or decision, and submission. Report the first correct finding only if supported by the content. Check participant shell counts against direct call expressions in the session envelopes. Flag missing observations and discrepancies. Include interruptions in the denominator. A committed standalone submission is the participant report even if the final chat message is lost. Require all checkpoints, the correct diagnosis before the change and all original verification criteria. Never reconstruct an answer or complete a stopped attempt.
- Use a new held-out regression outside participant worktrees. It failed on the planted build and passed on the reference in Linux preflight. Publish it after dispatch and scoring. Keep all trial invocations local.

```text
You are one independent coding agent in a local usability trial. Work directly. Other agents exist. Use ONLY your assigned worktree. Do not inspect other worktrees, Git metadata, history, existing evaluation results, solution docs, other agents, or network services. Never use git. Never revert others' work. No hints or other agents. You may read this brief, the specified source and manuals only. No persistent edits outside this trial except the specified compiler cache. You own trial outputs in trial/ and only the source changes explicitly permitted. Do not delete outputs. Use PowerShell 7 and native commands. Use tools.exec_command with workdir set to the absolute worktree and sandbox_permissions require_escalated for writing under E: or running builds/WSL. Budget 900 seconds, 30 shell invocations including the brief. Keep output compact. Use the supplied journal from trial/ in PowerShell on Windows. Begin was requested on opening this brief. Immediately after saving your first playable output (original.txt for Room, before.json for repair, control.json for edit), run .\trial_journal.exe played. Preserve that file. Then pipe your own specific finding and supporting evidence to .\trial_journal.exe diagnosis before changing source or applying an edit (for Room, after comparing outputs). Before your final message, pipe a complete standalone English report with results, explanation, evidence paths, shell invocation count and any interventions to .\trial_journal.exe submit. Use UTF-8 stdin up to 8192 bytes for each note. These four steps are ordered, timed automatically and cannot be overwritten. Check for errors. Send a brief final report in English. Do not wait for review.
```

## Input SHA-256

Use the same byte conventions as Round A. The planted executable, Linux replay runner and worker retain their Round A digests.

| Input | Digest |
| --- | --- |
| Room | 68648ADC05D65FD023F3B4726D0DBE528884994F4B839421FF8CC213E023C969 |
| Repair MCP | 0B0809E39F04364C63E26F595F46E7D5F4B0F6E0C5D0FCA8604329521AC6E1D9 |
| Repair CLI | 03EEA79BAEB38FEEB0BD2DAFB622FA26FD3EA6F2DF5B6A6A00E3B5374B5191F3 |
| Edit MCP | 37950197AF305C87687777E2B155D48D5C7E38BE5DD062A6D1880CDDA444A0E1 |
| Edit CLI | 74B9B7413CA6DFE12045794642F1B368B2E7D7E1CEFB3E8012BE72BDF71721FB |
| Held-out Rust test | 141C89FECB7072E065A72F0933B2B69BF1D66502CFD2AFBDF52E688FD9343928 |
| Windows release sample | 0CA94D29F256E1B88782DEA1EBC8E7D13BC443004E3968DE1844EF9D9792EA75 |
| Windows release trial client | D02786E756B5AE69491271D6CA9018CABB5B7095006B690BE30E291E3D9545CF |
| Windows release journal | 9DA5228C9742F6C44BA03EFE4FE2825F890DB371811C9D675506C8EC8B075C66 |
