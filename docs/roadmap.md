# Taktvale development roadmap

Plan 0.5 · [Engine design](design.md) · [Overview](../README.md)

Start with a single-screen 2D puzzle to establish the transition and replay laws. Prototype portable rules before networking. Introduce player hosting, dedicated hosting and prediction while the world is still two-dimensional. This lets us isolate network failures before adding 3D geometry.

Make coding agents part of the development workflow from Phase 2. Gate each new capability on a [repeatable task](#coding-agent-acceptance) that a developer can verify independently.

**Current decision.** The [Phase 2 exit review](action-acceptance.md) supports starting Phase 3 with a bounded Rust session. The [offline session runner](session.md) tests input admission and replay. The [process lab](session-lab.md) checks prediction and recovery under simulated link faults in both host modes. The [local host recovery test](world-recovery.md) covers forced process termination around checkpoint publication. [Loopback TCP](loopback-join.md) checks version negotiation and rejoin across a planned host restart. The [acknowledgement tests](session-lab.md#acknowledgements-and-effect-captures) exercise lossy feedback and diagnose duplicate effects. Work on local 3D and world prototypes can proceed in parallel with outstanding acceptance checks. Keep the Phase 3 exit open for live LAN, authenticated platform identity, real relay routes, hardware budgets and independent agent trials. Keep agent-driven authoring, reproducible edits and replay as acceptance criteria through the 3D and persistent-world phases.

**Rendering.** The [native client](rendering.md) has two foliage and shading tiers, animated skies, directional and local lights and repeatable frame measurements. The [lighting room](bounce.md) tests one and two diffuse bounces, local visibility and recovery as the light and blocker move. The [screen test](optics.md) measures contact darkening, bloom, occlusion of a bright surface, variable shadow width, light shafts and HUD separation. The [mesh tour](mesh-streaming.md) checks detail residency, camera changes and recovery with missing pages. [Indexed pages](indexed-pages.md) share exact vertices across triangles and check their order against the original archives. The [scenery importer](scenery-import.md) partitions a user mesh, limits displacement and preserves cuts between independently loaded clusters. [Camera plans](cameras.md) let an agent frame replayed targets and check images from multiple viewpoints. The [character workshop](character-art.md) produces editable parts and tests the same poses in the game and in isolation. The [nested grids](bounce.md#near-and-distant-receivers) check small emitters, a receiver 27.5 m away and a 4 m handover. The [reflection test](reflections.md) tracks surfaces behind the camera, a shutter and a local light. [Lotus Crossing](lotus-crossing.md) checks moving objects in a planar reflection, streamed garden detail and complete route timing against the headless trajectory. Test longer camera routes, other hardware and transitions between streamed regions separately. Keep render budgets independent of game rules.

**Forest sample.** [Fir Creek](fir-creek.md) has its own cameras, stream, ground, lighting and camp. Build the [pinned forest library](forest-pack.md) explicitly. Use the [dedicated Windows player](direct-forest.md#dedicated-player) for editing and capture. Inspect a close-up, walk through the trees, edit a light and retake the same frame. Track frame time, memory, page arrivals and changes to the other worlds. Future checks include larger terrain, material streaming, low-memory devices and an independent artist review.

**Native authoring.** [Taktvale Studio](studio.md) uses the CLI as the primary path for editing, checking camera visibility and reporting a change with images. The optional GUI opens two traversal courses in the game renderer. It lets a developer or agent edit cameras, props, pickups and inputs, inspect a field diff, reproduce a missed jump and compare the exported trajectory with the CLI. The [native kit](play-kit.md) gives agents the same mission, camera plans, saves and command-line checks without building an editor. [Editable looks](looks.md) carry the lighting, wind, effects and vegetation sources with each new field report. Retake the original cameras after an edit and check the changed frames and undo. Keep larger worlds, combat authoring and independent task trials open.

**3D prototype.** [Lantern Tor](lantern-tor.md) exercises integer capsule motion, scripted traversal, tick inspection and first-difference reports on Windows and Linux. The [3D player](lantern-player.md) shares history with the 2D host and records editable routes. Camera, depth and contact captures match the predefined limits on two tested Vulkan adapters. Independent agent trials and a proof of the motion rules remain open.

**Persistent worlds.** [Alder Reach](alder-reach.md) checks gathering, crafting, building, transfers, deferred crossings and ordered retries across four chunks in memory. The [settlement host](settlement-storage.md) recovers after interrupted publication and delivery, and moves closed worlds between Windows and Linux. The [settlement player](alder-player.md) can record new plans, resume the same saves and render each step with streamed terrain and local lighting. Live replication and independent recovery trials remain open.

**Cooperative combat.** [Bellback](bellback.md) supports four seats, sampled attack paths, reconnecting participants, one award per contributor and contact inspection. The offline half-hour trace matches on both platforms. [Loopback parties](party.md) in both host modes match the offline result in accelerated tests. The [playable encounter](bellback-player.md) records and replays local controls, displays four connected seats and compares captures against turn histories. [Paced tests](party.md#four-seat-paced-sessions) preserve the same 108,000 turns and rewards with late completions on both hosts. Deadline stability, remote sessions and agent evaluation remain open.

**Weather and effects.** The [wind study](wind.md) tests one local velocity field for plants, fabric and hair. Reconstruct weapon wakes, guardian waves and accepted hits from the same input tape. The [GPU particles](particles.md) reconstruct flames, firebrands, smoke, steam and contact bursts from named JSON emitters. Check a one-line edit, restore it and compare the same frame in a recorded clip. Measure overdraw and transitions under load before expanding to persistent simulations, local collisions, programmable trails and additional light sources. Test independent authoring and diagnosis on unfamiliar effects.

**Vegetation authoring.** The [instanced plants](ridgewater-trail.md#shared-vegetation-measurements) share models across streamed tiles. [GPU ground cover](ground-cover.md) places grass and moss on terrain and static triangles. Check masks, replay a seed, replace a boulder with a local OBJ and inspect a moving camera without a window. Measure saturation and visual changes on longer camera paths. The [tree generator](trees.md) lets authors prune a named branch, restore the original profile and test growth, wind response and silhouette changes at detail boundaries. Evaluate distant volumetric foliage against the mesh tiers only after measuring coverage, memory, motion and transition error.

**Streamed wildlife.** [Ridgewater](ridgewater.md) advances only the union of active regions, checks sparse reads at four map extents and measures local snapshots for 4, 8, 16 and 32 simulated observers. The [playable trail](ridgewater-trail.md) streams terrain and vegetation, records solo paths and checks camera reports against the same moving herds on two platforms. [Herd storage](wildlife-storage.md) parks dormant animals on disk and restores them on a return journey. [Loopback observers](wildlife-observers.md) follow saved routes over separate sockets, request full views after a lost baseline and verify the resulting checkpoint. The [native field camera](ridgewater-camera.md) keeps each confirmed view, checks the observation against a fresh replay and turns selected moments into a D3D12 album with editable shots. Test remote transport, independent agent workflows and device limits separately.

**Survival expedition.** [Emberford](emberford.md) links four travelers, editable terrain, solid props, the wildlife clock, resource contention and a shared hunt in one local replay. Exercise completion, failure and incomplete runs through the CLI and MCP. Checkpoints travel between Windows and Linux. The [3D client](emberford-player.md) records manual play, resumes a prefix and produces illustrated reports without opening a window. [Lake court](bellback-stage.md) takes the same encounter to a standalone Windows renderer with event-relative cuts, GPU articulation and a contact report. [Photograph the whole expedition](bellback-stage.md#photograph-the-whole-expedition) from a journal, including the approach, delivery and early failures. [Capture a short clip](bellback-stage.md#capture-an-event-in-motion) around an action and check its frames against the journal on either host platform. [Extract and compare](bellback-stage.md#extract-and-compare-recorded-choices) a recorded decision, its shared consequences and the first change in each milestone. [Play the trip](bellback-stage.md#play-the-whole-expedition) with keyboard control or a guide, resume a stop and submit a delayed gather from one seat. [Take over a seat](bellback-stage.md#take-over-a-seat) in the court or [compare two input plans](bellback-stage.md#try-a-different-decision) at the same instant. [Connect the court](bellback-stage.md#connect-the-court) to a local player or dedicated host and mix live seats with event-relative input plans. [Local parties](emberford-party.md) synchronize the journey on player and dedicated hosts and replay gaps across process restarts. [Expedition directories](emberford-recovery.md) preserve confirmed turns across host process loss and export verified histories across host platforms. [Placed parties](placed-hosts.md) keep the world anchor and clock across reconnects, restarts and transfers of an exported checkpoint. Test machine failures, multi-machine routes and independent tasks separately.

## Client, content and server work

These tracks advance alongside the playable experiments. The
[product targets](engine-targets.md) apply throughout. Linux keeps the
dedicated server, formal verification, tooling and CI. Keep existing
research viewers available for comparisons.

| Track | Order of work | Evidence for the next decision |
| --- | --- | --- |
| [World conventions](world-conventions.md) | Preserve historical data, add checked world and time boundaries, then test asset conversion, per-view rendering and cross-partition handoff. | Compare translated replays and distant simultaneous views using the [migration gates](#large-world-migration). |
| [Windows renderer](windows-renderer.md) | Compare the dedicated forest player and the [three rendering paths](direct-forest.md) on more devices. Measure foliage shape, motion, mesh arrivals and high-percentile frame times. Test binding and memory, the render graph, shader and pipeline preparation, HDR and temporal history, GPU-driven drawing, optional upscalers, dense geometry and GI. | Keep GPU and CPU distributions, frame pacing, memory, build and startup costs, visual checks, agent workload and validation results. Retire the old path only after a documented migration decision. |
| [Virtual Assets](virtual-assets.md) | Local sources, UUID and dependency checks, verified cache, common and client cooks, verified range access, storage and decompression trials, then distribution format. | Change one source. Show exactly which products and byte ranges changed, which stayed cached and how corruption was contained. Compare physical storage, cold and warm cook time, peak memory and bytes transferred. |
| [Simulation](engine-targets.md#shared-simulation) | [Timber Crossing](timber-crossing.md) links [ground queries](navigation.md) to four seats, collision, creature motion and portable saves. Replay [recorded actions](timber-crossing.md#record-and-replay-a-take) across edits and host roles. Use the [Windows player](timber-crossing.md#play-and-photograph-a-take) to take over a seat and recapture the route. Test [independent local seats](timber-crossing.md#join-a-local-party) and resume from the host's last verified input. In the [Hearth variant](timber-crossing.md#keep-the-camp-warm), spend shared timber on fuel and check the last safe turn to restore heat. In [Cedar Run](timber-crossing.md#carry-timber-to-camp), coordinate two carriers and resume a delivery with the timber still in their hands. [Assign team tasks](timber-crossing.md#assign-jobs-and-generate-a-guide) in JSON and generate controller inputs for the same player and hosts. [Create a mission](timber-crossing.md#create-a-mission) from the kit, audit the four-seat guide or a saved prefix and locate losses that later recovery can hide. Separate common content, test world partition and check worker scheduling and recovery over longer sessions. | Four players fell a tree, block a path, force a reroute, build, save and resume on the other OS. Compare each decision and the final world with a continuous replay. |

An agent must be able to check dependency closure, reproduce a view,
inspect a render pass and its GPU time, and report the first gameplay
difference from the CLI. Use bounded versioned JSON, stable IDs and
nonzero failure exits. A GUI remains optional for these tasks.
The [selection policy](../AGENTS.md#technology-selection) applies to
each significant choice. Treat proposed thresholds and SDK versions
as test inputs until the corresponding checks have run.

## Large world migration

Start with the [code audit](world-audit.md). Apply the
[coordinate, time and asset contracts](world-conventions.md) to new work.
Each step keeps existing samples playable. A verified local limit stays in
force until the wider path meets its own acceptance checks.

1. **Freeze compatibility.** Keep old rule, save, replay, wire and cook fixtures. Replay the old inputs on both hosts. Compare every confirmed result, then exercise version rejection and recovery before changing a field.
2. **Introduce checked boundaries.** [Room placement](lantern-tor.md#place-a-room-in-the-world) uses typed positions, deltas and clock intervals. [Tests](../action/tests/world_anchor.rs) cover negative seams, opposite endpoints, translated contacts, rejected excursions and a local session crossing a global 32-bit tick boundary. [Placed expeditions](world-checkpoint.md) persist an Emberford anchor, a 64-bit world clock and the pauses in wildlife updates during a hunt. Replay verifies all consumed intervals. Keep the local simulation and session limits while cross-server transfers remain open.
3. **Connect authoring and rendering.** [Asset spaces](../tools/assets/SPACE.md) and [weapon tracks](../tools/strikes/README.md) cover a rig round trip, a cook key change and reversible edits to a contact. [Distant forest cameras](distant-views.md) check two simultaneous placements against isolated D3D12 renders with separate histories. Next, move geometry between GPU origins, test listener-relative sound and check per-pixel motion and occlusion during an edit, recook and undo.
4. **Extend the shared simulation.** [Timber Crossing ownership](crossing-ownership.md) moves two loaded carriers as a group, checks delayed and reordered collision pages, then retries and resumes across OSes. [Path workers](navigation.md#route-a-group) replay a mid-search terrain change and compare up to 32 independent requests. [Resident pages](crossing-storage.md) separate storage squares and observer queries under one local writer. Test visual streaming, network subscriptions and remote authority transfer. Compare contacts, paths, AI, inventory, events and clocks against continuous play.
5. **Set supported limits.** Publish the tested radius, duration, worker counts, memory, latency and rendering error per workload. Recheck the four-player expedition and the 4–32 observer sweep. Increase one budget at a time. A larger coordinate range alone does not establish server capacity.

Use the [acceptance cases](world-audit.md#acceptance-cases) for positive and
negative controls. These checks complement the phase criteria. They leave
live networking, independent agent trials and formal proof gates open.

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
