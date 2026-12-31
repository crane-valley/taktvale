# Extend a saved village

Give a building goal to `taktvale-camp` after playing, moving a save
between machines or returning from an expedition. Previewing checks the
orders and shows the costs. Publishing writes a playable branch in a new
folder. Keep the original to try a different ending.

## Build a lodge

Use the [action tools](development.md) from the repository root. The
commands below use PowerShell and assume the executables are on the path.
Stop any player or host that owns the source. Run the first command only
for a fresh example. For a village of your own use its
directory in place of `Quay`.

```powershell
taktvale-camp upgrade --brief action/settlement/content/copper-quay.json Quay
$file = 'action/settlement/content/quay-lodge.json'
$p = taktvale-camp extend Quay $file | ConvertFrom-Json
if ($LASTEXITCODE) { throw 'Review the extension' }
$p.before.buildings
$p.after.buildings
$p.spans
taktvale-camp extend Quay $file --publish $p.preview_id Lodge
if ($LASTEXITCODE) { throw 'Check the source, instructions and destination' }
taktvale-camp inspect Lodge
```

The [lodge](../action/settlement/content/quay-lodge.json) uses two boards and two
stone. The pier supplies both. Builder 1 then walks to meet the crew.
The original pier still holds its starting stock. Try a different position
in the JSON and preview again. You can use a preview from one OS on the
other with the same closed world and identical file bytes.

To walk around your new village on Windows, use
`taktvale-alder --fps 30 --light dusk resume Lodge`. To take a picture
without entering play, run the [camera tool](alder-player.md) against
the closed save. Write `cameras.json` for the new
buildings and use a fresh album path.

```powershell
taktvale-alder --fps 30 --light dusk --clean saved Lodge Album cameras.json
```

### Put the two endings to work

After adding the lodge to a guided return, preview
[three cooking fires](../action/settlement/content/quay-fires.json) on that new
branch. Builders 2, 3 and 4 each need one timber and two stone.

```powershell
$file = 'action/settlement/content/quay-fires.json'
$f = taktvale-camp extend Lodge $file | ConvertFrom-Json
if ($LASTEXITCODE -eq 0) {
    taktvale-camp extend Lodge $file --publish $f.preview_id Feast
}
```

| Starting save | Pier after lodge, in stock order | Next result |
| --- | --- | --- |
| Guided grove | `[9,0,6,0,0]` | Step 0 lacks two stone. No output world. |
| Guided cliff | `[3,6,7,0,0]` | Three hearths leave `[0,0,7,0,0]`. |

The lodge adds eight inputs. The hearths add 26. Each issued task and
acknowledgement counts separately. A failure reports the blocked step
and provisional player state. On the grove branch the player has already
picked up one timber in the simulation. Check the original pier and
builder after the refusal. The timber is still on the pier.

## Agent contract

`taktvale --read-only camp brief` and `taktvale_camp_brief` expose the
`camp_extension` example and `extension_schema`. The host CLI owns
local files and publication. Use a UTF-8 object with `version` 1,
`supply` and the same [steps](settlement-authoring.md) as a new village.
The saved map supplies the recipes, nodes and world limits. The file
can hold up to 131,072 bytes and 256 steps. Expansion allows up to
2,048 additional inputs.

- Set `supply` to `{"storehouse":10000}` for a warehouse budget. The crew
  uses existing packs first, takes finished goods before making more,
  then obtains ingredients from this storehouse. New harvesting and
  withdrawals from another store are forbidden even through raw orders.
- Use `"gather"` for ordinary field work. The crew can harvest and craft
  as in the initial brief. To withdraw specific stock, add a `take` step.
- Refer to an existing building by its numeric ID prefixed with
  `building`, for example `building10000`. Only storehouses support
  transfers. New names last through this file. A later extension starts
  from the resulting numeric IDs.
- The planner follows your steps in order. It does not search for the
  cheapest sequence, move other players' belongings automatically or
  reserve materials for later steps. Complete pending requests and
  notifications before branching.
- A successful preview returns `inputs`, `spans`, `names`, stock order,
  players, buildings, state digests, the new ledger and both storage tips.
  Spans start at zero within this addition. The cursor and publication
  ordinal are absolute. Each delivered receipt adds an ordinal without
  consuming an input.
- A blocked step exits 1 and writes JSON to stderr. Inspect
  `problem.step`, `problem.boundary`, `problem.cause` and any
  `problem.cause.missing` in timber, stone, fruit, board, axe order.
  A missing warehouse or pending orders can block work before step zero.

## Publication and recovery

The [store](settlement-storage.md) takes its normal exclusive lock and
replays the inputs and receiver updates against a private copy. It checks
the result against the planner's full settlement and the storage
invariants. `preview_id` binds the source tip, exact instruction bytes,
result tip and final image using the existing TVCAMP02 settlement SHA-256
encoding.
It detects stale plans. It grants no authority over a save.

Publication repeats the check under the lock. Only a matching ID can
create a new directory outside the source. The branch starts with the
result checkpoint and its head, as for an imported save. Its exported
bytes match applying the same inputs with the live store. It carries no
earlier change files. After interruption, inspect the destination. A
matching `next_tip` means the branch landed. An incomplete directory
without a valid head is unusable. Choose a fresh path to retry. Later
play on either branch is independent. Keep a voyage's own village
paired with its original receipt.
