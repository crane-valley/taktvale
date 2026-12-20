# Portable action saves

Save Crossfire just before input tick 2 on Windows, copy the file to Linux and resume there, or reverse the direction. The [action CLI](action.md#run-and-inspect) reads and writes UTF-8 JSON. Use a fresh destination for each export.

Use PowerShell 7 on Windows.

```powershell
taktvale checkpoint 2 --sample | Set-Content -Encoding utf8NoBOM -NoNewline crossfire.json
Get-Content -Raw crossfire.json | taktvale resume
```

Use Bash on Linux.

```bash
taktvale checkpoint 2 --sample > crossfire.json
taktvale resume < crossfire.json
```

Use just the first command on the source machine and the second on the destination. You can also try the [Windows checkpoint](../action/tests/crossfire.checkpoint.json) or the [Linux checkpoint with a longer wind-up](../action/tests/tuned.checkpoint.json).

## Semantics

- `checkpoint TICK` accepts the same scenario as `run`. It validates the whole schedule, then exports the state after exactly TICK committed steps. Zero saves the initial state and the scenario length saves the final state. At boundary 2, ticks 0 and 1 have committed and the next input is tick 2.
- `resume` takes the **entire** successful response. It validates the envelope, checks both digests and replays the prefix to require an exact match with the decoded arena. It then starts the remaining commands at the saved boundary. The output contains the prefix once and the resumed suffix, so it can be compared byte for byte with `run`.
- A valid checkpoint can have failing final goals. Checkpoint creation succeeds, and resuming preserves the original exit code of 0 or 3. Invalid input exits 2 without a partial trace. The 65,536-byte limit applies independently to scenario and checkpoint input.
- Both commands work with `--read-only` and [MCP](mcp.md#tool-arguments). The caller handles file storage. The existing `save ID` command still publishes [failure artifacts](failures.md).

## Arena format 1

The [Rust library](../action/src/save.rs) exposes `Arena::save` and `Arena::load`. Loading builds a new arena directly from 140 bytes. It needs no input history. The caller supplies subsequent inputs and any between-tick spawns. Offsets start at zero and all multibyte integers are unsigned little-endian.

| Bytes | Field |
| --- | --- |
| 0–3 | ASCII `TVAS` |
| 4–5 | Save format 1 |
| 6–7 | Rules 1 and arena layout 1, one byte each |
| 8–11 | Next input tick |
| 12–107 | Four 24-byte records in slot order |
| 108–139 | SHA-256 of the first 108 bytes |

| Slot offsets | Field |
| --- | --- |
| 0–1 | Generation. Zero retires the slot. |
| 2 | 0 empty, 1 player, 2 enemy |
| 3–6 | X, Y, HP and attack wind-up |
| 7 | Attack present, 0 or 1 |
| 8–11 | Exclusive dodge deadline, including expired deadlines |
| 12–15 | Attack start tick |
| 16–23 | Four target generations already hit in the current window, two bytes each. Zero means unseen. |

Unused bytes must be zero. A killing hit can remain recorded for the old generation after slot reuse or retirement. The loader checks size, header, checksum, slot fields, attack ages, dodge timing and hit records. A structurally valid snapshot alone cannot prove a legal history.

The [scenario envelope](../action/src/scenario/checkpoint.rs) carries API 1, status `ok` and a `checkpoint` object. Its SHA-256 covers the version byte (1), four-byte little-endian tick, raw state bytes and compact JSON serialization of the typed [scenario](../action/src/scenario.rs) in declaration order. The outer JSON stores state as an array of byte values. Keep the field order of the typed serialization stable for version 1. The checksum detects accidental edits. Anyone able to rewrite the document can also recompute it.

A malformed save produces `invalid_checkpoint`, an unsupported envelope version produces `unsupported_version`, a changed digest produces `checkpoint_checksum` and a valid state that disagrees with the prefix produces `checkpoint_mismatch`. Scenario validation errors retain their original codes.

## Reproduce the exchange

From `action/`, run the [portable test](../action/tests/portable.rs) on each machine with the pinned toolchain. Set `TAKTVALE_SAVE_EXPORT` to an existing empty absolute directory. Run each profile with its own directory. The test creates new files and refuses to overwrite an existing one.

```text
cargo +nightly-2026-08-15 test --locked --test portable
cargo +nightly-2026-08-15 test --locked --release --test portable
```

Unset the export variable. Copy both directories to the other machine without text conversion. Set `TAKTVALE_SAVE_IMPORT` to each received directory in turn and run both commands for each directory. The test requires identical bytes before it loads the imported snapshots and replays the remaining inputs. Without either variable the same test runs locally. CI uses the existing native jobs and fixed fixtures. The exchange itself runs locally across systems.

## Recorded result

At [b72098d](https://github.com/crane-valley/taktvale/commit/b72098d22dd8fa06d94c17b88334d8447bab4780), Windows x64 MSVC and Linux x64 GNU under WSL exchanged 24 files per build. All eight combinations of direction, writer profile and reader profile passed. Every restored run matched uninterrupted execution.

| Per combination | Boundaries | Evidence |
| --- | ---: | --- |
| Four fighters, movement, dodge and two enemy wind-ups | 65 | Initial through final state of a 64-tick run, including all remaining commands, events and states |
| Crossfire | 7 | Full golden trace, exit 0 |
| Crossfire with wind-up 8 and 12 ticks | 13 | Full trace with failed goals, exit 3 |

The 9,100-byte arena stream had SHA-256 `c5347bfdd2a6ef222f6d80e2676a29d372992db3accb1826f341ab272d521b44`. The 79,287-byte frame stream had SHA-256 `54f20e22e909bb1e6057ce8b71f0bf3f4f1434649a5eb77d9ff3d0c4f5544318`.

The [combat comparison](combat.md) also round-tripped the arena before each of 102,544 steps and retained the checked reference output. These are empirical checks of Rust persistence. The Rattle proof covers the stationary combat transition. Durable host storage, crash recovery, concurrent writers, migration and network session restart remain [separate work](hosting.md#acceptance-gates).
