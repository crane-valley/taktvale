# Share a four-person expedition in one file

You can hand a friend a `.tvg` file if they already have a compatible
Windows x64 player. It carries the rules, chapters, routes, light, cameras
and landmark settings. The player supplies the built-in character art,
shaders and engine. Keep the outline and scene in source control.

## Make the game

Use the two executables in a [campaign book kit](campaign-kits.md#ship-a-binary-campaign)
that supports `TVGAME01`. Work in a writable copy of the kit's Taktvale
folder on a local volume that supports hard links. Pick fresh names for
all outputs. These PowerShell commands run without a GPU.

```powershell
$tool = '.\taktvale-expedition.exe'
$player = '.\taktvale-bellback.exe'
& $tool book valley plan.json
if ($LASTEXITCODE) { throw "Choose a new outline file" }
# Edit the two valleys, the party's routes or the terms of delivery.
$built = & $player road build plan.json game.tvg | ConvertFrom-Json
if ($LASTEXITCODE) { throw "Check the outline and all paths" }
$id = $built.game.file_blake3_256
& $player road inspect --game game.tvg $id
& $player road practice --game game.tvg $id lanterns,weir Rehearsal
& $tool book atlas game.tvg $id lanterns,weir Weir.html
& $tool book atlas-check game.tvg $id lanterns,weir Weir.html
```

The default scene follows the active party. For the two mills and
lighthouses in [The Reedglass Run](campaign-authoring.md#lay-out-a-valley),
use its [scene](../viewer/bellback/examples/reedglass.json) and a
different output, for example
`& $player road build plan.json Reeds.tvg --scene reedglass.json`.
For a fully expanded campaign JSON document, pass
`road build --project campaign.json Game.tvg --scene scene.json`.
The resulting file includes the exact scene bytes. Keep line endings
and whitespace consistent between builds.

A player supporting [TVVIEW01](cooked-views.md) can embed a binary view
instead. The same outline produces the same book section. The view
section and whole-file identity change. Use a new output path.

```powershell
$v = & $player scene cook reedglass.json Reeds.tvv | ConvertFrom-Json
if ($LASTEXITCODE) { throw "Check the scene and the output path" }
$packed = & $player road build plan.json Trip.tvg --view Reeds.tvv $v.file_blake3_256 | ConvertFrom-Json
if ($LASTEXITCODE) { throw "Check all routes and the output path" }
& $player road inspect --game Trip.tvg $packed.game.file_blake3_256
```

Older players require a JSON scene. Keep the original `--scene` build
for them. The headless `book part` command copies the exact section bytes.
For this binary example use `scene Look.tvv` in place of `scene Look.json`
when extracting, then run `scene export Look.tvv VIEW_ID Look.json`. Use
`$packed.game.scene_blake3_256` as the view ID.

The player validates an expedition scene and its bindings to the
campaign, rehearses every path with the guide, then reopens the cooked
bytes before publication. Invalid input and file errors exit 2 and
write JSON on stderr. For a structural outline error, check
`problem.pointer`. Exit 3 reports a lost route on stdout, with no new
game. Check `paths[].issue` for the failing chapter and shortage. To
keep and study a defeat use [book trial](../formats/expedition/CAMPAIGN.md#test-a-valley).
A successful build exits 0. Success covers the guide's inputs. People
can still lose.

For [The Last Bell](encounter-authoring.md), start with
`book hunt Bell.json` and supply the [matching scene](../viewer/bellback/examples/last-bell.json).
When building directly from an outline, read `trials[].attacks` for the
first observed cast, active sample and hit of each named move. Building
an expanded project produces the same game but no authoring labels.

## Play and resume

For your own trusted local game, drop the file onto
`taktvale-bellback.exe`. The player checks the internal ranges and
digests. This shortcut derives the file ID locally. It cannot identify
the publisher. For a file received from someone else, obtain the
64 lowercase hex characters of `game.file_blake3_256` independently
from a trusted source. Use your own trusted player.

```powershell
# Set $id to the expected BLAKE3-256 file ID first.
& $player road open game.tvg $id
```

Pick a road with the arrow keys. Press Enter to take control or G to
follow the guide. Leave with Escape. Open the same game again to
continue from the latest closed session. An already finished campaign
opens at the beginning. Earlier attempts are preserved. The
[controls](../viewer/examples/playkit/CAMPAIGN.md#on-the-trail) are the
same as in a campaign kit.

New sessions live next to the game in
`Trips-<campaign ID>/Trip-0001`, `Trip-0002` and so on. Both the
shortcut and `road open` use that convention. The player looks for
the highest numbered folder with a close marker. It passes that
journey through the usual replay checks. A folder left without a
marker is skipped. Damage to the selected save stops restoration.
Use one writer per save root, and move old folders aside before the
4,096-entry or four-digit limit. Keep saves in a trusted local folder.

At the same location, renaming the file or changing only the camera
keeps the same history. A different campaign ID starts a separate set.
To choose the output and source yourself, use `road play --game` or
`road practice --game`. These explicit commands ignore automatic slots.

```powershell
& $player road practice --game game.tvg $id lanterns Camp --stop 59
& $player road practice --game game.tvg $id lanterns,weir West --resume Camp
& $player road practice --game game.tvg $id lanterns,haven East --resume Camp
& $player road drill --game game.tvg $id lanterns Crew
```

The drill checks a host and three guests on loopback. The usual
`road host` and `road join` arguments also accept `--game FILE ID`.
The file adds no network service or discovery. The player rejects a
separate `--scene` with `--game`. To try a new look, edit the scene
and build another file.

## Hand a result back to the author

Open a locally generated or independently verified atlas. Pick a
chapter, a traveler and a moment. **Replay details** gives the native
capture command, assuming the file is called `game.tvg`. Adjust the
path if necessary, keeping the ID. Windows and Direct3D 12 are required
for a picture. A matching page covers the scripted route, independent
of the current save.

```powershell
& $player --game game.tvg $id --route lanterns,weir inspect first-hit
& $player --game game.tvg $id --route lanterns,weir shot first-hit Hit.png
```

For shared simulation, recover the exact campaign and give its own
ID to a headless tool. You can also recover editable inputs.

```powershell
$shared = & $tool book part game.tvg $id book Shared.tvb | ConvertFrom-Json
if ($LASTEXITCODE) { throw "Check the expected game and output path" }
& $tool book survey Shared.tvb $shared.file_blake3_256
& $tool book export Shared.tvb $shared.file_blake3_256 Expanded.json
& $tool book part game.tvg $id scene Look.json
```

Export recovers the expanded project. Retain the short outline and any separate design notes. See the
[storage contract](../formats/expedition/CAMPAIGN.md#portable-game-layout)
for validation limits and the difference between a product identity
and a campaign identity.
