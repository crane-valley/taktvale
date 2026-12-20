# Room transitions, codec and worker

This page records the original single-input milestone. For current commands, results and proof coverage, see [Replay and history](replay.md). The current worker accepts multiple frames and 1–16 inputs per frame.

At this milestone Room had a total one-tick transition, a version 1 codec and a one-shot Linux worker. The [game rules](design.md#6-room-rules-version-1) and [wire format](design.md#wire-format) define the behavior. This checkpoint supports **one request with one input byte per process**. Counts 2 through 16 returned invalid content in the recorded build.

## Original checks

After [setting up the pinned compiler](development.md), [set `$Distro`](development.md#select-a-wsl-distribution-in-powershell) in PowerShell and run the following from the worktree.

```powershell
wsl.exe -d $Distro -- bash tools/room.sh
```

The [runner](../tools/check/src/main.rs) prints an evidence directory under `~/taktvale-phase1/`. It builds in a fresh Linux workspace, archives the worker and completion witness with their theorem files and verdicts, then tests the archived executables. The [combined run record](room-results.json) contains input hashes, build settings, case counts and executable hashes. The large artifacts and mutation logs stay in that directory.

To process a single 246-byte frame, use the archived `worker` in WSL with binary redirection.

```bash
./worker < request.bin > reply.bin
```

For a well-framed request, expect 400 bytes and process exit code 0. Status 0 contains one next state and ordered event flags. Status 1 means invalid content. Status 2 means a valid state already at the tick limit. Both errors echo the ID with a zero count and payload. Empty input exits cleanly. Invalid magic, version or kind and mid-frame EOF cause exit code 1 without a reply.

The [Rust demo](../tools/check/src/room.rs) starts at tick 4 of the first corrected replay. In WSL, use the path printed by the room check. For an all-suite run, choose the worker in either run directory.

```bash
bash tools/check.sh demo /absolute/path/to/worker
# tick=5 A.x=44 B.x=106 toggle=2 clear=1
```

Both events belong to tick 4. The printed positions are in pixels.

## What the proofs cover

- **P2.** [Room](../games/room/rules/src/lib.rt) calls the verified [sweep](movement.md) once for each player. The [specification](../games/room/rules/specs/Lib.antt) uses the one-unit walk for each axis. For a valid snapshot on a fixed 192-byte board, the next state and both event fields equal this reference and the next state remains valid. At the tick limit the pure step is the identity with no events. The [responder](../formats/room_v1/frames/src/lib.rt) reports End before dispatching a step.
- **Validity.** [Terrain validation](../games/room/terrain/src/lib.rt) rejects unknown tags, missing or repeated devices and non-floor spawn cells. Each spawn box fits entirely inside its center cell. Snapshot validation tests both boxes, the exact tick-zero state and agreement between the clear flag, latch and exit occupancy. Occupancy uses the union of both centers before and after motion. A handoff cannot trigger a second toggle. A cleared room advances only its tick.
- **P3.** The [byte layout](../formats/room_v1/layout/src/lib.rt) and [state codec](../formats/room_v1/codec/src/lib.rt) have inverse contracts in both directions. The 16-byte header carries eight opaque ID bytes. Coordinates use unsigned words internally. Every negative signed encoding exceeds the legal coordinate range and is rejected. The map is an unchanged parameter shared by both directions.
- **Canonical records.** The [frame predicates](../formats/room_v1/frames/specs/Lib.antt) cover one-input requests, one-slot successes and both errors. Writing an allowed record gives accepted fields and reading them recovers the record. Writing a decoded accepted record reproduces the fields, including padding. The validators prove both acceptance and rejection. The pure responder proves ID echo, invalid-before-End precedence and the successful slot's relation to the reference step. A canonical reply alone cannot establish its relation to a pending host request.
- **Witness.** The [total test executable](../tests/completion/src/main.rt) requires exit code zero. Its [proof](../tests/completion/proofs/Lib.antt) establishes a valid spawn and evaluates a live tick on the same board. Input `0x12` moves both players from x positions 42 and 108 to 44 and 106 pixels, toggles on and clears in that order.

## Executable checks

The [independent oracle](../tools/check/src/room.rs) compares all 400 response bytes. It uses a [Rust unit walk](../host/room/src/lib.rs) and a separate check of both center cells. The three [history fixtures](design.md#9-room-regression-tests) compare all 36 fresh steps with the retained history after 29 suffix steps. The original toggles at tick 3 and clears at 4. The first edit moves both events to tick 4. The second removes both events.

The remaining checks cover simultaneous entry, handoff, toggle-off behavior, exact edges, frozen and final ticks, all 256 input values on seeded boards, content errors, all 245 internal truncation points, and a reply while stdin stays open. One process handles only its first request. [Seven mutations](../tools/check/src/audit.rs) must fail specific proof obligations, including a weakened step contract, swapped flag offsets and a broken tick-limit check.

## Recorded results

Both clean builds in the [recorded run](room-results.json) passed 8,683 paired movement cases and 822 worker cases each. The eight executables, their theorem files and their verdicts matched byte for byte across both runs and a separate local run of the one-job CI command. The proof settings also matched. The suite rejected 14 controls across all milestones, including the seven Room mutations. A separate local pipe check split a valid request and a content error at every internal byte boundary. All 490 exchanges returned the expected reply with input still open. These split checks are observational and outside the recorded suite.

## Limits

The [toolchain trust boundary](probes.md#trust-boundary) applies. The dependency audit records the standard library's 12 unproved declarations. Application rules enable proofs and declare no extra axioms, unproved modules or foreign shims. The binary verdicts cover the checked contracts. This checkpoint predates the [worker I/O contract](io-history.md).

Batch composition, the general replay law (P4), host history and the proof about reads, writes and partial output (P5) were open at this checkpoint. The fixtures exercise successive corrections with a Rust harness. They do not establish arbitrary replay equivalence, snapshot reachability, latency bounds or crash recovery.
