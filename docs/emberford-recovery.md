# Resume an interrupted expedition

A local [Emberford party](emberford-party.md) can keep its progress across host process loss. One writer owns the world at a time. Opt in with `--world`. Without that option the networking loop keeps its history in memory. A local file system, the same game rules and trusted participants on one machine are required.

For offline checks and an approved extension of a closed copy, use
[shared project recovery](project-recovery.md). Keep the native party
commands below for hosting, creating and exporting worlds.

## Try it without a window

For a fixed origin and a 64-bit clock, [start from a world checkpoint](placed-hosts.md). Keep using the full checkpoint for each guest, append and export. The example below uses a plain expedition save.

Build `taktvale-party` from `action` with `cargo build --locked --release --bin taktvale-party`. Use an empty workspace and put the executable on the path.

```sh
taktvale-party frontier create river
taktvale-party frontier advance river 901
taktvale-party frontier export river den.json
taktvale-party frontier lab dedicated 4 crew --gap 2 1263 3152 --world river
taktvale-party frontier inspect river
taktvale-party frontier export river signal.json
```

The lab makes one report directory and launches four clients. It starts inside the encounter. Seat 2 leaves in the middle of the fight and rejoins after the defeat. Check `crew/report.json` for `stored`, `offline_match`, the catch-up count and four final receipts. Check `run.stage`, `run.progress`, `run.rewards` and `run.survey.settlement` in the inspection output. The sample ends at boundary 3518 with a delivered seal and one reward for each traveler.

Copy the two JSON exports to another computer. Reproduce the branch there without opening the editor or exposing a port.

```sh
taktvale-party frontier create branch --resume den.json
taktvale-party frontier append branch signal.json
taktvale-party frontier append branch signal.json
taktvale-party frontier export branch checked.json
taktvale-3d --light dusk frontier review checked.json pictures
```

The second append reports zero in `committed`. The last command is optional. It uses a Vulkan device to make an [illustrated report](emberford-player.md). The server tools work without one.

| Command after `taktvale-party frontier` | Effect |
| --- | --- |
| `create NEW_DIR` | Create an exclusive private directory with the sample. Add `--mission FILE` or `--resume SAVE` to supply a different initial history. |
| `inspect DIR` | Lock the world and replay the selected prefix. Print the current boundary, stage, objectives, travelers, resources, wildlife counts and state digest. |
| `advance DIR BOUNDARY` | Test a scripted continuation and commit it in one batch. Use an absolute boundary. A past or unreachable target fails before publishing. |
| `append DIR SAVE` | Verify an entire player recording against the same mission and all prior inputs. Commit only the new suffix in one batch. Reject shorter or conflicting recordings. |
| `export DIR NEW_FILE` | Write the seed's save type outside the directory and verify it by replay. Keep this portable copy for transfer and backups. |

Use new paths. Keep report directories, guest recordings, mission files and backups outside the private world directory. Leave the internal files to the host. A locked, incomplete, corrupt or incompatible world fails to open. If the seed or committed history is damaged, restore your last known good export into a fresh directory.

## Restart a live local host

1. Create a world once with `taktvale-party frontier create trail`.
2. Run `taktvale-3d frontier host 4252 2 --world trail` and join with `taktvale-3d frontier join 4252 1` in another terminal. For a dedicated host use `taktvale-party frontier serve 4253 2 run-a --world trail` and join slots 0 and 1 on that port. Use the same mission on all clients. For a placed directory also supply a matching `--resume` world checkpoint to each guest.
3. If the host stops, wait for its process to exit. Inspect the directory. For an unfinished trip, restart with the same `--world trail` and a fresh report path for a dedicated host. All invited clients need to connect again. Each can supply its own matching `--resume SAVE` or start at the beginning of the mission. The host supplies missing turns.
4. If the expedition ended before the final reply arrived, export the completed save. A finished world cannot start a new lobby. Inspect or replay the result directly.

