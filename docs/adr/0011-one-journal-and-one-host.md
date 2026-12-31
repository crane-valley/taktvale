---
status: accepted
date: 2026-12-31
---

# Keep and play every world through one journal and one host

## Context and problem statement

Emberford and Alder Reach each had a store, a host and a protocol. The village
wrote rotating snapshots, a ring of 96 change files and a head, and counted
inputs and publications apart. The expedition wrote a tape with two heads and a
selector byte. One host answered polls ten times a second, the other read its
guests one after the other with blocking sockets and could wait 8 seconds for
one. The Bellback party was a third host for a fight that Emberford contains.

A room compared a digest of the whole `action` workspace, as
[ADR 0010](0010-one-crate-for-each-game.md) noted. A change to a tool or to the
other game kept two builds apart. The player, a program of its own, was not
compared at all. How can the games share this, and what must two programs have in
common to play together?

## Decision drivers

- One place to get durability, limits and hostile input right.
- A guest never sees an input that a crash could take back.
- One slow guest costs the others nothing.
- Two builds with equal rules can meet. Two with different rules cannot.
- No compatibility with older worlds, builds or messages is needed.

## Considered options

1. Share helpers and keep two stores and two hosts.
2. Store and send images of a running world with the changes since.
3. Store and send the start and every input. Replay them everywhere.

## Decision outcome

Option 3. [One journal](../world-journal.md) is the store of a host, the copy of a
guest and the preview of a tool. One session serves every guest. A game keeps its
rules, its clock and the check of an input.

Images would need a decoder for data from the network, a proof of which rules made
them and a way to repair them. Replay needs none of these. A million settlement
inputs replay in under 0.1 seconds.

An acknowledgement in Alder Reach is one event now. The separate delivery, its
counter and the state "delivered but not acknowledged" are gone. Resending an
order is safe because the order has a key and the host answers `duplicate`.

The identity of a session is a digest of the protocol number and the rules of one
game. The protocol number is raised by hand, and a test over pinned bytes asks
for it. A room adds its roster. The player sends the same identity in its greeting,
so a program with other rules is refused and does not diverge. `ACTION_SOURCE` stays in reports as evidence of a build.

The compiler for wire schemas and the check of old schema versions are gone. They
described two fixed bodies of 9 and 24 bytes so that old and new builds could be
compared. The bodies are now 1 and 16 bytes, written next to the inputs. Builds
with another layout have another identity and never talk.

Rejected details:

- A third fallback that compares the state of the older head. The older head has
  to pass the same replay, which already decides.
- Stamps inside a batch of history. The state at its end depends on every input.
- A readiness API. It needs another dependency or unsafe code. A blocking peek on
  the one awaited stream wakes as fast.
- Removing duplicate deliveries in the campaign. The settlement log holds the
  accepted exchange once.
- Opening a file in place. An adopted append may never have been flushed, and a
  hard linked copy would change with it.

### Consequences

- Good, because about 3,500 fewer lines of code do the same for both games, and a third
  game gets storage, sessions and rooms from one trait.
- Good, because a village guest sees the orders of others at once. It used to ask
  ten times a second.
- Good, because a guest needs no mission, map or save to join. The host sends the
  start.
- Good, because a change to tools, the host, the player or the other game no
  longer separates two rooms.
- Bad, because a world only grows. A log is full after 256 MiB, and nothing cuts
  old history yet.
- Bad, because changed rules can make an old world unreadable. It opens only if the
  new rules lead to the stored state.
- Bad, because the identity does not see a changed dependency or compiler. The
  stamps find a difference during play and end that connection.
- Bad, because a village that traded with a campaign cannot be written as a plan.
  A plan holds player inputs only. Its export and its world still work.
- Bad, because Windows does not promise that a rename is durable. The host flushes
  the file and the directory.
- Neutral, because three labs keep files of their own: the network and sleep stores
  of `wilds` and the region handoff. No player uses them, but their code is part of
  the rules crate and of its digest.

### Confirmation

- The tests of the host crate kill and fail every step of an append and serve slow,
  silent and hostile peers.
- A test compares the digest of the rules with the files that the compiler read.
- Both players, the command suite and the rooms run on the shared host.
- The turns of a stored four-seat expedition take as long as before.
