# Client and server targets

The targets below guide new work. Existing [experiments](roadmap.md)
keep their recorded scope. They establish individual behaviors and
measurements on named builds. Read [hosting](hosting.md) before
opening a session.

| Target | Required | Keep separate |
| --- | --- | --- |
| Windows x64 player | Input, graphics, audio, interpolation and a local prediction history | Authority lives behind the same command boundary as a remote server. |
| Windows x64 player host | Player plus the portable server, a local bounded queue and the same admission checks for all seats | GPU stalls and display cadence must never select a simulation result. |
| Windows and Linux x64 dedicated processes | The same Rust server, headless commands, common content, storage, transport and diagnostics | No graphics interface, GPU runtime, display, audio, editor, client assets or client SDK. |
| Linux research and automation | Rattle, AnTT, test oracles, cookers, CI and existing reference viewers | Separate from the dedicated artifact. A Linux player is outside the current product targets. |

## Shared simulation

Build from [action](../action/Cargo.toml) and the
[party entry point](emberford-party.md). Reuse one transition and
serialization path on all authority targets. The local player submits
commands. The renderer receives immutable snapshots and events through
a bounded channel. Dropping an obsolete picture never drops an accepted
command. Use backpressure and explicit recovery for simulation queues.
Keep a headless replay path that can run with the entire client directory
missing.

1. Cook bounded collision primitives and spatial bounds, navigation tiles
   and portals, animation samples used for judgments, root motion, AI
   parameters, resource sites and destruction rules for every server.
   Use [versioned product keys](virtual-assets.md). Record the common
   gameplay content identity and rule version when joining and saving.
   Block incompatible simulation content before accepting a command.
2. Publish meshes, material mips, render poses, shaders, sound waveforms
   and cosmetic effects separately. Sampling a lower detail mesh, changing
   shaders, turning off wind or skipping an animation cannot change reach,
   contact, a harvest, sound perception or available cover. Store audible
   gameplay events with the rules if AI needs them.
3. Use the [integer region convention](design.md#coordinates-and-contact)
   for gameplay. Derive a collision change and its affected navigation
   tiles from the same committed event. Enumerate tiles and portals by
   stable ID. Block newly obstructed edges immediately. Publish a rebuilt
   tile and its cross-border links under one revision. Reject stale path
   results and stale tile versions together.
4. Schedule by accepted positions, activity and conservative contact
   bounds. Record active regions, AI cadence and wake ticks. Keep combat
   and interacting regions at full rate. Apply the existing
   [catch-up and dormancy rules](design.md#chunk-scheduling) everywhere.
   GPU visibility and disk completion order have no authority.

### Deterministic path requests

The [ground query](navigation.md) exercises revision changes, fixed
slices and checkpoint replay on a single layer of square cells. Use
`taktvale-party route` to reproduce the tile-border detour.
[Timber Crossing](timber-crossing.md) connects these queries to a
walking creature, four recorded seats and changes to collision geometry.
[Accepted inputs](timber-crossing.md#record-and-replay-a-take) can
override individual seats. Verify the same inputs against edited plans
and recheck a suffix through a player host or dedicated loopback.

Give a request a stable sequence number, entity generation, start and
goal, navigation revision and eligible tick. Reserve a bounded number
of node expansions per logical tick. Visit edges in increasing stable
order. Use checked integer costs and break equal priorities by a
specified tuple such as estimated total cost, cost so far, tile and
polygon ID. Keep the first predecessor under the declared tie rule.
Specify endpoint snapping and portal rounding per navigation version.

Workers may prepare a slice early. At its application tick the authority
consumes the prescribed work in request order. If a worker is late,
compute that same slice locally or stall the logical tick and record
the missed wall deadline. Never substitute a different path because a
thread was slow. If the *logical* budget expires, keep the agent at
its last safe position and continue the frontier on the next tick.
Bound the frontier and lifetime. Emit a deterministic failure on
exhaustion, invalidation or an unreachable goal. Test each case.
Checkpoints must preserve pending requests and frontiers or replay
them from a recorded origin with exactly the same work quota.

## Cross-platform acceptance scene

Use a small fixed world and four recorded participants. Run one
continuous headless reference, then the Windows player host and both
dedicated targets. Record command IDs and canonical results per tick.

| Operation | Required observation |
| --- | --- |
| Fell a tree across a tile border | Exactly one harvest and one new solid. Count inventory, resource and destruction versions. |
| Send a creature through the crossing | Invalidate the old route, rebuild only affected tiles and take the same detour. Run again with equal cost routes, no route, reversed worker completion and missing work. |
| Build a shelter | Resolve conflicting claims in the same order and debit materials once. |
| Save during the change | Close and resume on the other OS in both directions. Repeat with a stale result and an interrupted write. Recover the same committed generation. |
| Finish and replay | Compare accepted commands, contacts, navigation versions, waypoints, AI decisions, resources, event order and canonical state. Show the first differing tick, field and stable IDs on a mismatch. |

Include long runs across region sleep and wake, with rendering omitted,
then with a congested render queue. Track tick p50, p95, p99, maximum,
missed deadlines, memory high water, queue depth, path latency in ticks
and save recovery time. Repeat with different thread counts and
supported CPUs. [Timber Crossing](timber-crossing.md#verification)
covers the small, single-threaded recording and cross-platform restores.
[Ownership cells](crossing-ownership.md) add collision page workers,
group transfers, process interruption and retry with the original inputs.
[Batched path queries](navigation.md#route-a-group) exercise concurrent
searches and a [mid-search edit](navigation.md#interrupt-an-active-route)
under the same worker budget. [Resident pages](crossing-storage.md)
separate the storage grid from ownership and local observer queries.
Test independent job completion times, visual streaming, paced long runs
and graphics contention separately. Local loopback tests cannot cover physical LAN, relay, host
invitation or cross-machine failures.

The [private room tests](online-play.md#verification) use Windows and
a Linux guest on the same host, distinct processes and an address on
the guest's private network. They cover direct connections and outbound
relay pairing, including a separate dedicated installation. Repeat the
same procedure across physical hosts and a public Internet route before
making claims about those networks.

## Check the build boundary

Use the pinned compiler on each native host. From the repository root,
inspect the resolved production and build dependencies and build the
dedicated entry point independently.

```sh
cargo tree --locked --manifest-path action/Cargo.toml --no-default-features --edges normal,build
cargo build --locked --release --manifest-path action/Cargo.toml --no-default-features --bin taktvale-party
```

Test narrower products independently. The [settlement and expedition
checks](product-boundaries.md) consume v1 documents without storage or
network services. Check their normal and build edges with
`bash tools/check.sh locks --frozen`. [Rebuild each](build-evidence.md#rebuild-from-measured-inputs)
without the other adapter or client files. Also rebuild Ridgewater without
Bellback and compare its recording and images. Development tools may use a
wider graph than the executable.

At revision `6964e26` the locked action trees inspected on Windows MSVC
and Linux GNU x64 excluded wgpu, winit and audio libraries. The
corresponding reference viewer depended on wgpu 26.0.1 and winit 0.30.13.
Inspect the installed binaries and exercise the server without graphics
drivers or client files before making an installation claim. Continue
to compare native outcomes to the checked reference only where its
[proof scope](room.md#limits) applies.
