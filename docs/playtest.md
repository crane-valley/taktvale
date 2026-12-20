# Find and replay a combat solution

Build the [action CLI](action.md#run-and-inspect). Run `taktvale playtest --sample` to start Crossfire with an empty player schedule. The search uses the regular combat engine and its enemy AI. It runs offline, reads no project files and makes no edits.

## Repeat a result without the search

In PowerShell, keep the successful response, replay just its scenario and compare the two full traces.

```powershell
$result = taktvale playtest --sample | ConvertFrom-Json
if ($LASTEXITCODE -ne 0) { throw $result.status }
$result.scenario.commands
$replayed = $result.scenario | ConvertTo-Json -Depth 12 -Compress | taktvale run | ConvertFrom-Json
@{ expected = $result.trace; observed = $replayed } | ConvertTo-Json -Depth 24 -Compress | taktvale compare
```

With policy `joint-dfs-v1`, the first solution takes 58 search steps. Player 1 attacks at tick 0 and player 0 attacks at tick 2. The final HP values are 3, 0 and 0. Expect `classification` to be `identical`. The hand-authored `run --sample` also reaches those goals but includes a dodge, so it has a different input trace.

## Supply a scenario

Pass one [scenario](action.md#api-1) on standard input to `taktvale playtest [LIMIT]`. The `playtest` section of `taktvale schema` includes a starting sample, policy and limits. Keep at least one explicit final HP goal. All goals must hold at the end of **the same run**. This includes any goals for players who must survive or die.

Use `"commands":[]` to search from tick 0. Any supplied commands fix **every tick through the last scheduled command**, including gaps and omitted actions by other players. The ordinary runner validates this prefix. If it already spans the scenario, the search uses zero steps. The enemy follows the selected content version, including [wind-up edits](windup.md).

The default limit is 16,384 joint transitions. Set an integer from 1 through 65,536 to change it. Each attempted tick costs one step, including idle and duplicate states. Prefix validation and final replay are separate, each bounded by the 64-tick scenario limit. The response records `search.policy`, `prefix_ticks`, `steps` and `limit`.

## Interpret a result

| Exit | Status | Meaning |
| --- | --- | --- |
| 0 | `ok` | One replayed schedule passed every goal. |
| 2 | `invalid` | Check `error.code` for an invalid limit, scenario, goal set or fixed schedule. |
| 3 | `failed` | `goals_unreachable` means all legal continuations of this prefix within this horizon failed. A `violation` instead identifies a combat invariant failure on an explored path. |
| 5 | `incomplete` | `budget_exhausted` means work remained. Each goal in the joint search is unresolved. No schedule or trace is published. |

Try `playtest 57 --sample` and `playtest 58 --sample`. The last allowed step can still decide the result. Missing a goal on one candidate only rejects that candidate. A duplicate hit or damage mismatch ends the search immediately, even if ordinary HP assertions pass. Internal transition or replay errors also fail with exit 3 (`search_transition` or `replay_divergence`) and mark the goals `untested`.

A completed search returns a winning scenario or the first completed failing example. For an early violation the example uses idle player inputs for the remaining ticks. The tool replays the example and checks the explored frames before returning it.

- `scenario` contains canonical accepted player inputs, initial fighters, goals and versions. `scenario_id` is the SHA-256 of its compact UTF-8 JSON with sorted object keys and no trailing newline.
- `trace` is the ordinary `run` response with accepted player and enemy commands, states and events. The top-level `goals` describe this example. A goal that failed here may pass on a different path.
- For a `violation`, pass the scenario to [`reduce`](failures.md) to check and shrink the failure. Ordinary `run` evaluates final HP only.

## Search order and limits

The policy explores joint inputs depth first. For each ready player it starts with idle, attack, dodge, left, right, up and down. It swaps the preferred action to the front. Target the nearest enemy whose HP exceeds its goal. Prefer an attack if in range, otherwise close the distance horizontally first, then vertically. Ties use actor ID. Without a target, prefer idle. The lowest ready player ID changes fastest. Busy or dead players issue no commands.

Equal arena states at the same tick share the remaining search, including attack memory, generations and timing. There is no random generator or external decision source. The first solution need not be shortest. A successful playtest checks only the paths visited before stopping. Formal verification and the full [agent trials](roadmap.md#phase-2-trials) remain open.
