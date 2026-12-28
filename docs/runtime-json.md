# Where players still read JSON

[Runtime contract](runtime-data.md) · [Cook Fir Creek](forest-cook.md) · [Build roots](engine-foundation.md)

Start with the work a player repeats when opening a project. Some
documents contain very little text but trigger expensive reconstruction.
Others are protocols with existing peers and saved histories. Changing
their encodings requires versioned readers and compatibility tests.

## Reproduce the inventory

The opening survey used [c1a4ce9](https://github.com/crane-valley/taktvale/tree/c1a4ce988706c9c00df2c3dfbcf10b9fd4733fb1).
Repeat these searches in the repository root. Follow the callers through
the player, kit, optional overrides and the host. Include embedded bytes,
data inside a binary envelope and files that have no JSON extension.

```sh
git grep -l -E 'serde_json::(from_(str|slice|reader|value)|Deserializer)|json::from_(str|slice|reader|value)|serde_json::de::' c1a4ce9 -- 'viewer/*.rs' 'action/*.rs' 'host/*.rs' 'rhi/*.rs' 'physics/*.rs' 'formats/*.rs' | grep -Ev '/(tests|examples)/|/(build|tests)\.rs$' | wc -l
rg -n 'serde_json::(from_|Deserializer|de::)|json::from_|use serde_json::' action viewer host rhi physics formats -g '*.rs'
rg -n 'include_(bytes|str)!.*json|\.json"|::(decode|read|load)\(' viewer action -g '*.rs'
rg -n 'launcher\(|include_(bytes|str)!|\.json' viewer/examples/playkit
```

The first pipeline found 107 candidate Rust files before manual
classification. It excluded examples, build
scripts and separate test directories but still included inline tests.
The table groups the paths by behavior. File counts do not measure
runtime work. Check CLI output separately from the files read to run
the game. A command that prints JSON can have a fully binary input.

## Static data and startup

| Consumer | Data and entry points | Current decision |
| --- | --- | --- |
| Fir Creek | [Scene and walk](../viewer/src/expedition/creek/scene.rs), [effects](../viewer/src/expedition/particles/recipe.rs), [TVF library](../viewer/src/forest_pack.rs), [site](../viewer/src/expedition/creek/site.rs) and [terrain](../viewer/src/expedition/creek/ground.rs) | First conversion. The measured compressed example has 7,256 B of scene text, 2,279 B of effects and 56,337 B of directory. Terrain, vegetation, collision obstacles and moss sampling dominate its CPU preparation. [Binary path and results](forest-cook.md). |
| Shared action inputs | [Hunt definition](../action/src/hunt/data.rs), [mission](../action/src/frontier/mission.rs), [campaign](../action/src/frontier/campaign.rs) and [outline](../action/src/frontier/campaign/outline.rs) | Some readers parse both typed data and a JSON tree to enforce shape. Keep that work in the authoring path when using [cooked encounters](../formats/encounter/README.md), [journeys](../formats/expedition/README.md) and [campaigns](../formats/expedition/CAMPAIGN.md). Check the selected play or host command before counting a source read. |
| Bellback and Emberford | [Scene](../viewer/bellback/src/scene.rs), [project and cues](../viewer/bellback/src/project/source.rs), [road](../viewer/bellback/src/road/files.rs) and [portable presentation](../viewer/bellback/src/road/game.rs) | [TVVIEW01](cooked-views.md) moves the camera list, lighting, motion, landmarks and presentation settings into an independently verified product. The cooked Bellback and expedition launchers use it. A portable game can carry either representation. Editable kits, unqualified defaults, authored projects, clip requests and receipts retain JSON. [Startup counters](replay-startup.md) separate view loading from replay and first-frame preparation. |
| Alder Reach and the settlement host | [Project](../viewer/alder-reach/src/project.rs) reads a brief or [plan and map](../action/src/camp.rs). [Settlement storage](../action/src/camp/store/codec.rs) also decodes JSON inside an envelope. | [TVPLAN01](cooked-ranges.md) is an optional map and plan for headless replay and selected reads. The player and storage retain their source paths. Compare planning, reconstructing progress and launching the view. A previously committed delivery must survive a representation change. Leave the live journal independently versioned. |
| Timber Crossing | [Mission](../action/src/crossing/plan.rs), [scene](../viewer/timber-crossing/src/scene.rs), [acting](../viewer/timber-crossing/src/acting.rs) and [world](../viewer/timber-crossing/src/world.rs) | The example plan and scene are 1,320 B and 567 B. Profile a long [take](../action/src/crossing/replay/take.rs) and restoration separately before optimizing small defaults. Separate the shared inputs from camera and performance cues. |
| Ridgewater, Lantern Tor and Lotus Crossing | [Wilds](../action/src/wilds.rs), [camera](../viewer/ridgewater/src/camera.rs), [session](../viewer/ridgewater/src/session.rs), the [built-in room](../viewer/src/expedition/lotus.rs) and [Room reader](../action/src/room3.rs) | Measure generation and placement alongside parsing. Preserve the same anchored movement, contacts and session timeline. |
| Shared view inputs | [Lighting flags](../viewer/src/expedition/lighting.rs), [look files](../viewer/src/expedition/look/files.rs), [tree](../viewer/src/expedition/forest/trees.rs), [cover](../viewer/src/expedition/cover.rs), [wind](../viewer/src/expedition/wind/field.rs) and [particles](../viewer/src/expedition/particles/recipe.rs) | Profiles can be lazy process defaults or user overrides. Built-in wind presets use typed values. A custom wind file is JSON. Protect overrides and capture identity. The cooked forest supplies its own effects. Its native [device creation](../viewer/src/expedition/gpu/woodland/direct.rs) still reads an embedded [shader manifest](../rhi/d3d12/src/forest.rs) to check source identity. Shader code itself is precompiled. |
| Compound physics | [Source decoder](../physics/compound/src/lib.rs) and [embedded tables](../physics/compound/COOK.md) | The authoring decoder remains available. The embedded rigs already use a binary cook. Check the actual entry point before classifying a JSON symbol as a runtime cost. |

The [Moss Vault viewer](../viewer/src/main.rs) emits JSON diagnostics.
Its [room worker](../host/room/src/lib.rs) exchanges fixed-size records.
The [mesh importer](../viewer/src/expedition/stream/import.rs) consumes a
JSON plan when building a mesh. Neither case alone establishes a JSON
load on a rendered frame.

## Different compatibility constraints

- [Quorum messages](../action/src/frontier/world/handoff/quorum/network.rs)
  and [replica storage](../action/src/frontier/world/handoff/quorum/replica.rs)
  perform live serialization and decoding. Measure messages per step,
  CPU, bytes, durable writes and recovery together. A future binary
  transport needs a protocol version and a mixed-peer decision.
- [Expedition crew recordings](../action/src/frontier/crew/recording.rs),
  [Timber ownership](../action/src/crossing/ownership/store.rs),
  [sleep indices](../action/src/wilds/sleep.rs) and [Wilds recording
  headers](../action/src/wilds/network/record.rs) mix structured metadata
  and changing progress. A [passage lobby](../viewer/bellback/src/road/game/passage/boarding.rs)
  also reads its own rendezvous file. These readers need recovery tests
  independent of a static scene cook.
- [World checkpoints](../action/src/frontier/world/record.rs),
  [frontier saves](../action/src/frontier/journal.rs),
  [Timber replay](../action/src/crossing/replay.rs) and ownership records
  represent progress. Keep old inputs readable and compare every resumed
  boundary. History hashing can serialize on each tick. [Measure it
  separately](runtime-data.md#emberford-history-trial) from deserialization.
- [Display settings](../viewer/src/expedition/creek/display.rs), capture
  reports, [shot plans](../viewer/src/expedition/director.rs), [workspace
  descriptors](../viewer/src/expedition/studio/project.rs), CLI and MCP requests stay
  editable. The measured forest display file is 32 B. The installer
  verifies `kit.json`. The cooked shortcuts pass the expected manifest
  hash directly. Reports and retakes can still use JSON snapshots.

These are source and local kit observations. The [forest comparison](forest-cook.md#results)
measures a startup improvement. [Bellback and Emberford](cooked-views.md#observations)
show a faster view load with no clear improvement once the trip is replayed.
Rerank other candidates after measuring representative worlds and save sizes.
