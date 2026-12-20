# Session lab

From the source checkout, run one trial, capture its detailed JSON, or compare both host modes across all 54 cases. Each command starts its own workers. No service or account is needed.

```sh
cd action
cargo test --locked --example session_lab
cargo run --locked --release --example session_lab -- player 2 160 5
cargo run --locked --release --example session_lab -- trace dedicated 2 160 5
cargo run --locked --release --example session_lab -- matrix
```

Use `player` or `dedicated`, 2–4 players, 0, 80 or 160 ms round trip, then 0, 2 or 5 percent loss. The [controller](../action/examples/session_lab.rs) runs one trusted fixture. The player host runs the authority on a thread and seat 0 locally. Other seats use child processes. Dedicated mode runs the authority and every seat in separate processes. Both modes use the same Rust session. Child pipes use one request at a time, 64 KiB frames and a five-second reply timeout.

## Reading a failure

The matrix fails on an incorrect local prediction, a confirmed snapshot that disagrees with history, an event mismatch, an offline replay mismatch, a missed deadline or different reports between modes. Rerun the failing parameters with `trace` on a known good build. The `trials[0].trace` rows at a tick record the following in order.

1. Each client reports its generation, proposed input, display pose and prediction boundary. Its zero-based `cursor` is the first index of `applied` in the cumulative event stream. During a disconnect, proposed inputs stay local.
2. The controller records the `arrivals` offered to the server, including lifecycle decisions and a deliberate stale packet.
3. The authority records accepted player commands, the first event index and the new events. Compare an applied event at index N to the authority row containing N. A repeated payload at a different index can be valid.

The summary includes a `trajectory` SHA-256 over successive compact JSON pairs of accepted commands and events, each followed by the binary arena save. This compares the full trajectory across builds of this fixture. Keep the same configuration and tool versions. Use the [offline session runner](session.md) for editable short schedules.

## What the controller measures

- The [link simulator](../action/examples/session_lab/link.rs) uses fixed per-seat seeds in both directions. It samples loss, adds integer jitter from −20 to +20 ms to half the round trip, clamps at zero and rounds up to 60 Hz ticks. Roughly one surviving packet in ten gets a second copy one tick later. `reordered` counts sends scheduled ahead of a pending packet. A client first sees a server update on the next controller iteration at the earliest.
- Seat 1 disconnects for ticks 72 through 191. A new generation starts at 192. The host rejects a deliberate old-generation input. `resume_ticks` counts ticks from reconnect until that seat has both a snapshot at or beyond boundary 192 and every event committed before reconnect. This differs from catching a moving server in real time.
- Full snapshots are sent every three ticks. Independent event pages start at the first unconfirmed event and carry at most 12 entries. The controller knows each applied cursor immediately. The client's gap, overlap and duplicate handling is tested separately. Inputs stop after tick 235. Freeze at boundary 252, repeat the final snapshot and drain for up to 120 ticks. Every peer must match the full arena and ordered event log.
- The [local predictor](../action/src/prediction.rs) replays only the pending player actions from the latest confirmed boundary, up to 24 ticks. A second countdown model checks position, dodge and attack recovery on each update. A missing pose indicates no living player at this generation. `prediction_errors` counts speculative samples that differ from eventual authority, including repeated samples during outages. These differences are expected when an input is lost or a player dies. No prediction awards hits or deaths.

## Scope and evidence

On Windows x64 and Linux x64, debug and release each passed 54 trials. The matrix JSON had SHA-256 `eed2add71ba91256b679dc3757caae3cab8b25a92c7f7d6fda08c91f5904d0fe` on all four builds. The two release builds also matched on `trace dedicated 2 160 5`. Recovery took 3–70 logical ticks and final drain took 0–10. The matrix counted 7,108 differences in 38,662 speculative samples. Every confirmed state and applied event matched. All 54 deliberate stale inputs were rejected. No input arrived late or hit the rate limit under this fixed lead.

Two and three players share the arena with one enemy. Four players occupy all available slots and test movement and timers only. The original profile uses a common clock, known identity, instantaneous cursor feedback and a full in-memory history. It simulates link conditions over local pipes. The sample has no hit stun, stamina or remote interpolation. The [remaining gates](hosting.md#acceptance-gates) include real LAN and relay routes, authenticated joins, combined link faults and host loss, packaged play, hardware budgets and independent agent trials.

## Acknowledgements and effect captures

The optional `feedback` profile uses an independent lossy link for each
client's cumulative event acknowledgements. The host advances its cursor
only for the current connection, up to the end of the pages sent. It retains
that lower bound across the outage. A client acknowledges its first missing
event each connected tick, even if the previous page was a duplicate. Neither
an input nor a snapshot counts as an acknowledgement. Freeze also waits for
the last acknowledgement. The original matrix, gameplay, save and network
versions stay unchanged. The added profile uses report version 2.

A version 1 effect capture compares one seat's actual applications, in order,
with the server stream. The server commits tick T after the client update
for T. The first possible local application is T+1. The zero-based event
number never resets on reconnect. Connection zero marks an outage. The audit
consumes a bounded, completed capture and trusts the supplied server record.
It does not authenticate that record or replace offline replay.

From `action`, run the matrix and compare the normal and planted cases.
The capture commands return one JSON document, suitable for piping to
`taktvale audit` or passing as `capture` to `taktvale_audit` over [MCP](mcp.md).

```sh
cargo build --locked --release --bin taktvale --example session_lab
cargo run --locked --release --example session_lab -- feedback matrix
cargo run --locked --release --example session_lab -- feedback capture player 2 160 5 1 |
  cargo run --locked --release --bin taktvale -- audit
cargo run --locked --release --example session_lab -- feedback capture-duplicate dedicated 2 160 5 1 |
  cargo run --locked --release --bin taktvale -- audit
```

The last argument is the zero-based seat. Use seat 1 to inspect reconnect.
The host sends at most two pages per tick, starting at the oldest unacknowledged
event. Later pages ahead of a gap can be discarded and sent again. Use
`feedback trace MODE PLAYERS RTT LOSS` to inspect the acknowledgement and
publication boundaries. The duplicate control repeats the first effect
presented at or after tick 192 in the presentation sink. It preserves the
authoritative log, input history and network cursor. A capture requires at
least one event. The control also requires an effect after reconnection.

`taktvale schema` lists the input under `audit.schema`. A capture starts at
generation 1, alternates disconnects and new generations and ends at the
inclusive client tick `through`. It admits up to 64 connection rows, 1,024
commits and 1,025 applications in 512 KiB. Give all three lists in chronological
order. The first mismatch includes the expected index and commit, the observed
application and the commit at the reported index, when present. A missing
tail is reported at the end of the observation period. Exit 0 means every
index and payload matched in order on a valid connection after commitment.
Exit 3 reports a mismatch. Invalid captures exit 2.

On Windows x64 and Linux x64, debug and release returned identical version 2
matrix bytes (SHA-256 `825d17aefd43f1eefc8357f40d8c344e6233b925c5d7cfddb97a88553893d64d`).
All 54 cases drained, including 782 lost, 3,368 duplicated and 3,070 reordered
acknowledgements. Recovery took 3–70 ticks and final drain took 0–16 ticks.
Both host modes produced the same two-player captures at 160 ms and 5% loss.
The clean case matched all 237 commits. The control reported 238 applications and the first duplicate at tick 196 in generation 2.
It repeated index 99 when 100 was next. Both commits came from tick 66.
These are deterministic regression results. Independent agent trials and
measurements on physical networks remain separate.
