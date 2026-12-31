# Settlement storage

`taktvale-camp` keeps an [Alder Reach](alder-reach.md) village in a directory of
its own. The village is its map and every input since, in one
[world file](world-journal.md#the-file). A lost process, a move to another
computer and a replay all end in the same state.

Use a private directory on a local disk and one path for every copy. The host
locks the directory while it is open. Commands that create a world need a new
directory. Exports need a new file outside of it. No command merges two
histories.

## Walk a shipment across the border

Build with `cargo build --locked --release --bin taktvale-camp` in `action` and
put the binary on the path. Each command below is a separate process.

```sh
taktvale-camp create village --sample
taktvale-camp run village 8 --sample
taktvale-camp inspect village
taktvale-camp export village crossing.tvw
taktvale-camp import crossing.tvw camp-copy
taktvale-camp run camp-copy 9 --sample
taktvale-camp lookup camp-copy 1 1 3
taktvale-camp lookup camp-copy 1 1 4
taktvale-camp run camp-copy 13 --sample
taktvale-camp lookup camp-copy 1 1 8
taktvale-camp run camp-copy 14 --sample
taktvale-camp lookup camp-copy 2 1 1
taktvale-camp run camp-copy 64 --sample
taktvale-camp inspect camp-copy
```

The stop is an absolute count of inputs. After eight inputs, issuer 1 has
committed two requests and holds numbers 3 and 4. The player has one timber and
one stone at [254,254]. The ninth input loads chunk 1 at tick 125, moves the same
player to [258,254] and adds one timber from source 103. At 13 the storehouse
holds one stone. At 14 that stone is in player 2's pack. Check `world.ledger`,
`player_chunks`, `orders`, `waiting`, `buildings` and `players` in the world view.
Lookup returns a null receipt for an unknown, pending or expired key. Use the
issuer's generation and watermark to tell these cases apart.

| Command after `taktvale-camp` | Effect |
| --- | --- |
| `create NEW_DIR [SOURCE]` | Start a village from the map of a source. Without one, read a map from stdin. |
| `inspect DIR` | Replay the world and print its cursor, tip and state. |
| `run DIR STOP [--sample]` | Continue with a plan from stdin or the sample. The plan must begin with the whole history. Repeat it after an interruption. |
| `apply DIR TIP` | Commit one [plan input](alder-reach.md) from stdin at that tip. |
| `notify DIR TIP LIMIT` | Acknowledge up to 1 to 1,024 receipts in player and sequence order. |
| `lookup DIR PLAYER GENERATION NUMBER` | Show the receipt of an order. |
| `upgrade PLAN NEW_DIR`, `upgrade --brief FILE NEW_DIR` | Replay a whole plan into a new village. |
| `export DIR NEW_FILE`, `import FILE NEW_DIR` | Move the whole history. Import replays every input. |
| `extend WORLD FILE` | [Preview and publish an addition](village-extension.md). |

A source is `--hearthstead`, `--sample`, `--brief FILE` or a plan file.

`cursor` counts every input, also refused ones, repeated orders, acknowledgements,
changes of a region and a completed [campaign](#return-from-a-campaign). `tip` proves
the whole history. Commands that change a village take the tip that you saw and
refuse an older one. Read the status and effects of a reply even if the process
succeeded. A stale tip, a wrong input or an I/O error exits with JSON on stderr.

After a lost reply, inspect the village before you act. Sending the same order
with its old key is safe. Never repeat an advance of the clock blindly. After a
write error the open store refuses everything. Open the directory again to learn
whether the last input was saved.

## Return from a campaign

A storehouse can send supplies on an [Emberford campaign](expedition-campaigns.md)
and take back what returns. The log holds this as one event with the storehouse,
the goods that left and came back in timber, stone and fruit order, and the digest
of the final delivery. Only the checked [return path](../action/src/freight.rs)
creates it. Players cannot submit it. It counts once and changes no order and no
clock.

A plan holds inputs of players only. A village with a campaign therefore has no
plan and no project trace, and `run` cannot continue it. Its world and its export
work as before. Keep the campaign if an audit has to replay the expedition itself.

## Recovery checks

```sh
cargo test --locked -p taktvale-settlement --all-features
cargo test --locked --features online-play --test camp_storage
```

The [store tests](../action/settlement/src/host/tests.rs) reopen a village at
chosen inputs and compare every reply. The shared [journal tests](world-journal.md#checks)
fail and kill each step of an append. The [CLI check](../action/tests/camp_storage.rs)
pins the export of the 64-input sample through independent processes. It has
20,480 bytes and the SHA-256
`514921e1b28e5a3efb6d598b6ab6998ab7892c81b840aba24b71cdebfde61b83` on Windows and
Linux.
