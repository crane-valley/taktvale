# Coding agent acceptance · Round A

**Phase 2 agent acceptance remains open.** Only one of three MCP repair sessions delivered a complete submission. Each candidate task needs at least two. We retained all 15 attempts, including four interrupted sessions. No attempts were replaced.

[Registration](registration.md) · [Participant briefs](briefs.md) · [Reproduction guide](reproduce.md)

| Task | Candidate | CLI baseline | Result |
| --- | --- | --- | --- |
| Explain successive Room corrections | Linux replay 3/3 | Unavailable | Met |
| Diagnose and repair repeated damage | Windows MCP 1/3 | Windows CLI 1/3 | Below threshold |
| Change, verify and undo enemy timing | Windows MCP 3/3 | Windows CLI 3/3 | Met |

The candidate completed 7 of 9 sessions. The two combat workflows each completed 4 of 6. The failures occurred in repair sessions on both interfaces. These observations cannot establish an interface advantage.

## Interruptions and next round

The agent platform stopped four individual runs with a safety classification. The underlying cause was not established. The same model remained available for other scheduled attempts. We scored each stop as a non-completion, without retrying it, changing the prompts or supplying a diagnosis. These are participant interruptions, distinct from both game failures and expected tool refusals.

- `fixm1` and `fixc3` left no gameplay evidence. `fixc2` retained a failing run and reduction report but did not finish the repair.
- `fixm3` left a working repair and a regression. Its first post-fix test had the wrong order for two later legal contacts. The participant corrected the expected order while retaining exact event and HP checks. We verified the final regression on both platforms. The session ended without the required explanation or final report. Counting files alone would raise the MCP repair score to 2/3. We did not substitute the evaluator's diagnosis for the participant's.

Before another qualifying round, document a fix for incomplete submissions and verify it outside scoring. Capture step times and tool counts in the harness, and persist the participant's own diagnosis alongside the replay before starting source edits. Review the platform interruptions through supported channels. Keep the same safety controls. Register a full new round with fresh held-out cases and retain this one.

## Attempt ledger

Times are approximate seconds from the first available clock sample after opening the brief. Exact brief-read timestamps were unavailable. Decision means the first reported diagnosis or choice of edit. Accepted time uses the last reported submission or verification checkpoint for a subsequently accepted result. Calls count participant-reported shell invocations including retries. A dash indicates missing measurements. These observations do not include agent startup, and the evaluator could not audit missing counts on interrupted sessions.

| Attempt | Outcome | Playable (s) | Decision (s) | Accepted (s) | Calls |
| --- | --- | ---: | ---: | ---: | ---: |
| room1 | Accepted | 10 | 35 | 44 | 7 |
| room2 | Accepted | 14.6 | 26 | 39 | 5 |
| room3 | Accepted | 12 | 39 | 47 | 7 |
| fixm1 | Interrupted | — | — | — | — |
| fixm2 | Accepted | 16 | 27 | 128 | 13 |
| fixm3 | Interrupted | — | — | — | — |
| fixc1 | Accepted | 15 | 25 | 107 | 11 |
| fixc2 | Interrupted | — | — | — | — |
| fixc3 | Interrupted | — | — | — | — |
| editm1 | Accepted | 13.4 | 20.6 | 76 | 10 |
| editm2 | Accepted | 23 | 24 | 74 | 8 |
| editm3 | Accepted | 16.6 | 38.8 | 79 | 7 |
| editc1 | Accepted | 13 | 22 | 83 | 8 |
| editc2 | Accepted | 14.6 | 29.1 | 96.7 | 9 |
| editc3 | Accepted | 14.2 | 14.2 | 62 | 7 |

No human hints or repairs were provided. Participants could approve the exact local test writes described in their briefs. Incremental paid API cost across all attempts was $0, or $0 per accepted submission (11 total). Subscription use, compute cost and total cost per acceptance were unavailable. No workflow group had zero successes. The only Room workflow uses the Linux replay runner. There is no comparable Room MCP tool.

## What the evidence shows

**Room.** All participants distinguished input tick `t` from post-state `S[t+1]`. The first replacement at tick 3 changes `12` to `10` (hex). A stops at 42 instead of 44 pixels in `S[4]`, B is at 108 and the latch remains off. Toggle disappears at source tick 3. A reaches the switch a tick later, as B reaches the exit. The simulation updates the latch before testing the exit, so Toggle and Clear both occur at 4. The second replacement at 4 removes the remaining rightward move. In `S[5]`, A is at 42 instead of 44, B is at 106 and both flags are false. Both tick 4 events disappear. Keeping the stale latch would falsely clear the room. The three final A coordinates are 46, 44 and 42. We independently repeated all nine Linux outputs with the worker matching the P5 evidence.

**Repair.** The planted condition let a contact in window 0 repeat at tick 2. The enemy `[2,1]` had already hit `[1,1]` at tick 1 in the attack starting at 0. Each complete report identified this exact contact. The retained artifact shortens six ticks to five. Replaying both cases on the faulty build reproduces the duplicate. After repair the original passes. The shorter case still reports an HP mismatch because the final intended player hit would fall outside its horizon. Its recorded duplicate no longer reproduces. Judging by exit status alone would miss the fix.

Three attempts produced source repairs byte-identical to the registered clean library. We ran all three new regressions independently against both binaries' library builds on each OS. Each exposed the defect and passed after repair. The [previously held-out test](held.rs) exercised two targets at wind-ups 1, 3 and 8, checking each hit identity, HP, suppression within each window and fresh damage in the second. It failed on the planted version and passed on the repaired one. No planted code ships in the engine.

**Edit.** The successful edits used format 1, rules 1 and content version 2. Only enemy `[2,1]` changed to a two-tick wind-up. Player inputs agreed. First enemy contact moved from tick 1 to tick 2. The original HP goals remained 3, 0, 0. Final HP became 6, 0, 0, so a failed HP goal was expected. The competing three-tick preview returned `revision_conflict`. A superseded undo returned `stale_undo`. The bundled encounter, original version during the edit and restored run matched. Replaying the retained edit after undo matched the edited run.

## Independent checks and boundaries

- The registered implementation passed 46 Windows and 47 Linux tests in each of debug and release. The extra Linux test rejected a symlink outside the project. CLI and MCP checks covered malformed scenarios, empty goals, incomplete search, unauthorized publication, invalid artifact paths, pagination, replay and comparison. A ten-response MCP transcript agreed across four builds (SHA-256 `9f8ca4607171e7af87678635339771f4a294b7c75e567800d7c76d15e953aa93`). Playtest found a two-command schedule and ordinary replay reproduced the complete trace.
- Copied release executables ran from empty directories with cleared environments. Windows and Linux produced identical scripted run and tick 3 inspection bytes. These are development machines with installed runtimes. A clean-machine package installation and comparison with a checked combat reference remain outstanding. The Room proof does not cover combat.
- Rechecked retained repair and edit data separately on Windows and Linux. Shared evidence files represent equal JSON results across attempts, with platform-specific build identities preserved in the saved artifact. The single-call client covers the tested workflow. It does not measure the usability of MCP discovery inside a particular editor or of multi-page results in an agent session.
- Trial isolation used disjoint worktrees, scoped instructions and separate storage. Participants did not receive the protected cases or expected answers. This setup used a shared OS account and is unsuitable for mutually untrusted users. We found no weakened checks or false passes in the tested tools.
