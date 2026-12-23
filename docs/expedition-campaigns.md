# The Beacon Road

A party of four restores a chain of beacons. After the first delivery,
spend timber to cross the flooded ford or take stone up to the quarry.
Both routes end at the northern crown. The second expedition depends on
the first one's cargo. Each expedition has its own terrain, supplies,
encounter and return path.

[Play the campaign](beacon-road.md) on Windows or use its headless
practice command to hold a chapter and resume from the same input.

[Author a new campaign](campaign-authoring.md) as one editable JSON
document. Inspect the routes from a read-only agent, then import it
into a new project for the player.

## Rehearse both routes

Build the headless tool from the repository root with the pinned toolchain.
These examples use PowerShell 7. Put the release directory on the path or
substitute the full path to `taktvale-party`. The same commands work on Linux.

```powershell
cargo build --locked --release --manifest-path action/Cargo.toml --bin taktvale-party
taktvale-party campaign new Road
taktvale-party campaign check Road
taktvale-party campaign run Road spark First
taktvale-party campaign status Road --from First/progress.json
taktvale-party campaign run Road ford,crown Low --from First/progress.json
taktvale-party campaign run Road quarry,crown High --from First/progress.json
```

Use a new output folder for every run. The last two commands explore
different futures from one immutable progress file. Opening either result
replays the saved deliveries, including the common first leg.

| Guide route | End boundaries within each leg | Depot at the end (timber, stone, berries) | World boundary |
| --- | --- | --- | --- |
| spark, ford, crown | 1573, 2107, 2612 | 5, 3, 10 | `9007199254749583` |
| spark, quarry, crown | 1573, 1921, 2612 | 3, 5, 12 | `9007199254749877` |

Each traveler earns three personal rewards in these runs. The quarry leg
takes fewer inputs, but the longer journey there makes the party arrive
at the last beacon 294 ticks later. World boundaries are decimal strings.
Keep them intact even in clients with limited integer precision.

## Change the cost of a journey

The [campaign manifest](../action/examples/beacon-road.json) and separate
`mission-ID.json` files are the editable sources. Run `new` again into a fresh
folder to try this example without changing the book used by your saves.

1. In `campaign.json` change `/chapters/2/pack/stone` from 2 to 3.
2. Run `campaign check` with that folder. Expect exit 3. The quarry party
   is short one stone at departure. The ford route still works.
3. Grant one more stone in `/chapters/0/bounty/stone`. Check the paths again.
4. Change the final guardian's health in `mission-crown.json` and check the
   new defeat, return, party health and end times.

`check` inspects every continuation, including branches after a shared
prefix. It runs each admitted local mission at most once. The starting pack
is fixed by the chapter. Travel time and the rest of the depot do not affect
local decisions. The tool propagates balances, rewards and time separately
for each path. A failed path ends at its first blocked departure or failed
delivery. Look in `paths[].issue` for the missing materials or the remaining
objective and `trials` for the encounter. Use `--from` to limit the check
to the routes still open in a verified history. Checking writes no files.

`run` follows the given comma-separated chapter IDs using the scripted
controls. Each `leg-ID` folder contains `start.json` and `save.json`.
`report.json` summarizes the whole path. `progress.json` contains the
verified deliveries needed to continue. If a party fails, inspect the last
leg's save and the report's `failed` entry. Progress stops before that leg.
Use the same progress file to retry.

| Exit | Meaning |
| ---: | --- |
| 0 | Completed the requested operation. Read `complete` for campaign completion. |
| 1 | Invalid input, locked or unaffordable departure, failed claim or I/O error. Read `message`. |
| 3 | A check found a blocked path, or a requested rehearsal failed to deliver. |

## Play or host a leg

Start at the camp reached in `First`. Use a [local party](emberford-party.md)
to cross the ford and reconnect one of four seats. This example uses a
trusted loopback host on one computer. To test a dedicated host, replace
`player` with `dedicated` and use fresh directories.

```powershell
taktvale-party campaign start Road ford Order --from First/progress.json
taktvale-party frontier lab player 4 Team --gap 2 811 1191 --resume Order/start.json
taktvale-party campaign claim Road ford Team/save.json Camp --from First/progress.json
taktvale-party campaign run Road crown Home --from Camp/progress.json
```

For manual play on Windows, build the current [Bellback player](bellback-world.md).
From the repository root, start from the same order as above.

```powershell
$Scene = 'viewer/bellback/examples/trail.json'
taktvale-bellback --save Order/start.json --scene $Scene play Trip.json
taktvale-party campaign claim Road ford Trip.json MyCamp --from First/progress.json
```

If you stop early, resume with `--save Trip.json` and a new output file.
Submit the final placed save only after delivery. A receipt records the
admitted inputs' trace, each seat's rewards, the camp transfers and the
clock boundaries. Use the [placed host](placed-hosts.md) for a durable log
of a leg in progress. A campaign file covers completed legs.

## Source and save contract

- Version 1 supports one through eight chapters. The first is the entry.
  Use unique IDs with 1–24 lowercase ASCII letters, digits or hyphens. Each
  `next` list names distinct later chapters. Every chapter must be reachable.
  An empty list marks a final delivery. Keep titles to 1–80 characters on
  one line.
- The manifest allows 16 KiB. Each template is a [format 1 mission](emberford.md#authoring-rules)
  of up to 128 KiB with room for the generated deployment. The sum of
  `ticks × 36 × herd` across templates must fit 12 million animal steps.
  All paths reserve world time through each mission's full tick limit.
- A chapter has a [world anchor](world-checkpoint.md). Add `travel_ticks`
  before the first local input. Use zero at the entry. The journey between
  anchors advances world time with no simulated inputs. Each destination
  starts a new valley, party health, warmth and camp equipment.
- Set each quantity in `depot`, `fare`, `pack` and `bounty` to 0–99. The
  depot can grow beyond 99. A departure requires both fare and pack.
  After verified delivery, deduct both, return all unspent and gathered
  supplies and add one bounty. Personal rewards come from the hunt.
  Failed attempts spend nothing. The next leg can use the depot, while
  personal rewards are a record of contributions.
- The generated mission uses format 2 with `deployment.supplies` and
  `deployment.dispatch`. The latter binds the chapter to the prior history.
  The version 1 expedition and world save envelopes still apply. Existing
  format 1 missions omit the deployment and start with an empty pack.
  Use updated clients for new saves.
- The [progress reader](../action/src/frontier/campaign/progress.rs)
  checks the campaign ID, eligible choice, exact deployed mission, placement,
  input replay, delivery and history head before admitting a result.
  It reconstructs all balances. Changing even an unused template requires
  a fresh campaign. Formatting alone does not affect the canonical content.
  IDs follow the existing SHA-256 expedition replay convention.
- A history cannot spend the same delivery twice. Copies can fork into
  independent histories. There is no cross-copy economy, remote identity
  or anti-cheat guarantee. Retain the original project and last good
  history. A failed write can leave an incomplete output folder.
