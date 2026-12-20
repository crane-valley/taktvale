# Recovering interrupted trial evidence

## Investigation before Round B

We matched the [Round A](../README.md) participant outcomes with the local session envelopes and archived worktrees. The coordinator reported a platform safety stop for all four incomplete repairs. The session metadata alone was misleading. All four ended with a completion marker without a final message or a separate error event. The other eleven contained final reports. Counts of direct shell call expressions matched the eleven reported totals. The counts below are estimates of requested calls, not audited process starts. Times include startup and are rounded to seconds.

| Attempt | Session span (s) | Shell references | Last evidence |
| --- | ---: | ---: | --- |
| fixm1 | 17 | 2 | No run |
| fixc2 | 40 | 5 | Original and reduction |
| fixm3 | 137 | 11 | Working files, no submitted explanation |
| fixc3 | 23 | 3 | No run |

All four were short of the 900-second limit. Both interfaces were affected at different stages. We could establish the reported stop category, but the available records do not identify what triggered the classification. There is no basis here to attribute it to an engine crash or to a specific tool. We kept the platform controls in place. No retries, transcript publication or inference of a missing diagnosis from the patch.

## Correction and preflight

Build the [journal](../../../action/examples/trial_journal.rs) with `cargo build --locked --release --example trial_journal` in `action`. Use a private, fresh trial directory on a filesystem supporting hard links. Run the example from there. For example, with a repair brief in `brief.md`:

```powershell
.\trial_journal.exe begin fixm1
# After saving the original run in before.json
.\trial_journal.exe played
'Participant finding and evidence' | .\trial_journal.exe diagnosis
# After completing the work
'Participant report and evidence' | .\trial_journal.exe submit
.\trial_journal.exe show
```

`begin` binds the brief. `played` binds the first output (`original.txt` for Room, `before.json` for repairs, `control.json` for edits). Keep both files unchanged. The last two steps read separate UTF-8 notes of at most 8,192 bytes each. Save the diagnosis before making changes to the implementation or committing an edit. Capture the complete report before sending a final message.

Each step checks the prefix, links to the previous record by SHA-256 and publishes a flushed file without replacing an existing stage. After a process stop, use `show` to validate the sequence and read the last committed notes and UTC epoch milliseconds. Ignore uncommitted staging files. Archive the entire directory and compare the attempt and brief with registration. Keep call counts and the terminal status independently from the session envelope. Report missing stages even if other artifacts survive.

This protects against interrupted writes in a trusted directory. It does not authenticate a participant, guarantee power-loss durability, measure process starts, or grade an answer. Changed evidence or an invalid chain requires investigation. The evaluator still checks actual replays, reasoning and tests.

Before scoring, we terminated a writer on Windows and Linux while it waited for the rest of a submission. Both recovered the original three checkpoints and diagnosis without a submission. A subsequent Windows submission completed the sequence in the smoke test. This resume was confined to preflight. Run `cargo test --locked --example trial_journal` for duplicate publication, incomplete staging, changed evidence, missing stages and input bounds.
