# Action tools acceptance registration

Round A, registered before dispatch. Retain all attempts. This round scores tool usability only. Packaging on clean machines, the checked combat reference and the other [hosting gates](../hosting.md#acceptance-gates) remain separate.

- Source and evaluator rules: [1b9c1aa](https://github.com/crane-valley/taktvale/commit/1b9c1aa3a3f850efdda6cf6aae230a4ca3bb789a), [Phase 2 trials](../roadmap.md#phase-2-trials), API 1. Use that revision's existing test suites, direct artifact replay and manual review against the criteria below. All logical values and trace bytes must match exactly. No images.
- Machines: i5-13500, Windows x64 build 26300 MSVC, Ubuntu 24.04.5 x64 on WSL 2 kernel 6.18.58.1. Use Rust nightly-2026-08-15 and locked dependencies. Agent: Codex desktop subagents, sol_worker (GPT-6.2 Sol, medium), fresh context without parent history. Local CLI version 0.179.0. No vendor snapshot ID or per-session billing data available.
- Three independent runs of each brief below, at most two concurrent. Use separate detached worktrees, isolated output folders, fresh sessions, no Git or other worktree access. Source edits restricted to the two files in the repair brief. Keep held-out cases and expected results outside agent scope. Every run counts, including timeouts. No hints, human repairs, replacements or weakened checks. Record interruptions and do not silently resume a broken round.
- Windows combat workflows: local MCP via a single-call Rust stdio client vs the same revision's direct CLI. Both include reduction and editing. This compares access paths, not tool availability. The Room task has only one supported workflow for this fixture: the Linux checked worker with the replay runner. Neither the one-step demo nor the action MCP server supports these Room corrections.
- Budget per attempt: 900 seconds from opening the brief, 30 shell invocations, zero incremental paid API spend. Existing subscription usage is unpriced. Record first playable output, diagnosis or decision, and submission time in elapsed seconds from participant observations when available. Count shell invocations including failures. Record interventions. Time to an accepted submission is the submission time conditional on independent verification. Report missing measures explicitly. Timing and tool counts are descriptive, not a ranking.
- Require at least two unaided completions in each candidate group. Score baseline groups independently. Any false pass or skipped required check by a candidate tool blocks advancement. Recheck the action suite in debug and release and the approved combat artifacts on both native targets. Repeat the Room outputs with the recorded worker. Verify first differing inputs, snapshots and events, occupancy and stale-history reasoning. For edits check the version decision, actual input and contact timing, both refusals, retained versions and exact control/restoration. For repairs require a retained original, a smaller replayed failure before the fix, a red then green new regression, green existing suite and exact held-out contact and HP assertions. The fault adds `&& hit.window == 1` to the existing duplicate suppression guard in `Arena::resolve`. Only disposable worktrees contain the planted defect.
- API bounds: 64 ticks, 65,536 scenario bytes, 524,288 comparison bytes, 196,608 artifact bytes, 4,096 preview bytes, 1,048,576 MCP frame bytes and 16,384 bytes per result fragment. Expected refusals are successful checks only when the code and effect match. Limit the trial client to single-page calls. Check pagination separately through the existing interactive suite.

## Frozen inputs

SHA-256, uppercase. Prompts are UTF-8 with LF and no final newline. Give the agent the assigned directory and instruct it to read only its brief first. Use the same brief for all three attempts of each group.

| Input | Digest |
| --- | --- |
| Room | 93069F53D2E754823C3FEA8AF1F66772A95A9873F5307E19DE76232AFFDC1407 |
| Repair MCP | 8E23DDE1D269E9D93B9168BAED761BD2771F2B276378F369C8ABE9243BABA5DB |
| Repair CLI | 8B5E8D59282FB4CF1864AA09ED59CEF76EBF417F78B3561550CC57C4129FBF59 |
| Edit MCP | B3EE9D099AAB47932C9FF049FA04735437D5481D666398483706E4E4E943F9EB |
| Edit CLI | 80D7C8495AE0DAEE8A83B13E5D90C12FFFCDFEB2756AAEBF5B1EF9C9FCD299A5 |
| Held-out Rust test, LF with final newline | 353FDB30AE485A6FDA922F232FF24589AB22447505A708E2F18C59D5C43CBA3A |
| Windows release sample | A4021993E896420CBCDF822327B1F9204D34060420DCD3448762DE05522C0A8F |
| Windows release with planted defect | C6C84E08AA72576DC878373CCA8F1E7065E0EBB6F59AD05C53A102489957A81E |
| Windows release trial client | CCAD1AAFEFF3F3213A999D3F638257D3E07F815935CE96B1CA5A8B585BA76D38 |
| Linux replay runner | 125D5D8C24ED02DFAE2E05B7AE082CD845A3C948398C5341694A2FF05B773BE9 |
| Linux worker matching the [P5 verdict](../io-history.md) | 3A318B9B4BB101F77B67E593A6465BE2A58034E7A377EE15E54C866A15817B21 |
