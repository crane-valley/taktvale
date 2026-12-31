# A local expedition party

Play [Emberford](emberford.md) with two to four people on one computer, or test an
edited mission with one process for each seat. For a LAN or Internet game with the
stock mission use [the play kit](online-play.md).

The host accepts IPv4 loopback only and knows no accounts. Do not forward its port.
Every process on the computer can take a free seat.

## Reproduce a multiplayer run from a terminal

Build `taktvale-party` in `action` with
`cargo build --locked --release --bin taktvale-party` and put it on the path. The
lab and the server need no display.

```sh
taktvale-party frontier lab player 2 duo
taktvale-party frontier lab dedicated 4 crew --gap 3 901 3152
taktvale-party frontier lab player 3 retry --paced --gap 2 1010 2011 --resume crew/left.json
```

Each run needs a new folder for its report. As the last option choose
`--mission FILE` for a [mission](../action/expedition/content/emberford.json),
`--resume SAVE` for a recording or `--world DIR` for a
[saved expedition](emberford-recovery.md). `--paced` plays 60 turns a second.
`--gap SLOT LEAVE BACK` stops one guest before turn LEAVE and starts it again at BACK.

`report.json` holds the run, the traffic, the turns of each seat that the script
played, the turn times and the reports of the guests. The lab compares every guest
and the recording with an independent replay without a network, and it fails on a
lost guest or receipt. Read `run.stage` and `run.remaining` to tell a won expedition
from a verified defeat. `save.json` and `left.json` are recordings that you can
replay or resume.

Pass a [campaign departure](expedition-campaigns.md#play-or-host-a-leg) through
`--resume` to take supplies into a leg.

## Play with a local host

On Windows build the [player](emberford-player.md#play-the-sample). Start the host and
run the second command in another terminal. The host plays slot 0. For more guests
raise the number of seats and join slots 2 and 3.

```powershell
taktvale-emberford host 4252 2 --record leader.json
taktvale-emberford join 4252 1 --record guest.json
```

Use the [local controls](emberford-player.md#play-the-sample). G hands your seat to
the script or takes it back. The display counts the seats that people hold, also
those that follow the script. Escape leaves. The session goes on while the window
has no focus, and held keys are released then. You cannot pause a party. A thread
of its own keeps the network going, and the window shows committed turns. A slow GPU
skips pictures.

| Option, in this order | Where | Effect |
| --- | --- | --- |
| `--ahead` | `join` | Send each input five turns early, so that a slow line holds up nobody. |
| `--guide` | both | Start on the script. |
| `--record NEW_FILE` | both | Save the turns that the window showed. |
| `--mission FILE`, `--resume SAVE`, `--world DIR` | `host` | Choose what to play. A guest gets it from the host. |

When the host leaves, the windows of the guests say so and keep the last picture.
After a lost connection they do the same. Leaving still writes the recording.

## Use a dedicated server

Run these in three terminals. A bot follows the script. A window can take its place
with `taktvale-emberford join`.

```sh
taktvale-party frontier serve 4253 2 ridge
taktvale-party frontier bot 4253 0 --record red.json
taktvale-party frontier bot 4253 1 --until 901 --record early.json
```

When the bot has left, connect a new one to the same slot.

```sh
taktvale-party frontier bot 4253 1 --record blue.json --resume early.json
```

`--resume` saves the guest the turns that it knows. Without it the host sends all of
them. The lobby waits up to 120 seconds for every invited seat. The script plays the
seats that nobody holds and takes over when a guest leaves. A server without a
player waits while everybody is away. To watch a seat without taking one, add
`--observe VIEW_PORT` after the report folder and use the
[observation reader](observation-deltas.md).

## How a turn works

The [session](world-journal.md#the-session) carries the turns. A guest sends the
number of a turn and one byte, a control from 0 to 62 or 255 for the script. The host
commits a turn when it has the input of every guest in play. Two seconds after the
turn began it drops the late ones and lets the script play them. The commit goes to
everybody with the seats that gave their input. A guest compares its own command in
the turn with what it sent and proves its state every 60 turns and at the end.

A guest that joins takes part once it has replayed the past. Until then it holds up
nobody. Recordings do not say who played a seat.
