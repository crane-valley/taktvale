# A four-player expedition

Extract the entire ZIP into a new writable folder on Windows x64 with
Direct3D 12. Run `Start.cmd` to see the supply camp. Each journey uses
its own folder. The campaign and its camera settings stay unchanged.

## At the supply camp

- Use Left and Right to browse open roads. Compare the fare spent on
  travel, the pack taken from storage, and the bounty for delivery. The
  last row shows what stays at home or what you still need.
- Press Enter to take a seat. You start paused. Or press G to let the
  guide play all four seats until the party returns. You can still take
  control at any time.
- Only a delivered seal spends the fare and settles the pack. Unused
  supplies and the bounty go into storage. A failed trip returns you to
  camp with the same supplies. Choose again to retry.

## On the trail

Use WASD to move. Drag with the left mouse button to turn the camera and
scroll to zoom. Approach the marked site and use E to gather, forge gear,
light the fire or deliver. Q eats a berry. In battle use J and K for light
and heavy attacks, Shift to dodge and Space to jump. Tab pauses, G toggles
the guide and H toggles hints. Three companions choose their own moves.

## Leave and resume

Press Escape or close the window normally. Open the new `Journey-...`
folder next to `Start.cmd` and double-click `Resume.cmd` there. On the
board, Enter or G continues a held expedition at its saved boundary.
Each run creates another folder next to the original. Keep the folders
beside this kit. Resume twice from the same fork to try different roads.

Each completed attempt has its own start, save, report and progress.
If a session ended abnormally, use a completed attempt's progress with
the command below. An unfinished expedition requires a normal exit to
save. Keep a copy of the original project when editing an existing run.

## Inspect the game or play a route from a terminal

Run these commands in PowerShell from the kit folder. Choose fresh paths
for all outputs. The first commands take no GPU time.

```powershell
$kit = Get-Content -LiteralPath kit.json -Raw | ConvertFrom-Json
if ($kit.campaign_book) {
    $id = $kit.campaign_book.file_blake3_256
    $route = $kit.campaign_book.rehearsal_route
    $game = @('--book', 'campaign.tvb', $id)
    $view = $kit.campaign_book.view.file_blake3_256
    .\taktvale-bellback.exe road inspect @game --view scene.tvv $view
    .\taktvale-expedition.exe book survey campaign.tvb $id
} else {
    $route = $kit.campaign.rehearsal_route
    $game = @('Campaign')
    .\taktvale-party.exe campaign check Campaign
}
$first = $route.Split(',')[0]
.\taktvale-bellback.exe road inspect @game --scene trail.json
.\taktvale-bellback.exe road practice @game $route Practice --scene trail.json
.\taktvale-bellback.exe road drill @game $first Crew --scene trail.json
.\taktvale-bellback.exe road preview @game Camp.png --scene trail.json
```

In the binary campaign kit, Start and Resume use `scene.tvv`. The
commands with `--scene trail.json` use the editable source. Edit a copy
and use `scene cook MyTrail.json MyTrail.tvv` to create a new view. Pass
`--view MyTrail.tvv ID` with its reported `file_blake3_256`. The chapter
directory kit uses the editable source throughout.

The survey exits with code 3 if any road is blocked, for example by a
shortage. Check each path in the report. The practice
plays a complete route with the guide. The drill runs the opening chapter
with one local host and three loopback guests. The last command renders
a picture on the GPU.

To start a different route from a completed attempt, use its progress
file. Substitute the actual journey folder and attempt name.

```powershell
.\taktvale-bellback.exe road play @game NewRoute --from .\Journey-123-456\attempt-01-first\progress.json --scene trail.json
```

## Give a friend a game

With a campaign book kit, make a game from one editable outline in
PowerShell. In a writable copy of this folder, choose fresh names.

```powershell
.\taktvale-expedition.exe book valley Plan.json
if ($LASTEXITCODE) { throw "Choose a new outline file" }
# Edit Plan.json before the next step.
$p = '.\taktvale-bellback.exe'
$result = & $p road build Plan.json game.tvg | ConvertFrom-Json
if ($LASTEXITCODE) { throw "Check the structure and failed paths" }
$id = $result.game.file_blake3_256
& $p road inspect --game game.tvg $id
& $p road open game.tvg $id
```

