# Play a settlement with four local builders

The host of a [village](settlement-storage.md) owns its world. Builders harvest and
share materials in it at the same time, and a spectator can follow without opening
its files. The server and the terminal clients are the same program on Windows and
Linux. For several computers use the [room host](online-play.md). It can also run a
race for two.

Use a trusted computer. The host accepts IPv4 loopback only. It has no accounts and
no encryption. Every process on the computer can take a free seat and read the
village. For a view of the surroundings without the history, use the optional
[observation feed](observation-deltas.md).

## Reproduce an authored settlement

Build with `cargo build --locked --manifest-path action/Cargo.toml --bin taktvale-camp`
and put the binary on the path. Run this in one terminal.

```sh
taktvale-camp create village --hearthstead
taktvale-camp serve village 127.0.0.1:42730 --guided --record take.json
```

The first line announces `listening`, `clock`, `cursor` and `tip`. Port zero picks a
free port. Run the tour in another terminal.

```sh
taktvale-camp tour 127.0.0.1:42730 37 --hearthstead
taktvale-camp tour 127.0.0.1:42730 end --hearthstead
```

A tour connects four builders and one director. Builders submit their own orders
and acknowledgements. The director submits time, regions and generations. The stop
is an absolute count of inputs. The clients compare their tips every 24 inputs and
at the end. The report counts orders, acknowledgements and directed inputs and
gives the final digests.

[Hearthstead](settlement-authoring.md) ends at cursor 83. Type `stop` in the terminal
of the server to close the world and write the recording. The
[player](alder-player.md) can replay and photograph it.

```sh
taktvale-camp inspect village
taktvale-camp upgrade take.json check-village
taktvale-alder inspect end take.json
taktvale-alder capture end pictures take.json
```

Compare the first two tips. The second village was built from the recording alone.
To change the layout, replace `--hearthstead` in both commands with `--brief FILE`, a
plan or `--sample`. A guided host commits an input only at the exact position that
the client saw, and it keeps repeated and refused inputs of the plan.

## Let players choose their own actions

Leave out `--guided` for free play.

```sh
taktvale-camp create camp --sample
taktvale-camp serve camp 127.0.0.1:42731 --record session.json
```

Run `taktvale-camp join 127.0.0.1:42731 1` in another terminal, and the same with
seats 2, 3 and 4. `watch` joins as an observer. Send one JSON value on each line and
wait for the reply.

```jsonl
{"task":{"gather":100}}
"sync"
"leave"
```

Every line of the reply has `update` and `current`, with the cursor, the tip and the
world. `update.inputs` holds everything that was committed since the last line, also
by others. An applied order can still be refused by the game, for example because
another player took the last resource.

| Outcome | Meaning |
| --- | --- |
| `applied` | Committed. Read the effect in `inputs`. |
| `duplicate` | The village holds this order already. |
| `conflict` | Another order has the same key. |
| `stale` | The player saw a village that is too old. |
| `out_of_order` | The order does not follow the last one of this player. |
| `forbidden` | This role or clock does not allow it. |

A task takes the next free order ID. To retry after a lost reply, send the whole
order with its ID, for example `{"issue":{"id":[1,1,1],"task":{"gather":100}}}`.

The clock runs 60 ticks a second while a builder is connected. It does not make up
for a stall. A builder can open a region with
`{"set":{"chunk":1,"mode":"active"}}` at the present tip, but cannot set the clock
or acknowledge. The host acknowledges finished orders itself, up to four with each
commit. Each builder may change the village ten times a second. Further orders
wait. A disconnect leaves the village as it is. The player joins again with the
same command.

## Keep a replay

`--record NEW_PLAN` writes every input of the village as a plan when the server
stops, from the first one on. Retries that changed nothing are not in it. A plan
holds up to 2,048 inputs and 128 KiB of JSON and no
[campaign](settlement-storage.md#return-from-a-campaign). The server refuses the
option at the start if the village is past that. If it grows past it during play,
the world stays saved and only the plan is missing. `export` has no such limit.

## What the host does with an order

The [session](world-journal.md#the-session) moves inputs of 16 bytes. An order in
free play may come from a view up to 92 events old, so two builders can act at the
same time. The host decides in the order in which it reads them and commits. The
log keeps this order. In a guided session the view must be the present one.

## Checks

```sh
cargo test --locked -p taktvale-settlement --all-features --test session
cargo test --locked -p taktvale-settlement --all-features --lib host::
```

They cover all roles and clocks, retries, races, reconnects and a restart. After
the tour above the export of the village has the same bytes on Windows and Linux,
with the SHA-256
`c16ed0ef62ebcdcfeadafd89294f21a0f3455228d3970677e2fb9b4babd39177`. The checks do
not cover a physical network or the move of a running host.
