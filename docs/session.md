# Multiplayer input replay

Use the [action CLI](action.md#run-and-inspect) or the read-only `taktvale_session` MCP tool to test delivery faults before connecting a transport. The included [two-player encounter](../action/examples/session.json) should produce exactly the same combat frames as uninterrupted Crossfire.

```powershell
$result = taktvale session --sample | ConvertFrom-Json
$result.receipts
$result.decisions[4]
$result.scenario | ConvertTo-Json -Depth 16 -Compress | taktvale run
```

In Bash, use `taktvale session < action/examples/session.json` from the repository root. Get the script schema and editable sample from `taktvale schema` under `session`. With MCP, omit `script` for the sample or send a complete script. Follow [pagination](mcp.md#transport-and-results) for large results.

## Read the result

- `deliveries` records the input schedule. Each entry's `at` is the open server tick before the operation. `receipts` has one result per delivery in the same order. Queuing is provisional.
- `decisions[t]` records the result at the deadline in player ID order. Missing, conflicting, offline, busy and dead outcomes do not generate commands. Only an accepted action enters the returned `scenario.commands`. Enemy decisions come from the shared rules.
- `snapshots` contains [arena bytes](saves.md#arena-format-1) every third committed tick and at the end. Pending inputs and connections are external to the arena.
- `trace` is the complete API 1 run. The runner independently feeds the accepted player commands back through ordinary scenario playback and compares every frame before setting `replay_match`. A discrepancy stops the run with `session_diverged`. Goal failure still exits 3. Compare the trace with a control via `taktvale compare`.

In the sample, the first player's attack for tick 2 is queued early. Disconnecting discards it. The old connection's later movement is refused. The new connection resubmits the attack. Remove the resubmission and compare the resulting trace with the original to find the first changed command. Two requests for tick 4 conflict and become neutral.

## Change the schedule

Use version 1 and a 32-bit unsigned session ID. The scenario needs at least two players, an enemy, goals and an empty command list. The four-slot arena fits two or three players with enemies. The session library also tests four player seats without an enemy. The runner accepts at most 256 arrivals in nondecreasing `at` order within the run and the usual 65,536 input bytes. Omit a delivery to simulate loss. Move its arrival time to test delay or change the order of requests targeting different ticks.

```json
{"at":1,"delivery":{"session":7,"actor":[0,1],"connection":2,"operation":{"kind":"input","target":2,"action":"attack"}}}
```

The [session library](../action/src/session.rs) owns a fixed inbox per player. At open tick T, targets T through T+12 are eligible. A target after the end of the simulation can remain pending. Each online seat has four input attempts per step, including retries, late and early requests. Further attempts receive `rate_limited`. Identical actions for one target collapse. A distinct action makes that key conflicting until closure or disconnect. Actor availability is checked at closure. A failed step preserves the inbox and state.

Use `{"kind":"disconnect"}` or `{"kind":"reconnect"}` as the operation for an explicit host lifecycle event. Connections start at 1. Reconnect requires the disconnected generation and increments it without resetting the rate counter. Session, actor generation and connection checks precede queuing.

This is an offline test interface. Host code must supply trusted seat bindings and lifecycle decisions. Never forward a client's claimed actor, reconnect or disconnect as a trusted operation. The [process lab](session-lab.md) exercises prediction, recovery and event delivery under simulated faults. The [network gates](design.md#network-acceptance-test) still require live transport checks.
