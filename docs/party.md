# Bellback party stream

[Play in the 3D viewer](bellback-player.md#host-and-join) or use the headless lab below.

## Run a local party

From `action`, run `cargo build --locked --release --bin taktvale-party`.
The examples assume the resulting executable is on your path.

```sh
taktvale-party lab player 4 hosted
taktvale-party lab dedicated 4 dedicated
taktvale-party replay hosted/session.tvh 62
taktvale-party lab dedicated 4 long-run --paced --soak
```

Use a new directory for each lab. Its `encounter.json`, `session.tvh` and
`report.json` retain the source, replay and measurements. The report's
`build` object identifies the hashed build inputs, compiler, target and
profile independently of the logical trace. The harness starts
one independent client process per remote seat. Choose 2 to 4 controlled seats.
The script always has four fighters. Unassigned fighters use built-in controllers.
In player mode the host submits slot 0 locally. In dedicated mode it has no seat.

Omit `--paced` for accelerated execution. `--soak` sets the sample to 108,000
ticks and enables repeat. Replace it with `--scene FILE` for a custom encounter
or `--resume FILE` for a verified, unfinished recording. The server rejects
requests to reserve a remote seat that cannot return by the final tick.
The lab requires every invited guest to confirm the terminal digest and checks
both a fresh file replay and a separate continuation without sockets.

For a dedicated session in separate terminals, start the first command and then
the two clients. Replace 4242 with a free local port. The host waits up to two
minutes for the initial connections. Initially offline guests include that
lobby period in their join budget. The host collects all active inputs against
one two-second turn deadline. When a seat stalls, the host still consumes
already queued commands from the remaining sockets. When a new guest needs history, add one
millisecond per turn in the longest missing prefix, at most 108 seconds.
Client reads allow for this and for the lobby on the first turn. Supply the same scene on both sides. The
ordinary server leaves a disconnected seat open for another process.

```sh
taktvale-party serve 4242 2 trial
taktvale-party bot 4242 0
taktvale-party bot 4242 1
```

## Protocol and scope

This protocol is for a trusted, same-machine experiment. Bind and connect to
IPv4 loopback only. A seat invitation is a slot allocation. Anyone on the
machine may claim an available invited seat. There is no remote exposure,
identity provider, encryption or relay. Version 1 is independent of the 2D
wire. Never dispatch one protocol as the other.

The authority owns one [Bellback](bellback.md) simulation and commits 60
ticks per second in paced mode. The player host owns slot 0 in process.
A dedicated host can serve all four sockets. Uninvited seats use the built-in
controllers. A client can request only its assigned seat's next input. This
experiment runs one lockstep turn per active socket with a bounded timeout.
Slow clients can stall a turn. Prediction over physical networks
requires a separate transport experiment.

Use little-endian integers. Pack a command as
`9 * button + 3 * (z + 1) + x + 1` with buttons wait, light, heavy, dodge and
jump numbered 0 through 4. Reject values above 44. Pack all four commands
into the low 24 bits of a u32, six bits per slot in slot order. The next four
bits indicate online slots. Require the high four bits to be zero. Offline
slots must send neutral input in a record. All command values in a turn are
checked before simulation.

1. The client sends the magic and protocol `TVP1`, requested slot, canonical
   script digest, consumed boundary and transcript digest at that boundary.
   The host validates the invitation, script, prefix and current occupancy.
   A new binding gets a monotonically increasing generation. The host
   advertises its current boundary and transcript digest. Send only missing
   four-byte records. The client replays them and checks the digest before
   submitting another command.
2. Each input carries a u32 binding, u32 target tick and one command byte.
   It must match the current connection and next open tick exactly. The
   server supplies the player ID. On a scheduled disconnect, end the old
   socket and commit neutral input until the scheduled return. On unexpected
   losses, fail a strict test or leave the seat disconnected in live mode.
3. Each commit carries a u32 tick and one packed u32. Send the full
   transcript digest every 60 ticks and at the final tick. A client applies
   the record only at the indicated boundary, compares digests and returns
   its terminal digest for verification. Catch-up replay never emits old
   notifications to the live display.
4. A recording contains a bounded script, the committed prefix and its final
   transcript digest. A fresh process checks every row before accepting the
   recording. Replaying a complete or partial file does not consult a socket,
   clock or renderer. A digest detects differences. It does not establish
   authenticity.

## Recording and limits

The on-disk magic is `TVHUNT01`, followed by a u32 byte count, the canonical
UTF-8 scene, a u32 tick count, four bytes per turn and a 32-byte transcript
digest. There is no trailing data. Both count fields are limited before
allocating or stepping. The header is at most 65,536 bytes of scene data and
the turn section is at most 432,000 bytes. The host retains a 32-byte prefix
digest per boundary for reconnect verification. Session files are written to
new paths. A truncated file is rejected. This recording is independent of
transactional world storage.

The hello is 73 bytes, the successful response 41 bytes before missing rows.
A refusal uses one byte. A successful client sends nine bytes per turn and
a final 32-byte receipt. An ordinary commit costs eight bytes per peer and
a digest commit costs 40 bytes. The `traffic` counters describe application
payloads on successful exchanges. They exclude IP and TCP headers, retransmits
and failed partial writes.

## Recorded accelerated runs

Native x64 Windows and Linux release builds ran both host modes with four
seats using `--soak` and no pacing. Each run lost the connection to slot 2
at tick 520, recovered 124 missing turns, matched the
[offline transcript](bellback.md#reproduction-evidence) and verified every
client receipt. Replaying the Linux file on Windows and the Windows file on
Linux reproduced the same trace. All four files were identical at 433,103
bytes with SHA-256
`54e51284d4001a0043a6e524721e5d8ef27a65cc6139ca3a640e679c82f341f6`.

| Host | Remote clients | Bytes sent | Bytes received | Client receipts |
| --- | ---: | ---: | ---: | ---: |
| Player | 3 | 2,764,404 | 2,915,272 | 3 |
| Dedicated | 4 | 3,686,045 | 3,887,377 | 4 |

## Four-seat paced sessions

Release binaries from `11e681e7b7fbb8a686dc0d50074cd6d6a045cbad` ran
`lab player 4 NAME --paced --soak` on native Windows x64 and
`lab dedicated 4 NAME --paced --soak` on Linux x86-64 in a virtual machine
on the same development PC. Each spawned separate loopback bot processes.
The build input fingerprint in both reports was
`48b6f125c2166da6dc057c25c985ff7b2efe4d6ccdeec5e730f65a2ceff97a10`.

Both authorities committed 108,000 turns, replayed their own session files
and matched all client receipts and the offline transcript. A returning
client recovered 124 turns. Both files matched the accelerated recording
above byte for byte, including 935 simultaneous-hit turns, 130 dodges,
39 defeats and 39 rewards for each of the four seats. The payload byte
counts in the table above also held with pacing enabled.

| Authority | Step p50 ms | p95 ms | p99 ms | Max ms | Late completions |
| --- | ---: | ---: | ---: | ---: | ---: |
| Windows player | 0.1374 | 0.3671 | 0.6339 | 105.521 | 2,070 |
| Linux dedicated | 0.1111 | 0.3194 | 0.3916 | 39.870 | 28 |

Step times include command collection, simulation and sending the result.
They exclude the scheduled wait. A completion is late if it falls after the
start of the next 60 Hz slot, including any scheduling delay. The loop
catches up without dropping a turn. Both monotonic timers reported
1,800,000 ms. The external Linux process timer reported 32 minutes
3.53 seconds, including startup and verification. A preliminary run also
showed a gap between those two clocks. The cause remains unconfirmed.

The Windows authority reached 11,423,744 bytes of sampled working set.
The largest sample summed over all four processes was 42,450,944 bytes
(713 samples). The Linux process timer recorded a maximum resident set
of 12,980 KiB. These measures have different scopes. Other rendering and
build work ran concurrently. This is evidence of agreement under load.
Deadlines were missed on both hosts. Minimum hardware, sustained frame
rate, remote transport and the cause of late wakes remain open.

The [wire microbenchmark](loopback-join.md) also reports `party` data
for a nine-byte input and a four-byte turn. The latter encodes three active
players and one offline seat. Observed medians in nanoseconds on one Core
i5-13500 using the same release harness were as follows.

| Native build | Encode input | Decode input | Encode turn | Decode turn |
| --- | ---: | ---: | ---: | ---: |
| Windows | 2.23 | 4.91 | 6.42 | 11.38 |
| Linux | 1.75 | 4.39 | 5.28 | 7.62 |

These are hot, fixed-input CPU samples. Socket operations and full state
serialization are outside the measurements. Do not infer network latency
or host capacity from them.
