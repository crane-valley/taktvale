# Phase 1, Week 2

This checkpoint tests one fixed Room layout and the feasibility of keeping a pipe worker alive. It does not implement the Room wire protocol.

## Reproduce

Prepare and bootstrap the [pinned toolchain](development.md), then run this command in the feature worktree.

```powershell
wsl -d Ubuntu-24.04 -- bash tools/week2.sh
```

The [runner](../tools/check/src/main.rs) prints a fresh evidence directory under `~/taktvale-phase1/`. Keep the sources unchanged until it exits. It saves the explicit dependency graph, Bazel rules, build log, executables, theorem files, verdicts and rejection diagnostic. A successful run writes `passed.json`. Compare the hashes in [the recorded run](week2-results.json) before reusing its results. The [Week 1 trust assumptions](week1.md#trust-boundary) still apply.

## Model

Use the 16 × 12 board, 4,096 units per tile, 2,048-unit square bodies and 512 units of horizontal movement from [Room v1](design.md#6-room-rules-version-1). This fixture has one solid cell at (4, 2). Reserve (3, 2) for the switch and (6, 2) for the exit. All other cells are floor. The geometry is encoded in the specification. The experiment does not parse arbitrary maps or simulate devices.

- [Timeline](../core/timeline/src/lib.rt) advances a 32-bit tick by one, returning no successor at the maximum. It has no dependency on Room or spatial logic.
- [Tiles](../space2/tiles/src/lib.rt) clamps signed motion inside a legal interval. The distance calculation widens before subtraction. Its [contract](../space2/tiles/specs/Lib.antt) describes the permitted endpoint for every input combination.
- [Room](../games/room/src/main.rt) establishes tick zero, both initial flags, the exact spawn coordinates, legal bodies and centers inside the floor cells (2, 2) and (7, 2). It selects the horizontal interval using the player's vertical span and the wall face. The [path contract](../games/room/specs/Lib.antt) uses half-open rectangles and integer positions. For a legal start, both buttons or neither leave X unchanged. Otherwise all positions from the start through the endpoint are legal and in the requested direction. The endpoint is at most 512 units away. If closer, the next unit would be illegal.

This is a single-wall result. Equivalence to a general unit-step solver, multiple walls, vertical motion, device transitions and replay remain open.

## Failure controls

The build checks explicit transitive dependencies of every target under `//core/...`, excluding implicit and tool dependencies. Only local core targets and the pinned standard core package are allowed. The runner adds a temporary reference to Room and requires the graph check to catch it. It also changes a contact threshold by one unit in a disposable copy. Both legality and path obligations must fail. The executable tests include true contact and one-unit overlap in the orthogonal span at both wall edges.

## Pipe experiment

[The host](../tools/check/src/io.rs) makes 1,000 sequential exchanges per process with each of the two checked Week 1 stream programs. It waits for a one-byte response before sending the remaining bytes. The next nonblocking write exceeds the input pipe capacity. Every exchange must actually produce a short host read and a short host write. The host compares every returned byte and requires complete output before closing stdin. It rejects EOF, trailing data, timeouts and nonzero exit status.

The deadlines are five seconds for the first exchange and 250 ms for later ones. The reported times cover each exchange from the first host send attempt through receipt, excluding process creation. They are observations on this machine. The test does not force short writes inside the worker or prove latency, framing, throughput or P5.

## Recorded outcome and next estimate

The fresh build produced three verdicts. Each matched its executable byte for byte. The compiler, stream executables and stream theorems matched the Week 1 hashes. All three new production targets enabled proofs and declared no foreign shims, custom axioms or unproved modules. The standard libraries retain the exclusions recorded in Week 1. No Room target appeared among the 1,380 explicit core dependency labels. The injected dependency and one-unit overlap were both rejected. A separate development run moved A's starting X from 9,216 to 9,217 and failed the initial-state proof.

Each exchange used 4,357 bytes over a 4,096-byte input pipe. Both processes completed 1,000 exchanges before EOF. The slowest warm exchange in this run took 0.164 ms for the stream copy and 1.892 ms for the one-byte echo. Timing varies with scheduling. The test supports continuing live pipe experiments. It does not establish a frame budget for the game.

Allow about four minutes per clean validation on this host. The build tool reported 215 seconds for 89 actions. A partially cached rebuild after restoring the spawn constant took about 1.4 seconds. The default tactic discharged the one-wall obligations. Retain the three-week budget for the next stage, starting with a general unit-step reference and sampling proof time again when multiple walls and both axes are present. If the optimized solver stalls, keep the proved reference path.
