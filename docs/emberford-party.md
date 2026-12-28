# A local expedition party

For a LAN or Internet game with the stock mission, use
[the private play kit](online-play.md). The local commands below
remain available for trusted experiments with custom missions.

Play [Emberford](emberford.md) with two to four participants or test an edited mission with one independent process per remote seat. This experiment uses trusted IPv4 loopback on **one computer**. Do not expose it through a port forward. Guests have no account identity or authenticated channel. Anyone on the machine with the mission and prefix can request a free seat.

To follow a viewpoint without occupying a seat, run
`taktvale-party frontier serve PORT SEATS NEW_DIR --observe VIEW_PORT`.
The [observation reader](observation-deltas.md) uses a separate loopback
socket. The `lab` command has no observer option.

Build `taktvale-party` in `action` with `cargo build --locked --release --bin taktvale-party`. For the optional window, build `taktvale-3d` in `viewer` with `cargo build --locked --release --no-default-features --bin taktvale-3d`. Put the binaries on the path. No studio, editor session, display or GPU is required for the lab and server commands.

## Reproduce a multiplayer run from a terminal

```sh
taktvale-party frontier lab player 2 duo
taktvale-party frontier lab dedicated 4 crew --gap 3 901 3152
taktvale-party frontier lab player 3 retry --paced --gap 2 1010 2011 --resume crew/left.json
taktvale-3d --light dusk frontier review crew/save.json field-notes
```

Use a new report directory for every run. To resume after host process loss, [create an expedition directory](emberford-recovery.md) once and use `--world DIR` as the last option on `lab`, `serve` or the 3D `host`. Keep that directory private and store all reports and guest recordings outside it. Replace the sample with `--mission FILE` or start from a verified `--resume SAVE` as the last option. Supply a [mission JSON file](../action/examples/emberford.json) or the unwrapped `save` object from a checkpoint. With `--gap SLOT LEAVE BACK`, the selected client saves its prefix and exits before input LEAVE. A fresh process opens that prefix at BACK. Choose an invited seat and two increasing boundaries strictly inside the remaining run. In the example the guest leaves just after entering the den and returns just after the defeat.

Inspect `report.json` for the run, receipts, bytes transferred, per-seat fallback counts, guest bindings, recovered ticks, host timings and replay status. The lab checks the departure, control mask of every turn, handoff count, catch-up length, reciprocal payload totals, terminal receipts and exact save against an independent offline continuation. It also reads and replays the written file. Check `run.stage` and `run.remaining` to distinguish mission success from a successful test of failure. Keep `start.json`, `save.json` and the optional `left.json` to reproduce any view. All three use the same save type as the seed. [Placed parties](placed-hosts.md) keep a world checkpoint in each file. Use its embedded `expedition` for local-only tools.

