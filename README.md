# Taktvale

Taktvale is a game engine research project focused on deterministic simulation for cooperative 3D action games and persistent worlds.

The first experiment is a two-player puzzle in a single 2D room. Change an input from a few ticks ago, then compare the corrected run with a fresh replay. Every intermediate state and every event must agree, even after a second correction.

**Taktvale is in the design stage.** Implementation, machine-checked proofs, and performance measurements are planned.

- [Engine design](docs/design.md) defines the simulation, multiplayer protocol, and verification goals. It includes a replay example where a stale snapshot changes the outcome of the game.
- [Development roadmap](docs/roadmap.md) sets out seven phases, the first twelve weeks of experiments, and the criteria for moving forward.
