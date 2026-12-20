# Paired movement and tile sweeps

This checkpoint covers movement in [Room v1](design.md#6-room-rules-version-1). The two players can share a position. Both see the same immutable board. Each moves along X and then along Y using the new X.

## Reproduce

After [bootstrapping the pinned compiler](development.md), [set `$Distro`](development.md#select-a-wsl-distribution-in-powershell) in PowerShell and run this from the Taktvale worktree.

```powershell
wsl.exe -d $Distro -- bash tools/movement.sh
```

The [runner](../tools/check/src/main.rs) stages the movement packages in a new Linux workspace. It checks core dependencies, builds two executables with proof checking enabled, compares each binary against its own verdict, runs the archived binaries, and rejects three faulty variants. It writes the inputs and results under the printed `~/taktvale-phase1/movement-*` directory. The [historical run before the Rust migration](movement-results.json) includes file hashes, dependency flags, case counts and timings. The [toolchain trust assumptions](probes.md#trust-boundary) still apply.

## What is proved

| Obligation | Checked claim |
| --- | --- |
| P0, movement | Total functions bound both coordinates, casts, 32-bit arithmetic and every index into the 192-byte board. The mathematical walk terminates by decreasing its remaining budget. |
| P1 | For any legal start and either axis, the solver ends at the same integer coordinate as a walk that stops at the first illegal unit or after 512 units. Flush contact is legal. |
| P2, movement | The X result defines the vertical sweep. The composed position stays legal and equals the unit-step result. The paired call applies the low nibble to A and high nibble to B. Opposite buttons cancel and diagonals keep the full budget on each axis. |

The [paired entry point](../games/room/motion/src/lib.rt) accepts signed coordinates and requires in-bounds inputs. [Its contract](../games/room/motion/specs/Lib.antt) guarantees output bounds. Each player's exact motion and collision guarantees require that player's start to be legal. A wall byte is 1. Other bytes are traversable for this computation. Map validation, recovery from invalid starts, tick advancement, switches, completion, the frozen state and the wire format are outside this checkpoint.

## Why the solver can skip intermediate steps

A body occupies 2,048 units and a cell spans 4,096. For a position `p`, the first occupied cell is `p / 4096` and the last is `(p + 2047) / 4096` using integer division. At most two cells are involved on each axis. The [geometry lemmas](../space2/sweep/proofs/Path.antt) relate this corner test in both directions to positive-area overlap with any tile.

The [solver](../space2/sweep/src/lib.rt) clamps the target to the board before computing the leading cell. A 512-unit displacement can cross at most one boundary. If the leading cell changes, the solver tests at most two cells across the body. At a wall the body stops flush with its near face, from either direction. An axis therefore needs at most two terrain reads.

The [reference](../space2/sweep/specs/Lib.antt) tests each candidate pose one unit farther from the start. It shares the definition of occupancy but uses no collision shortcut. The proof first characterizes any recursive walk by a legal prefix and a blocked next unit or exhausted budget. It then establishes those facts for each direction, transposes the occupancy test, and composes the two axes. The [public pose proof](../space2/sweep/proofs/Lib.antt) applies the resulting equality to the implementation's output.

## Executable evidence

- The [total witness](../tests/witness/src/main.rt) checks that input `0x12` on an empty geometry fixture moves A from (36, 36) to (38, 36) and B from (116, 36) to (114, 36) in pixels. Its contract requires exit status zero.
- The [differential adapter](../tests/movement/src/main.rt) calls the same paired function. Its entry point is unconfined for test I/O. The stream format and host comparison have no I/O correctness proof. They are independent of the eventual game protocol.
- The [Rust reference](../host/room/src/lib.rs) visits integer positions and enumerates all overlapping cells at each unit. It compares all four returned coordinates for every case. Fixtures cover all input bytes, coincident players, diagonal corner order, board edges, contacts on every wall tile that has an accessible face, offsets crossing a second row or column, and seeded boards containing multiple walls.
- The [negative controls](../tools/check/src/audit.rs) allow a one-unit wall penetration, use the original X for the Y sweep, and give B the low nibble. Each edit must leave its own named proof obligation open. An unrelated build failure cannot pass a control.

## Recorded results

The clean Linux run produced verdicts for both executables. Both programs, their verdicts and their theorem files matched the development build byte for byte. The compiler matched the contact experiment. The application rules enabled proof checks and declared no additional axioms, unproved modules or foreign shims. The dependency report retains the 12 standard-library exclusions discussed in [the probe report](probes.md#first-run-on-the-pinned-toolchain).

| Case family | Paired transitions |
| --- | ---: |
| All 256 inputs at spawn, on edges, with coincident players and at a corner | 1,024 |
| Accessible wall faces at gaps 0, 1, 511, 512 and 513 | 3,560 |
| Orthogonal offsets around a tile boundary | 2,051 |
| Seeded multi-wall layouts | 2,048 |
| **Total with all four coordinates matching** | **8,683** |

The three injected faults failed the expected proof obligations. On this host, allow about four minutes for a fresh build. The test adapter processes one batch, so its timing does not measure per-tick gameplay latency. Keep the next checkpoint focused on device occupancy, event order, completion, and the versioned codec. Recheck the exact worker executable before attributing any movement guarantee to it.
