# Taktvale

Taktvale is a game engine research project focused on deterministic simulation for cooperative 3D action games and persistent worlds.

The first experiment is a two-player puzzle in a single 2D room. Change an input from a few ticks ago, then compare the corrected run with a fresh replay. Every intermediate state and every event must agree, even after a second correction.

**Phase 1 is in progress.** Room now runs one tick per request, including wall collisions, switch handoffs and completion. The Linux worker handles one request per process. Batch replay, host history and a viewer are still ahead.

- [Language and runtime decisions](docs/languages.md) assign engine, tooling, editor and GPU responsibilities.
- [Player hosting and dedicated servers](docs/hosting.md) describes Windows and Linux targets, network sessions and save recovery.
- [Development setup](docs/development.md) prepares the pinned toolchain.
- [Week 1 checks](docs/week1.md) reproduce the executable checks and explain their limits.
- [Week 2 checks](docs/week2.md) cover spawn validity, wall contact, dependency boundaries and 1,000 live exchanges per worker.
- [Weeks 3–5 checks](docs/movement.md) cover two-axis movement, wall contact and the paired input byte.
- [Weeks 6–8 checks](docs/room.md) cover Room rules, canonical bytes and the one-shot worker.
- [Engine design](docs/design.md) defines the simulation, multiplayer protocol, and verification goals. It includes a replay example where a stale snapshot changes the outcome of the game.
- [Development roadmap](docs/roadmap.md) sets out seven phases, the first twelve weeks of experiments, and the criteria for moving forward.
