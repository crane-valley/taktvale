# Large-world implementation audit

[Conventions](world-conventions.md) · [Roadmap](roadmap.md#large-world-migration)

Snapshot of `e624b6a` before expanding the world. **Aligned** means that
the named path implements the cited rule. **Local** means its correctness
or precision depends on the current domain. **Open** identifies a missing
contract or test. These are source findings backed by the checks below,
with no general proof of 3D simulation or claim of full-range play.

Since this snapshot the [wind probe](wind.md#probe-a-long-running-world)
has gained an integer clock and a world-space diagnostic. The finding
below describes the earlier behavior used to reproduce the issue.

[Room placement](lantern-tor.md#place-a-room-in-the-world) now connects
an absolute spawn and a continuous world tick interval to a version 1
scene. The [anchor tests](../action/tests/world_anchor.rs) check relative
motion near the limits and a separate combat pause. Two traversal scenes
retain their local cameras and artwork under a uniform shift. These checks
cover one room at a time.

[Placed expedition checkpoints](world-checkpoint.md) now preserve one
Emberford anchor and the input intervals before, during and after a hunt.
The four original input lanes replay on the same local clocks after a
restart. This covers a fixed placement and a paused valley.

[Regional transfers](expedition-handoff.md) now move the shared expedition
at a confirmed party boundary or a change of clock. A receiving process
replays the proposed checkpoint before one local coordinator publishes it.
The original anchor stays fixed. A [three-server experiment](region-quorum.md)
also moves that expedition between independent processes. Two votes
confirm each decision. Recovery preserves decisions that received both
votes before the coordinator stopped. An isolated owner cannot confirm new work alone.
[Automatic recovery](region-quorum.md#automatic-failover-and-rejoin)
can replace an unreachable owner through the surviving pair. Returning
voters replay the missed decisions and can receive the next crossing.
[Supervised servers](region-client.md) restart from the same voter
file. The client follows the owner and retries a pending input across
ownership claims. The first game decision after the supplied head
determines whether the retry can succeed. This covers process loss and
partition on one machine with fixed membership.
[Mutual TLS](region-transport.md) binds voters and input clients to
the cluster. Upgrading the local voter record preserves world history.
[Individual player grants](region-players.md) use the decision log to
move seats, restrict exports and disable input across owner changes.
[Certificate changes](region-certificates.md) fence partial inputs,
retain the world clock and keep voter trust under local operator control.
[Authenticated distribution](region-trust-distribution.md) carries the
operator's updates to running hosts. An expired confirmation blocks
regional exchanges without changing the decision log.
[Redundant publishers](region-trust-failover.md) let each host
switch automatically when two publishers agree on the same policy.
[Redundant managers](region-trust-authority.md) order voter key changes
through a separate quorum. A returning manager recovers missed decisions
without rolling back the game. [Partition recovery](region-partitions.md)
expires old managed approvals even when publishers remain reachable.
Regional voters resume from their last verified page after a second cut.
[Regional agreement](region-consensus.md) proves that the fixed-group
voting model preserves decisions and the common prefix of learned logs.
The storage and network implementations still need separate verification.
A separate [dynamic pool](region-membership.md) adds and retires game
servers without changing the world clock. [Reconfiguration](region-consensus.md#changing-voters)
covers majority intersection and agreement on learned values and derived
voter sets. Changing the trust managers and running across machines
remain open.

[Timber Crossing ownership](crossing-ownership.md) now checks five
residents, loads and collision support on a separate cell grid. Two
carriers change owner together under one writer. Tests delay a page,
reverse collection order, interrupt publication and retry.
[Resident pages](crossing-storage.md) add a separate storage grid,
partial reads and a shared commit point for the full group. Transfers
between independent authorities and long-running partitions remain open.

[Source conventions](../tools/assets/SPACE.md) now survive the asset
graph and affect cook keys. A bounded rig round trip tests transforms,
skinning and markers. [Weapon tracks](../tools/strikes/README.md)
use evaluated samples to generate replayable combat edits.

[Two Fir Creek views](distant-views.md) now cross different region
boundaries, change observer origins and compare isolated and paired
D3D12 captures. Each view retains a fixed GPU site and its own history.
Listener-relative sound, shared world resources and live transfers
across GPU origins remain open.

## Rules and storage

| Status | Evidence | Consequence |
| --- | --- | --- |
| Aligned | [Position and Space](../action/src/space3.rs) validate the signed region interval. `Position::new` uses Euclidean quotient and remainder and `world` widens before multiplying. `forbidden` rejects orthogonal distances ≥1536 before squaring. [Tests](../action/src/space3/tests.rs) cover negative and extreme coordinates, far boxes, contact ties and an independent unit walk. | Keep the bounded fast path. The tests do not establish arbitrary dot products, long travel or a general world-to-local adapter. |
| Local | [Lantern Tor](../action/src/room3.rs) uses `i64` scene coordinates, `Position` for feet, a one-meter component guard in `within` and at most 3600 inputs. [Motion](../action/src/space3.rs) subtracts 32 from vertical speed per falling step and limits it to −2048. | Preserve the game constants, `u32` tick, layout and trajectory bytes. This is an authored game rule. |
| Local | [Ridgewater](../action/src/wilds.rs) uses the same `[i32; 2]` alias for XZ units and region keys. Radius is 1–4096 **inclusive** on each side of region zero. Paths have at most 36000 steps of at most 512 units per axis. The [herd](../action/src/wilds/herd.rs) mixes a seed, animal ID and a `u32` phase. | The largest admitted interval per axis is [−262144, 262208) m. Distinguish keys from points before extending it. Preserve the local seed, phase and consumption order. |
| Local | [Emberford terrain](../action/src/frontier/land.rs) uses whole-meter XZ cells, centimeter heights and unit positions. `centre` sends half-meter ties toward positive infinity. [Distance](../action/src/frontier.rs) uses unsigned differences with saturating squares and sum. [Missions](../action/src/frontier/mission.rs) inherit the 36000-step limit. | Retain the established snap rule. Opposite corners can saturate the sum even in the permitted square. [Nearby site selection](../action/src/frontier/field.rs) filters by reach before ordering. Use wider exact distances for global ranking. Do not extend unchecked cell conversions beyond validated inputs. |
| Local | [Bellback](../action/src/hunt.rs) has `u32` starts, cooldowns and ticks. The [script](../action/src/hunt/data.rs) allows 108000 ticks. [Timber Crossing](../action/src/crossing/plan.rs) limits a mission to 4096. The [expedition clocks](design.md#a-combined-survival-mission) advance conditionally. | Treat each admitted session as a bounded timeline. Record pauses when relating it to a world tick. |
| Aligned | [Navigation](../action/src/navigation.rs) uses 8 × 8 one-meter cells per tile with Euclidean indexing. [Search](../action/src/navigation/search.rs) carries entity, generation, sequence, `u64` eligibility, work limits and ordered tick application. | Keep tiles distinct from coordinate regions. The 256-tile bound and deterministic search slices do not establish asynchronous streaming or arbitrary world capacity. |
| Local | [Alder Reach](../action/src/camp.rs) uses a `u64` clock capped at 10¹², four 256 × 256 chunks of `u16` cells and [per-issuer progress](../action/src/camp/order.rs) with `u32` generation and sequence. | Reuse its retry and recovery tests. Do not identify a settlement cell or a chunk with a 3D grid unit or region. |
| Aligned | [Emberford save](../action/src/frontier/journal.rs) v1 contains the mission and source digest, four lanes, `u32` tick, trace and state. `verify` replays all inputs. A [crew submission](../action/src/frontier/crew.rs) is two little-endian `u32` values and one command byte. [Arena wire](../action/src/wire/codec.rs) separates protocol and rules. | Keep the actual versions and byte order. A widened clock cannot be inserted into any of these records in place. |
| Open | The paths above do not provide a shared world epoch, cross-model handoff or independent replay of a durable assignment of all world data to owners. | Require a checked adapter, dependency identities, stale-handle tests and explicit failure or atomic transfer before larger sessions. |

## Authoring and clients

| Status | Evidence | Consequence |
| --- | --- | --- |
| Aligned | [3D math](../viewer/src/expedition/math.rs) and [Timber Crossing](../viewer/timber-crossing/src/session.rs) subtract integer points before converting to meters. [Trail](../viewer/src/expedition/wilds/land.rs) and [journey](../viewer/bellback/src/journey.rs) widen coordinate and origin before subtraction. | Retain these conversion points. Check bounds on the difference and attach the origin to each view. A correct subtraction alone cannot guarantee distant subpixel detail. |
| Local | [Studio](../viewer/src/expedition/studio/project.rs) checks a ±96 m range. [Numeric editing](../viewer/src/expedition/studio/editor.rs) and [dragging](../viewer/src/expedition/studio/input.rs) pass absolute positions through `f32`. | Single grid positions fit this range. Beyond 4096 m distinct neighbors can collapse. Preserve the integer anchor, edit local offsets in `f64` and test a no-op save before lifting the bound. |
| Local | [Trail](../viewer/src/expedition/wilds.rs), [expedition](../viewer/src/expedition/frontier.rs) and [journey](../viewer/bellback/src/journey.rs) derive presentation seconds from short ticks. The [wind probe](../viewer/src/expedition/wind.rs) accepts 36000000 ticks but passes `tick as f32 / 60.` to the [volume](../viewer/src/expedition/wind/field.rs). | Even 16777216 and 16777217 have the same binary32 input. Keep an integer time key and use bounded phase for continuous effects. This is a presentation precision issue. It does not change the saved expedition. |
| Local | The forest [pipeline](../rhi/d3d12/src/forest/pipeline.rs), [shadow clear](../rhi/d3d12/src/forest/shadow.rs) and [material upload](../rhi/d3d12/src/forest/scene/data.rs) use less-or-equal, clear 1, floating HDR color, BC3 sRGB base color, linear packed data and BC5 normals. [History](../viewer/src/expedition/gpu/woodland/history.wgsl) reprojects a previous view and wind. | Keep these settings as a measured baseline. [Single-view coverage](direct-forest.md#wind-history) leaves independent origins, full actor and particle motion, calibrated lights and distant views open. |
| Local | The [Blender bridge](../tools/art/atelier.py) converts axes and exports evaluated local triangle corners, normals and bend weights. The [forest reader](../viewer/examples/forest_pack/gltf.rs) reads pinned glTF primitives and restricted accessors. | These do not establish a general scene, pivot, skeleton or animation round trip. Keep [character meshes](character-art.md) separate from authority. |
| Open | The [asset description](../tools/assets/src/lib.rs) v1 exposes scale and vertical UV flip. The [cook key](../tools/assets/src/cook.rs) binds the import tool, inputs and dependency roles. | Add source-space metadata under a new version. Exercise general glTF/GLB, USD and DCC adapters, skin and collision, and selective recooking before advertising interchange. |
| Open | [Room audio](../viewer/src/audio.rs) maps events to tones. The client paths above do not demonstrate large-world listener-relative audio or simultaneous distant GI, shadows, reflections, vegetation and particles. | Test origin shifts with stationary emitters and multiple moving observers. Keep audio and graphics outside headless dependencies. |

## Reproduce the snapshot

Run these commands at the repository root with the pinned toolchain and
the locked dependencies installed. The test selection passed on Windows
x64 (167 library + 31 integration tests) and Linux x64 (169 + 31).
These are CPU checks. No new GPU or DCC measurement is implied.

```sh
cargo test --manifest-path action/Cargo.toml --locked --release --lib --test navigation --test wilds --test bellback --test crossing --test portable
cargo build --manifest-path action/Cargo.toml --locked --release --bin taktvale
```

Use that `taktvale` binary. Append `--sample` to each command below.
Compare the UTF-8 response lines including a single LF each, in order,
without a BOM. SHA-256 of each group matched on both hosts. These are
response fingerprints. For a mismatch inspect the first changed JSON
field and compare the actual state and trace separately.

| Commands after `taktvale` | SHA-256 |
| --- | --- |
| `room3 run` followed by `room3 inspect T` for T = 28, 134, 142, 152, 270, 305 | `bd01f99a981403205d61e9e0dbaa89c2cf86ba060233c4d1fed63b4b702abb2a` |
| `frontier run` | `d0fbdb82a16065c81158b66d6ef045ad45696553c1634ef55900f5fd3377a072` |
| `frontier inspect 963` | `000deaca0a93c96cd597a150cf5f87ac200898797de90a0aec183759ca6f83d6` |
| `wilds run` | `1c1839ae3e90d31e0dca6568d45bf0cac517dede0c56e1719bbcf9270b709eb6` |

Run `rustdoc --edition 2024 --test docs/world-audit.md` for independent
arithmetic checks. The example exercises the numbers used in the review,
outside the engine. Changing a model's bounds requires rechecking its own
implementation too.

```rust
let side = 64_i64 * 4096;
let limit = side << 31;
for (p, r, local) in [
    (-limit, i64::from(i32::MIN), 0),
    (-side - 1, -2, side - 1),
    (-1, -1, side - 1),
    (0, 0, 0),
    (side, 1, 0),
    (limit - 1, i64::from(i32::MAX), side - 1),
] {
    assert_eq!((p.div_euclid(side), p.rem_euclid(side)), (r, local));
    assert_eq!(r * side + local, p);
}
for p in [-limit - 1, limit] {
    assert!(i32::try_from(p.div_euclid(side)).is_err());
}

let span = i128::from(2 * limit - 1);
assert_eq!(128 - (3 * span.pow(2)).leading_zeros(), 102);
assert!(i64::try_from(3_i128 << 60).is_ok());
let width = (2 * 4096 + 1) * i128::from(side);
assert!(i64::try_from(2 * (width - 1).pow(2)).is_err());

let origin = 1_i64 << 24;
assert_eq!((origin + 1) as f32 - origin as f32, 0.0);
assert_eq!(((origin + 1) - origin) as f32 / 4096.0, 1.0 / 4096.0);
let seconds = |t: i64| t as f32 / 60.0;
assert_eq!(seconds(origin), seconds(origin + 1));
let start = u64::from(u32::MAX) - 1;
assert_eq!(start.checked_add(2), Some(1_u64 << 32));
assert!(u64::MAX.checked_add(1).is_none());
```

## Acceptance cases

The following gates are required before widening the corresponding
contracts. The snapshot checks above cover only part of this work.

1. **Compatibility.** Keep the exact old mission, dependencies, inputs,
   checkpoints and expected results. Replay every boundary on Windows and
   Linux. Compare ordered decisions, state, events and canonical bytes.
   Change a rule, dependency, version and length separately. Reject each
   incompatible record before applying inputs. Verify the original still
   loads. Resume just before and after a freeze and a handoff.
2. **Translation.** Run all 306 Lantern Tor inputs at the origin, across
   negative seams and near all eight corners with room for the swept
   extents. Translate the entire static layout, goals and return plane
   consistently. Undo only the known translation when comparing positions.
   Require identical contacts, support IDs, step decisions, pickup ticks and
   final relative state. Absolute layout and state hashes may change.
   Move one endpoint outside the domain and require atomic rejection.
3. **Time and ordering.** Start two ticks before 2³² and run through it.
   Pause one local clock, save, resume and check the exact phase and random
   draws. Repeat near `u64::MAX` and reject exhaustion. Test signed slow
   motion, reversals and repeated root-motion loops. Reverse worker order,
   delay one tile and change worker counts. Apply the same logical work.
   Reject stale results and compare confirmed paths and ownership.
4. **DCC and editing.** Place an asymmetric one-meter rig with an offset
   pivot, labeled left socket, mirrored instance, nonuniform scale, skinned
   joint, normal map, collision box and animated root beside a camera.
   Exercise each supported import and export pair. Compare bind and posed
   vertices, winding, tangent sign, camera target, socket and root path.
   Require identical cooked contact samples and a documented error budget
   for the visual transforms. Reject an unsupported shear or zero scale.
   Change only a source convention and verify affected cook keys. Undo and
   repeat at 4096 m plus one unit and near the world edge.
5. **Distant views.** Render the same near scene at two widely separated
   anchors. Move both viewers across different seams, hold still and
   change only origins. Require zero ideal velocity for stationary points,
   no cross-view history, audio pulse, particle reset or simulation change.
   Inspect shadow, GI and reflection boundaries, vegetation, cloth, hair,
   attack gusts and contacts. Seek one view and retain the other. Record
   per-view pixel drift, disocclusion, exposure, frame times and memory.
   Declare tolerances against repeated captures before judging the result.
6. **Ownership.** Play the [shared expedition](engine-targets.md#cross-platform-acceptance-scene)
   across different navigation, streaming and storage boundaries. Delay an
   upload, retry the crossing, stop each side around commit and resume on
   the other OS. Require one owner, one resource transfer and one confirmed
   event per accepted action. A missing visual page cannot alter a path.
   Report the first differing tick and stable ID through the CLI.
