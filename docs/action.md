# Portable 2D action sample

Run the first Phase 2 encounter on Windows x64 (MSVC) or Linux x64 (GNU). The Rust library owns the rules. The development CLI embeds the example and input schema, and runs offline without an editor, a model account, the Room worker or a proof toolchain.

## Run and inspect

With Rustup and the target's native linker installed, run these commands from the repository root.

```text
rustup toolchain install nightly-2026-08-15 --profile minimal --no-self-update
cargo +nightly-2026-08-15 build --locked --release --manifest-path action/Cargo.toml
```

Run the executable in `action/target/release` (or your Cargo target directory). Use `.\taktvale.exe` in PowerShell or `./taktvale` in Bash. The following examples assume it is on your path.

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

In Bash, pass a scenario directly with `taktvale run < action/examples/crossfire.json`. The CLI reads one UTF-8 JSON document to EOF unless given `--sample`. It opens no project files.

## API 1

Each response is one compact JSON object followed by LF. It contains `api` and `status`. The bundled [schema](../action/scenario.schema.json) describes the input shape. Use integer literals, unique object keys and no unknown fields. The runner also checks the following limits and relationships.

- Input is at most 65,536 bytes. Format, rules and content versions must each equal 1. Supply 1–64 ticks, 2–4 fighters including both sides, at most 256 commands and 1–4 distinct final HP goals for initial fighters.
- Slots 0–3 start at generation 1. An actor ID is `[slot, generation]`. Death releases the slot and increments its generation. After generation 65535 the slot retires. Only library callers can spawn between ticks.
- Each player may submit at most one command per tick. Omission means no new action. Reject stale IDs, enemy commands, out-of-range ticks and commands during an attack or dodge. A rejected step leaves the arena unchanged.

| Operation | Result |
| --- | --- |
| `schema` | Operations, input byte limit and JSON Schema under `schema` |
| `sample` | Editable scenario under `sample` |
| `run` | All frames and final goals |
| `inspect TICK` | One frame at the zero-based source tick and the same final goals. The whole schedule must still be valid. |

Exit 0 means success (`ok`). Exit 2 means `invalid`, with `error.code` and where available a line and column, field, tick or reason. No partial trace is returned. Exit 3 means `failed`. Every goal reports expected and observed HP, counting death as zero. A failed goal includes `hp_mismatch`. Exit 1 indicates a write failure.

## Rules 1

Each frame contains `before`, admitted `commands` including AI decisions, ordered `events` and `after`. The arena tick advances by one. The following order is part of the replay contract.

1. Read the starting snapshot in actor ID order. An idle enemy targets the nearest living player by maximum absolute axis difference, breaking ties by ID. Attack at distance 0 or 1. Otherwise step toward the target on X first, then Y. With no target, wait.
2. Move one cell, clamped to 0–15 on each axis. Up decrements Y. Occupants may share cells. A dodge at tick `t` protects and locks the actor over `[t, t+2)`.
3. An attack locks its actor for four ticks. After wind-up at `t`, window 0 covers `t+1` and `t+2`, and window 1 covers `t+3`. Check all opposing fighters within distance 1 after movement. Skip protected targets. Reject candidate overflow before committing the tick.
4. Sort hits by target, attacker, attack start and window. Remember the target generation per slot in each attack window. Apply three damage once per tuple. Sum in a wider integer, clamp HP once and emit deaths in ID order after all hits. Mutual defeat is valid.

## Reproduce the checks

Run both profiles on each target from `action/`.

```text
cargo +nightly-2026-08-15 test --locked
cargo +nightly-2026-08-15 test --locked --release
```

Each profile compares the complete sample stdout with the same [golden trace](../action/tests/crossfire.trace.json). The tests also check 49 stationary duels against an independent damage schedule, repeated and reordered candidates, changes in input order, stale generations, invalid requests and goal failures.

This is a headless prototype. The [Room proof](io-history.md) does not cover combat. Comparison with a checked subset, portable saves, release packaging, automated search, trace comparison and reduction, editing, MCP and the [agent trials](roadmap.md#phase-2-trials) remain open.
