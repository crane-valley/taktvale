# Taktvale

Taktvale is a game engine research project for cooperative action games and persistent worlds. A player and a coding agent can replay the same inputs, inspect a single tick and check what changed after an edit.

**[Edit a game on Windows](docs/game-editing.md)** · Change a mission in JSON and replay the first affected hit. For a headless edit on Linux, try the [shell example](docs/game-editing.md#check-a-change-on-linux).

With just the executable, run `taktvale --read-only project source emberford` or `taktvale --read-only project source alder-reach`. Keep the returned `request.observed` as the original, edit a copy and [check the result](docs/project-operations.md#verify-an-intended-change). The [MCP project tools](docs/project-operations.md#local-mcp) expose the same sources and limits.

**[Start a game in your own Rust crate](docs/external-consumer.md#start-a-game-in-your-own-crate)** · Copy the [smallest game](client/first/src/main.rs) with its window, input and shader build, and [replay your own inputs](docs/external-consumer.md#replay-your-own-inputs). The built-in project commands select the two games above. Recovery, packaging and MCP registration still belong to the host.

[Engine design](docs/design.md) · [Roadmap](docs/roadmap.md) · [Engine development](docs/development.md) · [MCP tools](docs/mcp.md)

## Try a sample

[![Four builders gather around a cooking fire below the windmill at the harvest fair](docs/screenshots/alder-reach.jpg)](docs/alder-player.md)

[Alder Reach](docs/alder-player.md) and [Emberford](docs/emberford-player.md) have a window on Windows. [Build a kit](docs/alder-player.md#make-a-kit) of Alder Reach for a folder with the player, an editable plan and its cameras. The other samples run headless through the CLI, [MCP](docs/mcp.md) and local hosts. [ADR 0005](docs/adr/0005-retire-old-renderers-and-samples.md) explains why.

| Sample | What you can try |
| --- | --- |
| [Emberford](docs/emberford.md) | Author a four-seat survival expedition in JSON. [Gather, craft, build a fire, defeat a guardian](docs/emberford-player.md) and return with one seal. [Host a party](docs/emberford-party.md), [recover a host](docs/emberford-recovery.md) or [join over a LAN or relay](docs/online-play.md). |
| [Bellback](docs/bellback.md) | Fight a large opponent with three companions or [host a loopback party](docs/party.md). Change a weapon path in JSON and explain a disputed hit. |
| [Ridgewater](docs/ridgewater.md) | Trace herds near moving players. Request one region, apply a delta and measure recovery after packet loss in a local simulation. |
| [Alder Reach](docs/alder-reach.md) | [Build a village](docs/alder-player.md) with four local builders, record a plan and replay it in the CLI or MCP. [Save and resume](docs/settlement-storage.md) across a chunk boundary. [Invite friends or race another builder](docs/online-play.md). |
| [Lantern Tor](docs/lantern-tor.md) | Run, jump and light three beacons on a floating island. Change an input and compare the route. |
| [Crossfire](docs/action.md) | [Install the native sample](docs/action-package.md), replay a six-tick encounter and [resume it on another platform](docs/saves.md). |

## Investigate a hit

With the [pinned Rust toolchain](docs/development.md), run these commands from the repository root.

```sh
cd action
cargo run --locked -- hunt inspect 86 --sample
cargo run --locked -- hunt inspect 87 --sample
```

The first fighter's heavy attack hits the crown for 42 damage on tick 86. The next sample belongs to the same attack window, so the same target cannot take damage again. An agent can inspect both steps with `taktvale_hunt_inspect`.

[Check movement separately](docs/bellback-collision.md). Replay a recorded approach with the compound obstacle, test clearance under a larger creature and compare contacts across world regions.

For a longer workflow, [find a failing schedule](docs/playtest.md), [reduce and replay it](docs/failures.md), [edit attack timing](docs/windup.md) and [compare the traces](docs/action.md#compare-two-runs). The [agent trials](docs/agent-trials/round-b/README.md) record the observed outcomes and remaining gaps.

## Engineering notes

Windows x64 is the client and player-host target. Windows and Linux x64
share the headless server. See the [target decisions](docs/engine-targets.md),
the [rendering layers](docs/adr/0002-rendering-layers.md) and
[Virtual Assets](docs/virtual-assets.md).
The [local asset CLI](tools/assets/README.md) verifies originals, fills a
cache for a chosen UUID and derives target-specific cook keys.

- [Language and runtime decisions](docs/languages.md) assign engine, tooling, editor and GPU responsibilities.
- [Player hosting and dedicated servers](docs/hosting.md) describes Windows and Linux targets, network sessions and save recovery.
- [Development setup](docs/development.md) prepares the pinned toolchain.
- [Build an external Rust client](docs/external-consumer.md) to check input, save and resume, drawing and sound through public crates.
- [Draw a textured, animated GLB](docs/animated-assets.md) with the public model reader and the rendering layers. Inspect a pose or check a fixed camera against a CPU reference.
- [Toolchain probes](docs/probes.md) reproduce the executable checks and explain their limits.
- [Contact and pipe checks](docs/contact.md) cover spawn validity, wall contact, dependency boundaries and 1,000 live exchanges per worker.
- [Movement checks](docs/movement.md) cover two-axis movement, wall contact and the paired input byte.
- [Room checks](docs/room.md) cover Room rules, canonical bytes and the original one-shot worker.
- [Replay and history](docs/replay.md) covers the replay law, streaming worker and confirmed events.
- [Checked combat comparison](docs/combat.md) compares each tick of the Rust arena on Windows and Linux with the Rattle model for stationary combat.
- [Multiplayer input replay](docs/session.md) lets you test delivery faults and replay the accepted commands offline.
- [Session lab](docs/session-lab.md) runs two to four players in native processes and checks local prediction, reconnects and event delivery under simulated link faults. [Audit the first incorrect effect](docs/session-lab.md#acknowledgements-and-effect-captures) from the CLI or MCP.
- [Host recovery](docs/world-recovery.md) saves each committed step and restarts a two-player sample under a fresh session generation. [Measure storage costs](docs/checkpoint-ring.md) for the default and fixed-size layouts.
- [TCP rejoin](docs/loopback-join.md) lets agents edit inputs on either side of a host restart and inspect the resulting per-tick trace.
- [Phase 2 exit review](docs/action-acceptance.md) records the evidence, limits and first multiplayer development steps.
- [Engine design](docs/design.md) defines the simulation, multiplayer protocol, and verification goals. It includes a replay example where a stale snapshot changes the outcome of the game.
- [Development roadmap](docs/roadmap.md) sets out seven phases, the Phase 1 milestones, and the criteria for moving forward.

## Contributing

Start with the [Linux and WSL setup](docs/development.md#prepare-a-fresh-environment) and [contribution guide](CONTRIBUTING.md). Sign off each contribution under the [Developer Certificate of Origin](CONTRIBUTING.md#developer-certificate-of-origin). See the [security policy](SECURITY.md) for private reporting and the limits of the verification process.

## License

Original Taktvale code, proofs, tests and documentation are licensed under the [Apache License 2.0](LICENSE). See [NOTICE](NOTICE), [third-party software](THIRD_PARTY_NOTICES.md) and [names and logos](TRADEMARKS.md).
