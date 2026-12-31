---
status: accepted
date: 2026-12-31
---

# Give the rules of each game a crate of their own

## Context and problem statement

The package `action` held the rules, stores and hosts of Emberford and of Alder
Reach, the space and navigation code, the observation feed, the rooms and the
command suite. Both players linked all of it, so each compiled the other game.
Four small packages took single files of it with `#[path]` to check one game
without the other, and 35 `cfg` lines cut the shared files apart for them. The
build script listed about 150 files by hand for the source digest. A room admits
only peers with the same digest, and at least one file with rules was missing
from the list. How should the code be divided?

## Decision drivers

- Cargo keeps the games apart, and no convention has to.
- One copy of the rules serves the player, the check and the command suite.
- A room never admits two builds with different rules.
- No compatibility with older builds, saves or commands is needed.

## Considered options

1. Keep one package with a feature for each game.
2. Independent packages with a lock each, as before, but with real libraries.
3. One workspace with a crate for each game and crates for what they share.

## Decision outcome

Option 3. `action` is a Cargo workspace with one lock.

- [`taktvale-space`](../../action/space/src/lib.rs): units, bodies, solids and
  navigation.
- [`taktvale-replay`](../../action/replay/src/lib.rs): bounded, read-only replay
  for the project adapter of a game.
- [`taktvale-host`](../../action/host/src/lib.rs): what the host of any game needs.
  It has the binary codec, the frame generator, files and locks, admission,
  project writes and the observation feed. It knows no game.
- [`taktvale-expedition`](../../action/expedition/src/lib.rs) and
  [`taktvale-settlement`](../../action/settlement/src/lib.rs): Emberford and Alder
  Reach. Rules need no host. The feature `host` adds stores, sessions and
  observations.
- [`taktvale-action`](../../action/src/lib.rs): the Crossfire sample, the command
  suite and the rooms. Only this one sees both games.

A game describes its observations with a `Scope` and the trait `Scene` instead of
a variant in a shared enum. The number of the game on the wire keeps a reader of
one game away from the feed of the other.

The build script now walks the sources of the workspace and of compound physics.
The digest covers the path and the bytes of each file. A test compares the walk
with the files that the compiler read for `taktvale-online`.

Stores fail on purpose in tests. A test of a game cannot set `cfg(test)` in the
host crate, so the hooks are behind its feature `faults`, which only development
dependencies enable. The [dependency policy](../../tools/check/src/locks/products.rs)
refuses it in every product. It also refuses the feature `online`, the entry for
peers that a room has authenticated, outside the room server.

`build-report` loses `compare` and `isolate`. The first told rules, wire and
storage of two party builds apart by file name. The crates do that now. The second
rebuilt a check from its measured files alone. A workspace member cannot be built
without the manifests and targets of the others. `audit` compares the measured
files with the folders of each product instead.

The storehouse of Alder Reach can send supplies on an Emberford campaign.
`taktvale-settlement` takes the result as a plain `Shipment` and trusts its
caller. [`taktvale-action`](../../action/src/freight.rs) replays the campaign
before it makes one. Only tests use this link today.

Option 1 unifies features when two products build together, so a check would
silently get the host. Option 2 repeats one dependency set in six locks.

### Consequences

- Good, because a change to one game no longer rebuilds the player of the other.
- Good, because a new rule file takes part in the source digest without a list.
- Good, because a third game adds a crate and no branch in the shared ones.
- Bad, because rooms from before this change cannot be joined. The digest changed.
- Bad, because the digest still covers the whole workspace with its one lock. A
  change to a tool or to the other game still separates two rooms.
  [ADR 0011](0011-one-journal-and-one-host.md) replaces it with an identity from
  the rules and the protocol version.
- Bad, because both games still have a host and a store of their own. ADR 0011
  joins them.
- Bad, because `cargo test` in `action` runs the root package only. Use
  `--workspace`.
- Bad, because `cargo test --workspace` enables `host` everywhere. CI checks both
  games again without it.

### Confirmation

- `taktvale-check locks` resolves each crate and both players and compares the
  local packages and the features of the host crate with the policy.
- `build-report audit` finds no foreign source in either check or player.
- The tests from before the change pass, and both players draw the same pictures.
- Two builds that differ in one rule file refuse each other in a room.
