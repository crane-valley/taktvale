# Taktvale development roadmap

Plan 0.8 · [Engine design](design.md) · [Overview](../README.md)

**Priority.** Consolidate the [engine foundation](#engine-foundation) on two games, Emberford and Alder Reach. [ADR 0005](adr/0005-retire-old-renderers-and-samples.md) removed the older renderers and the other players. The set of samples stays frozen. Use existing recordings and small test fixtures for new coverage. Keep the [seven phases](#seven-phases) as product acceptance criteria. The work below determines implementation order.

Make coding agents part of the development workflow from Phase 2. Gate each new capability on a [repeatable task](#coding-agent-acceptance) that a developer can verify independently.

## Engine foundation

Use [Emberford and Alder Reach](engine-foundation.md) to test the engine on two existing games. Work in small reversible changes. Retain the original commands, readers and proof baselines until the replacement passes the corresponding checks.

| Order | Deliverable | Evidence needed to advance |
| --- | --- | --- |
| 1 | Restore reproducible builds | [Resolve every independent lock](development.md#check-cargo-dependencies), reject an intentionally stale downstream lock and build the [Alder Reach kit](alder-player.md#make-a-kit). Check [changed and removed inputs](build-evidence.md#find-affected-products), their consumers and unknown owners against measured builds and installed products. |
| 2 | Separate provenance and compatibility | Compare the [legacy source predicate and candidate](build-evidence.md#compare-two-party-builds), classify unknowns and repeat the [rollback rehearsal](engine-foundation.md#compatibility-and-rollback) before changing admission. |
| 3 | Share read-only operations | Use [project check and inspect](project-operations.md) on immutable Emberford and Alder Reach inputs. One client identifies the first affected or missing boundary in both. Keep paged discovery opt-in and preserve the original MCP catalog and permissions. |
| 4 | Share write approval and recovery | [Recover a closed store and approve a suffix](project-recovery.md) for either game. Compare both paths under identical failures. Require the selected position, no duplicated deliveries and no false success. Keep publication in the native writers. |
| 5 | Isolate products and shared views | [Rebuild the two checks and the observation player](product-boundaries.md) from measured inputs. Preserve full rule validation, verify required and forbidden dependencies and compare common and client cooks separately. |
| 6 | Qualify the complete workflow | [Verify an edit through replay, recovery, packaging and undo](project-workflow.md) on Alder Reach, then on Emberford once it has a player again. Require [at least two unaided completions in three attempts](#how-to-evaluate-usability) per task and zero false passes. See the [two-project results](agent-trials/projects/README.md). |
| 7 | Share the player controls and text | Exercise [settings, input, display, focus and sound](player-services.md) and [ten-language gameplay and HUD catalogs](game-localization.md) in the Windows player. Compare [agent previews](game-localization.md#preview-dialogue-before-writing) with generated plural and gender branches and [ordinal page labels](game-localization.md#decimals-and-ordinals). Inspect the paginated conversations. Review translated text and layout with native speakers at all three text sizes. Qualify real Xbox and DualSense reconnects and translated input separately on Windows 10 and 11. |
| 8 | Play across a network | Rehearse [private co-op and competitive play](online-play.md) over direct TCP and an outbound relay. [Invited observations](online-observations.md) follow both games on the same authenticated endpoint. Compare a virtual LAN, private hosts and a public relay separately. Test physical LANs and multiple access networks before setting latency targets. |
| 9 | Generate shared record layouts | [Compile the two existing input bodies](wire-schema.md) from a single schema. Check the old bytes, malformed inputs, generated dependencies and host agreement before expanding coverage. |
| 10 | Check schema changes | [Compare published versions](wire-schema.md#check-a-schema-change) and replay the two saved inputs. Require lossless conversion or an explicit refusal before enabling a new format. |

**External projects.** Keep the [independent Git consumer](external-consumer.md) building against each relevant change. Check input, localization, replay after a restart and software rendering in CI. The [animated GLB check](animated-assets.md#reproduce-the-acceptance-test) now compares two rigs with known poses and a CPU image reference. Require a measured workload before moving skinning to the GPU. Verify window presentation and sound locally. Keep the fixture small and independent of game code.

The two local adapters now check the selected history before and after a write. The [interruption tests](project-recovery.md#repeat-the-comparison) cover process loss, incomplete publication, lost replies and a pending delivery. Request attribution remains unknown. The [dedicated readers and shared view](product-boundaries.md) now separate settlement, expedition and observation. The [workflow runner](project-workflow.md) tests a camera change, a rule change, process loss and undo on Alder Reach. Its Windows reference run checks four installations. [Developer-supplied edits](project-workflow.md#verify-your-own-edits) run as a batch with a first-difference check and byte-for-byte undo. In the [registered trials](agent-trials/projects/README.md), all three independent agents using the common CLI completed both projects without help. Their replays and recovered worlds matched on Windows and Linux. Keep live server migration and power loss as separate checks.

**Current scope.** Locked resolution runs in CI. The [offline report](build-evidence.md#review-observations) now covers both revisions, compiler records, generated assets, shader manifests, combat evidence and selected installed kits. Changes to a tool and a compiled input produced opposite discrepancies in the old source predicate. Keep release groups matched and leave required checks intact. Extend coverage to observed runtime reads, independent reproductions and upgrades of closed replicated stores. Measure the missed consumers and runner cost before considering any narrower check selection.

## Current evidence and open gates

**Current decision.** The [Phase 2 exit review](action-acceptance.md) supports starting Phase 3 with a bounded Rust session. The [offline session runner](session.md) tests input admission and replay. The [process lab](session-lab.md) checks prediction and recovery under simulated link faults in both host modes. The [local host recovery test](world-recovery.md) covers forced process termination around checkpoint publication. [Loopback TCP](loopback-join.md) checks version negotiation and rejoin across a planned host restart. The [acknowledgement tests](session-lab.md#acknowledgements-and-effect-captures) exercise lossy feedback and diagnose duplicate effects. Use the existing 3D and world prototypes to exercise the common engine while these checks remain open. Keep the Phase 3 exit open for live LAN, authenticated platform identity, real relay routes, hardware budgets and independent agent trials. Keep agent-driven authoring, reproducible edits and replay as acceptance criteria through the 3D and persistent-world phases.

**Rendering.** Players draw through the [rendering layers](adr/0002-rendering-layers.md) over D3D12 or Vulkan. Alder Reach still uses the older [D3D12 stage](native-stage.md) until it moves to those layers. Delete the stage after that. The [character workshop](character-art.md) produces editable parts. Keep render budgets independent of game rules. The lighting, reflection, forest and streaming experiments ended with the wgpu viewer. Their results stay in the history at `dad65e3`.

**3D rooms.** [Lantern Tor](lantern-tor.md) exercises integer capsule motion, scripted traversal, tick inspection and first-difference reports on Windows and Linux. Independent agent trials and a proof of the motion rules remain open.

**Persistent worlds.** [Alder Reach](alder-reach.md) checks gathering, crafting, building, transfers, deferred crossings and ordered retries across four chunks in memory. [Hearthstead](settlement-authoring.md) compiles four builders’ goals to the same replay and checks the ledger after every input. A [village extension](village-extension.md) spends saved stock on a new branch and reports the first shortage before publication. The [settlement host](settlement-storage.md) recovers after interrupted publication and delivery, and moves closed worlds between Windows and Linux. The [Direct3D 12 player](alder-player.md) records new plans, resumes the same saves, loads the brief directly, shares wind between characters and foliage, and ships an editable kit with replay-checked shots. [Local settlement sessions](settlement-session.md) replicate committed inputs to four builders and observers, record free play and replay a brief across restarts. [Private rooms](online-play.md) connect the Windows players through a direct host or an outbound relay and support a two-builder race. [Agent trials](agent-trials/projects/README.md) include store recovery. Physical network tests and a measured comparison of resident and streamed terrain remain open.

**Cooperative combat.** [Bellback](bellback.md) supports four seats, sampled attack paths, reconnecting participants, one award per contributor and contact inspection. The offline half-hour trace matches on both platforms. [Loopback parties](party.md) in both host modes match the offline result in accelerated tests. [Paced tests](party.md#four-seat-paced-sessions) preserve the same 108,000 turns and rewards with late completions on both hosts. Deadline stability, remote sessions and agent evaluation remain open.

**Streamed wildlife.** [Ridgewater](ridgewater.md) advances only the union of active regions, checks sparse reads at four map extents and measures local snapshots for 4, 8, 16 and 32 simulated observers. [Herd storage](wildlife-storage.md) parks dormant animals on disk and restores them on a return journey. [Loopback observers](wildlife-observers.md) follow saved routes over separate sockets, request full views after a lost baseline and verify the resulting checkpoint. Test remote transport, independent agent workflows and device limits separately.

**Survival expedition.** [Emberford](emberford.md) links four travelers, editable terrain, solid props, the wildlife clock, resource contention and a shared hunt in one local replay. Exercise completion, failure and incomplete runs through the CLI and MCP. Checkpoints travel between Windows and Linux. A window on the rendering layers comes next. [Local parties](emberford-party.md) synchronize the journey on player and dedicated hosts and replay gaps across process restarts. [Expedition directories](emberford-recovery.md) preserve confirmed turns across host process loss and export verified histories across host platforms. [Placed parties](placed-hosts.md) keep the world anchor and clock across reconnects, restarts and transfers of an exported checkpoint. [The Beacon Road](expedition-campaigns.md) links expeditions with a shared depot, branching routes and verified deliveries. Check the remaining paths without starting a host. Test machine failures, multi-machine routes and independent tasks separately.

## Client, content and server work

Apply these tracks to the current projects in foundation order. The
[product targets](engine-targets.md) apply throughout. Linux keeps the
dedicated server, formal verification, tooling and CI.

| Track | Order of work | Evidence for the next decision |
| --- | --- | --- |
| [World conventions](world-conventions.md) | Preserve historical data, add checked world and time boundaries, then test asset conversion, per-view rendering and cross-partition handoff. | Compare translated replays and distant simultaneous views using the [migration gates](#large-world-migration). |
| [Rendering layers](adr/0002-rendering-layers.md) | Put Alder Reach and Emberford on the [game client](adr/0006-one-crate-to-start-a-game.md) and remove the D3D12 stage. Then measure binding and memory, the render graph, shader and pipeline preparation, GPU-driven drawing and dense geometry on more devices. | Keep GPU and CPU distributions, frame pacing, memory, build and startup costs, visual checks, agent workload and validation results. |
| [Virtual Assets](virtual-assets.md) | Check local sources, UUIDs, dependencies and cache entries. Cook common and client products with verified range access. Use the [release workflow](#release-protection-and-updates) to group, protect and update them. | Change one source. Show which products and ranges changed, which stayed cached and how corruption was contained. Compare physical storage, cold and warm cook time, peak memory and bytes transferred. |
| [Runtime data and binary cooking](runtime-data.md) | Resolve authoring references, split portable and client products, remove repeated work from ticks, stream verified ranges and specialize measured bottlenecks. | [Compare the same playable route](#runtime-data-and-binary-cooking) from source and cooked data on client and dedicated targets. Include edit latency, compatibility, failure handling and peak memory. |
| [Simulation](engine-targets.md#shared-simulation) | [Ground queries](navigation.md) serve moving agents with bounded work per tick. Separate common content, test world partition and check worker scheduling and recovery over longer sessions. | Four players change the terrain, block a path, force a reroute, build, save and resume on the other OS. Compare each decision and the final world with a continuous replay. |

An agent must be able to check dependency closure, reproduce a view,
inspect a render pass and its GPU time, and report the first gameplay
difference from the CLI. Use bounded versioned JSON, stable IDs and
nonzero failure exits. A GUI remains optional for these tasks.
The [selection policy](../AGENTS.md#technology-selection) applies to
each significant choice. Treat proposed thresholds and SDK versions
as test inputs until the corresponding checks have run.

## Release protection and updates

The release tools check group reuse, interrupted updates, capacity
limits, key rotation and rollback on small fixtures. No game exercises
them in this revision. The byte counts in these runs measure
local files. Actual store transfers still need a separate trial.

| Task | Available tools | Evidence still needed for a game |
| --- | --- | --- |
| Organize content | [Cook packs](../formats/pack/README.md), [group products](asset-grouping.md) by edit history, dependencies and size, and [compress independent pages](pack-compression.md). | Compare changed files, cold reads, decoding time, memory and staging space on representative data. |
| Protect a build | [Choose a preset](release-presets.md), [sign or encrypt content](release-protection.md), [reduce caller information](release-protection.md#reduce-tracked-caller-information) and [manage keys and audit the installation](release-keys.md). | Confirm key custody, revocation and the final contents on every target. |
| Ship the player | [Package incremental updates](release-updates.md), [sign or reuse the executable](player-signing.md) and [retain private function maps](player-symbols.md). | Exercise the intended signing provider and timestamp chain. Locate a known fault from the game's crash reporter in the matching archive. |
| Distribute data separately | [Review and approve data mods](mod-publishing.md) or [publish expansion and language packs](optional-content.md). | Validate game-specific inputs, rights, activation, fallback and save behavior. |
| Prepare delivery | Generate and verify [base depot scripts](depot-builds.md) and [optional depot assignments](optional-depots.md). | Confirm the target directory layout, packages and launch configuration on the service. |
| Measure delivery | Check an isolated [base update](delivery-measurements.md) or [one optional update](optional-delivery.md) against the retained candidates. | Collect exact download counters on an isolated client and corroborate build and manifest IDs. Fixture results only exercise the checker. |

## Serialization and replication

The first [schema and generator](wire-schema.md) serve Emberford and
Alder Reach. Use those games throughout. Keep each new format optional
until its reader, upgrade and rollback checks pass.

1. **Define common schemas and generate code.** The action build now emits both Rust codecs. Pin the 9-byte submission and 24-byte order, every operation tag and all reserved bytes. Require deterministic generation, rejection of ambiguous layouts and the same results on Windows and Linux.
2. **Share checked binary I/O.** Both generated bodies, the expedition and settlement session envelopes, and the arena protocol use the [same checked fields](wire-schema.md#checked-binary-io). Tests cover truncation, oversized counts, invalid references, short writes and interrupted transfers. Keep the [fixed-array comparison](wire-schema.md#cost-of-the-checked-fields) as the baseline for the next migration.
3. **Automate schema evolution checks.** The [action suite](wire-schema.md#check-a-schema-change) checks published layouts and retired symbols in both games. It exercises generated readers and writers, edits with explicit presence, a rejected upgrade and V1 replays. The wider layout stays in tests. Require migration and rollback evidence for each real change before revisiting admission.
4. **Read cooked ranges in place.** Keep full admission checks. An optional range index existed for the retired campaign products. Start again from a measured workload in Emberford or Alder Reach.
5. **Replicate changes per connection.** [Observation deltas](observation-deltas.md) now follow Emberford and Alder Reach on trusted loopback and in [authenticated rooms](online-observations.md). Each reader has a dedicated invitation online, a 64–512 byte payload budget and eight retained views per endpoint. Test loss, reordering, eviction, reconnect and full refresh. Keep commands, deliveries and receipts exact.
6. **Qualify on real workloads.** [Compare full and delta traffic](online-observations.md#measurements) at the reader, including setup and TLS. Keep cloud-only tests separate from a public relay round trip. Repeat on a physical LAN and independently connected clients. Track CPU time, allocations, peak memory, payload and transport bytes, recovery time, image or state error, and editing and rebuild cost before changing defaults.

## Runtime data and binary cooking

This goal applies across phases. Each step needs a runnable source baseline
and a cooked candidate for the same workload before a default changes.
The [runtime contract](runtime-data.md) defines the evidence to collect.
Select a workload from the remaining JSON reads in Emberford and Alder
Reach.

1. **Establish the baseline.** Record startup, steady tick, allocation, memory and edit-to-replay costs. Freeze historical rule and trace bytes on both hosts. Separate per-tick history work from loading and diagnostics. The [Emberford history trial](runtime-data.md#emberford-history-trial) covers the original JSON byte stream and reusable storage.
2. **Cook a common product.** [Compound physics](../physics/compound/COOK.md) uses build-time rig tables. Exercise the portable reader without authoring or client directories. Verify the first contact, each subsequent event, historical saves, recovery and final state on Windows and Linux. Reject incompatible or corrupt products before activation. The earlier encounter, expedition and campaign formats had no remaining consumer and are gone.
3. **Cook the client separately.** Keep visual rig data, material mips and geometry outside the authority. Change a cosmetic input and then a shared input. Prove that the dependency report, recooked outputs, cache reuse and patch bytes agree. Rebuild from an empty cache and compare canonical bytes.
4. **Stream a real route.** [Cooked product loading](../formats/pack/README.md) resolves dependencies offline, coalesces verified batch reads and serves partial requests. Replay the same demand with ordinary asynchronous reads, uncompressed and compressed ranges, CPU and supported GPU decoding and DirectStorage. Measure validated data ready for use, transfer and residency, tail latency, camera motion and image differences. Inject late, cancelled and corrupt reads. Check deterministic activation and recovery.
5. **Decide by target.** Retain a portable path. Publish the comparison and a rollback procedure for each changed default. Admit new binary history versions separately from asset formats. Re-run the [agent trials](#coding-agent-acceptance) for differential edits, failure diagnosis and old replay reproduction.

### Procedural surface materials

- The [engine cook library](procedural-materials.md) generates repeatable tiles without a graphics device, including [bark and rock](procedural-materials.md#bark-and-rock). No player uses it in this revision.
- Before widening adoption, compare the full surface maps in a textured player under changing light. Check repetition and motion at mip transitions. Retain the original art until review supports a change.
- Add recipe import and incremental cache reuse only with versioned inputs, invalidation tests and rollback to the previous product. Track GPU generation separately if measured cook cost warrants it.

## Large world migration

Start with the [code audit](world-audit.md). Apply the
[coordinate, time and asset contracts](world-conventions.md) to new work.
Each step keeps the two games playable. A verified local limit stays in
force until the wider path meets its own acceptance checks.

1. **Freeze compatibility.** Keep old rule, save, replay, wire and cook fixtures. Replay the old inputs on both hosts. Compare every confirmed result, then exercise version rejection and recovery before changing a field.
2. **Introduce checked boundaries.** [Room placement](lantern-tor.md#place-a-room-in-the-world) uses typed positions, deltas and clock intervals. [Tests](../action/tests/world_anchor.rs) cover negative seams, opposite endpoints, translated contacts, rejected excursions and a local session crossing a global 32-bit tick boundary. [Placed expeditions](world-checkpoint.md) persist an Emberford anchor, a 64-bit world clock and the pauses in wildlife updates during a hunt. Replay verifies all consumed intervals. Keep the local simulation and session limits while wider deployment remains open.
3. **Connect authoring and rendering.** [Asset spaces](../tools/assets/SPACE.md) cover a rig round trip and a cook key change. Next, move geometry between GPU origins, test listener-relative sound and check per-pixel motion and occlusion during an edit, recook and undo.
4. **Extend the shared simulation.** [Path workers](navigation.md#route-a-group) replay a mid-search terrain change and compare up to 32 independent requests. [Regional expeditions](expedition-handoff.md) move a party between valley and encounter writers with verified replay, durable preparation and retry under one coordinator. Test physical LAN links, longer soaks, network subscriptions and visual streaming. Compare contacts, paths, AI, inventory, events and clocks against continuous play.
5. **Set supported limits.** Publish the tested radius, duration, worker counts, memory, latency and rendering error per workload. Recheck the four-player expedition and the 4–32 observer sweep. Increase one budget at a time. A larger coordinate range alone does not establish server capacity.

Use the [acceptance cases](world-audit.md#acceptance-cases) for positive and
negative controls. These checks complement the phase criteria. They leave
live networking, independent agent trials and broader formal proof gates open.

## Seven phases

| Phase | Playable experiment | Criteria for advancing, plus [agent trials](#coding-agent-acceptance) from Phase 2 |
| --- | --- | --- |
| 1 | Local 2D cooperative puzzle with an editable replay | Check [P0–P5](design.md#7-room-proof-obligations), compare against an independent implementation, and replace corrected history consistently. Keep [worker I/O evidence](io-history.md) separate from host observations. |
| 2 | 2D action with generation-based entity IDs, attacks, dodges, and AI | Reject stale IDs. Count at most one hit per attack, target, and window. Permuting storage and candidate enumeration must preserve canonical results. Compare [native Windows and Linux replays](hosting.md#acceptance-gates) with the checked subset. |
| 3 | 2D player host on Windows and dedicated server on Linux, two to four players | Demonstrate convergence under delay, loss, reordering, and reconnection. Exercise LAN and relay routes, host loss and checkpoint restart. Compare both modes with an offline replay. |
| 4 | One 3D room with capsule movement and a camera that moves from fixed to free | Preserve test cases for coordinate normalization, initial overlap, steps, corners, and simultaneous contacts. Keep all 2D replays passing. |
| 5 | Four players fighting one large enemy in 3D | Run a 30-minute session covering simultaneous attacks, dodges, rejoining, and defeat rewards. Match outcomes and rewards to the server record. |
| 6 | Gathering, construction, crafting, and saving across four chunks in a 2 × 2 layout | Interrupt and recover border crossings. Require zero loss or duplication under retries. Check sleep and wake semantics and move closed worlds between host platforms. |
| 7 | A streamed world with many simulated creatures | Test 4, 8, 16, then 32 simulated connections. Measure tick time, bandwidth, memory, and recovery time before setting capacity limits. |

Before introducing a new runtime or moving rules to a new target, apply the [language and runtime gates](languages.md). Record the evidence with the phase results.

At every phase boundary, record proof effort, rebuild time, runtime cost, and gaps in verification. Use those measurements to estimate the next phase.

Pause feature work if old logs break, a proven contract weakens, an input applies twice, or a state difference cannot be reproduced. Version any specification change and test migration.

## Coding agent acceptance

The [first Phase 2 sample](action.md) supports scripted combat, final HP goals, single-tick inspection, [replay comparison](action.md#compare-two-runs), [failure reduction, storage and replay](failures.md), [enemy wind-up edits with undo](windup.md) and [bounded automated playtests](playtest.md) through both the CLI and the [local MCP server](mcp.md) on Windows and Linux. [Round B](agent-trials/round-b/README.md) met the agent usability threshold for all three tasks after [Round A](agent-trials/README.md) fell short on repair. The new journal preserves completed diagnoses across process interruptions. One CLI baseline stopped before saving a diagnosis. [Native package checks](action-package.md) cover offline installation, the full run and tick 3 on clean Ubuntu Base and Windows Server Core filesystems. The [checked combat comparison](combat.md) covers stationary encounters on Windows and Linux in both profiles. [Portable save checks](saves.md) cover both transfer directions and all four debug and release pairings per direction. Durable world storage and host restart remain separate [hosting gates](hosting.md#acceptance-gates).

Apply the [development tool contract](design.md#development-tools-for-coding-agents) alongside the existing gameplay and platform requirements. Budget the Phase 2 CLI, scenario runner, reducer, data editing, local MCP adapter and evaluation runs together. Run development trials locally. Keep external model calls out of routine CI.

### Phase 2 trials

On clean Windows x64 and Linux x64 machines, run the packaged Rust action sample and inspect a tick without an editor or proof bootstrap. Require identical canonical traces across native builds. Compare the shared subset separately with the checked Linux reference under the [hosting gates](hosting.md#acceptance-gates). The Room explanation runs only on Linux x64 with the checked worker. For both combat tasks, verify the resulting artifacts on both native targets.

| Task given to the agent | Evidence required for acceptance |
| --- | --- |
| Explain the [two Room edits](design.md#a-stale-snapshot-changes-the-outcome) | Identify the first changed input, state and event after each edit. Explain why Toggle moves from tick 3 to 4, then both events disappear. Reproduce all three outcomes without patching gameplay. |
| Repair duplicate damage in [2D combat](design.md#combat-rules-to-establish-in-2d) | Reproduce a planted duplicate, isolate its first bad tick and reduce the case. Retain the original and replay the reduced failure before the fix. Add a regression and fix the implementation. Held-out cases must show one hit per attack, target and window and a legal hit in a later window. |
| Change an enemy's wind-up deliberately | Preview a data edit, record the version decision and check the intended timing shift against an unchanged control encounter. Replay the original while the edit is active. Reject a conflicting write and stale undo. Undo the edit, recover the original trace and replay the edited version by ID. |

Run deterministic checks for the action sample on both native platforms through the CLI and MCP. Require matching results and refusals for equivalent permissions. Check invalid schemas and empty goal sets as invalid requests, budget exhaustion without a violation as incomplete, and path escapes and unauthorized edits as refusals. Verify bounded pagination. Demonstrate a successful automated playtest and replay its inputs without the agent. Keep expected refusals distinct from failures of the test harness.

### Later phase trials

| Phase | Additional task and required evidence |
| --- | --- |
| 3 | Exercise two clients in each [host mode](hosting.md#acceptance-gates). Capture delay, duplication and reconnect. Reproduce a planted duplicate effect and locate the first incorrect confirmed event. After repair, check convergence and exactly one application of every expected effect. |
| 4 | Inspect a 3D contact at a selected tick. Capture camera, depth and collision overlays. Compare logical state exactly and images on recorded GPU configurations against predefined tolerances. |
| 5 | Explain a disputed hit using the attack window, animation sample and hit zone. Attach a bounded performance trace and check that instrumentation preserves the logical trace. |
| 6 | Inspect a region before and after interrupted recovery. Use persistent IDs and transaction records to show no loss or duplication across a chunk boundary. |
| 7 | Query a fixed active region and its deltas from a named revision as the world grows. Measure copied and returned bytes. Enforce declared region and output limits without copying the full world. |

### How to evaluate usability

1. Register one qualifying round before starting. For each task, choose one supported OS for agent attempts. Score that task once and repeat deterministic checks on every required target. Fix the starting revision, prompt, baseline, agent and model versions, permissions, machine, tool and evaluator builds, thresholds (including image tolerances and byte limits where applicable), time and cost budgets. Protect held-out cases and expected results from agent writes.
2. Run three independent attempts per task per workflow, including the baseline where available. Reset worktrees, agent sessions and tool state between attempts. Count every attempt, including timeouts. Allow required approvals. Count hints, human repairs, tampering and weakened checks as failures without replacement.
3. Require at least two unaided completions out of three with the new tools for each task. A developer must reproduce each accepted result from its artifacts. A false pass or skipped required check by the candidate tools in any attempt or deterministic test blocks advancement regardless of score.
4. Keep all rounds. After a failed gate, require a documented fix before a new qualifying round. Repeat affected tasks when commands or rules change. If infrastructure fails or a model becomes unavailable, record the interruption and register a full replacement round before restarting. Never select the best round after the fact.
5. Report completion counts, time to first playable run, first correct diagnosis and accepted result, tool calls and human interventions. Divide total cost including failures by accepted results. Mark unavailable baselines, missing measures and zero-success ratios explicitly. Limit baseline comparisons to observed differences in these runs.

## Phase 1 milestones

Advance when the evidence for each milestone is reproducible. Record actual build and test durations with their inputs. Carry any open obligations forward explicitly.

| Milestone | Work | Evidence to continue |
| --- | --- | --- |
| [Toolchain probes](probes.md) | Build the pinned toolchain in an isolated 64-bit environment. Check complete binaries for the bundled stream-copy example, a minimal move, and a pipe echo worker. | Keep verification verdicts, dependencies, axiom lists, and clean rebuild results. A false postcondition must fail. Document the trusted components required for I/O. |
| [Wall contact and pipes](contact.md) | Check build dependencies for leaks of Room types into the core. Establish initial validity and horizontal motion against one wall. Run 1,000 pipe exchanges with short reads and writes. | Each response must arrive while the input pipe remains open. If this fails, use finite file replay and defer live interaction. Re-estimate effort from proof time and rework. |
| [Paired movement](movement.md) | Cover the movement parts of P0–P2, both axes, contacts, board edges, corners, and both players. | Show that the optimized solver matches the specification. If blocked, prove and benchmark unit steps first. |
| [Room and codec](room.md) | Add devices and completion. Finish P2 and P3 and build a single-request worker. | Pass the [three replay fixtures](design.md#9-room-regression-tests), simultaneous occupancy tests, invalid-input cases, and both codec proofs. Reduce scope to one map if necessary. |
| [Replay and history](replay.md) | Address P4, batch replies, the P5 I/O invariant, and host history. | Pass successive edits at every supported depth in Room and the counter. Check the worker entry point and reject mutations that break partial transfers. |
| Viewer and acceptance | Measure performance, rebuild cleanly, and obtain an independent review. | Run 100,000 transitions, inject faults, repeat negative tests, and record which executable each proof covers. Report only results supported by evidence. |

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
