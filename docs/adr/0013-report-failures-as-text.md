---
status: accepted
date: 2027-01-01
---

# Report failures as text

## Context and problem statement

When a game crashed or lost its device on the PC of a player, nothing was left
but the text of one failed call. What should a game be able to keep, and who
writes it?

## Decision drivers

- A player can read what the file holds before sending it.
- No server, service or second program is needed.
- A release keeps its private function maps out of the hands of players.

## Considered options

1. Write a minidump, in the process or from a helper program.
2. Leave it to Windows Error Reporting.
3. Write a short text in the process, with addresses in place of names.

## Decision outcome

Option 3 for crashes. Feature `crash` of `taktvale-windows` writes the reason, the
version and the stack as module names and addresses. The archive of the release
[finds the functions](../player-symbols.md#check-a-panic-trace). A game has to
turn it on, and it sends nothing.

A minidump holds parts of the memory, which can contain names, paths and keys. It
is more use with a debugger, and a helper process survives more kinds of damage.
Windows Error Reporting gives its reports only to a registered publisher.

For a lost device the backend writes a number before and after each pass into
memory that outlives the device. `Error::Lost` then names the last pass that was
finished and the first that was not. The records that Direct3D offers for this
(DRED) need a switch for the whole process, and reading them means following lists
that belong to the runtime.

### Consequences

- Good, because the text fits in a message box, a log and a bug report.
- Good, because a normal game costs one number on each side of a pass.
- Bad, because values of variables are missing.
- Bad, because a crash that damages the stack or ends the process at once leaves
  a short report or none.
- Bad, because the passes show the neighbourhood of a fault and not the cause.