Only hosts accept `--world`. A normal player window close signals its world writer and waits for it to finish. A client-side `--record` file covers turns already presented and can trail the host. The last durable turn may also be ahead of a guest that never received the reply. Reopen and inspect after any write error. An errored writer cannot continue. Use an absolute target or a matching recording to retry. Bindings, owners, traffic, pending inputs and receipt counters end with the session.

## Storage contract

- The host holds an exclusive OS lock on `writer.lock`. The immutable `start.json` stores a verified mission and starting prefix. `turns.tvf` holds one selector byte, two 108-byte headers and three bytes per remaining possible tick. Maximum tape size is 108,217 bytes for 36,000 ticks. A fresh writer replaces its verified snapshot once before updating the file in place, so existing hard links cannot change other copies.
- Store four six-bit controls per tick. A header contains `TVFORD02`, the seed hash, an absolute little-endian u32 boundary, the expedition stamp and a SHA-256 checksum over the slot marker and header body. The stamp includes the commands and events, both local clocks through their state, the party and wildlife.
- Write only new rows and the inactive header. Sync and read back both. Select the new prefix with one byte, invalidate the previous header, sync and check the markers. Then send the turn to guests. A failed publication leaves the writer unusable. An interrupted write may leave unpublished bytes beyond the selected boundary.
- Recovery checks the exact tape size, replays the selected controls from the seed, and recomputes the selected header. It ignores unpublished rows and the inactive header. A failed header or state check stops recovery. Verification cost grows with the history.

These checks cover abrupt process termination with the OS and local volume still running. They assume a private directory and one cooperating writer. Power cuts, disk failure, network file systems, hostile replacement, automatic host election, authenticated identity and exactly-once external side effects are outside the tests. No proof of the combined expedition or file system is claimed.

## Local evidence

The Windows x64 and Linux x64 tests each terminated a child host with a connected guest at eight points. They covered the first file replacement, incomplete and complete rows, a verified header, selection, final sync and a sent reply. The guest saw no premature response. Restart replayed the published side of each interruption. A new connection took the missing suffix and committed the next turn. Separate write faults bracketed the forge, hearth, encounter entry, first crown hit, defeat, return and delivery. The four final reward counts remained one.

Each platform exercised five accelerated four-seat labs with storage. The sample, interrupted fight, edited route, mid-fight seed and freezing case all matched offline exports. Fourteen sample prefixes and the output of a 36,000-turn route matched byte for byte across the two native builds. Both imported and extended histories from the other build. Repeating an append committed zero turns.

Two live 3D player hosts each resumed a save from the other platform at boundary 1,263. Both refused a concurrent reader, lost one guest, replayed the returning guest's missing commands (105 on Windows and 75 on Linux), and collected three final receipts. The host, all final guests and a reopened world exported identical saves. The Windows host presented 1,225 frames during the remaining trip and the Linux software renderer presented 153. The display can skip turns.

The table records one four-seat dedicated trial per row using the sample, storage and four independent guest processes. The release builds ran separately on one Core i5-13500. Linux ran under WSL on its native file system. Times measure the host turn including network collection, simulation, persistence, confirmation and any final receipt wait. A late turn ended past its scheduled deadline. Accelerated runs have no deadline.

| Platform | Clock | p50 ms | p99 ms | Maximum ms | Late in 3,791 |
| --- | --- | ---: | ---: | ---: | ---: |
| Windows | Accelerated | 0.514 | 0.739 | 7.353 | n/a |
| Linux | Accelerated | 0.725 | 1.498 | 7.279 | n/a |
| Windows | 60 Hz | 0.834 | 1.862 | 8.103 | 0 |
| Linux | 60 Hz | 1.172 | 5.544 | 20.432 | 1 |

The Linux turn finished 3.86 ms late. A separate Windows player-host trial with all 3,791 turns measured 1.069 ms at p99 after moving to the fixed tape, down from 19.677 ms in an experimental version that replaced a file on every turn. Some accelerated runs under concurrent load still exceeded 16.67 ms. Local timings vary with storage, scheduling and background work. Measure the intended host with `lab dedicated 4 NEW_REPORT --paced --world DIR` before relying on its cadence.