The default expedition scene travels with the game. Add
`--scene FILE` to **build** to supply a compatible scene of your own.
You can drop your own trusted `.tvg` file on the player. Leave normally
and open it again to resume. The newest closed trip sits in a numbered
folder under `Trips-<campaign ID>` beside the file. Completing the game
lets you start again without erasing the previous trip.

Recipients need a compatible player. Share the game file and send
its full BLAKE3-256 ID by a trusted channel. The recipient should use
`road open game.tvg $id` with that ID. Dropping a file alone cannot
authenticate it. Keep your own outline for edits. Leave `Start.cmd`
for the game supplied with this kit.

## Read the field atlas

For a kit with `campaign.tvb`, run these commands in a new PowerShell
session in the Taktvale directory. Use the hash from a trusted copy of
the kit manifest. Choose a fresh name for each page.

```powershell
$book = (Get-Content kit.json -Raw | ConvertFrom-Json).campaign_book
$path = $book.rehearsal_route
$id = $book.file_blake3_256
.\taktvale-expedition.exe book atlas campaign.tvb $id $path Atlas.html
if ($LASTEXITCODE -eq 2) { throw "Check the route and destination" }
.\taktvale-expedition.exe book atlas-check campaign.tvb $id $path Atlas.html
if ($LASTEXITCODE) { throw "Use a matching page and kit" }
```

Open the verified page in a browser. Select a chapter, jump to a
gathering stop or hit and select a traveler to emphasize their path.
The dotted line shows the rest of that chapter. **Replay details**
gives a PowerShell command to capture that moment with the 3D player.
Choose an unused image name. The page shows a sampled rehearsal,
including losses. It never changes your saved journeys. A matching
page can still show a failed or unfinished trip.

## Try your own expedition

The player includes a five-chapter starter called Lanterns at Low Tide.
Create a new project outside the installation. Edit `scene.json` for
lighting, landmarks and camera shots or `campaign.json` for rules and
missions. Reissue a command to see the changes.

```powershell
$p = '.\taktvale-bellback.exe'
& $p road new '../My River'
& $p road check '../My River'
$first = @('--campaign', '../My River', '--route', 'wharf')
& $p @first plan
& $p @first sight first-flame mark:east-bank
& $p @first shot first-flame '../Light.png'
& $p @first clip '../My River/first-flame.json' '../First Light'
& $p clip-check '../First Light'
& $p --campaign '../My River' --route wharf,cedars watch mill
```

Use new output names for every capture. The route runs from the beginning
and carries forward supplies before showing the last named chapter.
The starter stays independent of your installed campaign.

## Film a new attack cycle

With a campaign book kit, use `taktvale-expedition book hunt Bell.json`
to start with The Last Bell. The shared guardian has two sweeps with
different timing. Run `taktvale-expedition book trial Bell.json Bell.tvb`.
Pick a chapter from `trials` and an attack from its `attacks`. Pass a
non-null `first_hit` to `shot` on the route that ends in that chapter.
The number is a local boundary, measured from departure.

In High Water, the final guardian saves its shockwave until phase one.
Run the following in the kit directory using a fresh destination.

```powershell
$p = '.\taktvale-bellback.exe'
& $p road new '../High Water' --phases
& $p road check '../High Water'
$last = @('--campaign', '../High Water', '--route', 'wharf,cedars,lighthouse')
& $p @last plan
& $p @last inspect rising-water
& $p @last shot breakwater '../Breakwater.png'
& $p @last clip '../High Water/rising-water.json' '../Waves'
& $p clip-check '../Waves'
```

Look for the lighthouse mission's `boss.phases` in `campaign.json`.
Each number in a cycle selects a move starting at zero. The guardian
checks HP when it starts an attack. A hit during the wind-up leaves the
current attack intact. A large hit can skip a phase and its shot.
Match the first `cycle` to the camera or change its `shift` in
`scene.json` to follow a different move.

