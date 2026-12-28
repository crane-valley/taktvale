# Portable 2D action sample

Run the first Phase 2 encounter on Windows x64 (MSVC) or Linux x64 (GNU). The Rust library owns the rules. The development CLI embeds the example and input schema, and runs offline without an editor, a model account, the Room worker or a proof toolchain.

## Run and inspect

With Rustup and the target's native linker installed, run these commands from the repository root.

```text
rustup toolchain install nightly-2026-08-15 --profile minimal --no-self-update
cargo +nightly-2026-08-15 build --locked --release --manifest-path action/Cargo.toml
```

Run the executable in `action/target/release` (or your Cargo target directory). Use `.\taktvale.exe` in PowerShell or `./taktvale` in Bash. The following examples assume it is on your path.

`taktvale --help` lists the games, links to the [game editing guide](game-editing.md)
and gives a read-only project request. It takes no input and returns one
API 1 JSON object with status `ok` and exit code 0. `-h` and `help`
return the same result.

```text
taktvale schema
taktvale sample
taktvale run --sample
taktvale inspect 3 --sample
```

In [Crossfire](../action/examples/crossfire.json), two players face one enemy. At tick 3, player 1 and the enemy both enter their second hit window. Player 1 lands a hit even though the enemy defeats that player in the same tick. The enemy falls at tick 5. Final HP in slot order is 3, 0, 0.

To change a goal and reproduce a failure in PowerShell, use the scenario inside the response.

```powershell
$case = (taktvale sample | ConvertFrom-Json).sample
$case.goals[0].hp = 4
$case | ConvertTo-Json -Depth 12 -Compress | taktvale inspect 3
$LASTEXITCODE  # 3
```

In Bash, pass a scenario directly with `taktvale run < action/examples/crossfire.json`. For agent access, [start the local MCP server](mcp.md). The scenario CLI reads one UTF-8 JSON document to EOF unless given `--sample`. The scenario runner opens no project files. The [artifact commands](failures.md) and [wind-up editor](windup.md) use separate files in the working directory.

## API 1

Each response is one compact JSON object followed by LF. It contains `api` and `status`. The bundled [schema](../action/scenario.schema.json) describes the input shape. Use integer literals, unique object keys and no unknown fields. The runner also checks the following limits and relationships.

