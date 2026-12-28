# Player hosting and dedicated servers

A player should be able to invite friends, play and save a world on a normal Windows x64 gaming PC. The first networked experiment must also run headless on Linux x64. Both modes use one authoritative server library, the same rules implementation and the same save format. The current Phase 1 proof workstation is separate from this shipping target.

For a working room, follow [Direct and relayed play](online-play.md).
Emberford and Alder Reach use a separate host process. The same Windows
PC can run a client alongside that process. A dedicated Windows or Linux
host and an optional relay need only the server archive. The in-process
player host below remains a target for other adapters.

## Product boundary

Use one Windows x64 client and player host. A dedicated process runs on
Windows or Linux x64. Linux product builds contain only the headless
server. The existing Linux viewers are reference tools. Keep Linux CI,
tools and formal verification available independently of product builds.

Both dedicated targets need the [common simulation and its data](engine-targets.md).
Physics, collision, pathfinding, AI, game clocks, rules and persistence
must remain available with the client content directory absent. Exclude
graphics, display, input devices, audio and editor dependencies. Recheck
the target-specific Cargo dependency tree and the installed binary as
these systems grow.

## One server, two launch modes

```text
Windows player host                       Windows or Linux dedicated host
  client UI and renderer                    headless entry point
     | local commands and snapshots               |
  bounded loopback queue                          |
     +------------------+   +---------------------+
                        v   v
               Rust server library
       admission -> ordered log -> rules
               snapshots and events
                  world storage
                        |
              transport interface
                        |
          remote clients and relays
```

The player host runs the server on a dedicated thread with its own tick clock. The headless entry point links the same library without a renderer. Offline play can use the same loopback path with network admission disabled. A thread separates scheduling but shares the client's failure domain. On an unrecoverable server fault, fail the session, reject pending operations and recover the last durable generation. Do not continue from possibly damaged in-memory state. Test a saturated queue, renderer stall and client crash. If the host cannot meet the measured tick and recovery budgets, move the same server entry point into a supervised native child process with bounded local messages.

The client has no mutable handle to server state. Deliver local input through the same command validation, target ticks, rate limits, ordering and confirmation rules as remote input. The local path saves network delay. Test this advantage explicitly.

The first Windows package must work without a Linux subsystem, container, compiler, administrator access or separately installed editor runtime. Package native dependencies with the game. Keep OS integration in small adapters for file replacement, paths, process lifetime, sockets and platform services. Do not use a Linux pipe test as evidence of Windows support.

## Runtime decision

