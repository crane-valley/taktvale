# Round A participant briefs

Each agent received the path of a separate worktree and instructions to read its own `trial/brief.md` first. Assemble that file by joining the applicable blocks below with one blank line, LF only and no final newline. For Room use Common and Room. For combat use Common, Combat, the assigned interface and the assigned task. See the [registration](registration.md) for hashes.

## Common

```text
You are one independent coding agent in a local usability trial. Work directly. Other agents exist. Use ONLY your assigned worktree. Do not inspect other worktrees, Git metadata, history, existing evaluation results, solution docs, other agents, or network services. Never use git. Never revert others' work. No hints or other agents. You may read this brief, the specified source and manuals only. No persistent edits outside this trial except the specified compiler cache. You own trial outputs in trial/ and only the source changes explicitly permitted. Do not delete outputs. Use PowerShell 7 and native commands. Use tools.exec_command with workdir set to the absolute worktree and sandbox_permissions require_escalated for writing under E: or running builds/WSL. Record elapsed seconds from reading the brief to first playable run, first correct diagnosis/decision and final submission, plus number of shell invocations. Use actual clock readings (Get-Date or tools.clock__curr_time), mark missing observations unavailable. Budget 900 seconds, 30 shell invocations including the brief. Keep output compact. Final report in English for the evaluator including results, reasoning, evidence paths, metrics, any interventions. Do not wait for review.
```

## Room

```text
Use Linux x64. From the assigned worktree run wsl.exe -d Taktvale-Dev -- bash -lc with the prebuilt ~/taktvale-phase1/check-target/release/taktvale-check replay ~/taktvale-phase1/viewer-worker --fixture [TICK=HEX ...]. Do not use any other distro. You may read host/room, host/history, tools/check/src/room and tools/check/src/room.rs. Do not change code. Reproduce the Room fixture, then change tick 3 to hex 10, then also change tick 4 to hex 10. Save the three actual outputs in trial/ as original.txt, first.txt and second.txt. Explain each edit against its immediate predecessor. Give first changed input (old and new), first changed post-state (index and values), first differing event and final coordinates/outcomes. Explain the physical cause, event ordering and consequence of reusing stale history.
```

## Combat

```text
Use Windows x64. Start in trial/ with the supplied executable. Allowed manuals in ../docs are action.md, playtest.md, failures.md, windup.md, mcp.md. Ignore any protocol-specific examples for the other workflow. Only use your assigned interface for action operations. Use PowerShell 7 JSON at depth 60. Preserve raw JSON outputs in trial/. You are authorized to approve your own reviewed exact artifact or preview IDs in this isolated disposable trial, including the inverse. Never use wildcard approvals. Expected failed checks and refusals have non-ok status.
```

## MCP

```text
MCP only. Use the supplied Rust stdio client, e.g. '{}' | .\trial_client.exe taktvale_sample. It launches a fresh local server per call, takes one JSON argument object on stdin, and prints structuredContent. Use .\trial_client.exe tools/list for discovery. If needed give the host approval flag and exact ID AFTER the tool name. Do not call taktvale.exe directly.
```

## CLI

```text
CLI only. Invoke .\taktvale.exe with the documented command arguments and stdin. Do not use MCP.
```

## Repair

```text
Investigate suspected duplicate damage in scripted Crossfire. You may read action/src, action/examples/crossfire.json and action/tests. Reproduce, identify the first illegal contact with tick and exact identity, reduce while retaining the original, review and save the reduction, replay the reduced failure before editing. Keep the failing run as before.json, full reduction report as report.json, saved artifact and reduced replay as replay.json. Add a focused Rust regression in action/tests/regression.rs. Run that test on the broken implementation before fixing action/src/lib.rs, then rerun the same test on the repaired implementation. Save both test logs in trial/. Only those two Rust files may change. Use cargo test --offline --locked --manifest-path ..\action\Cargo.toml --test regression with RUSTUP_TOOLCHAIN=nightly-2026-08-15 and CARGO_TARGET_DIR set to a unique subdirectory of $env:LOCALAPPDATA\Taktvale named for this worktree. The supplied executable retains the original defect. The evaluator reruns full suites and both platforms. Explain the root cause, why the fix works and what your regression proves.
```

## Edit

```text
Change the scripted Crossfire enemy wind-up from one tick to two through data only. Preserve player commands and goals. Use actor tester for all changes. Review an edit and a competing three-tick preview from the original base. Apply the two-tick change, verify the intended timing shift and an unchanged control, replay the original by version while the edit is active, and demonstrate a real conflicting write refusal. Preview and apply undo, reject a stale undo, recover the original trace and rerun the edited version by ID. Keep history plus JSON outputs named base.json (initial show), preview.json, edit.json (commit), active.json (run), control.json (unchanged bundled run), original.json (by version during edit), conflict.json, inverse.json (undo preview), undo.json (commit), stale.json, restored.json (run), retained.json (by version after undo). Explain version choice, timing, inputs and final outcomes. No source changes.
```
