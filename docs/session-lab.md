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

Two and three players share the arena with one enemy. Four players occupy all available slots and test movement and timers only. The controller supplies a common clock, known identity, instantaneous cursor feedback and a full in-memory history. It simulates link conditions over local pipes. The sample has no hit stun, stamina or remote interpolation. The [remaining gates](hosting.md#acceptance-gates) include real LAN and relay routes, authenticated joins, loss of acknowledgements, durable host restart, packaged play, hardware budgets and independent agent trials.
