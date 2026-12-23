# Write a four-builder settlement

**Hearthstead** is a short [Alder Reach](alder-reach.md) project. One builder raises a storehouse, a second makes an axe and delivers two boards, a third uses the boards to build a cabin and the fourth carries stone for the cooking fire. The crew then assembles near shelter before the first hunger check.

An agent can work entirely through the [read-only CLI or MCP tools](mcp.md). Edit the [brief](../action/examples/hearthstead.json) and keep the resulting version 1 plan for playback. The authoring step computes every position, generation, sequence number, receipt and acknowledgement using the same rules as ordinary play. It grants no items.

[Copper Wake](copper-wake.md) takes a second settlement from construction to an expedition and back. Its crew pays the fare from a working storehouse and brings home a different cargo from each route.

To [extend an existing village](village-extension.md), use `camp_extension` and `extension_schema` from `camp brief`. Preview against a closed save, then publish a new branch with `taktvale-camp extend`.

## Try a change

Build the [action CLI](development.md) and put it on your path. From the repository root, inspect the schema and compile the sample.

```sh
taktvale --read-only camp brief
taktvale --read-only camp compose < action/examples/hearthstead.json
```

The first command returns an editable `camp_brief` and `brief_schema`. Send just the brief to the second command. The following smaller brief also works. The default map supplies the recipes, four spawns and renewable nodes from `camp sample`. Its recorded inputs are ignored.

```json
{
  "version": 1,
  "steps": [
    {"build": {"player": 1, "kind": "storehouse", "name": "pantry", "at": [253, 253]}},
    {"give": {"player": 2, "to": "pantry", "item": "stone", "count": 2}},
    {"take": {"player": 3, "from": "pantry", "item": "stone", "count": 2}}
  ]
}
```

Increase the last count to three. The result has exit code 3, no plan and a `problem` at step 2. The cause reports a refused transfer and a shortage of `[0,1,0,0,0]`. Increase the delivery to three to repair it. Stock fields always list timber, stone, fruit, boards and axes in that order. Malformed input or a bad version has exit code 2.

For MCP, call `taktvale_camp_brief` and pass its `camp_brief` field to `taktvale_camp_compose` under the same key. After a successful composition, pass `plan` to `taktvale_camp_run` and compare `final.state` with the returned `state`. Read [large replies](mcp.md) through `taktvale_page` before extracting a plan. The tools do not open files.

## Play the brief directly

The [Windows settlement player](alder-direct.md) reads a brief and a camera plan directly. Use `taktvale-alder cameras end viewer/cameras/hearthstead.json --brief action/examples/hearthstead.json` to check the final shot targets on Windows or Linux. On Windows, replace `cameras end` with `shots end` and insert a fresh directory name after the camera file to render the village.

## Replay, extend or inspect

Every successful result includes the plan, a `names` table of building IDs, one span per step and the final state digest. Each span covers input indices `first` through `end - 1`. The tick is the clock at `end`. An already satisfied step can have an empty span. Use the first input of a nonempty span with `camp inspect` and the end boundary with a player or persistent host. A rejected composition reports the number of prior inputs in `problem.boundary`. Generated steps before an error remain private.

Here is a complete example for a shell with `jq`. Use a fresh directory for output. The [player](alder-player.md) and [settlement host](settlement-storage.md) are separate binaries. To test how four connected builders execute the brief, run a [guided tour](settlement-session.md#reproduce-an-authored-settlement).

```sh
mkdir hearthstead
taktvale --read-only camp compose < action/examples/hearthstead.json > hearthstead/product.json
jq -ec .plan hearthstead/product.json > hearthstead/plan.json
taktvale --read-only camp run < hearthstead/plan.json
taktvale --read-only camp inspect 36 < hearthstead/plan.json
taktvale-3d --light dusk camp shots 83 viewer/cameras/hearthstead.json hearthstead/dusk hearthstead/plan.json
taktvale-3d camp demo hearthstead/plan.json
taktvale-3d camp play hearthstead/plan.json
jq -c .map hearthstead/plan.json | taktvale-camp create hearthstead/world
taktvale-camp run hearthstead/world 37 < hearthstead/plan.json
taktvale-camp export hearthstead/world hearthstead/transfer.tvc
taktvale-camp import hearthstead/transfer.tvc hearthstead/return
taktvale-camp run hearthstead/return 83 < hearthstead/plan.json
```

The [two cameras](../viewer/cameras/hearthstead.json) follow the cooking fire. On other builds, use the actual hearth ID from the names table and choose a boundary after construction.

At boundary 37 the boards have arrived and the delivery still needs its acknowledgement. At 38 that receipt has been acknowledged. The withdrawal is committed at 45 and acknowledged at 46. At 83 the ledger balances and no notifications remain. To edit an earlier step, recompose and create a separate world unless the committed prefix and map still match.

## Step contract

Use `version` 1 and 1–256 ordered `steps`. To change the terrain's resource layout, include an optional full `map` in the [ordinary settlement format](alder-reach.md). A brief and a compact output plan each have a limit of 131,072 bytes. The plan allows up to 2,048 inputs including acknowledgements. Each step is a one-key object.

| Key | Arguments | Behavior |
| --- | --- | --- |
| `stock` | `player`, `item`, `count` | Acquire at least this much in the pack. An axe can produce one extra unit. |
| `walk` | `player`, `to` | End at the specified pair of grid coordinates. |
| `build` | `player`, `name`, `kind`, `at` | Acquire ingredients, enter reach and build a `storehouse`, `hearth` or `cabin`. |
| `give` | `player`, `to`, `item`, `count` | Acquire and deliver an exact quantity to a numbered player or a named storehouse. |
| `take` | `player`, `from`, `item`, `count` | Withdraw an exact quantity from a named storehouse. |
| `order` | `player`, `task` | Submit a single ordinary task as written. No automatic movement or preparation. |
| `advance` | A tick count | Advance the clock by 1–108,000 ticks. Only this step advances time. |

Players range from 1 to 4. Counts range from 1 to 32. Each cell is a quarter metre, with both coordinates in 0–511. A building name starts with a lowercase ASCII letter and uses up to 32 lowercase letters, digits, underscores or hyphens. Declare each name once, before use. Raw `order` tasks use numeric IDs.

The builder moves by at most eight cells per axis toward a target until in reach. This sample has no blocking structures. It chooses a stocked source by whether the yield fits the pack, squared distance and then source ID. It prepares axes before reserving boards and raw ingredients. This greedy policy can fail where a different sequence would work. Change the steps to transfer excess items, wait for regrowth or reach a different source. Use a raw plan for deferred chunk loads, intentional refusals, conflicts and retry experiments.

## Verification

The twelve sample steps produce 41 accepted orders, 41 acknowledgements and one clock advance, with seven chunk crossings and no refusals. Windows x64 and Linux x86-64 under WSL produced matching plans and replay reports. Exports matched byte for byte at boundaries 0, 13, 14, 37, 38, 45, 46, 58, 67, 68, 74, 82 and 83. Imports on the opposite OS followed by replay to 83 matched the uninterrupted final export in both directions. At boundary 37 the Linux export resumed on Windows and produced the same two 1920 × 1080 pixel digests as a direct replay at 83. The reference player used Vulkan on an RTX 4070 Ti. This tests closed saves on one PC. Live replication and multi-machine play are separate tests.

Run `cargo test --locked --manifest-path action/Cargo.toml --test camp_brief` and `cargo test --locked --manifest-path action/Cargo.toml --test cli -- settlement_steps` to check the compiler and its tool contract.
