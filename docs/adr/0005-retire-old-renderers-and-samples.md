---
status: accepted
date: 2026-12-30
---

# Remove the old renderers, the surplus samples and the regional quorum

## Context and problem statement

The [rendering layers](0002-rendering-layers.md) draw a full game on Direct3D 12
and Vulkan. The repository still carried two older renderers for Direct3D 12
(`stage` and `forest`), a wgpu viewer with its own WGSL, players for eight
more samples, several cooked formats that only those players read, and a voting protocol for
region servers that no game started. Each engine change had to keep all of them
building. What do we keep?

## Decision drivers

- One way to draw, to cook and to host a game.
- A sample stays only if it shows something no other sample shows.
- Less code that handles network input and private keys.
- Old saves, builds and commands need no compatibility.

## Considered options

1. Delete everything that a kept game does not use, now.
2. Port each player to the rendering layers first, then delete the old renderers.
3. Keep the old code in the tree and take it out of CI.

## Decision outcome

Option 1. Porting a player costs more than writing the two that we want, and code
outside CI breaks without notice. The last revision with everything is `dad65e3`.

Removed:

- The wgpu viewer, its WGSL, the studio and the `forest` renderer with its
  shader translation, mesh codec and asset pack.
- The players for Fir Creek, Timber Crossing, Ridgewater, Bellback, Emberford,
  Lotus Crossing, Lantern Tor and Moss Vault.
- The rules of Timber Crossing with their commands and MCP tools.
- The encounter, expedition and campaign formats, their tools and the collision
  and weapon-track labs.
- The regional voting servers, their transport, the `regions` commands that set
  them up and the proved ballot rules in `rules/consensus`. One coordinator
  still hands a region from one server to another.

Kept:

- Two games. Emberford shows a session of four players, Alder Reach a world that
  persists. Emberford uses the rules of Bellback and Ridgewater, so those stay
  without a player.
- The [external consumer](../external-consumer.md) as the smallest client.
- `stage`, because Alder Reach and the external consumer still draw through it.
  Nothing new uses it. It goes when both have moved to the rendering layers.
- Asset, pack and release tools. No kept game uses the release tools yet, so
  their future is a separate decision.
- The proofs and the 2D demo they cover.

This changes [ADR 0001](0001-native-client-backends.md), which kept wgpu as the
reference path. The two native backends now check each other.

### Consequences

- Good, because about 200,000 lines, 12 Cargo roots and 70 external packages are
  gone, and with them a second TLS transport.
- Good, because a change to the rules or the renderer has two games to satisfy.
- Bad, because Emberford has no window until it is written on the rendering
  layers.
- Bad, because Windows online builds from before this change cannot join. The
  room identity covers the action sources, and they changed.
- Bad, because navigation and the release tools lost the game that exercised them.
  Their own tests remain.
- Bad, because `build-report isolate` rebuilt the Ridgewater player from its
  measured inputs alone. It now covers only the settlement and expedition crates.

A directory with region keys that `taktvale-party frontier regions provision` wrote is no
longer read by anything. Delete it by hand.

### Confirmation

- `taktvale-check locks` resolves every Cargo root, and the dependency policy
  still forbids wgpu, winit and audio crates in headless products.
- Alder Reach replays Hearthstead to the same state as at `dad65e3`.
- The removed subcommands fail as unknown input.