Pass a [campaign departure](expedition-campaigns.md#play-or-host-a-leg)
through `--resume` to take supplies into a leg. Return the final placed
save to the same campaign history to settle the delivery.

## Play with a local host

Start the first command and run the second in another terminal. The player host controls slot 0. Choose a free local port. For additional guests increase the seat count and join slots 2 and 3.

```sh
taktvale-3d frontier host 4252 2 --record leader.json
taktvale-3d frontier join 4252 1 --record guest.json
```

Use the [local controls](emberford-player.md#take-control-and-resume). G hands your seat to its script or gives you control again. The display counts seats controlled by the player host and connected clients, including those running the guide. Escape leaves. The session keeps moving while the window is unfocused and clears held input on focus loss. Pause and step are local-only controls. A separate worker handles the network clock. The renderer follows committed turns, checks the simulation every 60 ticks and on completion, and can skip intermediate displays on a slow GPU.

Place `--guide` immediately after the seat count or guest slot to start on the script. Use `--hidden` instead for an automated window test that exits at the final receipt or failure. It still needs a display server and a Vulkan device. Choose a fresh `--record` path. A normal close after synchronization writes the last prefix applied to the presentation. The host may have advanced since that boundary.

## Use a dedicated server

Start the following commands in three terminals. Seats start at 0. A bot can replace a window in either mode.

```sh
taktvale-party frontier serve 4253 2 ridge
taktvale-3d frontier join 4253 0 --guide --record red.json
taktvale-party frontier bot 4253 1 --until 901 --record early.json
```

After the bot exits, connect a new client to slot 1 while the expedition is still active.

```sh
taktvale-3d frontier join 4253 1 --guide --record blue.json --resume early.json
```

For a custom run give the host and all guests the same mission, either directly or through matching saves. Guests can start at boundary 0 or an earlier matching prefix. The initial lobby waits up to 120 seconds for all invited seats. After play begins, the host uses scripted input for unassigned and disconnected travelers. A guest must wait for the host to notice the departure before reclaiming the slot. Rejoin explicitly. The guest receives only the missing turns and checks the resulting state before submitting new input. A disconnected seat remains in the simulation and can receive rewards under the same rules as a scripted traveler. The lab requires all final guests to confirm. In live play inspect `traffic.lost`, `traffic.fallback` and `traffic.receipts` for incomplete participation.

## Frames on the wire

All integers are little endian. TCP transports a single ordered stream per guest. The host binds only to 127.0.0.1. This is a separate protocol from the [standalone hunt](party.md). It uses the same deadlines and local socket configuration. The host keeps at most eight incomplete greetings with a two-second assembly deadline. All seats share one two-second input deadline with a one-time allowance for replaying a suffix.

| Message | Bytes | Contents |
| --- | ---: | --- |
| Request | 73 | `TVF1`, seat, mission identity, u32 boundary, SHA-256 of the first three bytes of each earlier packed turn |
| Refusal | 1 | Status 2 |
| Accept | 41 + 4 per missing input tick | Status 1, u32 seat generation, u32 boundary, state stamp, missing turns |
| Input | 9 | u32 generation, u32 tick, one control code in 0 through 62 |
| Commit | 8 or 40 | u32 tick, four six-bit commands, four bits for participating seats, four zero bits, plus a stamp at every 60th boundary and the end |
| Final receipt | 32 | Guest's terminal stamp |

For an ordinary save the mission identity is SHA-256 of the normalized mission. The stamp covers the boundary, transcript and logical state including wildlife. [World checkpoints](placed-hosts.md#data-contract) also bind both values to the anchor and first tick. Every guest checks its own command and slot before accepting a turn. The transient ownership bits stay out of saves. A restored host reconstructs earlier turns with a zero ownership mask. A client with a different mission, incorrect history, stale binding, wrong tick or invalid controls cannot use that input for the requested seat. These checks detect accidental differences. They do not identify a user or protect a session from a malicious local process.

## Local measurements

Windows x64 and Linux x64 under WSL each completed 20 accelerated labs, using player and dedicated hosts, two through four seats, uninterrupted and interrupted hunts, an encounter prefix, high water, freezing and a 36,000-input route. Every save matched the corresponding offline file, including a guest missing 28,579 ticks. With no interruptions a full 3,791-tick trip used 34,224 guest-to-host and 32,417 host-to-guest application bytes per remote seat, including the handshake and final receipt. TCP headers and retransmission are outside these counters.

Four live sessions used guided 3D windows alongside headless processes. Each host mode ran on both platforms. One Windows player host saw a guest recover 105 missing turns. A Windows dedicated host started at boundary 1,263 and served four guests with starting prefixes of 0, 1,263, 54 and 0. All four terminal saves and the server save matched the uninterrupted reference. Both Linux runs included a departure and return. The software renderer displayed only 259 frames of one full trip. Matching the terminal state makes no guarantee about display rate.

In two paced, headless four-seat trials, one client left at 1,010 and returned at 2,011. The Windows player host measured 0.271 ms at p99 over 3,791 ticks. One late turn began 21.33 ms after its scheduled start. The rejoin turn took 18.68 ms including process launch. The Linux dedicated host measured 0.181 ms at p99 with no late turns in that run. Other dedicated tests with rendering had nine late turns in 2,528 on Windows and four in 3,791 on Linux. These are individual observations with different workloads. Inspect `timing.worst_late` to separate start lag and time spent advancing the turn.

Run `cargo run --locked --release --example measure_wire` in `action` and read `expedition`. On one Core i5-13500 the median nanoseconds per operation across 51 batches of 25,000 after four warmup batches were as follows.

| Native build | Encode input | Decode input | Pack four seats | Unpack four seats |
| --- | ---: | ---: | ---: | ---: |
| Windows | 2.23 | 2.23 | 6.74 | 7.80 |
| Linux | 1.88 | 1.83 | 6.68 | 7.43 |

These samples use fixed hot inputs. They exclude socket I/O, state stamps, file serialization, rendering and simulation. [Process recovery](emberford-recovery.md) has separate timings. Multi-machine LAN, relay and authenticated hosting remain open.
