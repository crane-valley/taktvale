# Copper Wake

Four builders stock a ferry at [Copper Quay](../action/examples/copper-quay.json).
They can reopen a timber sluice or light the quarry watchfire. Their choice
changes what the crew can build back home. The [route plan](../action/examples/copper-wake.json)
sets the fare, what leaves with the party, and the bounty at each stop.

| Cargo at the pier | Timber | Stone | Fruit | Boards | Axes |
| --- | ---: | ---: | ---: | ---: | ---: |
| Before sailing | 4 | 2 | 2 | 2 | 0 |
| After a guided return from the grove | 9 | 2 | 6 | 2 | 0 |
| After a guided return from the cliff | 3 | 8 | 7 | 2 | 0 |

The last two rows are alternatives from the same start. A crew can use
the two boards and two stone for a cabin on either route. The cliff
also leaves stone for three more hearths. Try changing the packs in
both final chapters to one timber, one stone and one berry. Both guides
now freeze before building a hearth. This is a test of those routes and
inputs. A person may find another way through.

[Build a lodge after the voyage](village-extension.md) to test both returns.
Preview the next three fires against the pier and see who runs out of stone.

## Choose the next voyage from a saved village

[The Kiln Tide](../action/examples/kiln-tide.json) starts with three
timber and two fruit from an existing storehouse. Four builders cross
a new valley. Burn wood at Bent Hook and send the crew to gather
windfalls or haul stone. See the [playable example](passage-kit.md#leave-again-from-your-own-village)
for the launcher and the commands that turn a shortage into a second trip.
Use `--scene viewer/bellback/examples/kiln-tide.json` for the
[landmarks and cameras](../viewer/bellback/examples/kiln-tide.json) at
Bent Hook. The forge starts the mill and the fire lights the beacon.
Capture `current` and `stones` on the `kiln` chapter.

```text
road refit WORLD STOREHOUSE_ID OUTLINE [--scene FILE] [--goal EXTENSION]
    [--publish PREVIEW_ID NEW_PORT | --depart NEW_PORT]
```

Close any active host. Choose a building ID from `taktvale-camp inspect`.
Omit the last option for a preview. The engine checks the outline,
validates the scene, verifies that the storehouse can supply the depot
and checks return capacity on every guided route. An unavailable
load reports the current stock, the requested counts and the shortfall
in village item order. The village and any previous trips stay intact.

With `--goal`, the engine additionally replays each path from its
actual dispatch. It checks the delivery, then simulates the proposed
construction from that arrival using the same planner and input log
as [camp extend](village-extension.md). This costs more than the
chapter survey. One feasible ending is enough for the building goal.
All routes must still pass the guide and capacity checks.

| Result | Meaning |
| --- | --- |
| `paths[].arrival` | Replay-checked cargo and expected settlement tips for this guided route |
| `paths[].goal` | The projected extension ID, tip, buildings and input count, or the first blocked step |
| `recommended` | Feasible path with earliest arrival by 64-bit world tick, in survey order on ties |
| `preview_id` | BLAKE3-256 over the versioned preview including the exported world, raw outline, optional goal and cooked game identities |
| `ok: false` | No port written. Inspect `issue` or a failed path and retry. Exit code 3. |

Use `--publish` to verify an earlier preview. A stale ID fails before
output. Use `--depart` for a single invocation against the current locked
world, as the Windows launcher does. Both require an unused directory
outside the source. A port contains the same three files as an outfitted
game, with `game.id` written last. Keep an interrupted directory for
diagnosis and choose a new name on retry.

The projection cannot grant cargo. Play with `road passage` to earn it.
Compare the actual receipt with the preview before using its extension
ID. When actions or stock differ, preview the construction again against
the returned village. A branch never merges back into the original.

## Build a playable kit

On Windows x64, use the [native build setup](campaign-kits.md) with the
pinned toolchain and Windows SDK. Run this from the repository root.

```powershell
cargo run --frozen --release --manifest-path viewer/bellback/Cargo.toml --example playkit -- --copper-wake "Copper Wake"
```

Extract the archive in `Copper Wake/dist` and follow the
[play and editing guide](passage-kit.md). The builder checks the
extraction, replays the included guide routes and reopens each
returned settlement. To package a different world, replace
`--copper-wake "Copper Wake"` with
`--passage BRIEF STOREHOUSE_NAME OUTLINE --scene SCENE NEW_DIRECTORY`.
Use the storehouse label from the brief. The launchers use the
packaged game, leaving an editable copy of each plan in `Source`.

For a headless build with the Bellback executable, use
`road outfit action/examples/copper-quay.json pier action/examples/copper-wake.json Port`.
The default scene is the same trail. Use `road passage --port Port Trip
--guide ferry,cliff`, then inspect `Trip/Home/Village` with the camp tool.

## Play a chapter with a crew

Follow the [seat and host instructions](passage-kit.md#sail-together).
`road passage --port Port Trip --drill ferry,cliff` rehearses a single
leg with four participants on loopback. Run it again for the following
leg. Use `--status` to check the closed board or find an active host
without starting or resuming a journey. The player host records the
shared result. It can reopen the same village that a solo game uses.
The [party controls](beacon-party.md) and
[transport limits](emberford-party.md) apply.

## Sail and return

Start in the repository root with [the pinned tools](development.md).
Build the settlement host and the [expedition tool](../formats/expedition/CAMPAIGN.md)
and put both on the path. This example uses PowerShell 7.3 or newer and
fresh output names. Keep games, progress files and exports outside the
world directory. Only use products you trust.

```powershell
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$quay = taktvale-camp upgrade --brief action/examples/copper-quay.json Quay | ConvertFrom-Json
$trial = taktvale-expedition book trial action/examples/copper-wake.json Wake.tvb | ConvertFrom-Json
$pier = $quay.world.buildings[0].id
$trip = taktvale-expedition book provision Wake.tvb $trial.file_blake3_256 Quay $quay.tip $pier Outbound.tvb | ConvertFrom-Json
$game = @('Outbound.tvb', $trip.file_blake3_256)
taktvale-expedition book run @game ferry First.json
taktvale-expedition book resume @game First.json grove Final.json
$quote = taktvale-expedition book cargo @game Quay Final.json | ConvertFrom-Json
$quote | Select-Object items, before, sent, returned, after, next_tip
```

For the other ending use `cliff` in place of `grove`. Commit one
return after reviewing the preview.

```powershell
taktvale-expedition book deliver @game Quay Final.json $quote.next_tip
taktvale-camp inspect Quay
```

Open the village with `taktvale-alder --fps 30 resume Quay` on Windows.
Use the [building controls](alder-player.md#build-a-storehouse) to take
materials from storage. Use [export and import](settlement-storage.md)
to move a closed settlement to another host.

### Let people play

Use a compatible [Windows player](campaign-kits.md) instead of
`book run` and `book resume`. Use the same booked product, including
its new digest. Follow the guide with G or take control with Enter.
Return home after the last chapter before previewing the cargo.

```powershell
taktvale-bellback road play --book @game Travel --scene viewer/bellback/examples/trail.json
$quote = taktvale-expedition book cargo @game Quay Travel/progress.json | ConvertFrom-Json
```

For the same guide without a window, use `road practice --book @game
ferry,grove Travel --scene viewer/bellback/examples/trail.json` in
place of `road play` above.

`provision`, `cargo` and `deliver` also take a
[portable game](portable-games.md) and its file ID. In this case the
new file is a game with the original scene. Use `--game` instead of
`--book` and omit `--scene`. The shared book extracted from that game
can verify the same progress on a server. The progress must contain
the final delivery. An active game or a defeated party cannot pay.

## What is committed

1. Stop the village host. Check the current tip, select an active
   storehouse and resolve queued orders. A nonempty starting depot
   must fit in stock. Expedition berries correspond to fruit. Boards
   and axes stay home.
2. `provision` binds the exact tip and building ID to a
   [version 2 campaign](../formats/expedition/CAMPAIGN.md#tvbook01).
   Every dispatch inherits the resulting identity. It writes a new
   product and leaves the village unchanged. Normal version 1 books
   and source projects keep their existing bytes.
3. Play while the village stays closed. Campaign time can advance while
   the settlement clock stands still. A change at home invalidates
   all outstanding offers. A closed copy with the same history is the
   same starting point. Copies can diverge independently.
4. `cargo` replays every recorded delivery. It checks that the final
   chapter ends the route and the resulting cargo fits the 96-item
   storehouse. For each item, `after = before - sent + returned`.
   The entire starting depot counts as sent. The ending depot already
   contains all unused materials, deliveries and bounties. Adding
   individual bounties a second time would overpay.
5. `deliver` repeats these checks under the settlement writer lock and
   verifies the proposed next tip. It publishes one
   [freight exchange](settlement-storage.md#return-from-a-campaign).
   The ledger records both totals even when the net change is zero.
   The new tip makes the previous campaign ineligible. A different
   choice, a replayed request or a new copy of the same game cannot
   pay that revision again.

If interrupted, reopen the settlement and compare its tip to the
preview. The proposed tip means the delivery committed. At the original
tip, preview and retry. At any other tip, inspect the intervening work.
Keep the original product, progress and receipt for comparison.

This uses an optimistic check on one closed world. Holding a
[writer lock](https://doc.rust-lang.org/std/fs/struct.File.html#method.try_lock)
throughout the journey would block unrelated work and would release on
process exit. A live reservation would require its own timeout and
recovery protocol. The closed path reuses the settlement log and handles
a changed village by refusing the return. Files, the product ID and the
host are trusted locally. There is no remote authentication, shared
lock across hosts or global limit on independent copies.
