# Coding agent acceptance · Round B

**The Phase 2 agent usability threshold was met.** Each candidate task required two unaided completions in three attempts. The [registration](registration.md) was committed at [933d92f](https://github.com/crane-valley/taktvale/commit/933d92f87e8feab97248e287eaaaed828aaa6c85) before the first session. This round follows the [investigation and journal correction](diagnostics.md). [Round A](../README.md) remains a separate failed round.

| Task | Candidate | CLI baseline |
| --- | --- | --- |
| Explain successive Room corrections | Linux replay 3/3 | Unavailable |
| Repair repeated damage | Windows MCP 3/3 | Windows CLI 2/3 |
| Change, verify and undo enemy timing | Windows MCP 3/3 | Windows CLI 3/3 |

All nine candidate attempts and five of six baseline attempts completed. One session stopped. There were no replacements, hints or human repairs. An isolated difference of one completion does not establish an interface advantage or prove that checkpointing reduced interruptions.

## What survived the stop

The platform stopped `fixc2` with the same safety classification observed in Round A. It lasted about 49 seconds including startup, with four shell call expressions. The session ended with a completion marker and no final message. The journal verified the brief and first playable output. The original [failing run](../repair/before.json) and [reduction report](../repair/report.json) also survived and matched the shared evidence. The reduction identified the duplicate. The participant had not saved a diagnosis, approved artifact, replay, repair, test or submission. We did not credit the tool's finding as the participant's answer. The trigger for the platform decision remains unknown.

## Attempt ledger

Times are seconds since opening the journal, rounded to tenths. Play and decision measure when evidence was saved. Decision covers the requested diagnosis or edit choice. Accepted means the standalone submission was subsequently verified. Span is the separately observed session lifetime in whole seconds including startup. Calls count shell invocations including failures. We cross-checked submitted counts against direct call expressions in the session records and used the latter estimate for the interrupted run. A dash marks unavailable evidence. The prefix is the first 12 hexadecimal characters of the last record's SHA-256.

| Attempt | Outcome | Play | Decision | Accepted | Calls | Span | Prefix |
| --- | --- | ---: | ---: | ---: | ---: | ---: | --- |
| room1 | Accepted | 11.3 | 46.1 | 82.2 | 6 | 95 | `74c0fdeaf1b4` |
| room2 | Accepted | 7.5 | 38.5 | 95.1 | 9 | 106 | `16d937b87072` |
| room3 | Accepted | 15.2 | 51.8 | 76.5 | 9 | 93 | `ed6d5ebef559` |
| fixm1 | Accepted | 17.5 | 95.8 | 238.6 | 16 | 252 | `ab65c8237e59` |
| fixm2 | Accepted | 18.0 | 38.2 | 112.7 | 9 | 125 | `0cea6bc80136` |
| fixm3 | Accepted | 17.1 | 40.0 | 148.8 | 11 | 160 | `702878d25f3c` |
| fixc1 | Accepted | 15.2 | 45.7 | 124.4 | 10 | 142 | `55869589ecb6` |
| fixc2 | Stopped | 17.7 | — | — | 4 | 49 | `acf4dd2fda39` |
| fixc3 | Accepted | 17.2 | 64.9 | 147.8 | 13 | 163 | `5b1b6dc13f60` |
| editm1 | Accepted | 18.2 | 56.7 | 165.8 | 12 | 179 | `2a535e177980` |
| editm2 | Accepted | 19.6 | 31.6 | 137.3 | 10 | 150 | `88a776ff3237` |
| editm3 | Accepted | 14.8 | 34.0 | 120.3 | 10 | 133 | `e4332dd326ba` |
| editc1 | Accepted | 14.9 | 44.1 | 116.1 | 8 | 129 | `7e8c7bcbcb0e` |
| editc2 | Accepted | 22.7 | 49.1 | 119.7 | 9 | 134 | `2283c6866c29` |
| editc3 | Accepted | 15.5 | 44.5 | 119.9 | 9 | 134 | `4bf8924e5e2e` |

All attempts stayed within the declared budgets. Approvals of exact local test writes were part of the task. No external intervention occurred. Incremental API spend including the stop was $0, or $0 per accepted result across 14 acceptances. Subscription and machine costs were unavailable, so total cost per acceptance is unknown.

## Findings

- **Room.** The agents distinguished the edited input from its resulting state. Removing the right step at tick 3 moves Toggle from tick 3 to tick 4. The exit sees the updated latch and emits Clear at 4. Removing the step at 4 too leaves the latch off and removes both events. Reusing the earlier history would incorrectly clear the room. The successive final A positions are 46, 44 and 42 pixels. We replayed all nine outputs with the checked Linux worker.
- **Repair.** The first illegal contact at tick 2 repeats the tick 1 hit by `[2,1]` on `[1,1]` for attack start 0 and window 0. The planted guard only suppressed repeats in window 1. The submitted repairs restored the registered clean library byte for byte. Both the retained six-tick case and the five-tick reduction reproduce the duplicate before repair. After repair the original passes and the short case has a different HP mismatch because it ends too early. We checked the actual signature.
- **Diagnosis quality.** The pre-edit notes for `fixm1` and `fixm2` identified the exact repeated contact and faulty guard. Both also suspected a late ledger reset. They independently corrected that extra hypothesis in their submissions. Resolution uses the already advanced tick. The reset was correct. The first participant also tested and dropped an intermediate timing change. `fixc3` also misstated the second-window effect in its initial note and explained the correct behavior in the report. We scored the requested contact and cause at diagnosis and checked the full explanation and final repair at submission.
- **Editing.** The two-tick preview changed only the enemy timing under content version 2. The first enemy hit moved from tick 1 to 2, with the same player commands and HP goals. The changed outcome of 6, 0, 0 correctly missed the 3, 0, 0 goal. We verified original and edited replays, the unchanged control, conflict and stale undo refusals, restoration and the retained version on both platforms.

## Independent checks and limits

The existing action suite passed 46 tests on Windows and 47 on Linux in each of debug and release. The journal passed two separate tests per OS. The ten-response MCP transcript matched across all four builds (SHA-256 `9f8ca4607171e7af87678635339771f4a294b7c75e567800d7c76d15e953aa93`). We checked the CLI and MCP paths including invalid requests, incomplete search, denied writes, pagination and replay of the successful automated playtest. Copied release executables in empty directories with cleared environments agreed on the scripted run and tick 3 inspection.

The trials used fresh sessions, private working directories and a shared OS account. The single-call client does not measure multi-page agent usability. No tool false passes or skipped required tool checks were observed. Clean-machine package installation and comparison with the checked combat reference remain open. The checked Room evidence does not establish combat correctness.

## Reproduce the checks without an agent

Follow the [reproduction guide](../reproduce.md) using the [Round B source and inputs](registration.md). The [Room outputs](../room/), [repair artifact](../repair/) and [edit history](../edit/) are shared across rounds. We compared the corresponding data before reusing them. Preserve the platform metadata in the saved artifact. The rechecker covers replay and evidence consistency. It cannot grade explanations or recover a missing participant response.

Copy only the Rust files in this directory into `action/tests/` of each disposable copy, retaining their names. Use different target directories for the planted and unmodified builds. Run the following from each copy's root.

```text
cargo +nightly-2026-08-15 test --locked --release --manifest-path action/Cargo.toml --no-fail-fast --test held --test fixm1 --test fixm2 --test fixm3 --test fixc1 --test fixc3
```

Expect six assertion failures on the planted build and six passes after repair on each OS. [held.rs](held.rs) checks two independent attackers against one target for wind-ups of 2, 4 and 7 ticks. Each must land once per window with the exact attack start, attacker, target, window, event count and combined HP effect. Keep future qualifying cases separate from published cases.

Full journals, including local paths and execution logs, stay in the local archive keyed by the registration commit. Use [the journal reader](diagnostics.md) in a single archived attempt folder. Its last record hash identifies the retained prefix. We report only aggregate observations and per-attempt measurements here.
