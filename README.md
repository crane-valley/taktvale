# Taktvale

Taktvale is a game engine research project focused on deterministic simulation for cooperative 3D action games and persistent worlds.

**[Play Bellback](docs/bellback-player.md)** on Windows or Linux. Control one of four fighters against a large opponent or [replay the encounter](docs/bellback.md). Edit attack timing and paths in JSON. Inspect a disputed hit and compare an instrumented run to ordinary playback. [Host a local party](docs/party.md) with separate client processes, rejoin and replay the saved session.

![A heavy strike at Reed Hollow](docs/bellback.png)

**[Explore Alder Reach](docs/alder-reach.md)** with the CLI or MCP. Edit the map and recipes, follow four border crossings and check every material transfer while a settlement grows.

**[Play Lantern Tor](docs/lantern-player.md)** on Windows or Linux. Run, jump and light three beacons on a floating island. Record your inputs as an [editable scene](docs/lantern-tor.md), replay it through the CLI or MCP, and inspect a contact from three cameras.

![A jump to the second light in Lantern Tor at tick 152](docs/lantern-tor.png)

The first experiment is a two-player puzzle in a single 2D room. Change an input from a few ticks ago, then compare the corrected run with a fresh replay. Every intermediate state and every event must agree, even after a second correction.

**[Play Moss Vault](docs/viewer.md)** in the Phase 1 Linux viewer. Guide both players, edit up to 12 provisional ticks, then replay the confirmed inputs. The [acceptance results](docs/viewer.md#recorded-run) cover the local experiment. The [worker I/O proof](docs/io-history.md) covers ordered replies and partial writes.

![Moss Vault](docs/moss-vault.png)

**[Run Crossfire](docs/action.md)** on Windows or Linux, or [install the native sample archive](docs/action-package.md). The first Phase 2 sample runs a six-tick 2D encounter and lets you inspect any tick or [compare two replays](docs/action.md#compare-two-runs) from the command line. [Save and resume an encounter](docs/saves.md) across Windows and Linux. [Reduce and replay a failure](docs/failures.md) to isolate a regression. [Edit the enemy's wind-up](docs/windup.md) and compare the original and edited runs before and after undo. [Find a schedule automatically](docs/playtest.md) and replay it without running the search again. [Connect an MCP client](docs/mcp.md) to use these tools locally.

Read the [agent acceptance results](docs/agent-trials/round-b/README.md) for the observed CLI and MCP workflows and remaining gaps.

- [Language and runtime decisions](docs/languages.md) assign engine, tooling, editor and GPU responsibilities.
- [Player hosting and dedicated servers](docs/hosting.md) describes Windows and Linux targets, network sessions and save recovery.
- [Development setup](docs/development.md) prepares the pinned toolchain.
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
