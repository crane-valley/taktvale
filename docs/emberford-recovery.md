# Resume an interrupted expedition

An [Emberford party](emberford-party.md) keeps its progress with `--world DIR`. The
directory holds the mission and the commands of every turn in one
[world file](world-journal.md#the-file). No guest sees a turn before it is saved.
Without the option the host keeps the expedition in memory.

Use a private directory on a local disk. One host opens it at a time. For checks
and approved writes on a closed copy, use [project recovery](project-recovery.md).
For a fixed origin and a 64-bit clock, [start from a world checkpoint](placed-hosts.md).

## Try it without a window

Build `taktvale-party` in `action` with
`cargo build --locked --release --bin taktvale-party`, use an empty folder and put
the binary on the path.

```sh
taktvale-party frontier create river
taktvale-party frontier advance river 901
taktvale-party frontier export river den.json
taktvale-party frontier lab dedicated 4 crew --gap 2 1263 3152 --world river
taktvale-party frontier inspect river
taktvale-party frontier export river signal.json
```

The lab starts four guest processes inside the fight. Seat 2 leaves at 1,263 and
returns at 3,152, after the defeat. `crew/report.json` shows `stored`, the turns that
were caught up and four receipts. The expedition ends at turn 3,518 with a delivered
seal and one reward for each traveler.

Copy the two JSON files to another computer and build the same expedition there.

```sh
taktvale-party frontier create branch --resume den.json
taktvale-party frontier append branch signal.json
taktvale-party frontier append branch signal.json
taktvale-party frontier export branch checked.json
```

The first append commits 2,617 turns, the second none. `checked.json` has the same
bytes as `signal.json`.

| Command after `taktvale-party frontier` | Effect |
| --- | --- |
| `create NEW_DIR` | Start with the sample. Add `--mission FILE` or `--resume SAVE` for another start. |
| `inspect DIR` | Replay the world and print the turn, stage, goals, travelers, supplies, wildlife and state digest. |
| `advance DIR TURN` | Follow the script to an absolute turn and save all of it at once. |
| `append DIR SAVE` | Take the later turns of a recording with the same mission and the same turns before. |
| `export DIR NEW_FILE` | Write the recording outside the directory and verify it by replay. Keep it as a backup. |

A locked, incomplete or damaged world does not open. Restore the last good export
into a new directory then.

## Restart a live host

1. Create a world once with `taktvale-party frontier create trail`.
2. Run `taktvale-party frontier serve 4253 2 run-a --world trail` and join slots 0
   and 1 with `taktvale-party frontier bot 4253 0` and `1`. Guests need no files.
3. If the host stops, wait until its process is gone. Start it again with the same
   `--world trail` and a new report folder. Every guest joins again and gets the
   turns that it misses.
4. A finished expedition cannot open a lobby. Export or inspect it.

A player window that closes waits for its writer. A recording of a guest holds the
turns that its window showed and can end before the host's. After a write error the
host stops. Open the world again to see the last saved turn.

## Checks

```sh
cargo test --locked -p taktvale-expedition --all-features --lib host::
cargo test --locked --features online-play --test placed_hosts
```

The [store tests](../action/expedition/src/host/store_tests.rs) stop a host with a
connected guest at every step of an append, reopen the world and let the guest
return. The [journal tests](world-journal.md#checks) do the same without a game. The
[turn times](world-journal.md#waiting) of a stored party are in the shared guide.
