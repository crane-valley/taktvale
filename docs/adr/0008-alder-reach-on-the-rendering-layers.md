---
status: accepted
date: 2026-12-31
---

# Draw Alder Reach with the rendering layers and delete the stage

## Context and problem statement

[ADR 0005](0005-retire-old-renderers-and-samples.md) kept one old renderer, the
`stage` for Direct3D 12, because Alder Reach and the external consumer drew
through it. Alder Reach also had its own window and frame pacing on winit. The
engine therefore had two ways to draw, two shader tools and two ways to open a
window, and a new game was told to use the ones that the only finished game did
not use. How does Alder Reach get to the [rendering layers](0002-rendering-layers.md)
and the [game client](0006-one-crate-to-start-a-game.md)?

## Decision drivers

- One way to draw and one way to start a game.
- The village looks as before.
- What a game needs and the layers lack shows up here and not in the next game.

## Considered options

1. Put the interface of the stage on top of the layers, as a scene renderer that
   any game can use.
2. Write the renderer of the village in the game, on the layers, and delete the
   stage.
3. Keep the stage for this one game.

## Decision outcome

Option 2.

- The [renderer](../../viewer/player/src/gpu.rs) belongs to the
  game: its shaders, materials, lamp, sun shadow and compute skinning. The engine
  has no scene and no materials.
- [One plan](../../viewer/player/src/gpu/plan.rs) names the passes
  of a frame. The layers place barriers and transient images. The game keeps
  what outlives a frame, such as the cached shadow of the lamp.
- `run`, `Client::frame` and `Screen` replace the window, the pacing and the
  recovery that the game had.
- The [external consumer](../../tests/consumer/src/render.rs) has a small
  renderer of its own, which is also the example for animated models.
- `stage`, its pipeline library on disk, `tools/forest-shaders` and winit are
  gone. `taktvale-d3d12` has no features and only the backend, in the same form
  as `taktvale-vulkan`.
- The backend takes the first adapter with Shader Model 6.0 and not the first
  that opens. That rule came from the stage.

Option 1 would carry the choices of one village into every game: its vertex
format, its light and its limits. Option 3 is what we had.

### Consequences

- Good, because a change of the contract, a backend or the client meets a whole
  game before a release.
- Good, because the game takes about half of the memory, and the lockfiles name
  142 external packages and not 239.
- Bad, because a second game with the same look has to copy the renderer. Find
  the common parts when there is one. [ADR 0009](0009-share-the-player-between-two-games.md)
  did, and the renderer moved out of the village.
- Bad, because the drivers alone keep compiled pipelines between two starts. The
  time of a first start with a new driver was not measured.
- Bad, because the picture tests of the stage on WARP went with it, for example
  for single faces of the lamp shadow. One test now compares a renderer that has
  drawn other scenes with a new one, and the album of Hearthstead is verified.
- Emberford had no window at this point. It got one with ADR 0009.

### Confirmation

- Six scenes of the old and the new player, with day, dusk and night, both
  quality levels and a gale, differ by 0.09 of 255 in the mean at most. Under
  0.8 % of the pixels differ by more than 4. Those we looked at are roof tiles
  that lie in one plane.
- On one PC with Windows 11 and a GeForce RTX 4070 Ti, private memory in play
  went from about 827 MB to 421 MB with about the same load of the processor.
- The device was removed three times in a real window, in play and in pause. The
  game went on each time.
- `cargo test --release --manifest-path viewer/alder-reach/Cargo.toml -- --ignored`
  draws the menus, the race and the comparison above on a real device.
- The external consumer compares its models with a reference from the processor.