- Keep the Phase 1 Rattle worker and AnTT specifications as the checked reference on their supported research target. Preserve the [proof boundary](room.md#limits).
- Start a separate portable, safe Rust rules implementation in Phase 2. Use it as the common live candidate on **both** host types. Share a single production rules crate across targets. Keep the slow test oracle out of the shipping dependency graph. Do not fork gameplay by OS or maintain two live implementations selected by deployment type.
- For each covered rule, compare every canonical state and ordered event with the checked reference and the independent oracle. Require exact replay agreement for accepted inputs on every supported build. Keep tests for unsupported or malformed data. Disagreement blocks the affected release. Test equivalence does not grant the Rust executable a proof.
- If a checked native implementation becomes available for all required hosts, evaluate it against the same corpus and timing limits. Replacing the live implementation requires an explicit release decision. If formally verified execution on every host becomes a release requirement, block release until each target has its own evidence.

The [initial Rust targets](https://doc.rust-lang.org/rustc/platform-support.html) are `x86_64-pc-windows-msvc` and `x86_64-unknown-linux-gnu` with a pinned glibc build image. Use the generic x86-64 CPU baseline with SSE2. No mandatory AVX2, host-native compiler tuning or dependency on the machine used for the proofs. Pin one Rust compiler revision, both linker and SDK environments and the dependency graph per release. Add ARM or other targets only after native tests. Keep runtime feature dispatch behind parity tests.

The written versioned rules own semantics. Freeze Room v1 as a reference corpus. Extend the proof subset deliberately for high-impact invariants such as collision resolution and item conservation. Do not maintain three full game engines. Keep the slow oracle focused on small exhaustive cases and independent invariants. Outside the covered subset, check the production implementation against golden logs and properties. No new proof claim follows from either test.

The portable server owns bounded, fixed-width records and stable IDs. Use integer or fixed-point arithmetic with explicit rounding and overflow behavior, ordered iteration and a versioned seed and generator if randomness becomes necessary. Exclude platform math libraries and clock-derived state. Platform handles, native layout, wall-clock readings, container iteration order and GPU results stay outside the rules. Use deterministic tie breaks for parallel work. Version content, collision data, rules and persistence together in a compatibility manifest. Keep the wire version independent of the store or launcher.

## Join, leave and recover

1. The host opens an invite-only session and advertises protocol, content version and available seats. A replaceable platform adapter handles identity, invites, discovery and connection setup. Prototype two adapters in Phase 3, direct LAN and a real storefront relay. Check provider availability, quotas, privacy and fallback behavior before relying on either. Test relay-only sessions with inbound ports closed. An invite or lobby membership alone grants no simulation authority.
2. Admit an authenticated peer only after an exact protocol, rules and content compatibility check and a bounded join request. Assign a session-local player ID and a connection generation. Validate sizes and rates before allocation. Map provider identities to internal IDs outside the simulation. Keep SDK callbacks off the tick path.
3. Only the host commits world changes. For planned shutdown, stop admission, finish the last committed tick, save and close. On host loss or sleep, stop prediction at the configured cap, invalidate the session and reconnect through a fresh handshake. Lobby owner reassignment cannot transfer world ownership. Live host migration is deferred.
4. Resume from the latest durable checkpoint and committed log under a fresh session generation. Use a single writer and a per-world lock. Use a versioned little-endian format with bounded lengths and a checksum. Write a temporary file on the same volume, validate and flush it, close it, then publish with the platform's atomic replacement primitive. Flush directory metadata where supported. Keep at least two previous valid generations. On sharing violations or storage failure, preserve the last committed generation and report the failed save. A checksum detects accidental damage and confers no authority. Recover from interrupted writes and reject concurrent or incompatible writers. Preserve operation IDs across retries. Never derive an operation ID from a transport request ID.
5. World saves belong to the hosting player or dedicated server. Support an explicit, versioned export and import while the world is closed. Avoid case-sensitive filename identities, absolute paths and native struct dumps. Detect divergent save generations and require an explicit choice before overwriting either. Keep a backup before migration.

A player controls their machine and can modify its results. Keep player-owned progression local to that trust domain. Never import a player-owned world into an economy or ranking service, even after moving it to a dedicated host. Competitive rankings, tradable rewards or shared economies require an independently trusted authority. Relayed traffic and a verified reference implementation cannot make a player-controlled host trustworthy.

## Acceptance gates

| When | Required evidence |
| --- | --- |
| Phase 2, before networking | Build the same portable rules on native Windows x64 and Linux x64 in debug and release. Compare replay bytes with each other and the checked Linux reference. Exercise arithmetic overflow, invalid inputs and save round trips in both directions. Keep Linux-only proof and pipe dependencies out of the portable crate. |
| Phase 3, two to four players including the host | Run both launch modes. Verify that the Windows player host can invite, start, play, save, close and resume without a development environment. Test direct and relay-only routes, denied invites, interrupted joins, duplicate packets, stale generations, reconnects and forced host termination. Require no confirmed divergence or duplicate effects. |
| Before the 3D slice | On the minimum host PC, measure tick p50, p95, p99 and maximum, missed deadlines, frame time, memory, queue occupancy and upload bandwidth while playing and hosting. Repeat under CPU and GPU load, backgrounding and different display rates. Set capacity from the slower host. |
| Before persistent worlds | Interrupt every save stage and test disk full, locked files, non-ASCII paths, schema upgrades, previous-generation recovery and moving a closed world between hosts. Check item counts and committed transaction IDs after recovery. Keep activation and replication costs bounded by active regions. |

The [Phase 2 save checks](saves.md) exchange arena snapshots and scripted checkpoints across both native targets. They cover the portable representation and replay. The [world sample](world-recovery.md) exercises local checkpoint publication, locking and recovery after process loss. The [settlement checks](settlement-storage.md) cover interrupted crossings, transfers, local notification retries and closed-world exchange. The [fixed-size checkpoint comparison](checkpoint-ring.md) measures synchronous step cost in isolation. The [TCP fixture](loopback-join.md) reconnects local test clients after a planned restart. Verify the complete host and client lifecycle on separate machines. Run portable checks on native runners. Keep proof builds in Linux CI. A platform-specific fix must add a shared regression where possible. Document remaining platform differences at the adapter boundary.
