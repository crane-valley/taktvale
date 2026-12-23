# Four seats on The Beacon Road

Choose an available chapter at the [supply camp](beacon-road.md).
Players and headless agents use the same book, dispatch, world placement
and confirmed input history. Run these commands in the extracted kit
with fresh destination folders. The shell examples use PowerShell.
Linux can use the corresponding headless binaries without the suffix.

## One command for a party rehearsal

```powershell
$game = "The Beacon Road"
$play = ".\taktvale-bellback.exe"
& $play road drill $game spark First --orders scout.json
& $play road inspect $game --resume First
& $play road drill $game quarry Ridge --resume First --until 1000
& $play road drill $game quarry Back --resume Ridge
& $play road play $game Home --resume Back --scene trail.json
```

The drill starts an accelerated player host and three socket guests in
one process. It needs no GPU, fixed port, display or extra terminal. It
checks participation, the four independently replayed saves, the final
receipts on a completed leg and the progression rules before writing the
resume marker. Inspect `party-report.json` for the host and its `guests`.
Seat zero writes `party.json`. The three other saves are `seat-1.json`
through `seat-3.json`. Keep the new directory to hand control back to
a window or to another agent.

A drill accepts zero to four `--orders FILE` pairs followed by an
optional `--until N`. Each [plan](../viewer/bellback/examples/scout.json)
names a distinct zero-based seat and ends with `"finish": "party"`.
The sample holds seat 2 still for inputs 0 through 14. The guide fills
every other turn. Plan times are relative to recorded events on the
starting tape. A fresh departure has only boundary zero. To act at
a later event, first save through that event and use `--resume`.
Supply the plan again on resuming. Its original input numbers still
apply. For example, an interruption at boundary 9 leaves six of the
sample's orders. Check `submitted` to see how many were actually used.

For a provisioned game, [sail from a settlement](passage-kit.md#sail-together)
with `road passage`. Guests discover the host by voyage folder and slot.
Only the host publishes the return to the village.

## Independent processes

The transport is for trusted **IPv4 loopback on one computer**.
Do not forward the port. Each participant gets a separate output folder.
For two seats, run the host and then the guest in separate terminals.

```powershell
.\taktvale-bellback.exe road host "The Beacon Road" spark 4259 2 Lead --scene trail.json
.\taktvale-bellback.exe road join "The Beacon Road" spark 4259 1 Guest --guide
```

A player host controls seat 0 and invites slots 1 through the seat count
minus one. Use 2, 3 or 4 seats. An agent can pass port 0 to the host
and read `port` from the `listening` event on standard error. The guest
needs the actual port. Remove `--guide` for a native Windows x64 guest.
The party starts when the invited seats arrive. G toggles the guide in
a window. The network clock continues while a window loses focus.
See the [network rules](emberford-party.md) for timeouts, replacement
inputs and reconnects.

For a dedicated server, start with a held expedition. Run the last two
commands in separate terminals while the first is waiting. Both seats
join as guests. The server can also run without a renderer.

```powershell
.\taktvale-party.exe frontier serve 4260 2 Watch --resume Ridge\active.json
.\taktvale-bellback.exe road join "The Beacon Road" quarry 4260 0 West --resume Ridge --guide
.\taktvale-bellback.exe road join "The Beacon Road" quarry 4260 1 East --resume First --guide
```

West starts at the held boundary. East starts at the same departure
with a shorter history and verifies the missing 1,000 turns. Both should
reach the same progress head as Back. A different book, dispatch,
placement or divergent prefix cannot silently replace the starting trip.

## Option order and failure handling

1. Give the project, chapter, port, player count or seat index, then
   the new directory. A drill omits the port and seat.
2. Put `--scene FILE` and at most one of `--resume DIR` or
   `--from PROGRESS` before the control options. A held journey requires
   its original chapter. `--from` starts at a delivered camp.
3. For an independent participant choose a window by default, `--guide`,
   `--orders FILE` for that seat or `--smoke` for a hidden D3D12 check.
   A smoke seat sends one input and draws up to six frames.
4. Optionally stop at a later boundary with `--until N`. Give all
   participants the same limit to compare a planned interruption.
   A headless player host alone can append `--fast`. A drill sets it
   automatically.

Read `party.end`, `party.traffic` and `board` on stdout. A normal stop
can leave a held journey. A lost attempt grants nothing and exits 3.
A network or validation failure can leave a prefix in `party.json`
without `resume.json`. Keep the last complete journey. The records
support replay and local forks, with no authentication or remote
ownership guarantee.