- A scenario is at most 65,536 bytes. Use format 1, rules 1 and either the original content value 1 or a [version 2 enemy wind-up](windup.md#command-contract). Supply 1–64 ticks, 2–4 fighters including both sides, at most 256 commands and 1–4 distinct final HP goals for initial fighters.
- Slots 0–3 start at generation 1. An actor ID is `[slot, generation]`. Death releases the slot and increments its generation. After generation 65535 the slot retires. Only library callers can spawn between ticks.
- Each player may submit at most one command per tick. Omission means no new action. Reject stale IDs, enemy commands, out-of-range ticks and commands during an attack or dodge. A rejected step leaves the arena unchanged.

| Operation | Result |
| --- | --- |
| `schema` | Operations, input byte limit and JSON Schema under `schema` |
| `sample` | Editable scenario under `sample` |
| `run` | All frames and final goals |
| `inspect TICK` | One frame at the zero-based source tick and the same final goals. The whole schedule must still be valid. |
| `checkpoint TICK [--sample]` | [Portable checkpoint](saves.md) after exactly TICK committed steps, including the initial and final boundaries |
| `resume` | Complete run result from a checkpoint response, including the validated prefix |
| `playtest [LIMIT] [--sample]` | [Find player inputs that meet all goals and replay them](playtest.md) |
| `session [--sample]` | [Replay a multiplayer delivery schedule](session.md) and verify the accepted commands |
| `compare` | [First differences between two recorded runs](#compare-two-runs) |
| `reduce [LIMIT]` | [Checked failure and smaller scenario](failures.md) |
| `save ID` | Save the reviewed reduction report's artifact in the current directory |
| `replay ID [--original]` | Recheck the saved failure using the current build |
| `windup` | [Preview, apply, undo and replay enemy timing changes](windup.md) |

Exit 0 means success (`ok`). Exit 2 means `invalid`, with `error.code` and where available a line and column, field, tick or reason. No partial trace is returned. Exit 3 means `failed`. Every evaluated goal reports expected and observed HP, counting death as zero. A failed goal includes `hp_mismatch`. Exit 1 indicates a write failure. Exit 4 indicates a refused operation. Exit 5 indicates an incomplete playtest (`budget_exhausted`).

## Compare two runs

Send `taktvale compare` a single JSON object with `expected` and `observed`. Each value is a complete API 1 `run` response, including its final goals. Record the builds and platforms alongside the traces. The command works offline and does not read paths or run either simulation again.

Try removing the first dodge in PowerShell.

```powershell
$expected = taktvale run --sample | ConvertFrom-Json
$case = (taktvale sample | ConvertFrom-Json).sample
$case.commands = @($case.commands | Where-Object action -ne 'dodge')
$observed = $case | ConvertTo-Json -Depth 12 -Compress | taktvale run | ConvertFrom-Json
@{expected=$expected; observed=$observed} | ConvertTo-Json -Depth 24 -Compress | taktvale compare
$LASTEXITCODE  # 3
```

Both runs meet the same HP goals. The first input difference is the missing dodge at tick 0. The first state difference is `/slots/0/fighter/dodge_until` in the resulting state at tick 1. The first event difference occurs during tick 1. The enemy hits player 0 one tick earlier, still only once in that window.

### Read the result

The result reports `classification`, the earliest source tick `first_tick`, both tick counts and `goals_equal`. It compares simulation data independently of goal checks. Two runs that fail the same goal can still have identical replays. Check the original `run` statuses for gameplay success.

| Classification | Meaning |
| --- | --- |
| `identical` | All simulation records and lengths agree. Exit 0 and a null first tick. |
| `content_changed` | The content headers differ. Report the change at tick 0 and continue comparing inputs, states and events. |
| `initial_state_changed` | The two starting snapshots differ. |
| `input_changed` | The first difference is an admitted player command. |
| `divergence` | A state, AI decision or ordered event differs before any changed player input. |
| `duration_changed` | The common prefix agrees. The first missing tick is the shorter run's length. |

A difference returns exit 3. At each common tick compare the starting state first, then player commands, then AI decisions and results. Later input changes cannot hide earlier divergence. This identifies the first symptom, without inferring the cause.

The four entries under `first` independently locate differences across the common prefix. Each reports the source tick and both values, or is null when that category agrees.

- `input` and `decision` match commands by slot in ascending order and include actor IDs. A missing command has value null.
- `state` identifies the before or after snapshot, its own tick, both slot generations and a JSON Pointer within that snapshot. Compare slots and arrays by index and object keys lexically. Report creation or removal of a whole object at its parent field.
- `event` preserves order and duplicates. It reports the first unequal zero-based index and both events, with null for an absent event.

### Comparison limits

The [comparison schema](../action/compare.schema.json) is available under `compare.schema` in the `schema` response. Allow up to 524,288 input bytes for the pair. Each trace must cover ticks 0 through `ticks - 1` with consecutive frame numbers, at most four ordered commands and sixteen events per frame, and supported versions. Use compact JSON for long runs. A partial `inspect` result cannot substitute for a full trace.

Exit 2 indicates an invalid request. Checks cover shape, versions, frame coverage, actor references, command order and goal status consistency. The comparator deliberately preserves recorded discrepancies such as repeated hits and inconsistent adjacent snapshots for diagnosis. It does not certify that either trace was produced by a legal playthrough.

## Rules 1

Each frame contains `before`, admitted `commands` including AI decisions, ordered `events` and `after`. The arena tick advances by one. The following order is part of the replay contract.

1. Read the starting snapshot in actor ID order. An idle enemy targets the nearest living player by maximum absolute axis difference, breaking ties by ID. Attack at distance 0 or 1. Otherwise step toward the target on X first, then Y. With no target, wait.
2. Move one cell, clamped to 0–15 on each axis. Up decrements Y. Occupants may share cells. A dodge at tick `t` protects and locks the actor over `[t, t+2)`.
3. An attack at tick `t` with wind-up `w` locks its actor for `w+3` ticks. Window 0 covers `t+w` and `t+w+1`, and window 1 covers `t+w+2`. The default `w` is 1. Check all opposing fighters within distance 1 after movement. Skip protected targets. Reject candidate overflow before committing the tick.
4. Sort hits by target, attacker, attack start and window. Remember the target generation per slot in each attack window. Apply three damage once per tuple. Sum in a wider integer, clamp HP once and emit deaths in ID order after all hits. Mutual defeat is valid.

## Reproduce the checks

Run both profiles on each target from `action/`.

```text
cargo +nightly-2026-08-15 test --locked
cargo +nightly-2026-08-15 test --locked --release
```

Each profile compares the complete sample stdout with the same [golden trace](../action/tests/crossfire.trace.json). The tests also check 49 stationary duels against an independent damage schedule, repeated and reordered candidates, changes in input order, stale generations, invalid requests and goal failures.

This is a headless prototype. The [Room proof](io-history.md) does not cover combat. See the [native package checks](action-package.md) and [agent trial results](agent-trials/round-b/README.md). The [checked combat comparison](combat.md) covers 7,848 stationary cases with all eight enemy wind-ups. [Portable saves](saves.md) cover bounded scenarios and standalone arena snapshots. Production distribution and general project editing remain open.
