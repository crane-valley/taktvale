# Carry a saved camp between players

Start with two foresters carrying timber across a cell boundary.
Inspect the handoff, keep a copy of the accepted turns, then try a
different delivery without replacing the guide. The same camp opens
in the Windows player and the headless party tool.

Use a local, private, writable directory. Every example that creates a
file or folder expects a new name. Run the commands in the extracted
[Timber Crossing kit](timber-crossing.md), or build
`viewer/timber-crossing/Cargo.toml` and point `$Player` at the binary.
All the commands below except play and photography can run without a GPU.

## Cross the boundary

```powershell
$Player = '.\taktvale-crossing.exe'
$Start = & $Player world save 57 Camp --cedar | ConvertFrom-Json
$Tip = $Start.state.tip
$Step = & $Player world advance $Tip 58 Camp | ConvertFrom-Json
$View = & $Player world watch Camp $Step.storage.index_sha256 1 2 0 | ConvertFrom-Json
$View.residents | Select-Object entity, cell, generation, bundle
& $Player handoff 57 --world Camp --svg carried.svg
& $Player world export Camp through58.json
```

A boundary counts completed inputs. Input 57 moves foresters 1 and 3
together. At boundary 58, each carries four units. The shared depot
still holds zero. The kit also includes this checkpoint in `Cedar58`.
Use **Team Photo.cmd** to frame all four workers at that moment.
`TeamCamera.json` changes the shot independently of the saved camera.

- `world save BOUNDARY NEW_DIR` uses Cedar Run by default. Choose
  `--project DIR`, `--plan FILE`, `--hearth`, `--cedar` or `--take FILE`.
  For a separate plan or take, pass `--scene FILE` to keep the matching
  presentation. A project includes its own scene. Use `--placement FILE`
  to change the anchor, first tick and ownership grid. `placement` prints
  the defaults. Storage uses 1 m squares unless `--storage-metres N`
  sets another power of two through 64.
- `world inspect DIR` verifies the recording, placement and committed
  pages by replay. Keep `state.tip` for an advance or fork. The storage
  index digest pins a specific layout for reads. It changes on advance.
- `world advance TIP STOP DIR` commits through the requested boundary
  of the frozen recording. An exact retry of the latest advance
  acknowledges the same commit with no new writes. Re-read the current
  state after an unexpected tip or a conflicting writer.
- `world watch DIR INDEX_SHA256 ENTITY METRES RADIUS` uses the
  [resident page query](crossing-storage.md#query-a-neighbourhood).
  The example requests the 2 m square containing seat 1. A view checks
  the settings, pinned index and selected pages only. Obtain the digest
  from a trusted writer or full inspection before using this shortcut.
- `world export DIR NEW.json` writes a normal take through the saved
  boundary. It includes the mission with its guide orders. Only accepted
  inputs enter its recording. It omits the scene, placement and any
  later recorded player choices.

## Take over or make a second route

```powershell
$Parent = & $Player world inspect Camp | ConvertFrom-Json
& $Player play --world Camp --resume --seat 1 --save delivery.json
& $Player world fork $Parent.state.tip Camp delivery.json OtherCamp
& $Player world inspect OtherCamp
& $Player play --world OtherCamp
```

Take at least one turn before pressing Esc. Press 0 to give control
back to the guide. To reproduce the guide with seat 1 while paused,
tap W eight times and A twenty times, then G. If you wait instead,
the second worker may reach the build turn before the timber arrives.
The [audit](timber-crossing.md#diagnose-a-guide-or-take) reports
incomplete or missed goals with exit code 5.

A fork accepts the same mission and the entire saved four-seat prefix
plus at least one new input. It verifies the parent tip when opening
that snapshot. The parent remains independently writable. Keep
`forked_from` from the response to identify the observed parent. A
longer recording has a new source identity and its own ownership tip.
The branch starts at the last recorded turn. To continue again, use
`--resume` and fork to another fresh folder. For a changed plan or
earlier inputs, use an independent `world save`.

`--world DIR` supplies the accepted prefix to the same tools as
`--take`. Probes, maps and shots cannot seek past it. A handoff
uses the saved placement. If the underlying recording is longer, the
prefix has a different source and ownership digest. Compare the
crossing trace, positions, bundles and generations. Use full inspection
for the tip that can advance the original camp.

Without `--resume`, playback ends at the saved boundary. With it,
the window starts there and allows new actions through the mission
limit. Uncontrolled seats follow the mission guide. Only
`world advance` consumes later choices in the original recording.
For a [local party](timber-crossing.md#connect-two-views-on-one-pc),
pass the same save with `--world Camp --resume` to each process.
Wait for each to open before advancing the stored recording. The
windows keep their own snapshot. Write new outputs outside the camp.

## Transfer and recovery

Close all users of the save and copy the whole folder. It contains
`recording.json` (a complete guide or supplied take), `placement.json`,
`scene.json`, `state/` and `world.json`. The last file stores the layout
version and storage width. The writer publishes it last. A failed
creation may leave an incomplete folder. Keep it separate and start
again under a fresh name. For existing saves, the
[resident index](crossing-storage.md#publication-and-recovery) selects
the current state. Do not edit the recording, placement or pages.
The scene is presentation data outside the simulation receipt.
Use `--scene` with a probe, shot or play to override it.

The headless tool can inspect or resume the inner save. Use the width
from `world.json` and keep the same rules on both hosts.

```sh
taktvale-party crossing Camp/recording.json owners Camp/placement.json inspect Camp/state --storage-metres 1
taktvale-party crossing Camp/recording.json owners Camp/placement.json resume Camp/state --storage-metres 1 --host dedicated
```

Full inspection and startup reconstruct the bounded crossing.
A single local writer commits each advance. The files assume trusted
local storage. They provide neither a shared network directory protocol
nor authentication for a remote host.

## Reproduce the checks

On one PC, Windows release and Linux debug builds created independent
saves at 57 and advanced each other's files to 58. The 16 files in
each directory matched byte for byte. Both hosts read one of five
resident pages in the query above. Both exported the same take. Each
one forked from 58 with the 89-turn guide take from
`probe 89 --cedar --save guide89.json`. All ten branch files matched.
The Windows player host and Linux dedicated host resumed the original
camps through boundary 248. Their final ownership tips and crossing
traces matched uninterrupted play.

To check the packaged player, start these two hidden windows from
separate PowerShell terminals in the same extracted directory. Choose
an unused loopback port. Start the host first.

```powershell
.\taktvale-crossing.exe host 37841 3 --stop 87 --save leader.json --world Cedar58 --resume --guide --samples 1 --smoke --debug
.\taktvale-crossing.exe join 37841 3 --save guest.json --world Cedar58 --resume --guide --samples 4 --smoke --debug
```

Each process confirmed 29 turns and reported zero graphics warnings.
Both files matched `probe 87 --cedar --save reference.json` byte for
byte. At that point seat 2 had built the shelter with two units left.
A fork from the host take preserved that state. On the same Windows
GPU, two 1280 × 720 shots at 58 using `TeamCamera.json`, four samples
and a hidden overlay had identical pixel bytes, one from the world
and one from the exported take. These are local checks.
