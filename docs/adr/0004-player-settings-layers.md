---
status: accepted
date: 2026-12-30
---

# Keep mechanisms of player settings in the engine and the settings in the game

## Context and problem statement

A game outside this repository needs player settings: bindings for keys and
pads, full screen and a frame limit. The sample players have such settings
already, but they are tied to winit, to one settings file and to one panel.
Which part of player settings belongs in the engine?

## Decision drivers

- [Rendering layers](0002-rendering-layers.md) draws the line. OS calls go to the
  platform crate, a mechanism with two users goes to a shared crate, and names,
  looks and policy stay in the game.
- A settings file has to survive a new version of the game.
- A game must not depend on winit to get a setting.
- The sample players and their files keep working.

## Considered options

1. Leave everything to the game.
2. A settings service in the engine, with the file, the pages and the options.
3. Mechanisms only.

## Decision outcome

Option 3.

- `Key` and `Button` have stable names for a settings file.
- `Bindings` in the shell crate maps actions to inputs. It does not know what an
  input is, so it serves keys, pad buttons and the winit keys of the samples. An
  input that is in use swaps, so every action always has exactly one.
- `Beat` in the shell crate says when the next frame is due. It has no clock and
  does not wait. `Shell::next` waits on a timer that ends close to the deadline.
- The window in the Windows crate covers its monitor or goes back, and tells the
  character that the player's layout has on a key.

Not in the engine are the list of actions, what may be bound, words, pages and
the settings file. Quality levels belong to the frame recipe, which
[the game owns](0002-rendering-layers.md).

Option 1 makes every game write the same calls to Windows, and a table that has
to stay complete through swaps, loading and new versions. Option 2 needs an
answer to what a page looks like, which words it uses and where the file lies.
Those answers belong to one game, and the next one has others.

## Consequences

- A game writes its own file and page. It saves the changes from the defaults by
  name and binds them again on loading.
- The sample players use `Bindings` and `Beat`. They keep their own profile file
  with its format, their pad slots and winit for the window.
- `Button` and `Seat` live in the Windows crate although nothing in them needs
  Windows. They move out when a second platform reads pads.
- Exclusive full screen is left out. A flip-model swap chain can reach the
  display without composition in a borderless window, and an exclusive mode adds
  a change of resolution and its recovery. The
  [guide](../player-services.md#display-timing-and-focus) says when to look at
  it again.
- A choice of the monitor is left out. The window covers the one that it is on,
  and a player moves it with the keys of Windows. A list of monitors needs names
  that survive unplugging, and no game here needs one yet.
- For letter keys Windows gives a Latin letter on every layout. A game that
  wants to show Cyrillic letters needs `ToUnicodeEx` in the platform crate.
- Going back to a monitor with another scale and the look of the taskbar have to
  be tried by hand. Tests use a window that is never shown.
