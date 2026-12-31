---
status: accepted
date: 2026-12-31
---

# Share the player between Alder Reach and Emberford

## Context and problem statement

[ADR 0008](0008-alder-reach-on-the-rendering-layers.md) put the renderer of the
village into the game and left one question open: a second game with the same look
has to copy it. Emberford is that game. It needs a window, a menu, sound and a
renderer with the same light, characters and materials. Where do they live, and
who may depend on them?

## Decision drivers

- One place to fix the window, the menu and the renderer of the kept games.
- The engine still has no scene, no materials and no words
  ([ADR 0002](0002-rendering-layers.md), [ADR 0004](0004-player-settings-layers.md)).
- A game with another look pays nothing for this one.
- The valley of Emberford is long, and the village stands still.

## Considered options

1. Copy the renderer of Alder Reach into Emberford.
2. Move the renderer, the menu and the loop into a crate beside the games.
3. Make a scene renderer in the engine that both games use.

## Decision outcome

Option 2, the crate `taktvale-player` in [`viewer/player`](../../viewer/player).

- It holds what the two games do alike: the loop on the
  [game client](0006-one-crate-to-start-a-game.md), the menu with its settings
  file, the camera, the HUD, the shaders, the lamps and their shadows, the shapes
  of plants and the mountains.
- It belongs to the samples and not to the engine. It is not published, it has no
  promise of a stable interface, and the external consumer does not use it.
- A game implements the trait `Game`: its commands, its clock and one `Frame` to
  draw. The crate knows no rules.
- A game gives its resident `Land` once. A frame has a list of `Page`s and one
  mesh with the actors and the smoke, which is written anew. Each page has a
  bounding sphere, so the view, the sun and the lamp skip what they do not see.
  Alder Reach keeps one land, split into patches with spheres of their own.
  Emberford makes the pages around its party as it walks.
- Plants are instances of a few shapes, near and far, and not copies in a page.
- Every game keeps its own words. The crate compiles the
  [phrases of the menu](../../viewer/player/src/menu/phrases.tsv), and each game
  compiles the [words that both HUDs use](../../viewer/player/src/words.tsv) with
  its own.
- How much stands between the camera and the player is cut away is a number of
  the frame. The ground is never cut.

Option 1 doubles 6,900 lines that change together. Option 3 would make the look
of two samples a part of the engine, which ADR 0008 has already refused.

### Consequences

- Good, because a fix to the loop, the menu or the light reaches both games.
- Good, because the second game shows which parts of the first were its own.
- Good, because Emberford keeps about 30 MB of geometry on the GPU and not one
  mesh for the whole valley.
- Bad, because a change for one game can change the picture of the other. The
  pictures of both have to be compared.
- Bad, because Alder Reach still copies its plants into one land of 173 MB. It can
  use the instances of this crate later.
- Bad, because a third game with another look starts from the
  [smallest game](../../client/first/src/main.rs) and not from this crate.

### Confirmation

- Alder Reach draws the same 24 pictures as before the move, byte for byte: two
  cameras by day, at dusk, at night and in lean quality, each with its contacts
  and depth.
- Two windows of Emberford played the whole trip through a relay on one computer.
  Both wrote the same recording, and its state is that of the host.
- On one PC with Windows 11 and a GeForce RTX 4070 Ti, Emberford used about a
  quarter of one processor core and 405 MB of private memory in play.
- `cargo test --manifest-path viewer/emberford/Cargo.toml` replays the trip on
  Windows and checks that the pages hold their own geometry.
- CI builds and tests both players and the shared crate on Windows. No job draws
  them on a graphics device.
