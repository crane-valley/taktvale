---
status: accepted
date: 2026-12-30
---

# Give a game one crate to start from

## Context and problem statement

A game that wants a window, input and a device has to find and join `shell`,
`windows`, `gpu`, one backend and `frame`. An external game did that and had to
write parts that no two games do differently: collecting events into one input
for each frame, waiting for the display and a frame limit, reading pads on a
thread without a message loop, undoing the dead zone of a stick and opening a
lost device again. Alder Reach has its own version of most of them on winit. What
does the engine offer as the start of a game?

## Decision drivers

- One dependency and one short example lead to a running game.
- The parts below stay in reach, because a game goes below when it has to.
- Policy, words and looks stay in the game ([ADR 0002](0002-rendering-layers.md),
  [ADR 0004](0004-player-settings-layers.md)).
- Only what two users need. They are the external game and the two kept games.

## Considered options

1. A guide that shows how to join the crates.
2. A framework that owns the loop and calls the game back.
3. A crate that the game calls: it opens the window and gives one input after
   the other.

## Decision outcome

Option 3, the crate `taktvale-client` in `client`.

- `run` opens the window and calls the game on a thread of its own. The game
  keeps its loop.
- `Client::frame` waits, reads the pads and returns one `Frame`: the input, the
  pad with its names and the time since the last frame. The game says how long
  to wait at most and which frame limit applies.
- `Input` and what collects it are plain code in `shell`, tested without a
  window. `pad::State` also has the raw sticks and triggers.
- `Screen` holds the device, the surface and what the game made with them, all
  from one closure. It fits the surface to the window. After a loss it calls the
  closure again with growing pauses, up to five times in a row. While the device
  itself cannot be opened, as during the update of a driver, it goes on for a
  minute. It passes every other error on.
- The backend is a type that the game names. A backend says how it paces
  frames, and nothing else in the crate knows it.
- The crate exports the parts below under their own names.
- `taktvale-shaders` has the build script of a game: it finds the compiler,
  compares every shader with the program and writes the code to include.
- The smallest game, [first](../../client/first/src/main.rs), is a test of the
  crate and the place to copy from.

Option 1 leaves the parts that go wrong, such as recovery, to every game. Option
2 has to decide when a game simulates, draws and saves, and that belongs to the
game.

### Consequences

- Good, because the wait, the frame limit and the recovery have one place with
  tests, on a device without a GPU.
- Good, because the [external consumer](../external-consumer.md) needs no winit.
- Bad, because the window and the pads exist only on Windows. `Screen` and
  `Input` build everywhere.
- Bad, because the last picture stands still for a minute before the game ends
  when the device is gone for good. A game stops its clock while `Screen::get`
  gives nothing. One that is played with others goes on unseen.
- Sound came after this record, with [one stream](0007-one-stream-for-sound.md).
- Alder Reach [moved to the crate](0008-alder-reach-on-the-rendering-layers.md)
  after this record, and `stage` and winit went. [Emberford](0009-share-the-player-between-two-games.md) followed.

### Confirmation

- The tests of the crate lose a device, fail to open it again and resize a real
  window. The picture of the smallest game is checked on WARP in CI.
- `cargo test --manifest-path client/Cargo.toml -p first -- --ignored` removes the device of a real adapter in the
  middle of a run and waits for 100 more frames. It passed on Windows 11.
- The external consumer takes the crate as a Git dependency.
