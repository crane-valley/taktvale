# Carry timber across ownership cells

Two people are carrying four units of timber each. At input 57 they
both step north across the same ownership boundary. Pause before the
step, transfer both loads, then replay the rest of [Cedar Run](timber-crossing.md#carry-timber-to-camp)
on a different host. The shelter should still cost six units and the
fire should consume the other two.

## Reproduce the handoff

Use the source build from the repository root. The player can supply
a saved take. The ownership commands run in the headless party tool.

```powershell
cargo build --locked --release --manifest-path action/Cargo.toml --bin taktvale-party
$Target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'action/target' }
$Party = Join-Path $Target 'release/taktvale-party.exe'
$Route = @('crossing', 'action/examples/cedar-run.json', 'owners', 'action/examples/cedar-ownership.json')
$Expected = & $Party @Route run | ConvertFrom-Json
$Window = & $Party @Route trace 57 1 --workers 2 --delivery reverse | ConvertFrom-Json
$Window.turns[0].moves | ConvertTo-Json -Depth 12
$Start = & $Party @Route save 57 CedarOwners | ConvertFrom-Json
$Tip = $Start.state.tip
& $Party @Route advance $Tip 58 CedarOwners --host player --workers 2 --delivery late
& $Party @Route inspect CedarOwners
& $Party @Route advance $Tip 58 CedarOwners
$End = & $Party @Route resume CedarOwners --host dedicated --workers 4 --delivery reverse | ConvertFrom-Json
if (!$End.ok -or $End.state.tip -cne $Expected.state.tip) { throw 'Ownership mismatch' }
```

Use a **new private directory** for each initial save. To switch OS,
stop the writer and transfer the entire directory along with the
unchanged plan or take and placement. Use the same revision on both
hosts. From a Linux build, with `CedarOwners` at boundary 57, run

```sh
cargo build --locked --release --manifest-path action/Cargo.toml --bin taktvale-party
crossing() {
    "${CARGO_TARGET_DIR:-action/target}/release/taktvale-party" crossing \
      action/examples/cedar-run.json owners action/examples/cedar-ownership.json "$@"
}
crossing inspect CedarOwners
# Set TIP to state.tip from inspect at boundary 57.
crossing advance "${TIP:?supply the previous tip}" 58 CedarOwners --host dedicated --workers 1 --delivery late
crossing resume CedarOwners --host dedicated --workers 2 --delivery reverse
```

In the Windows player, use `probe 248 --cedar --save recorded.json`
or [play and save your own take](timber-crossing.md#play-and-photograph-a-take).
Replace the plan path in the commands with the path to that file.
A take ends at its last recorded boundary, even if the original guide
continues. Keep the take to inspect or resume its saves.

## Read the result

An input numbered *t* takes boundary *t* to *t + 1*. In a
[`version: 1` placement](../action/examples/cedar-ownership.json) the
anchor translates local zero. Each axis uses a signed 64 m region and
a local offset in 1/4096 m units. The clock starts at the canonical
decimal string `first_tick`. Keep `world_tick` as text when using
JavaScript. The sample crosses 2^53. The entire mission clock and
volume must fit, including replacement solids and a body margin.

An ownership cell covers 1, 2, 4, 8 or 16 metres per side. Divide the
absolute X and Z coordinates by the side length in world units, rounding
down. The mission uses 8 m navigation tiles in its own local frame.
Changing the ownership grid leaves that frame, movement, path quotas
and the original recording intact.

| Command after `owners CONFIG` | Effect |
| --- | --- |
| `run` | Follow all recorded inputs. Compare `state` across hosts and schedules. |
| `trace FIRST COUNT` | Return `before`, one to 64 turns and the resulting `state`. Each turn includes the original orders, decisions and outcomes, the previous and new tips, the world clock, timber and changed owners. |
| `save STOP NEW_DIR` | Create a save at the requested boundary with no previous receipt. |
| `advance TIP STOP DIR` | Require the current tip and a strictly later boundary. A retry of the last committed pair returns `replayed_commit: true` without applying it twice. |
| `inspect DIR` | Verify the stored boundary and its previous receipt against the recording. |
| `resume DIR` | Verify the save and play the suffix. Leave the saved boundary unchanged. |

IDs belong to a single recording. Entities 1–4 are the seats, 5 is
the creature. An entity has one cell, a generation starting at 1 and
an optional bundle. A change of cell advances its generation. On pickup
the log assigns a disjoint range of units to the carrier, starting at
zero. The log, carried loads and deliveries must add up to the harvest.
Available timber, building cost and fuel must add up to deliveries.
Each input updates all five residents as a group.

At boundary 58, seats 1 and 3 move from cell `[-16000000,16000000]`
to `[-16000000,15999999]`. Their Z region changes from 1000000 to
999999. Seat 1 carries units 0–3 from log 111 and seat 3 carries units
4–7. The generations become 3 and 2 respectively. Compare
`turns[0].moves` with the [player's view at 58](timber-crossing.md#carry-timber-to-camp).
Use `--host offline` (default), `player` or `dedicated`. Host traffic
counts only newly simulated turns. Player and dedicated loopback
check the existing crossing digests with three and four guests
respectively. The authority checks the ownership record locally.

## Pages and recovery

The [page builder](../action/src/crossing/ownership/pages.rs) translates
intersecting collision boxes, including the radius beyond the cell edge.
The authority checks each destination against the current terrain stamp,
position and support before admitting the group. Only occupied pages
survive a step. At most five are resident after admission. The original
mission still drives movement and pathfinding with its full local geometry.

- `--workers 0` runs inline. Values 1–4 share a bounded set of worker
  threads between collision pages and [path slices](navigation.md#route-a-group).
  Inspect `pages.counts` and `navigation` separately. The latter reports
  the actual search work for the creature across the full replayed prefix.
- `--delivery direct` collects jobs in request order. `reverse` collects
  each batch in reverse order. Admission checks residents in stable
  order regardless of the collection schedule.
- `late` holds the first result of each nonempty batch and does the same
  job inline. The authority discards the expired result at the next
  boundary or at the end. This tests a missed logical deadline.
  It makes no wall-clock latency guarantee.

Keep the original input file and configuration with each save. The
ownership tip binds the normalized mission, placement, recorded
actions and successive crossing digests and resident ledgers.
Changing a future input also changes the recording identity.
Recovery replays the prefix and compares the canonical record byte
for byte. The single writer publishes `owners.json` (up to 64 KiB)
with the previous receipt, using the [local file protocol](../action/src/publication.rs).
A reader takes the same lock. A mismatched source, stale request,
malformed record or unsupported version fails with a nonzero exit.
A tip is a consistency check. It cannot authenticate a writer or
detect rollback of an entire directory to a previously valid copy.

## Checks and limits

```sh
cargo test --locked --manifest-path action/Cargo.toml --lib crossing::ownership
cargo test --locked --manifest-path action/Cargo.toml --test crossing_ownership
```

With the supplied inputs on Windows and Linux on one PC, the 248 turns
produced 13 cell changes, two with cargo, 17 page builds and 763 reuses.
The final world tick was `9007199254741238`. The 60 turns starting at
40 agreed across OSes. Each OS advanced the other's save from 57 to
58. The two records matched byte for byte. Repeating the request and
resuming the remaining 190 inputs preserved the uninterrupted result.

| Check | SHA-256 |
| --- | --- |
| Boundary 58 file after advancing from 57 | `774fb2d8710e61bae7e67ed6df83cc368723f898f977b4d5ba4753f651133851` |
| Final ownership tip | `0471eb0cbae38bbae5f8964954217873745fbb7a3f88a054a1d7ffe7e3843d5f` |
| Original crossing trace | `57435b54c4ca3609c9cd7e8d162c8aff89c224f8ab4dbe2c9e90a02b458b41dd` |

The [recovery tests](../action/src/crossing/ownership/tests.rs) stop
a writer during staging, after flush, after verification and just
after replacement. They check that the old or new group can resume
and retry. This covers process termination during an advance. A power
loss or failed initial directory creation has different recovery needs.

This experiment keeps the 4,096-input limit and one local authority.
Independent storage services, server-to-server transfers, streamed
navigation and visual assets, and real network failures remain open.
