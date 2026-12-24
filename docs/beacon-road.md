# Play The Beacon Road

Take a seat in the [branching campaign](expedition-campaigns.md). The
Windows player keeps one native D3D12 window while the party moves from
camp to the trail, crosses the lake court, and brings back the seal. The
board at home lets you compare fares, packs and bounties. A headless
player can make the same decisions and take over the same trip.

## Start a kit

Use the pinned Rust toolchain with the Windows SDK compiler configured as
in [the native stage guide](bellback-stage.md). From the repository root,
prepare the [artifact launcher](artifact-retention.md#project-commands)
and use the cached dependencies.

```powershell
& $Artifacts project $Scratch . playkit bellback --beacon-road
```

Unpack the ZIP from `dist` in the reported directory to a new writable folder. The player
needs neither a toolchain nor the editor. The builder checks the inventory
before and after testing the extracted files. It checks four seats on
local loopback using the installed scout plan. It stops at boundary 1000
on the quarry road and compares the resumed ledger with an uninterrupted
run made by the party executable. This check uses no GPU.

Open `Start.cmd` to begin. Use the arrow keys to choose, Enter to play,
or G to follow the guide. Escape saves and leaves. Double-click the
`Resume.cmd` inside a journey to start a new folder from its last save.
See [the installed instructions](../viewer/examples/playkit/BEACON-ROAD.md)
for controls. When `TAKTVALE_ROAD_REHEARSAL` is defined the launchers
exercise the opening and ford continuation headlessly for packaging
tests. Leave it unset for normal play.

## Rehearse an edit

From the unpacked folder, check both routes, take the first seal and
preview a choice. The card uses the first camp as its background. Changing
the choice changes the costs and the destination. A new terrain loads
when you depart.

```powershell
$project = "The Beacon Road"
.\taktvale-party.exe campaign check $project
.\taktvale-bellback.exe road practice $project spark First
.\taktvale-bellback.exe road inspect $project --resume First --select quarry
.\taktvale-bellback.exe road preview $project Fork.png --resume First --select quarry --scene trail.json
.\taktvale-bellback.exe road practice $project quarry Cut --resume First --stop 1000
.\taktvale-bellback.exe road play $project Back --resume Cut --scene trail.json
.\taktvale-bellback.exe road tour $project quarry,crown Guide --resume Cut --scene trail.json
.\taktvale-bellback.exe road play $project Ford --from First\progress.json --select ford
```

The player reads a manifest and its named mission templates using the
same version, size, placement and work limits as the party tool. It also
requires the terrain and all travel sites to fit the expedition renderer.
Reopen an edited book as a new journey. To change just the presentation,
edit the [expedition scene](../viewer/bellback/examples/trail.json). An
optional shot named `supply-camp` sets the camp camera. It shows the first
departure at boundary zero and leaves the expedition camera alone.

| Player command | Output and scope |
| --- | --- |
| `road inspect PROJECT` | Read and verify without drawing. Prints the depot, receipts, available choices, selected ID and held boundary. |
| `road preview PROJECT NEW_PNG` | Render the corresponding camp card once. Includes the PNG digest and renderer data in stdout. |
| `road play PROJECT NEW_DIR` | Play through multiple expeditions in one window. Start an outing paused or engage the guide. |
| `road practice PROJECT IDS NEW_DIR` | Use the guide without drawing. Each ID names the next departure. |
| `road tour PROJECT IDS NEW_DIR` | Use the guide in a hidden validation window. Submit a few boards and trail, court or return views, with no real-time pacing. |

Both `inspect` and `practice` run on Linux and Windows. The three visual
commands require Windows x64 and D3D12. A tour also needs the debug layer.
All five accept `--scene FILE` and at most one of `--from PROGRESS_FILE`
or `--resume JOURNEY_DIRECTORY`. The first three accept `--select ID`.
For the last two, supply a comma-separated list of IDs. An optional
`--stop N` ends *inside the last outing*, after the current boundary,
before the outing finishes. Repeat the held ID first when resuming.
A lost guided attempt returns exit 3 with its report. Invalid requests
and I/O errors return exit 2. Treat new outputs as incomplete on errors.

## What crosses the boundary

The player reuses the party book and progress reader. Every finished
attempt has a new numbered folder with the starting checkpoint, final
world save, control report and resulting progress. A lost attempt leaves
progress intact. A successful one goes through the same replay, dispatch,
anchor, time and delivery checks as a [claim](expedition-campaigns.md#play-or-host-a-leg).
Use the progress from any finished attempt with `--from` to fork from
that camp. The camp window controls one seat with three companions. A
[four-seat rehearsal or live party](beacon-party.md) can start at a
saved camp and bring its progress back to the window.

On normal exit the player writes `progress.json` and, if still out,
`active.json`. It writes `resume.json` last. Reopening checks the progress
head, selected chapter, active file digest and verified placement against
the next legal departure. A held chapter cannot switch branches. Only
the game inputs and placement resume. The player chooses the camera,
guide mode and seat anew. The marker checks consistency. It does not authenticate
a player. An interrupted write might leave a partial directory.
Recover the most recent completed attempt with `--from`. This is local
play, with no promise of crash recovery for an unsaved outing.

## Rendering and cost

The camp uses the existing expedition scene, rig and vector overlay. Its
paused clock redraws on input and window changes. The player keeps the
same surface, sampling and lighting resources across departures. Each
terrain change retains the prior immutable mesh through the new upload
fence on the direct queue. A cached local light is ineligible. Trail and
court controls keep the normal frame cap and fixed 60 Hz simulation.
A hidden tour checks a bounded set of presentations. Use an interactive
run to assess pacing, input, visibility and focus.