## Build a campaign from five short chapters

Binary kits include the offline authoring tool. In a clean directory
beside this kit, write the Saltwind Watch outline and try its three paths.

```powershell
$tool = '.\taktvale-expedition.exe'
New-Item -ItemType Directory ../Saltwind
& $tool book outline ../Saltwind/plan.json
& $tool book compose ../Saltwind/plan.json
```

Edit `plan.json` with a coding agent or text editor. Keep the catalog
ID. Try changing the last chapter's `shift.cycle` to
`["ripple","crash","sweep"]`. Run the last command again. Check
`completed_paths`, the depot at each ending and the four players'
rewards. On failure read `paths[].issue.outline_pointer` and the
missing supplies. Keep the pack of two timber for the sea gate.

```powershell
& $tool book compose ../Saltwind/plan.json ../Saltwind/project.json
if ($LASTEXITCODE) { throw "Check the failed route or input" }
$book = & $tool book cook ../Saltwind/project.json ../Saltwind/game.tvb | ConvertFrom-Json
if ($LASTEXITCODE) { throw "Check the edited project" }
$watch = @('--book', '../Saltwind/game.tvb', $book.file_blake3_256)
.\taktvale-bellback.exe road inspect @watch
if ($LASTEXITCODE) { throw "Check the scene and terrain bindings" }
.\taktvale-bellback.exe road play @watch ../Saltwind/FirstTrip
```

Keep each revision in a fresh folder. These commands use the built-in
expedition scene. Include `--scene trail.json` only if the kit's landmarks
match the new map. The expanded project includes the missions and can be edited
independently of the outline.

## Make a river crossing

Create two landscapes for a three-chapter game. The party lights the
ferry and chooses between the upper weir and the landing.

```powershell
$tool = '.\taktvale-expedition.exe'
New-Item -ItemType Directory ../Reeds
& $tool book valley ../Reeds/plan.json
# Edit the second valley's chill_ticks from 40 to 30 for a tougher return.
$test = & $tool book trial ../Reeds/plan.json ../Reeds/test.tvb | ConvertFrom-Json
if ($LASTEXITCODE -notin 0,3) { throw "Check plan.json and the output path" }
$test.paths
& $tool book atlas ../Reeds/test.tvb $test.file_blake3_256 lanterns,weir ../Reeds/weir.html
```

Open `weir.html` to inspect the return. Exit code 3 means a guided trip
failed and the trial is available to investigate. Use fresh file names
for each run. Return to 40 and verify both routes before sharing.
Use `book compose` to export the editable project as above. Both examples
use local `[x,z]` metres. Each traveler follows their `via` sites and the
`together` sites before the game adds the den and beacon.

## Edit a copy

For a binary kit, keep `campaign.tvb` and its ID with the original saves.
Export the project, edit it and write a new product. Run the following
in PowerShell after loading `$kit` above. Keep a trusted copy of its ID.

```powershell
$id = $kit.campaign_book.file_blake3_256
$tool = '.\taktvale-expedition.exe'
& $tool book export campaign.tvb $id MyGame.json
# Edit MyGame.json in a text editor or with a coding agent.
$new = & $tool book recook MyGame.json campaign.tvb $id MyGame.tvb | ConvertFrom-Json
& $tool book survey MyGame.tvb $new.file_blake3_256
.\taktvale-bellback.exe road play --book MyGame.tvb $new.file_blake3_256 NewJourney --scene trail.json
```

For a kit with a `Campaign` folder use the party tool.

```powershell
.\taktvale-party.exe campaign export Campaign MyGame.json
# Edit MyGame.json in a text editor or with a coding agent.
.\taktvale-party.exe campaign import MyGame.json MyGame
.\taktvale-party.exe campaign check MyGame
.\taktvale-bellback.exe road play MyGame NewJourney --scene trail.json
```

Keep old journeys with their original campaign. You can copy `trail.json`
and pass the copy to the player to change the lighting and camera without
replacing any game data.
