# Follow a herd from another process

A [Ridgewater](ridgewater.md) host on the same machine can move the world
from one [saved boundary](wildlife-storage.md) to another while separate
processes follow different travelers. The host waits for every selected
view to be confirmed before publishing the next save. A follower needs
the plan, its slot and the starting tip. It runs no simulation and takes
no path to the host's save.

## Find a hart and recover its trail

Use PowerShell 7 from the repository root. This starts a host on a free
loopback port, records the first traveler and deliberately discards the
local baseline after boundary 6. Keep the save in a fresh private
directory. No GPU or editor is needed.

```powershell
cargo build --locked --manifest-path action/Cargo.toml --release --bin taktvale-party
$Target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'action/target' }
$Party = (Resolve-Path (Join-Path $Target 'release/taktvale-party.exe')).Path
$Plan = (Resolve-Path 'action/examples/ridgewater.json').Path
$Valley = Join-Path $PWD 'Valley'
$Start = & $Party wilds $Plan save 0 $Valley | ConvertFrom-Json
if (!$Start.ok) { throw 'Use a new private directory' }
$Source = [System.Diagnostics.ProcessStartInfo]::new($Party)
$Source.UseShellExecute = $false
$Source.CreateNoWindow = $true
$Source.RedirectStandardOutput = $true
foreach ($Word in 'wilds',$Plan,'broadcast',$Start.tip,'205',$Valley,'0','0') {
    $Source.ArgumentList.Add($Word)
}
$Server = [System.Diagnostics.Process]::Start($Source)
try {
    $Ready = $Server.StandardOutput.ReadLine() | ConvertFrom-Json
    if ($Ready.event -cne 'listening') { throw 'No lobby' }
    $Track = & $Party wilds $Plan follow $Start.tip $Ready.port 0 `
        --track 2148008960 --forget-after 6 --record field.rwv | ConvertFrom-Json
    $End = $Server.StandardOutput.ReadLine() | ConvertFrom-Json
    $Check = & $Party wilds $Plan check $Valley | ConvertFrom-Json
    if (!$Track.ok -or !$End.ok -or !$Check.checked -or
        $Check.tip -cne $Track.tip -or $End.tip -cne $Track.tip -or
        $End.observers[0].history_sha256 -cne $Track.history_sha256) {
        throw 'View or checkpoint mismatch'
    }
    $Track.traffic
    $Track.samples | Where-Object tick -in 0,6,12,138,205
} finally {
    $Server.WaitForExit()
    $Server.Dispose()
}
```

At boundary 12 the follower needs a complete view. It gets one repair,
confirms 36 views and finishes at 205, including the short final step.
Each sample uses the plan's integer X and Z coordinates in units of
1/4096 m. A missing subject gives `visible: null` even though it may
still be active for another traveler. Visibility here means membership in
the local interest set, including actors behind the camera or an obstacle.
The optional `--record` flag needs a new file. It stores only the confirmed
packets once the host announces publication, together with the slot and
the whole plan. Photograph `field.rwv` directly with the
[native field camera](ridgewater-camera.md) on Windows. Inspect and
verify it without a GPU on either host platform.

Keep the subject ID when asking the [trail camera](ridgewater-trail.md)
to plan photographs from the same world. With the reference player on
the path, make a second observation using the original plan.

```powershell
$Ticks = ($Track.samples | Where-Object tick -in 0,12,36,108,138,205).tick -join ','
taktvale-3d wilds track $Track.subject $Ticks $Plan > camera.json
taktvale-3d --light dusk wilds album camera.json Photos $Plan
$Photos = Get-Content -Raw Photos/manifest.json | ConvertFrom-Json
foreach ($Shot in $Photos.frames) {
    $View = ($Track.samples | Where-Object tick -eq $Shot.tick).visible
    if (!$View -or $Shot.subject.id -ne $Track.subject -or
        $View.kind -cne $Shot.subject.kind -or $View.motion -cne $Shot.subject.motion -or
        ($View.heading -join ',') -cne ($Shot.subject.heading -join ',') -or
        ($View.at -join ',') -cne ($Shot.subject.at -join ',')) {
        throw "Different subject at $($Shot.tick)"
    }
}
```

This camera replays the plan locally. Check `Photos/REPORT.md` to see
the animal enter a run. The transition from rest through walking to
flight can also be checked directly in the received samples.

## Observe several routes

Run the following commands with `taktvale-party` on the path. Substitute
the 64 lowercase hexadecimal characters from the first command for
`TIP` and the port from the second command's first JSON line for `PORT`.
Start both followers in other processes during the 30 second lobby.

```text
taktvale-party wilds action/examples/ridgewater.json save 0 Meadow
taktvale-party wilds action/examples/ridgewater.json broadcast TIP 205 Meadow 0 3,0
taktvale-party wilds action/examples/ridgewater.json follow TIP PORT 3 --track 4
taktvale-party wilds action/examples/ridgewater.json follow TIP PORT 0 --track 2148008960 --forget-after 6
```

Choose one to 32 distinct zero-based traveler slots in the plan.
Traveler actor IDs start at one. Each observer receives a separate
neighborhood, at most nine regions. The slot list only selects views.
All travelers still move according to the plan, including those with
no connected observer. The end must be 1 to 3,600 ticks after the current
save, within the plan and the ordinary work limit.

Read the final JSON line from the host. Compare each slot's
`history_sha256` and `traffic` with its follower and compare the new
`tip` across all reports. The history hashes the concatenation of
confirmed view checksums in order, including the initial and final
views. A repair contributes one confirmed view. Reports use slot order
regardless of connection order.

- A missing peer, dropped connection before its last confirmation,
  unexpected receipt or checksum mismatch aborts the advance. An invalid
  join also ends the lobby. The previous publication remains usable.
- After the last confirmation the host still has to publish. A follower
  that misses the final notice cannot infer whether publication succeeded.
  Close the host first and run `wilds PLAN inspect DIR`. The host field
  `commit_sent` reports a successful socket write, without proof of delivery.
- An exact retry of the most recent transition uses the same starting tip
  and stop as `advance`. It returns `replayed_commit: true` and
  `observers: []` without listening. Read the first output line before
  starting followers. A retry recovers the save, never a lost transcript.
- To resume, use the **new** tip and a later stop. The new run starts
  with a full view of the saved boundary. Run `wilds PLAN check DIR` to
  replay the whole route independently.

## Protocol and limits

Use only trusted local processes. The [host](../action/src/wilds/network/server.rs)
and [follower](../action/src/wilds/network/client.rs) use IPv4 loopback.
Plan IDs, checksums and tips catch mistakes. They provide no peer
authentication, permission checks or confidentiality. A local participant
can stall or cancel a run. The private save lock covers the lobby,
simulation and publication.

The existing party code already handles bounded reads on
[TCP streams](https://doc.rust-lang.org/std/net/struct.TcpStream.html).
An ordered stream lets the host wait for a receipt before changing that
slot's baseline. A [datagram path](https://doc.rust-lang.org/std/net/struct.UdpSocket.html)
would need separate sizing, delivery and loss rules. Use this local
transport to exercise the binary feed and recovery. It runs as fast as
the slowest follower permits. It does not measure internet latency or
test player input, authentication, relays or production capacity.

All multi-byte integers are little-endian. No messages include padding.

| Direction | Bytes | Contents |
| --- | ---: | --- |
| Join | 101 | `RWL1`, u8 slot, 32 raw plan ID bytes, 64 ASCII bytes of starting tip |
| Start | 12 | `RWL1`, u32 start, u32 stop |
| View | 2 + body | u16 length, one [RWA1 snapshot](ridgewater.md#observer-snapshots), at most 10,415 body bytes |
| Reply | 37 | u8 status, u32 tick, 32 raw view checksum bytes for status 1 or 32 zeros for status 0 |
| Commit | 68 | `RWC1`, 64 ASCII bytes of the published tip |

Start with a full view. Send a view every six simulation ticks and at
the exact stop. Every 60 ticks from the start, refresh all baselines.
Use a delta only when smaller. A status of zero requests one full retry
of the current delta at the same tick. The host shares a two-second
send and receipt budget across all observers for that boundary. A
`--forget-after TICK` test drops a *confirmed* local baseline before the
end. The next view only needs repair if it is a delta.

## Repeat the socket check

```text
cargo test --locked --manifest-path action/Cargo.toml --test wildlife_observers
cargo test --locked --manifest-path action/Cargo.toml --lib wilds::network::
cargo run --locked --release --manifest-path action/Cargo.toml --example measure_observers -- NewResults
```

The first test launches separate executables. The [measurement](../action/examples/measure_observers.rs)
uses one thread and one real socket per observer in the same process as
the host. Each traveler crosses a boundary and comes back on a disjoint
route. Each region has ten animals. Every fourth slot starting with zero
forgets its baseline after tick 6. Check each receipt history, the new
save and uninterrupted play after 121 ticks.

On one i5-13500 PC, three release runs per OS produced identical plan
results, view histories, traffic totals and save files. Windows x64 and
Linux x64 under WSL used separate loopback networks and local filesystems.

| Observers | Confirmed | Repairs | RWA1 bytes | All full | Host bytes | Observer bytes | Windows ms | Linux ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 4 | 88 | 1 | 56,682 | 143,088 | 57,180 | 3,697 | 11.71 | 10.01 |
| 8 | 176 | 2 | 113,609 | 286,176 | 114,605 | 7,394 | 16.21 | 11.81 |
| 16 | 352 | 4 | 227,169 | 572,352 | 229,161 | 14,788 | 20.67 | 15.84 |
| 32 | 704 | 8 | 455,276 | 1,144,704 | 459,260 | 29,576 | 32.42 | 54.46 |

RWA1 bytes include discarded deltas and replacement snapshots. All full
is the computed size of one full body per confirmed view. Host and
observer totals include framing, join, replies and publication, excluding
OS and network headers. Times are median wall times for the entire
interval, including thread creation, opening the save, connecting,
simulation, transfer and publication. The initial save and the
independent final check fall outside the timer. At 32 sockets, the
Linux runs took 53.12 to 56.91 ms and Windows took 29.52 to 38.57 ms.
The source of the jump on Linux has not been isolated.

The separate-process example above confirmed 36 views on each socket.
Slot 0 requested one repair and received 51,209 body bytes. Slot 3
received 44,711 body bytes with no repair. The two OS runs matched on
both reports, the host result, the original save receipt and the final
check after newline normalization. All five save files matched byte
for byte. On Windows the six reference camera cues matched the received
ID, position, heading, kind and motion, including the repaired view.
