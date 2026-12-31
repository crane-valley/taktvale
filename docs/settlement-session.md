# Play a settlement with four local builders

The [settlement host](settlement-storage.md) owns one world. Builders can
harvest and share materials in the same village, and a spectator can follow
the ledger without opening its files. The server and the terminal clients
use the same headless Rust binary on Windows and Linux.

For multiple computers use the [authenticated room host](online-play.md).
It can also run a two-player race with its own victory condition.

Use a trusted machine for the local commands here. The listener and clients accept only IPv4 loopback
addresses. A free seat goes to the first connection that asks for it.
The local listener provides no authentication, encryption, remote identity or relay. Other
processes on the computer can claim seats, read the world and affect play.

For a nearby view without the ledger, use the optional
[observation feed](observation-deltas.md). It has its own local port.
Keep using `watch` below to follow all committed inputs.

## Reproduce an authored settlement

Build with `cargo build --locked --manifest-path action/Cargo.toml --bin taktvale-camp`.
Put the resulting binary on the command path or substitute its full path.
Use fresh output paths. Run the following in one terminal.

```sh
taktvale-camp create village --hearthstead
taktvale-camp serve village 127.0.0.1:42730 --guided --record take.json
```

The first JSON line announces `listening`, `clock`, `cursor` and `tip`.
Use port zero for an automatically assigned port and pass the printed
address to each client. In another terminal, run the tour.

```sh
taktvale-camp tour 127.0.0.1:42730 37 --hearthstead
taktvale-camp tour 127.0.0.1:42730 end --hearthstead
```

A tour connects four builders and one director. Each builder submits its
own orders and acknowledgements. The director submits time, chunk and
generation changes. The clients check the input prefix before continuing,
synchronize when necessary and converge every 24 inputs and at the end.
The stop is an absolute input count. Each report gives the five clients'
combined byte counts, operation counts and final digests.

The [Hearthstead](settlement-authoring.md) example ends at cursor 83 and
revision 124. Enter `stop` in the server terminal to close the world and
publish the recording. The [Direct3D 12 player](alder-player.md) can now
replay and photograph the session.

```sh
taktvale-camp inspect village
taktvale-camp upgrade take.json check-village
taktvale-alder inspect end take.json
taktvale-alder capture end pictures take.json
```

Compare the first two tips. The second world was built solely from the
recording. To change the layout, replace `--hearthstead` on both create
and tour with `--brief FILE`. Both also accept a plan path or `--sample`.
Creation uses only the initial map. A guided tour preserves repeated and
refused inputs from that plan. Every guided mutation requires the exact tip.

## Let players choose their own actions

Start a new world. Leave out `--guided` for free play.

```sh
taktvale-camp create camp --sample
taktvale-camp serve camp 127.0.0.1:42731 --record session.json
```

In separate terminals run `taktvale-camp join 127.0.0.1:42731 1` and
`taktvale-camp join 127.0.0.1:42731 2`. Seats 3 and 4 work the same way.
Use `watch` for a read-only observer. In the first builder's terminal,
send one JSON value per line, waiting for a reply each time.

```jsonl
{"task":{"gather":100}}
"sync"
"leave"
```

The second builder can gather node 101. The observer can issue `"sync"`
at any time. Every join, poll or submission returns a JSON line with
`update` and `current`. The latter includes the input cursor, storage
ordinal, history tip, local receivers and world. Inspect the game replies
in `update.inputs`. An applied request can contain a gameplay refusal,
for instance if another player got the last resource. A client stops
on `"leave"` or end of input.

A task uses the next available order ID. To retry an uncertain submission,
keep the original player, generation, sequence and task together and send
the complete input, for example `{"issue":{"id":[1,1,1],"task":{"gather":100}}}`.
An identical retained request reports `duplicate`. Reusing that ID for
another task reports `conflict`. Check the current state and receipt
before deciding to issue a **new** order. An observer cannot issue orders
and no connection can switch roles.

The server advances 60 simulation ticks per elapsed second with at least
one builder connected. It skips catch-up after stalls. The clock stops
when only observers remain. Live builders may activate a chunk with
`{"set":{"chunk":1,"mode":"active"}}` at the current tip. They cannot
set the clock or acknowledge receipts directly. The host handles up to
four pending receipts at startup and after each committed player input or
clock advance. Disconnects leave the village and the order sequence intact.

