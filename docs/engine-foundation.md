# Reuse the engine across existing projects

[Engine design](design.md#engine-and-project-boundaries) · [Implementation order](roadmap.md#engine-foundation) · [Rendering layers](adr/0002-rendering-layers.md) · [Build checks](development.md#check-cargo-dependencies)

Keep the current games as independent consumers. Use [Emberford](emberford.md)
and [Alder Reach](alder-reach.md) to test whether one developer or agent can
explain an outcome, change data, verify the result and ship the affected
products. The expedition pauses a local clock during combat. The settlement
can commit a delivery before recording its acknowledgement. A common tool
has to preserve both meanings of progress.

This document sets migration and acceptance requirements. The current
commands and formats remain supported. Start with the [Cargo dependency check](#build-inputs-and-dependents).
Use the [offline build report](build-evidence.md) for observed inputs,
distribution checks and compatibility experiments. The [product comparison](product-boundaries.md)
covers bounded reads, two dedicated checks and the shared view. Use the
[project workflow](project-workflow.md) to repeat a change through
replay, recovery, package verification and undo on both projects.

## Build inputs and dependents

The repository has independent build roots. At
[`c1a4ce9`](https://github.com/crane-valley/taktvale/tree/c1a4ce988706c9c00df2c3dfbcf10b9fd4733fb1),
[Ridgewater's camera](../viewer/ridgewater/src/camera.rs) used Bellback's
journey, terrain, rig and wind. Changes to [Bellback](../viewer/bellback/Cargo.toml)
left Ridgewater's lock missing two local dependency edges and the encounter
and expedition packages. Building the parent viewer alone could not detect
this. The [lock check](../tools/check/src/locks.rs) resolves every registered
root when dependency inputs change, including consumers whose own manifests
were untouched. Keep a test that changes a transitive, platform-specific
build dependency and requires Cargo to reject the old consumer lock.

Keep distinct locks while measuring the cost of duplicate builds. A
[shared workspace](https://doc.rust-lang.org/cargo/reference/workspaces.html)
would change lock ownership and the location of build products. Measure
fresh and incremental builds, disk use, feature selection and affected
products before grouping roots.

**Available evidence.** The [product graph](../tools/check/src/bin/build-report/products.json)
adds generated data, shaders, proof staging, verification fixtures and
distribution files to local Cargo dependencies. Compare both revisions
and check the graph against a real [capture](build-evidence.md#check-actual-builds).
The [first measurements](build-evidence.md#review-observations) include
a deliberately broken packaging edge. Keep the report advisory.

For each target record the manifest, lock, target triple,
profile, features, flags, build and runtime dependencies, source inclusions,
generated tables, SDK and shader inputs, proof staging and packaged files.
Include the compiler, cooker and output identities. Check the list against
[compiler dependency files](https://doc.rust-lang.org/cargo/reference/build-cache.html#dep-info-files),
[build scripts](https://doc.rust-lang.org/cargo/reference/build-scripts.html#change-detection)
and observed reads on both systems. Review required and forbidden inputs.
For example, a change to [forest credits](forest-pack.md) can affect the
[kit](../viewer/examples/playkit/creek.rs) even though its source is Markdown.

Report affected consumers using both the old and new dependency graphs.
Include deleted and moved inputs. First run this report without suppressing
any checks. Test it on historical merges and remove an edge deliberately.
An unknown owner or a missed consumer keeps the existing checks in force.
Keep independent witnesses in the [proof staging list](../tools/check/src/main.rs)
and the [combat comparison](../tools/check/src/combat.rs). Check that the
witness ran, that its output agrees and that the negative controls fail.

## Compatibility and rollback

The [build script](../action/build.rs) currently includes tooling in the
source identity used for both [reproduction](../action/src/artifact.rs) and
[regional admission](../action/src/frontier/world/handoff/quorum/network.rs).
A tooling-only change can affect admission. The [save reader](../action/src/frontier/journal.rs)
uses a mission digest for a different purpose. Preserve those meanings.

| Record | Inputs and use |
| --- | --- |
| Build provenance | Reproduce source, resolved dependencies, toolchain, target, flags, generated inputs and binary. Classify every omission and deliberate extra input. |
| Portable profile | Identify ordered rules, fixed-point and scheduling contracts, and admitted common content. Map verified builds to reviewed profiles. A peer cannot authorize itself by supplying a digest. |
| Wire and storage | Version protocols, membership records, saves, traces and cooks separately. Admit only supported readers and routes. |
| Presentation | Identify view settings, client assets, converters and shaders. Invalidate the affected views and products independently. |

[Compare two party builds](build-evidence.md#compare-two-party-builds)
offline. The legacy source check misses some compiled files and includes
tooling outside the server. Compare the computed source predicate against
the observed receipts. A missing input, a different build environment or
insufficient evidence needs investigation. Recheck every target and route
before mapping approved releases to profiles. The
[rollback rehearsal](build-evidence.md#roll-back-on-disposable-copies)
covered local publication errors and cross-platform checkpoint exchange.
Live admission, membership records and saves retain their current checks.
Keep matching releases together while source identity still participates.
Use a changed rule, collision input, numerical convention or unsupported
protocol as a negative control. The proposed decision must reject it.
Never pin an obsolete identity to force acceptance. If a missing rule input
makes an old decision unsafe, restrict that group to verified matching
builds until the gap is resolved.

- For two acceptances, compare logical outputs, schedules and common bytes
  on both hosts.
- For an old acceptance and a new refusal, identify the missed input or
  regression before proceeding. Keep stable reasons for two refusals.
- For an old refusal and a new acceptance, run the pair offline on copies.
  Live traffic cannot demonstrate safety for a pairing the old system
  refused. A camera-only edit must preserve the portable profile.

Rehearse A → B → A on closed copies, on each host and in both OS directions.
Retain the verified A copy. Resume with B, advance, interrupt publication
and test recovery. A must accept B's selected prefix with identical results
or refuse before writing. For a refusal, demonstrate restoration and quantify
lost progress. A representation-only change must preserve all progress.
Never rewind a live voter log. Use [quorum recovery](region-quorum.md#recover-after-loss).

## Shared operations for agents

[Read-only project operations](project-operations.md) accept bounded inline
sources. The CLI and the opt-in `mcp --projects` session share the request
schema and replay loop. The adapters retain native rules, clocks, receipts
and digests. They never open a store. A verified export establishes the
recorded prefix only.
A [separate Rust client](external-consumer.md#replay-your-own-inputs) also
uses the same loop for its own input history. Public entry points are
limited to read-only replay. The built-in tools keep their fixed game IDs.
Keep the existing [expedition project](../viewer/bellback/src/project/source.rs)
and [settlement brief or plan](../viewer/alder-reach/src/project.rs).
A versioned project index may select installed rules, stable IDs, relative
source roots, recipes, supported targets and test inputs. Reject escaping
paths, cycles, duplicates, unknown requirements and oversized inputs.
A project cannot load arbitrary code or grant permissions.

Use one schema and implementation for the CLI and local MCP. The caller
selects a trusted directory locally. MCP accepts a preselected handle or
bounded data. Authorize the actual operation and target after dispatch.
Preserve [write approval](../action/src/main.rs). Specify bounds, side
effects, permissions and unsupported capabilities for each operation.
Return an explicit error when a headless server is asked to capture a view.

Include project revision, rule and content identities, status, resource use,
position kind, observed state, history and typed diagnostics. Use decimal
strings for integers beyond exact JSON client precision. Distinguish the
first verified difference from an unavailable prefix. Report the oldest
available boundary. Inspect immutable exports or closed copies without
opening a writable store or carrying out recovery.

The [reference client](../action/examples/trial_client.rs) supports both
catalogs. Keep [the discovery checks](../action/examples/trial_client/tests.rs)
for single and multiple pages, duplicate names,
stale cursors, cycles, truncated data and size limits. Preserve the existing
catalog, ordering, schemas and permissions for older clients. Offer
[paged discovery](https://modelcontextprotocol.io/specification/2025-11-25/server/utilities/pagination)
separately from [result paging](../action/src/mcp.rs). Repeat the
[wire and latency measurements](project-operations.md#measure-discovery)
before changing defaults.

## Recovery experiment

First use one comparison client on immutable exports. Introduce an event
offset, changed common input, missing receipt and invalid prefix. Require
the exact first affected or unavailable boundary. Then inject failures
into the existing writers on disposable copies.

| Project | What the client must distinguish |
| --- | --- |
| Emberford | A confirmed command prefix, mission, trace and local and world clocks. The [tape](../action/src/frontier/crew/store.rs) retains three command bytes of a four-byte turn. A matching prefix alone cannot establish who submitted it. Interrupt each publication step and check the selected prefix after reopening. |
| Alder Reach | Input cursor, durable revision, tip, receipt and delivery. The [delivery test](../action/src/camp/store/tests.rs) permits cursor 35 and revision 36 before acknowledgement. Preserve the single delivery. Apply only a valid acknowledgement under the original retention and conflict rules. |

A rejection requires proof of no durable changes. Report any partial commit
with its exact step. If the outcome is in doubt, stop the writer, withhold
success and downstream effects and reopen through the native recovery path
on a copy. Keep request attribution unknown when evidence has expired.
Never retry a whole request automatically after an uncertain result.

Compare the original and proposed control paths under the same fault schedule.
Include a broken retry strategy that the comparison must detect. Require
identical accepted commands, effects, receipts, clocks, state, history and
visible response. Keep a shared control loop only if it removes duplicated
work without game-specific branches. Otherwise retain the comparison and
the independent writers.

[The local recovery comparison](project-recovery.md) keeps the native
writers and shares [one controller](../action/src/project.rs) for lock
selection, interval checks, exact approval, progress on failure and
the final reread check. A separate MCP session admits a single host-approved
write attempt. The original inline catalogs have no access to these stores.
A matching selection after a lost reply cannot identify the caller.

## Remove dependencies and qualify the workflow

1. Keep bounded [directory reads](../formats/encounter-index/src/lib.rs)
   separate from [rule admission](../formats/encounter/src/lib.rs). Every playable
   path must still validate rules, dependencies and replay. Reject overlapping,
   truncated or stale ranges before publication.
2. Build the [settlement](../action/settlement/Cargo.toml) and
   [expedition](../action/expedition/Cargo.toml) checks independently.
   Retain hunt and wildlife for the expedition. Keep old CLI entry points.
   Build each dedicated product with unrelated sources and client assets
   absent. Follow the [target checks](engine-targets.md#check-the-build-boundary).
3. Keep the [view library](../viewer/presentation/src/lib.rs) independent
   of either player. Check rigs, projections, terrain and wildlife. Require
   Ridgewater's production graph to omit the Bellback player and unrelated
   encounter and expedition readers. Compare both players' state and images.
   Use [Fir Creek](forest-timing.md) for fixed-route streaming and rendering
   comparisons. Keep capped display, queued work and synchronous timings separate.
4. Run [the two projects](project-workflow.md#run-the-comparison) with
   `workflow kits` on Windows x64. Repeat the portable checks on Linux.
   Change a camera and an admitted rule input separately. Check the first
   affected event, dependent products, common bytes and display changes.
   Restore across a stage change or delivery, build clean kits and repeat
   after undo. Undo selects an older project revision without rewinding
   a live world.
5. Record engine files edited, artifacts invalidated, bytes recooked, build
   and startup cost, peak memory, time to the first correct diagnosis and
   time to replay. Require zero engine edits for supported data changes,
   zero new unrelated dependencies, zero unexplained differences and no
   successful result for a skipped or unsupported operation. Then use the
   [agent acceptance protocol](roadmap.md#how-to-evaluate-usability).
   The [two-project trials](agent-trials/projects/README.md) cover
   independent CLI users on Windows and reproduction on both hosts.
   Repeat affected tasks when the tools or rules change.

6. Play both installed games with [the shared player services](player-services.md).
   Change a binding and verify the same logical action with a keyboard or
   controller. Switch language and display mode, verify all focus policies
   and reopen the saved profile. Exercise reconnects and silent operation
   on real devices. Keep local settings outside the recorded world.

7. [Connect the two games](online-play.md) across OS and process boundaries.
   Compare direct and relayed cooperative expeditions at a checkpoint
   and on return. Reclaim a disconnected seat during play. Confirm all
   four builders see the same village and that a two-player race waits
   for both seats and preserves its winner after recovery. Unpack the
   dedicated server without any client assets. Record the network route
   and distinguish a private rehearsal from an external field test.

The [animated GLB reader and stage](animated-assets.md) now cover sampling
a clip, skinning and applying base colour. The external client checks
two independently constructed rigs, poses and fixed-camera output.
Keep clip selection and the playback clock in the caller. Evaluate a
shared animation controller when two projects can show a measurable
benefit. Continue to defer a universal save format, wholesale entity
system migration, dynamic plugins and a mandatory editor.
