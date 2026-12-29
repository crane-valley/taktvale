# Taktvale engine design

Design 0.8 · [Roadmap](roadmap.md) · [Overview](../README.md)

[Language and runtime decisions](languages.md) assign responsibility for the verified rules, native host, tools and presentation. The runtime gates apply before extending the research build to new targets.

Sections 1–4 cover the engine architecture. Sections 5–9 specify Room, the first 2D experiment. Player counts and performance numbers are research targets. Document versions are independent of save and protocol versions.

## 1. Goals and boundaries

**Make the engine reusable across the existing games.** Keep the sample set fixed. Use [Emberford and Alder Reach](engine-foundation.md) to show that the same agent can inspect, edit, replay, recover and package different projects. A supported data edit should require no engine source change. A camera edit must preserve the common product and confirmed history. Measure the affected builds, artifacts and first changed event for a rule edit.

**Coding agent usability is an engine goal from Phase 2.** A developer should be able to give an agent a failing replay or a proposed rule change and receive a reproducible explanation, a reviewable change when needed, and evidence of its effects. The developer must be able to repeat the checks locally without the agent. The [agent workflow gates](roadmap.md#coding-agent-acceptance) apply alongside gameplay, portability and performance requirements.

**Runtime data efficiency and binary cooking are engine goals.** Authors and agents edit small, versioned JSON files. A headless cook validates the dependency graph, resolves references and builds bounded binary tables and independently verifiable ranges. A player or server should be able to start, simulate and stream a cooked project without parsing its authoring documents. Measure the whole edit, build, play and replay cycle against the source path. Keep this goal independent of any storage API or compression format.

| Workload | First experiment | Scope |
| --- | --- | --- |
| Cooperative 3D action for two to four players | Simultaneous hits on one enemy, dodging, hit zones, and rejoining a fight | One arena. Synchronize the poses and actions needed to resolve combat. |
| Survival in a large persistent world | Crossing regions, building, transferring resources, waking dormant areas, and recovering after a crash | Start with one authoritative server. Transferring authority between servers is a separate research problem. |

```text
Client        input, prediction, interpolation, rendering, audio
     |        commands / authoritative snapshots / confirmed events
Server        admission, tick clock, ordering, interest management, storage
     |        validated batches / transition results
Engine core   time, identifiers, ordered events, replay
     +-- Rules     combat, inventory, crafting, quests
     +-- Space2D   tiles, axis-aligned boxes, 2D queries
     +-- Space3D   region-local poses, capsules, 3D queries
Proofs        independent witnesses for the specified rules and models
```

The local host plays both client and server roles in Phase 1. Phase 3 introduces [player hosting and dedicated servers](hosting.md) with one portable Rust server library. A player-hosted session has one authority even when the client and server share a process. The host validates commands before passing them to the core. Keep raw network packets and external build inputs outside the simulation. All phases assume an isolated research environment with trusted participants and inputs. Public deployment would require an independent assessment of toolchain soundness, security, and input handling.

### Engine and project boundaries

The following rules govern new work and incremental extraction. The [foundation acceptance cases](engine-foundation.md) identify where the current build still couples projects.

| Owner | Contract |
| --- | --- |
| Product entry point | Select compiled rules, trusted inputs and supported operations. A development tool can include several projects. A dedicated build should carry only the required rules and data. |
| Project adapter | Validate domain input and versions. Own the meaning of a turn, effect, checkpoint, receipt and recovery action. Declare genuine dependencies such as an expedition using a hunt. |
| Common engine code | Supply checked coordinates, clock intervals, stable ordering, bounded work and safe publication. Require matching semantics and tests in two consumers before extracting a service. Keep project names and UI policy out of it. |
| Cook and presentation | Resolve dependencies before play. Feed confirmed snapshots and explicitly marked prediction to the view. Keep D3D12 resource lifetimes and synchronization in the platform layer. |
| Development tools | Use one bounded operation and authorization contract from the CLI and local MCP. Keep the GUI optional and route player input through the same admission checks as remote input. |
| Verification | Maintain Rattle and AnTT witnesses, reference implementations, historical fixtures and expected results independently of the product code under test. |

Dependencies point from entry points through the selected project to shared services. A player must be able to reuse a view without linking another player's application. Introduce a package boundary only when a dependency check or a product build can demonstrate what it removes. The [product comparison](product-boundaries.md) measures dedicated replay checks and the shared CPU view used by Ridgewater and Bellback.

Separate build provenance, portable rule and content identity, wire and storage versions, and presentation identity. Keep the current admission checks authoritative through the [compatibility comparison](engine-foundation.md#compatibility-and-rollback). These design rules change no existing format or connection policy.

### Product targets and data ownership

Use a Windows x64 client with a thin Rust rendering hardware interface (RHI) over Direct3D 12. The current wgpu and Vulkan renderer remains the [comparison path](windows-renderer.md). The client can host the same authority as a headless Windows or Linux dedicated server. Only the dedicated server is a Linux product target. Retain Linux proof, development, CI and reference viewer paths.

The [shared simulation](engine-targets.md) owns collision, navigation, AI, resources and world progression. Presentation consumes immutable snapshots. Put gameplay shapes, navigation tiles and sampled motion in the common cook. Keep render geometry, textures, shaders and sound in client data. [Virtual Assets](virtual-assets.md) use stable UUIDs for logical references and BLAKE3-256 for new payload identities. Existing packs, external hashes, saves and replays keep their versioned contracts.

For [protected releases](release-updates.md), keep each frequently changed set of cooked products and its dependencies in a separate file. A signed catalog binds the current revision to the exact player, notices and authorized group seals. Reuse a verified group unchanged or seal its replacement with fresh randomness. Reconstruct and verify a new installation before switching the active build.

Compile [game text](game-localization.md) from shared and product-specific catalogs at build time. Keep message IDs and typed display parameters in the client until the frame is drawn. The same state can supply a different language to each player. A change to a translation rebuilds consumers of its catalog and leaves authoritative inputs unchanged.

Compile [integer plurals and grammatical gender](game-localization.md#count-and-grammatical-gender) alongside [decimal quantities and ordinal positions](game-localization.md#decimals-and-ordinals). Preserve the sign and visible precision of a displayed quantity. The language selects the numeric form and the translation supplies the wording, including any ordinal marker. The game supplies explicit grammatical gender. The optional dialogue layout accepts measured advances from the caller. Both Windows players and the agent preview paginate with that routine. The preview uses estimated columns and the players use the selected font. Keep the reader position, font choice and page cache local.

### Runtime data contract

The [binary cook](runtime-data.md) produces a portable common product and optional client products that name its identity. Resolve stable authoring IDs to checked, product-local numeric references at cook time. A saved command can outlive a build. Keep its versioned identity independent of table order, pointer width, compression and GPU layout. Apply the same distinction to the [clock and coordinate conventions](world-conventions.md).

Separate cold metadata, frequently accessed simulation fields and bulk payloads. Make invariant checks explicit at import, publication and load. The tick consumes already validated records. It does not resolve paths, traverse an asset graph or wait on presentation work. A storage completion makes bytes available. Only an agreed simulation boundary can activate new gameplay data. Preserve existing history encodings until a separately versioned path passes the [migration gates](roadmap.md#runtime-data-and-binary-cooking).

### Procedural materials

An offline [material generator](procedural-materials.md) takes an ordered recipe, seed and tile size. The engine owns periodic fields, bounded work and the derivation of colour, normals and surface properties. Projects own recipes, compression, artistic approval and the choice between generated and imported surfaces. Keep generator inputs in the cook dependency graph and identify the shipped material by its final bytes. Changing a surface invalidates dependent client products without introducing a simulation input or requiring a generator on the target.

### Shared schemas and serialization

Use one reviewed description of each logical record. Give each field a stable
number, a name, a meaning and an explicit representation for each supported
use. Editors keep readable JSON. The cook resolves references and prepares
data for bounded reads. Network peers exchange the agreed projection for
their protocol version. A record can support just one of these projections.
Keep transport, replication policy and authorization outside the codecs.

Start with [two fixed input bodies](wire-schema.md). Generate Rust types,
widths, operation tags and checked readers and writers from a common schema at
build time. The game adapters retain the meaning of a control, the authority
to submit it and checks on related fields. Preserve historical bytes and pin
the mapping with examples independent of the generator. Keep schema language,
record version, negotiated protocol and build identity separate.

Check [schema changes](wire-schema.md#check-a-schema-change) against the
published layouts and the target branch. Preserve each version in full
and reserve retired numbers and names within their scope. Test both
directions of a conversion with explicit presence, edits and replay.
Refuse a conversion that would silently drop a value. Keep the original
record available for recovery.

Use [borrowed, checked byte slices](wire-schema.md#checked-binary-io) for
the fixed fields and session envelopes. Validate counts against a protocol
limit and the available bytes before reserving memory. Resolve indices
against the supplied table. Return a complete fixed record or the occupied
prefix of a bounded buffer. Send it only after successful encoding. Keep
partial network transfers, deadlines and recovery with the stream owner.

For [cooked queries](cooked-ranges.md), pin the range directory separately.
Validate its complete layout, then borrow a verified page from resident
bytes or caller-owned scratch. Keep a partial answer out of admission.
Bind a client scene to the expected common file ID. A headless host can
verify and load the common file without loading the scene.

For replaceable observations, [project a bounded view per connection](observation-deltas.md).
Emberford and Alder Reach rank relevant actors around the requested seat.
Compare only visible fields against an acknowledged view. Reserve room for
a complete image when that reference expires. Keep trusted loopback observation separate from
[invited observation](online-observations.md). The latter uses a distinct
read-only certificate per viewpoint on the existing direct or relayed
room endpoint. A lost view cannot discard an accepted command or invent
a receipt.
Advance through the [serialization gates](roadmap.md#serialization-and-replication)
using the same two games.

### What the core can assume

For ruleset and spatial model revision `R`, the transition has the following shape.

```text
Step_R(config, S[t], orderedCommands[t]) -> (S[t+1], E[t])
```

The [host history](../host/history/src/lib.rs) takes state, input and event types. A ruleset adapter applies and validates each proposed batch before committing its trace. Each worker statically links one ruleset. Spatial dimensions, player counts, and record sizes belong to the ruleset. Only Room assumes two players, one input byte per tick and a 22-byte state. The Phase 1 history and both of its test rulesets use 32-bit ticks.

| Boundary | First implementation | Extension |
| --- | --- | --- |
| Timeline | Tick semantics, event order, save and restore, input correction | Each ruleset version supplies its types, encoding, and proofs. |
| Space | `space2/tiles` owns integer coordinates and X-then-Y motion. | `space3` defines its own poses, collision, and terrain rules. |
| Game | `games/room` owns the players, switch, and exit. | `rules/combat` models stationary encounters. Add `rules/inventory` later. |
| Host | `host/local` owns input editing, the child process, and display. | Split into `host/server` and `host/client`. Specify network traffic separately from local IPC. |

In Phase 1, run the same history and correction tests against a counter with no coordinates. Reject dependencies from shared host code to Room types. In Phase 4, run both 2D and 3D tests through the same history code. Revisit the boundary if that code needs dimension-specific branches.

### Development tools for coding agents

Phase 2 introduces one versioned Rust command API. Implement the headless CLI first and generate a [local Model Context Protocol (MCP) adapter](mcp.md) from the same definitions. Use the offline CLI as the primary authoring path. Produce local change reports and clean game captures without starting an editor. Keep the native [course editor](studio.md) optional at build time. It shares project validation and replay with the CLI. It accepts a revision-bound data proposal on explicit review. Keep general file access outside the MCP surface. Keep the CLI usable offline without an editor or model account. Bundle the supported operations, schemas, limits and examples with each build.

| Operation | Phase 2 contract |
| --- | --- |
| Validate and run | Validate a bounded text scenario with versioned content, initial state, named actions, tick limits and explicit goals. Compile it to canonical inputs. Support scripted playback and bounded automated play toward a goal. Record actual accepted inputs, external decisions and any random generator version, state and seed. |
| Inspect and compare | At source tick `t`, expose commands, `S[t]`, `S[t+1]` and `E[t]`. Find the first differing input, state field and ordered event separately, with expected and observed values and stable IDs. Distinguish a changed input from divergence under identical inputs. |
| Reproduce a failure | Keep the original case, rule and content versions, build identities and failure signature. Reduce the case while preserving the check, diagnostic code, field and actor roles. Recheck each candidate from a legal starting state. Save the smallest case found and the search limit. Rerun by artifact ID through a fixed command. |
| Edit and undo | Preview a typed change to project data. Bind the diff to the content hashes of the affected files and dependencies. Validate the complete change and recheck the base at atomic commit. Reject conflicts without partial effects. Record the actor, before and after hashes and inverse change. Undo checks the resulting revision before restoring the previous active version. |

Keep gameplay data in immutable versions. An edit creates a new content identity and moves the active reference. Undo moves that reference back. Retain both versions for replay. Follow the [version policy](languages.md#evidence-and-trust). For a deliberate rule change, run each version against its own expectations and review intentional differences explicitly. Identify the implementation, target and checks behind each claim. The [Room worker proof](io-history.md) covers only its stated contracts.

**Results.** Return versioned JSON with stable diagnostic codes, affected fields, limits reached and artifact IDs. Reject unsupported versions and unknown input fields. Bound input size, simulation and search work, artifact storage and response size. Page large results against a fixed revision and flag omissions. Keep timing and diagnostics outside logical equality. Use standard output only for results or MCP frames and send logs to standard error.

Report each goal as passed, failed, untested or budget exhausted. A playtest with no goals is invalid. Denied access, path escapes and revision conflicts are refusals with distinct diagnostic codes. A playtest passes only when every goal passes. A violation fails the run even if other goals were skipped. Otherwise, missing coverage or an exhausted search leaves the result incomplete. Map success, invalid request, refusal, failed check and incomplete run to distinct CLI exit codes. Return the same structured status, codes and logical data through MCP. Exclude transport IDs and timing from parity comparisons.

**Access.** Default to read-only project access. Require explicit authorization for the exact proposed write, including undo. Confine data reads, writes and artifacts to approved roots, reject traversal and link escapes, and treat replay strings as data. Expose no shell, arbitrary code execution or live state mutation through the adapter. Run agent source edits in an isolated worktree with protected evaluation inputs. Keep development interfaces out of distributed clients, player hosts and dedicated servers.

Extend the versioned API for each later [phase trial](roadmap.md#later-phase-trials). Apply the same access, result and resource rules. Restrict fault injection to isolated local test sessions. Record delivery schedules separately from accepted commands so developers can reproduce a network fault or replay the authoritative outcome independently.

## 2. What determinism covers

Successful runs should produce identical logical states and ordered events at every tick given the same rules, map and collision data, initial state, and accepted command stream. Network conditions can change which commands the server accepts. Replay consumes the accepted stream. If a later ruleset uses randomness, pin the generator version, state, and consumption order. Record external decisions as commands.

| Layer | Evidence to retain |
| --- | --- |
| Simulation | Proofs of refinement against a reference specification, invariant preservation, canonical serialization, and replay composition |
| I/O | A correspondence between accepted requests and completed replies, including the correct output prefix if a write stops early |
| Host and network | Admission decisions, prediction corrections, applied event records, and reconnect tests |
| Rendering, sound, and performance | Visual checks, duplicate playback tests, and measured latency distributions |

The [proof obligations](#7-room-proof-obligations) apply to Room. Each new spatial model or persistence rule needs its own claims and evidence.

## 3. Multiplayer timing and authority

### Combat rules to establish in 2D

From Phase 2, an entity reference is a pair of slot and generation. Increment the generation on release and retire slots at the generation limit. Keep simulation references separate from persistent IDs, connection IDs, and rendering handles.

Start with fixed-capacity arrays. Read a single snapshot, admit actions, move, collect hits, aggregate damage, then process deaths and rewards.

- Evaluate AI in entity ID order against the read-only snapshot.
- A dodge grants invulnerability over a half-open interval starting on its admission tick. Aggregate valid hits from actors alive at the start of the tick simultaneously. Mutual defeat is possible.
- Sort hit candidates by target ID, attack ID, and hit window. Apply each tuple once. Use a wide accumulator and clamp once at the end. Order deaths, rewards, and emitted events by stage and ID.
- Fail the entire tick if the candidate buffer fills beyond capacity. Silently truncating it would make outcomes depend on enumeration order. Worker count and render frequency must not affect results.

The [checked combat subset](combat.md) fixes both player positions and the enemy position. Its Rattle step specifies simultaneous contact and damage without a candidate buffer. The native arena still enumerates and sorts candidates. Compare both implementations at the tick boundary before extending the model to movement or slot reuse.

The [portable checkpoint](saves.md) captures a committed arena boundary. The rules library loads it directly. The bounded scenario runner also checks that the recorded prefix reaches exactly that state before it resumes. Restore attack start ticks, target generations, per-actor wind-up and dodge deadlines together. A display trace omits wind-up and cannot replace a save.

### Server input admission

In Phase 3, only the server advances authoritative state at 60 Hz. Before stepping tick `t`, close its inbox. The input key consists of session, server-assigned player ID, and target tick. Clients issue inputs for increasing ticks and may resend recent identical inputs. Use packet sequence numbers to observe duplicates. Reordering alone does not invalidate a future input.

Let `T` be the earliest open tick. Admit targets in `[T, T+12]`. Exclude expired inputs, old connection generations, and invalid actions. Identical retries collapse to one command. Missing inputs and conflicting values for a key at the deadline both yield neutral input. Sort by player ID and log accepted, missing, and conflicting inputs along with joins and departures.

### Clock alignment

Estimate the current server tick from tick numbers and send and receive times. In symmetric-delay tests with a one-way bound of `d` milliseconds, use `L = ceil(60d / 1000)`. Initially target `L + 2` ticks ahead. Fill startup and forward gaps with neutral inputs. A backward estimate must never assign a different action to an existing tick.

Once per second, adjust the lead within 2–8 ticks. Add one for late inputs or subtract one for inputs too far in the future. Re-estimate the clock if both occur. Measure lateness and input-to-display latency on hardware before tuning these values.

### Prediction and reconciliation

Send a full snapshot every three ticks. A client predicts its own movement, dodge displacement and remaining time, attack recovery, provisional stamina use, and reversible effects. Interpolate other players. Use the last confirmed doors and platforms. Disable player pushing for Phase 3.

Snapshot `S[k]` includes inputs through `k-1`. Discard earlier pending inputs and reapply only those from `k` onward. The server keeps resolved combat final. Clients wait for confirmation of hits, deaths, invulnerability outcomes, and rewards. Suppress movement during confirmed hit stun or death, and cancel invalidated effects. Keep interpolated poses out of gameplay decisions. The server replay proof excludes client predictions.

The provisional prediction cap is **24 ticks** beyond the latest confirmed state. At 160 ms round trip plus 20 ms of one-way jitter, the symmetric test gives `L = 6`. Allow six ticks for delivery, two for snapshot cadence, one for phase offset, eight for input lead, and one for the resulting state. That totals 18 ticks. The remaining six cover two missed snapshots. Greater loss and clock drift can exhaust the budget. Stop prediction and request a full state at the limit. Room's local edit window remains 12 ticks.

Check session, rules, map, and connection generation before accepting a newer snapshot. Deliver confirmed events on a separate numbered stream. Deduplicate them and request retransmission from the first gap. A snapshot does not acknowledge events. On reconnect, discard open inputs from the old generation and retain closed decisions. Fetch a snapshot and an event resume position for the same authoritative instant. Include rewards in state and suppress historical sounds.

### Network acceptance test

Run separate processes at round trips of 0, 80, and 160 ms with ±20 ms one-way jitter, 0%, 2%, and 5% loss, duplication, reordering, and a two-second disconnect.

1. While inputs are pending, compare reconciled poses with an independent implementation.
2. After recovery, stop inputs and freeze the test server at a common tick after the last target. Drain prediction and interpolation. Compare the local player's logical pose, recovery timers, and life state used for display with server state.
3. Compare applied event numbers, contents, and order against the server log for each connection generation. Inject repeated prediction, ignored hit stun, and missing events to verify that the tests fail.
4. Require zero confirmed state differences, duplicate event applications, and stale-generation inputs. Target resynchronization within two seconds of a stable connection. Record prediction errors, late input rates, and resynchronization frequency.

## 4. Moving to 3D and persistent worlds

### Coordinates and contact

Use a right-handed 3D world with +X right, +Y up and −Z forward for a neutral character or camera. One meter spans 4,096 integer units. A signed 32-bit region per axis spans 64 meters with a local component in `[0, 262144)`. Floor division maps −1 to region −1, local 262143. Reject overflow. An address that fits in storage can still exceed the range of a solver. Bound each operation, widen before arithmetic and check every narrowing conversion.

The [world conventions](world-conventions.md) govern new 3D interfaces. Keep confirmed positions and long-running clocks in integer units and 64-bit ticks. Give bounded simulations a fixed world anchor and a start tick. Preserve each existing ruleset's local arithmetic, clocks and data formats. Translate at a checked boundary. Split physics, navigation, visibility, storage and network interest according to their workloads.

Use double precision at editing and asset boundaries. Convert to single precision after subtracting a nearby origin for each view. A rendering origin change leaves the simulation, replay and saves untouched. The [implementation audit](world-audit.md) identifies local limits, portable evidence and gaps. The [migration gates](roadmap.md#large-world-migration) apply before increasing those limits.

The [Lantern Tor motion contract](lantern-tor.md#motion-contract) defines the first portable 3D experiment. Start with upright capsules against static boxes. Reject overlapping spawn poses. Break contact-time ties by stable collider ID. Version attack paths as per-tick integer data independent of skeletal interpolation. Specify contact rounding, separation distance, iteration limits, and the stopping rule before implementation. Prove 3D physics separately. Combat rules can be tested against recorded contact decisions while that work is pending.

### Persistence and recovery

Phase 6 assumes one authoritative server, one transactional boundary, and stable persistent IDs. Every entity belongs to exactly one chunk. Cross-border collision references are read-only. Defer transfers into unloaded chunks.

Give each move, resource transfer, and build operation an ID. Commit the source, destination, processed ID, result, and pending notification together before sending notifications. Recover from a consistent checkpoint and subsequent committed records. Test storage atomicity under faults as a separate assumption.

An operation ID combines persistent issuer ID, generation, and increasing sequence number. Process operations in order per issuer. Hold future numbers and reject conflicting payloads for the same number. Persist the active generation and highest committed number. Return cached results for the most recent 1,024 operations. Older or expired retries require resynchronization without reapplying the operation. Deduplicate notifications by the same ID. Inject failures immediately before commit, after commit, and after notification. Retry operations on both sides of the retention boundary.

### Chunk scheduling

| Mode | Rule |
| --- | --- |
| Active | Advance at 60 Hz. |
| Low | Every six ticks, run all six steps in order. Only isolated regions qualify. |
| Sleep | Apply explicit dormancy rules to systems such as time-based growth. Exclude combat. |
| Unloaded | Retain persistent state. Defer interactions until loading finishes. |

At the start of a tick, conservatively bound movement, attack reach, and unprocessed travel in neighboring chunks. Catch both regions up to the same instant before possible contact, promote both to Active, and resolve boundaries in stable region ID order. Disable Low when bounds are unavailable. Defer interactions with unloaded regions without partial updates. Log their resume ticks and all mode changes.

Sleep has its own semantics. Full-rate physics equivalence during sleep is outside the claim. Replicate each client's area of interest with periodic full recovery snapshots.

The [Ridgewater prototype](ridgewater.md) implements Active and Sleep with a one-region margin around each observer. Wildlife stays in its home region, reacts to neighboring players within eight meters and freezes during sleep. A replay rebuilds the schedule. The agent asks for one active region at two named times. The host sends each observer only its own sorted neighborhood and recovers from a lost baseline with a fresh snapshot. Keep this isolated from the durable settlement rules until ownership, movement across regions and storage recovery have joint tests.

At the end of Phase 2, measure bytes transferred, copy time, and validation cost per worker request. If one region exceeds budget, evaluate a resident worker with versioned checkpoints. A stateful worker needs a new deduplication contract and recovery proof before retries are safe.

### A combined survival mission

[Emberford](emberford.md) has one authoritative action clock and two local clocks. Entering a hunt freezes travel, resource cooldowns, exposure and the wildlife neighborhood. Keep the party's world coordinates while the hunt uses its local arena. The first defeat issues one shared seal and one reward per eligible contributor. Returning to the valley consumes no new input from the battle. Resolve competing uses of the same resource in seat order.

The author edits the mission as data. Local tools compile routes against the same collisions as the simulation, inspect a contact, compare first differences and reconstruct a prefix from actual controls. Separate the editable mission digest, input and event transcript, and boundary state digest. Store the controls for human and automated seats alike. [Local hosts](emberford-recovery.md) can commit each turn before sending it. Reopen the selected input prefix and replay all three clocks before accepting a matching guest. Keep connection ownership out of the journal. Check the state of sleeping wildlife, competing claims, seal, delivery and rewards on either side of interrupted transitions. Settlement receipts and expedition inputs use separate formats and share a local directory lock and publication primitives.

## 5. Phase 1 experiment

Room is a local, two-player puzzle on a single screen. Step onto a switch to open the exit. The viewer shows the board, input history, up to 12 provisional ticks, and differences after an edit. Support pause, single-step, input editing, and replay. Online play comes later.

Three outcomes define success.

1. Prove movement, contact, device behavior, serialization, and replay against one mathematical specification. Termination and panic freedom depend on the execution assumptions.
2. After successive edits within the last 12 unconfirmed ticks, match every state and event from a fresh independent replay. Changing display cadence must preserve the result for the same accepted inputs.
3. Run the interactive demo at 60 Hz on a documented machine. Measure performance and test I/O and host history management separately.

```text
Host     [input log | timeline | audio | renderer]
         -> request(map, S[t], inputs[t..n])
         <- [(S[t+1], E[t]), ..., (S[n], E[n-1])]
Worker   [framed I/O] -> [codec] -> [batch] -> [step]
                                                  |
                                     [motion] + [rules/room]
```

The proposed tree includes `core/{timeline,batch}`, `space2/tiles`, `formats/room_v1`, `games/room`, `bin/worker`, `host/`, `tests/vectors/`, and `toolchain.lock`. Separate implementation, specification, and proofs into `src/`, `specs/`, and `proofs/` within each verified module. Defer a public trait or scripting interface until a second game exercises the design.

Keep the computation pure and single-threaded. Exclude wall time, randomness, pointer values, floating point, foreign calls, and variable-size dynamic allocation. Measure stack use and check fixed-array feasibility early.

The host starts a worker with dedicated standard input and output pipes. Each request carries all its state so retries are independent of previous responses and elapsed time. Presentation never feeds back into simulation. Test reuse with another ruleset before generalizing. Rotation, rigid-body pushing, dynamic entity lifetimes, a generic entity component system, parallel execution, graphics verification, networking, and a full editor are outside Phase 1.

## 6. Room rules, version 1

| Property | Definition |
| --- | --- |
| Time | 60 ticks per second. State `S[t]` precedes input `I[t]`. The step returns `S[t+1]` and events `E[t]`. |
| Map | Immutable 16 × 12 cells of 16 pixels each. The origin is top left. Positive axes point right and down. |
| Terrain | 192 row-major bytes. Floor = 0, wall = 1, switch = 2, exit = 3. Exactly one switch and one exit. Treat the exterior as solid. |
| Bodies | Two fixed players A and B. Each occupies an 8 × 8 pixel box at its top-left position. They can overlap each other. |
| Spawn | A starts at (36, 36) px and B at (116, 36) px. Both centers must lie on floor and both bodies must be legal. Tick and both flags start at zero. |
| Coordinates | 256 units per pixel, signed 32-bit components. Width 65536, height 49152, body size D = 2048, tile size T = 4096. Legal x is 0–63488 and y is 0–47104 inclusive. |
| Input | One byte. Low nibble for A, high nibble for B. From least significant bit in each nibble, left, right, up, down. Opposites cancel. Each diagonal axis retains full speed. |
| State | A 32-bit unsigned tick, four coordinates in A.x, A.y, B.x, B.y order, then Boolean latch and clear flags. The session fixes the map and rules. |

### One tick

1. Let `MAX = 2^32 - 1`. At MAX return End without advancing. If clear is already true, increment only the tick and emit no events.
2. For each player, request −512, 0, or +512 units per axis. Resolve X first, then Y using the new X. On each axis take the longest prefix of one-unit steps for which every visited pose is legal. The path consists of two axis-aligned segments.
3. A legal box `[x,x+D) × [y,y+D)` stays inside the map and has no positive-area overlap with any wall. Flush contact is legal. Clamp the target to the map before division. The orthogonal span covers cells from `floor(p/T)` to `floor((p+D-1)/T)`, at most two cells. Check walls only when the leading edge enters a new row or column. For positive motion stop at the near wall face minus D. For negative motion stop at the far face in increasing coordinate order. Prove that the displacement is smaller than T and crosses at most one boundary.
4. A device is occupied when either center `(x+1024, y+1024)` falls in its cell, including its left and top edges. After both moves, flip the latch once on a false-to-true transition in aggregate switch occupancy. Emit `Toggle(newValue)`. A handoff that maintains occupancy does nothing.
5. If the updated latch is on and the exit is occupied, set clear and emit `Clear`. At most two events occur, always Toggle before Clear. Advance the tick. Both devices remain traversable and walls never change.

`Valid(M,S)` requires legal bodies and `clear == (latch && occupied(exit))`. Freezing the pose after completion preserves this invariant. At tick zero require the exact spawn state. Validity of a later snapshot alone establishes no history. Replay the inputs to establish reachability.

## 7. Room proof obligations

Define an independent reference function over integers and finite sequences. The specification must remain independent of the optimized implementation. See the [Phase 1 acceptance record](viewer.md#faults-and-proof-boundaries) and [worker I/O proof](io-history.md) for checked statements and their limits.

| ID | Goal | Key checks |
| --- | --- | --- |
| P0 | Bound coordinates, arithmetic, and indices. Prove loop termination. | Check ranges before addition. Cover both edges and the final cell. Use the remaining count as a decreasing measure. |
| P1 | Show that the fast axis solver equals the unit-step reference. | Distinguish contact from overlap. Prove the single-boundary lemma, first-wall safety, and maximal displacement. |
| P2 | Prove that Step equals the single-valued reference transition and preserves validity. | Compose X and Y. Cover simultaneous entry, switch handoff, same-tick completion, and frozen states. Include a witness requiring actual movement. |
| P3 | Prove both directions of the canonical codec for the same map and version. | For valid s, decoding its encoding returns s. For accepted bytes, encoding the decoded value returns the original bytes. Reject noncanonical forms. |
| P4 | Prove that splitting, restoring, and replaying a corrected suffix preserves the whole trace. | Induct on input length using P2 and P3. Include every intermediate state and the ordered events. |
| P5 | Relate every completed reply to an accepted request. Any partial write must be a correct prefix. | Maintain an I/O history invariant across short reads, short writes, EOF, and failures. Response deadlines and I/O termination remain separate. |

### Replay law

```text
Run(M, s, []) = (s, [])
Run(M, s, A) = (p, X)
Run(M, decode_M(encode_M(p)).value, B_corrected) = (q, Y)
----------------------------------------------------------
Run(M, s, A ++ B_corrected) = (q, X ++ Y)
```

Assume a valid starting state, identical map and version, a shared prefix A, and `length(A) + length(B_corrected) <= MAX - s.tick`. Each trace entry pairs the new state with events stamped at the source tick. Run accepts finite sequences. The worker takes batches of up to 16 and composes them using P4. An over-budget batch returns End without changing state. The law applies only within budget.

Claims about successful runs exclude process interruption, resource exhaustion, OS behavior, differences between the machine model and hardware, pixel or sound equality, and compatibility across rule versions.

## 8. Room transport and local history

### Wire format

Version byte 1 identifies format 1 and rules 1 together. Allocate a new pair number if either changes. Replay prior logs only with their original rules. Reject unsupported pairs on connection and log load. The session pins the map bytes. Exclude request IDs from logical replay comparisons.

Requests occupy 246 bytes and replies occupy 400 bytes. Encode fields explicitly in little-endian order without padding. Offsets below are inclusive.

| Bytes | Contents |
| --- | --- |
| Both 0–15 | Bytes 0–3 are ASCII `RD2D`. Byte 4 is version 1, byte 5 is kind (1 request, 2 reply), byte 6 is status, byte 7 is count N. Bytes 8–15 hold a 64-bit unsigned request ID echoed in the reply. |
| Request 16–207 | The 192 map bytes. Request status is zero and N ranges from 1 through 16. |
| Request 208–229 | State, 22 bytes. Tick uses four bytes, each of four coordinates uses four, and each flag uses one byte restricted to 0 or 1. |
| Request 230–245 | N input bytes followed by zeros to fill 16 bytes. |
| Success 16–399 | Status zero and the same N. Sixteen 24-byte slots, each containing the next state, a Toggle byte (0 absent, 1 off, 2 on), and a Clear byte (0 or 1). Zero all unused slots. |
| Error | Status 1 for invalid content or 2 for End. Count and the entire payload are zero. No partial success. |

The event tick is the starting tick plus the zero-based slot index. The state tick is one greater. Extend P3 to canonical request and reply records, including error replies.

- Validate request status, N, zero padding, every map constraint in section 6, spawn legality, state validity, and flag values. Return status 1 for violations. Then check `N <= MAX - tick`.
- Drop the connection for invalid magic, version or kind, or mid-frame EOF. EOF between frames is a clean shutdown. Consume a complete frame before reporting a content error. Loop on partial reads and writes. Stop on I/O error or a write with zero progress. Allow one outstanding request and one writer per endpoint.
- Assign increasing IDs, including a fresh ID for each retry. End the session before reuse. Check child generation, ID, count, consecutive ticks, states, event format, and pending input revision. The host tracks the child generation locally. Initial deadlines are five seconds at startup and 250 ms when warm.
- On timeout, mismatched ID, early termination, or corruption, close the old pipes, restart, and retry once with unchanged history. Pause on another failure. Hold all effects until acceptance. Never retry a logical error automatically.

A replay log contains four bytes of `RD2L`, a version byte, the full map, initial state, unsigned 32-bit input count, and exactly that many input bytes. Reject truncation, trailing bytes, and budget overflow. Enforce a separate host read limit. Replace edited bytes in place and preserve all other bits, even opposing inputs such as `0x03`. Keep toolchain metadata in a separate `replay.meta.json` file.

### Confirmation and correction

C is the next tick to execute. F is the first provisional tick. Maintain `0 <= F <= C <= MAX` and `C - F <= 12`. Avoid unsigned subtraction of 12 from either index. Retain up to 13 states from F through C and the inputs and events in `[F,C)`. At MAX permit correction and confirmation only.

1. Normal play confirms each single-tick reply immediately. Editing mode permits changes only to provisional ticks. Stop at 12 pending ticks until explicit confirmation. Open a separate replay session to revisit confirmed history.
2. For the earliest edit t, send `S[t]` and the corrected inputs in `[t,C)`. Validate the reply in temporary storage. Replace inputs, states from t+1 through C, and events in `[t,C)` atomically.
3. Freeze C and F while a request or retry is pending. Show a busy indicator and reject further inputs, edits, and confirmations without queuing them. If the retry fails, preserve the unapplied proposal and pause without side effects until the user resumes or discards it.
4. Only when F advances to F' may the host emit sounds and notifications in `[F,F')` in tick order. Deduplicate by session, tick, and kind. Provisional visuals can update immediately and must be reversible. Test duplicate playback within a session. External delivery across crashes has no exactly-once guarantee.

## 9. Room regression tests

### A stale snapshot changes the outcome

Place walls at (4,4) and (5,5), the switch at (3,2), and the exit at (6,2). Every other cell is floor. Both players keep a top-left y of 36 px. Append seven zero bytes to each five-byte sequence. Set C to 12 and F to 0.

| Run | First five inputs in hex | Events | Final x in pixels (A, B) | Clear |
| --- | --- | --- | --- | --- |
| Original | `12 12 12 12 12` | Toggle on at 3, Clear at 4 | 46, 106 | Yes |
| Edit tick 3 | `12 12 12 10 12` | Toggle on then Clear, both at 4 | 44, 106 | Yes |
| Then edit tick 4 | `12 12 12 10 10` | None | 42, 106 | No |

If the first edit leaves the old `S[4]` in history, the second edit starts with the switch already on and incorrectly clears the room. Keep all three fixtures and compare every state and event against a fresh run after each edit.

### Acceptance suite

- Enumerate the 16 wall patterns in a 2 × 2 block away from devices and spawns. For each axis offset a cell boundary or that boundary minus D by −513, −512, −511, −1, 0, 1, 511, 512, and 513. Test legal placements with all 16 directional inputs against the unit-step reference. Include all four board corners and positions unreachable from regular movement.
- Generate at least 100,000 transitions with a fixed seed. Split them evenly between ordinary trajectories and arbitrary valid states at tick 1 or later. Reject noninitial placements at tick zero. Compare every state byte and event with an independent integer implementation. Prove positive and negative witnesses separately.
- Exercise correction depths 1–12, repeated and reverse-order edits, refusal of confirmed edits, ticks 0–12 and MAX−12 through MAX, counts 0, 1, 12, 16, and 17, exact and exceeded budgets, splits, and recombination. Replay at 30, 60, and 144 Hz display rates.
- Split or cut frames at every byte boundary. Inject bad flags, unknown cells, duplicate devices, invalid bounds, stale IDs, restarts, and worker termination. Check for partial history updates and duplicate effects.
- Record CPU, kernel, power settings, and build revision on fixed hardware. After warm-up, run three trials of 10,000 requests per workload. Measure p50, p95, p99, and maximum latency from host send through validation and history replacement. For this two-player demo, target p99 at or below 2 ms for one tick and 8 ms for a 12-tick correction in every trial. Report startup and rendered frame times separately.
