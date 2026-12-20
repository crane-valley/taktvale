# Phase 2 exit decision

**Proceed to Phase 3 development.** Start with a deterministic, transport-independent Rust session and the existing action rules. Run two local players against one enemy first. The evidence permits work on multiplayer. Network convergence, durable restart, release certification and production capacity remain open.

The review covers [ca63c59](https://github.com/crane-valley/taktvale/commit/ca63c593750568fc2bd56fc9122b7e9cc70bdfde) plus [the ordering tests and measurement example](https://github.com/crane-valley/taktvale/commit/96696399aa3ae5ff7a148d5bd5c8a5b2c861f466). The review added no gameplay changes. Linux refers to x64 GNU in WSL 2 and Windows to x64 MSVC. Both used the [pinned Rust toolchain](../toolchain.lock).

## Evidence by gate

| Gate | Decision and scope |
| --- | --- |
| Identity and failure atomicity | Pass. [Arena tests](../action/src/tests.rs) reject stale and duplicate commands, enemy control, candidate overflow and tick overflow without a partial commit. [Save tests](../action/src/tests/save.rs) cover a killing hit, slot reuse, generation exhaustion and the tick limit. |
| Combat and AI | Pass. The independent 49-duel schedule, dodge boundaries, start-snapshot targeting, movement, wind-up and the [held-out regression](agent-trials/round-b/held.rs) exercise one hit per attacker, start, target generation and window, including a legal later hit. |
| Order independence | Pass for fixed slots. [Four fighters](../action/src/tests/ordering.rs) give 24 insertion orders with stable IDs and identical frames and bytes. Each of two contact ticks checks all 40,320 orders of eight hits against explicit event expectations and the canonical state. The intervening tick has no hit. All four die in ID order. Slot index is identity, so moving data to a different slot would rename an actor. Repeat this gate if storage and identity separate. |
| Portable authority | Pass for the [checked subset](combat.md). The [save review](saves.md) exercised 7,848 stationary encounters and 102,544 restored steps against the Linux reference. The pinned Rust output passed again in all four builds. The Rattle proof covers one stationary step. Movement, serialization and Rust equivalence remain empirical. |
| Persistence | Pass for bounded scenarios. [Eight native exchanges](saves.md#recorded-result) covered both directions, debug and release, 65 arena boundaries and 20 scenario boundaries per pair. The current suites read both fixed files and reject corruption, incompatible versions and inconsistent prefixes. |
| Offline packaging | Pass for the tested userspaces. Repeated the [clean Ubuntu Base installation](action-package.md#linux). The [Windows Server Core log](https://github.com/crane-valley/taktvale/actions/runs/50621098469/job/156200462884) on PR #20 contains the clean success line and both [expected hashes](action-package.md#acceptance-evidence). This is historical Windows evidence. The later checkpoint commands ran on the development hosts. Repeat clean installation for a distribution candidate. |
| Tool behavior | Pass. CLI and [MCP](../action/tests/cli/mcp.rs) tests cover run, inspection, comparison, reduction, retained failures, preview, conflict, stale undo, replay, invalid goals and schemas, incomplete search, successful play and replay, permission refusals and pagination. The checkpoint commands also agree on a read-only round trip. |
| Agent usability | Pass under the registered [Round B](agent-trials/round-b/README.md) protocol. Room, repair and editing each reached 3/3 against a 2/3 minimum. [Round A](agent-trials/README.md) failed. The interrupted Round B baseline counts as a failure. No candidate false passes or skipped checks were reported. The retained attempts establish the three tasks on the registered revision. The added save operations have deterministic tests, with no separate agent score. |

The agent scores have not been recomputed. Room and its worker are unchanged since Round B. The later additions preserve the tasks' command contracts. On both current release targets we repeated the [repair and edit evidence checks](agent-trials/reproduce.md) in separate source copies and target directories. The six published Round B tests failed on the planted guard and passed on the clean copy. Both rechecks accepted the retained artifacts. Repeat affected trials on any task or rules change. Include new session tools in the [next registered trial](roadmap.md#later-phase-trials).

## Costs and reproduction

Run `bash tools/check.sh quick` from the project root. From `action/`, use the [native checks](action.md#reproduce-the-checks) and `cargo run --locked --release --example measure_exchange`. Local checks passed, including nine verification-tool tests and 55 Windows and 56 Linux tests per profile. The [cross-platform exchange](saves.md#reproduce-the-exchange) and checked Linux build have separate reproduction commands.

| Local measurement | Windows | Linux |
| --- | ---: | ---: |
| Release CLI build with empty target and cached dependencies | 13.07 s | 8.43 s |
| Repeated unchanged release check | 0.06 s | 0.12 s |
| Five block means in ns per tick | 317, 524, 480, 337, 281 | 429, 492, 551, 529, 762 |

On one i5-13500 with concurrent work, Cargo reported elapsed times for `build --locked --offline --release --bin taktvale` and a second `check` with the same flags. [The harness](../action/examples/measure_exchange.rs) discards one warm-up and times 100,000 four-tick fights per block, including reset and result handling. These are throughput observations. Measure queueing, tail latency, allocation and recovery separately under host load.

The combat library used 115 Rattle lines, 66 specification lines and a four-line automatic tactic module. Two targeted mutations failed as required. The two recorded fresh combat builds took 345.51 and 233.86 seconds including upstream checks. The [reference verdict](combat.md#recorded-comparison) stayed identical. Human proof hours and total subscription cost are unknown. The trial ledger reports zero incremental model charges. Plan for a local Rust iteration per change, then budget a separate several-minute proof run when the checked path changes. Do not infer a network deadline from these measurements.

## Conditions for the first multiplayer slice

- Keep the 60 Hz authority, [13 open ticks](design.md#server-input-admission), snapshots every three ticks and 24-tick prediction cap. Assign each player a stable actor and a renewable connection generation. Record the delivery schedule separately from the canonical accepted log.
- Start with at most four seats and 52 pending actor/tick keys. Before opening a socket, cap each seat at four input attempts per tick interval, 256 bytes per input and one pending join or reconnect. Bound session-owned admission storage to 64 KiB and allow one step in flight. Reject excess before allocation, count refusals and exercise saturation. Measure these initial limits under load before setting capacity.
- Four arena slots currently include enemies. Four players plus an enemy require a version decision, new save and replay fixtures and a migration policy. Keep existing formats readable.
- Verify the [network fault matrix](design.md#network-acceptance-test), both [hosting modes](hosting.md#acceptance-gates), relay access, overload, stale generations and restart before progressing to 3D. A local replay cannot establish those results.

The longer-term authoring test is to build an original cooperative encounter and a streamed survival world from versioned data through the same CLI and MCP commands. Require a playable preview, a reproducible failure, a reviewed edit with undo and a replay after restart. Add the relevant [3D and persistence trials](roadmap.md#later-phase-trials) as each capability lands.