## Keep a replay

`--record NEW_PLAN` is optional. On a nonempty world add `--from SOURCE`
with the exact input prefix, such as `--from session.json`. The source
may include later inputs. The host verifies and retains only the prefix
through its current cursor. It then records the authoritative order of
all committed inputs, including automatic time advances and receipt
acknowledgements. Network retries rejected before publication add nothing.

Use a fresh file outside the world. On `stop` the writer replays the
complete recording, checks the final image, ordinal and tip, and publishes
the plan only on success. The ordinary plan limits are 2,048 inputs and
128 KiB of JSON. If the session exceeds them, the world stays saved and
export fails. The recording stays in memory until a clean stop. A process
crash can lose the recording while leaving committed storage recoverable.
A world recovered between delivery and acknowledgement may have to
complete that acknowledgement before its inputs can reproduce its tip.
Use `export` on a closed world to preserve a portable save independently.

## Replication and recovery

The server accepts up to 12 TCP connections and services at most one
request per peer per turn. A partial frame has a five-second deadline.
Idle connections expire after 30 seconds. Send periodic polls to stay
joined. Slow readers cannot block a different socket. All durable writes
still share one writer and a slow disk can delay the whole settlement.

`TVJOIN01` uses an 80-byte request and a 56-byte response header. A reply
carries one of three payloads.

| Payload | When | Body |
| --- | --- | --- |
| Snapshot | Initial join or an unavailable prefix | One checked `TVCAMP02` transfer, up to 2 MiB plus 88 bytes |
| Inputs | An exact retained prefix | One 24-byte little-endian operation per committed input |
| Current | Exact tip and revision | Zero bytes |

One input can publish both a delivery and an acknowledgement. Each
replica reconstructs those events, replies and storage hashes on a copy,
then installs the copy only when its final revision and tip agree.
The host retains 96 input boundaries. In live play a fresh order may use
a retained view up to 91 inputs behind, leaving room for the order and
four acknowledgements. The host resolves competing actions in commit
order. Wall-clock arrival order can vary. The recorded order is replayable.

A connected observer that falls behind can replace its view from a
checked snapshot. After a broken connection, the Rust `Client::resume`
requires an exact tip or a retained chain of inputs. If that fails, inspect
the intended world and explicitly join again for a new snapshot. An I/O
error after submission can leave a committed order without a reply.
After a server write failure, close the writer and reopen the world.

## Reproduction evidence

A Linux debug host and a Windows release tour ran on one machine.
A single uninterrupted Hearthstead run made 116 exchanges across five
connections. Of 62,196 application bytes, initial snapshots accounted for
36,460, replicated inputs for 9,960 (83 × 5 × 24), and fixed requests
and reply headers for 15,776. These counts exclude TCP and IP overhead.
They measure this route, with no claim about network latency or throughput.

We also stopped and reopened the host at cursors 0, 1, 2, 37, 82 and 83.
At every stop the Linux transfer matched a local Windows run byte for
byte. Every recorded plan replayed to the same tip on Windows. The final
transfer had SHA-256
`aeb1293c9d277440c5b60c13eea92c6d0b7ed20b814ba74f85e8bdac7ac1f2aa`.

For free play, Windows clients controlled seats 1 and 3, Linux clients
controlled seats 2 and 4, and a Windows observer followed all four.
Each builder collected one resource from the sample map. The observer
saw all four acknowledgements, a retry returned `duplicate` and a request
on behalf of another player returned `forbidden`. Replaying the observed
inputs reproduced the exported save. Replaying the server recording
reproduced its tip as well.

Run `cargo test --locked --manifest-path action/settlement/Cargo.toml --features host --test session`
for socket, reconnect and restart cases. Run
`cargo test --locked --manifest-path action/settlement/Cargo.toml --features host --lib store::session`
for frame validation, a corrupt update and an interruption between
receipt delivery and acknowledgement. These tests do not cover separate
physical machines, a public network or migration of the live writer.
