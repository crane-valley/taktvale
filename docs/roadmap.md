# Taktvale development roadmap

Plan 0.2 · [Engine design](design.md) · [Overview](../README.md)

Start with a single-screen 2D puzzle to establish the transition and replay laws. Prototype portable rules before networking. Introduce player hosting, dedicated hosting and prediction while the world is still two-dimensional. This lets us isolate network failures before adding 3D geometry.

## Seven phases

| Phase | Playable experiment | Criteria for advancing |
| --- | --- | --- |
| 1 | Local 2D cooperative puzzle with an editable replay | Check [P0–P5](design.md#7-room-proof-obligations), compare against an independent implementation, and replace corrected history consistently. Keep [worker I/O evidence](io-history.md) separate from host observations. |
| 2 | 2D action with generation-based entity IDs, attacks, dodges, and AI | Reject stale IDs. Count at most one hit per attack, target, and window. Permuting storage and candidate enumeration must preserve canonical results. Compare [native Windows and Linux replays](hosting.md#acceptance-gates) with the checked subset. |
| 3 | 2D player host on Windows and dedicated server on Linux, two to four players | Demonstrate convergence under delay, loss, reordering, and reconnection. Exercise LAN and relay routes, host loss and checkpoint restart. Compare both modes with an offline replay. |
| 4 | One 3D room with capsule movement and a camera that moves from fixed to free | Preserve test cases for coordinate normalization, initial overlap, steps, corners, and simultaneous contacts. Keep all 2D replays passing. |
| 5 | Four players fighting one large enemy in 3D | Run a 30-minute session covering simultaneous attacks, dodges, rejoining, and defeat rewards. Match outcomes and rewards to the server record. |
| 6 | Gathering, construction, crafting, and saving across four chunks in a 2 × 2 layout | Interrupt and recover border crossings. Require zero loss or duplication under retries. Check sleep and wake semantics and move closed worlds between host platforms. |
| 7 | A streamed world with many simulated creatures | Test 4, 8, 16, then 32 simulated connections. Measure tick time, bandwidth, memory, and recovery time before setting capacity limits. |

Before introducing a new runtime or moving rules to a new target, apply the [language and runtime gates](languages.md). Record the evidence with the phase results.

Budget only Phase 1 initially. At every phase boundary, record proof effort, rebuild time, runtime cost, and gaps in verification. Use those measurements to estimate the next phase.

Pause feature work if old logs break, a proven contract weakens, an input applies twice, or a state difference cannot be reproduced. Version any specification change and test migration.

## Phase 1 milestones

Advance when the evidence for each milestone is reproducible. Record actual build and test durations with their inputs. Carry any open obligations forward explicitly.

| Milestone | Work | Evidence to continue |
| --- | --- | --- |
| [Toolchain probes](probes.md) | Build the pinned toolchain in an isolated 64-bit environment. Check complete binaries for the bundled stream-copy example, a minimal move, and a pipe echo worker. | Keep verification verdicts, dependencies, axiom lists, and clean rebuild results. A false postcondition must fail. Document the trusted components required for I/O. |
| [Wall contact and pipes](contact.md) | Check build dependencies for leaks of Room types into the core. Establish initial validity and horizontal motion against one wall. Run 1,000 pipe exchanges with short reads and writes. | Each response must arrive while the input pipe remains open. If this fails, use finite file replay and defer live interaction. Re-estimate effort from proof time and rework. |
| [Paired movement](movement.md) | Cover the movement parts of P0–P2, both axes, contacts, board edges, corners, and both players. | Show that the optimized solver matches the specification. If blocked, prove and benchmark unit steps first. |
| [Room and codec](room.md) | Add devices and completion. Finish P2 and P3 and build a single-request worker. | Pass the [three replay fixtures](design.md#9-room-regression-tests), simultaneous occupancy tests, invalid-input cases, and both codec proofs. Reduce scope to one map if necessary. |
| [Replay and history](replay.md) | Address P4, batch replies, the P5 I/O invariant, and host history. | Pass successive edits at every supported depth in Room and the counter. Check the worker entry point and reject mutations that break partial transfers. |
| [Viewer and acceptance](viewer.md) | Complete the viewer, measure performance, rebuild cleanly, and obtain an independent review. | Run 100,000 transitions, inject faults, repeat negative tests, and record which executable each proof covers. Report only results supported by evidence. |

Stop engine expansion if the one-axis proof cannot be reproduced or the checker accepts a false postcondition. Reduce the problem to a minimal case for the toolchain fork. If only transport is blocked, prioritize an offline replay utility. Report performance for the exact build covered by each claim.

## Evidence for verification claims

- **Simulation core.** Retain a checked test executable that calls the functions covered by P0–P4, along with the proof results. A successful library build alone is insufficient. Supply a valid initial state and witnesses for movement and completion. Repeat negative tests with a weakened specification and a broken implementation separately.
- **Worker.** Require P5 and a verdict for the actual worker binary in addition to the core evidence. Record whole-program checks, axioms, unproved modules, foreign code, and optimization settings. Exclude custom axioms, unproved dependencies, foreign calls, and skipped proofs. Disclose the standard trusted base and assumptions. The I/O entry point need not be total. No proof of bounded response time is implied.
- **Interactive demo.** Test history selection, input assignment, sound, rendering, and deadlines. Keep claims scoped to the verified components. Known risks in source translation, proof checking, and the execution model rule out production deployment and untrusted inputs during this research.

## Toolchain management

The initial baseline is commit `3237c1496bb7566637d2bacf51c67d8c984d4e56` in the organization's public toolchain fork, repository ID `1503180173`.

1. Record the source location, upstream baseline, exact fork revision, host compiler, build tools, dependencies, flags, and environment image in `toolchain.lock`. Pin the language implementation, proof assistant, and processor model together by commit.
2. Keep the engine and viewer in this repository. Limit fork changes to the compiler, proofs, standard library, execution model, and reproducible builds. Exclude private assets, customer data, and product logs from public reproductions.
3. Reproduce defects on the pinned version. Add the regression test and fix on a dedicated branch. Review the fork change, then update the pin in a separate engine pull request. Changes to the checker, intermediate representation, execution model, or contracts require independent review and a full proof recheck. Treat any weakened contract as a specification change.
4. Rebuild old and new revisions in separate clean environments. Compare upstream tests, independent backend verification, engine proofs, negative cases, replay vectors, and performance. Tie each record to its binary. If validation fails, restore the prior toolchain pin.
