# Taktvale play kit for developers

For a short expedition try **Watch-Cold-Signal**. Four travelers
build a hearth and take on the guardian. The first player's heavy
strike lands on the crown. **Play-Cold-Signal** lets you take over.

Try **Watch-Emberford** to see four travelers gather materials, light
a fire, fight a guardian and return to camp. **Play-Emberford** puts
you in charge of the first traveler. **Watch-Ridgewater** follows a
scripted walk through herds in a river valley. **Explore-Ridgewater**
lets you take your own path.

Use **Watch-Bellback** for a four-person fight or
**Build-Alder-Reach** to take over a lantern-lit village. **Explore-Lantern-Tor**
opens a traversal course. **Cross-Lotus-Bridge** opens a garden with a
stepped bridge, two jumps and four folded birds. An optional
**Open-Lotus-Studio** launcher lets you preview and adjust the course. Use **Play-Bellback** to join the fight
and **Watch-Harvest-Fair** to see how four builders raise the village.

On Windows extract the whole ZIP, then run a `.cmd` launcher. On
Linux extract the tar archive and run a `.sh` launcher from an X11
session. The player needs a Vulkan driver. Try the commands below
from the extracted Taktvale directory. In PowerShell use
`.\taktvale-3d.exe` for `./taktvale-3d` and adapt the other names
the same way. The binaries are unsigned local development builds.

## Move the fight and keep the opening attack

Give an agent `scenes/cold-signal.brief.json`. Ask it to move the
den named `crater` from [85, 14] to [91, 14], keep every cue and
compare the first strike. Keep the original files for comparison.
To try it yourself, use PowerShell 7 in the kit folder.

```powershell
$brief = Get-Content -Raw scenes/cold-signal.brief.json | ConvertFrom-Json
$den = $brief.mission.land.sites | Where-Object id -eq crater
$den.at[0] = 91
$run = $brief | ConvertTo-Json -Compress -Depth 32 | ./taktvale frontier compose | ConvertFrom-Json
if (!$run.won) { $run.error; throw "Check the cues and route" }
$run.resolved[0] | ConvertTo-Json
$run.save | ConvertTo-Json -Compress -Depth 32 | Out-File -NoClobber -Encoding utf8NoBOM ../signal.run.json
./taktvale-3d --look looks/valley frontier replay ../signal.run.json
```

The first fight input moves from 901 to 949. The strike still
starts 38 turns into the fight and deals 42 damage 24 turns later.
Use `save.mission` to play the generated guide. Recompile the
brief after moving the den again. The guide contains fixed inputs.

## Make a game change without opening the editor

Give your coding agent this first task.

> Copy `scenes/emberford.json` to `../mission.json`. Replace the boulder
> at `[-4,15]` with a lantern. Change the campfire cost from two timber
> and two stone to one timber and two stone. Run the original and
> changed missions and tell me when the party built its hearth, whether
> it delivered the seal and which travelers earned rewards. Photograph
> the new lantern, the camp and the first damaging hit. Return the
> edited JSON, the save and links to those three images.

For the rules check, pipe each mission into `./taktvale frontier run`.
Use `./taktvale frontier schema` for limits and units. In
`costs.fire`, index 0 means timber and index 1 means stone. The output
includes `progress`, `remaining`, `rewards`, `state` and `trace`.
Check `stage` for `won`. To reproduce the task in PowerShell 7, use a fresh workspace and run the following from this folder.

```powershell
$mission = Get-Content -Raw scenes/emberford.json | ConvertFrom-Json
$mission.land.props[1].kind = "lantern"
$mission.costs.fire[0] = 1
$mission | ConvertTo-Json -Depth 32 -Compress | Out-File -NoClobber -Encoding utf8NoBOM ../mission.json
Get-Content -Raw scenes/emberford.json | .\taktvale.exe frontier run
Get-Content -Raw ../mission.json | .\taktvale.exe frontier run
.\taktvale-3d.exe --light dusk frontier report ../pictures ../mission.json
.\taktvale-3d.exe --light dusk frontier review ../pictures/save.json ../replay
.\taktvale-3d.exe frontier compare ../pictures ../replay
```

Use a new directory for each report. Inspect `REPORT.md`, `manifest.json`
and the shots that actually occurred. Use `frontier report` to follow
events after editing. Use a copy of `cameras/emberford.json` with
`frontier album PLAN NEW_DIR MISSION` for fixed angles and times.
For wildlife, run `./taktvale-3d wilds scout 111 scenes/ridgewater.json`.
The sample plan follows a hart. Try
`./taktvale-3d --light dusk wilds album cameras/ridgewater.json ../herd scenes/ridgewater.json`.
Rules and planning run without a GPU. Taking pictures requires Vulkan.

## Change a visual effect and show the difference

The Emberford and Ridgewater launchers read `looks/valley`. Keep
this folder as a reference. From the extracted kit, give your agent
this task.

> At the campfire, raise the cinder rate from 27 to 77 per second.
> Preserve the camera, wind, light, timing and save. Show me the
> same moment before and after, report the number of changed frames
> and confirm that the undo reproduces the original pictures.

```sh
./taktvale-3d --look looks/valley frontier clip 560 15 2 hearth ../before
./taktvale-3d --look ../before look set /effects/emitters/cinders/rate_hz 77 ../more
./taktvale-3d --look ../more look retake ../before ../after
./taktvale-3d --look ../more look set /effects/emitters/cinders/rate_hz 27 ../undo
./taktvale-3d --look ../undo look retake ../before ../back
```

Use fresh folders for all outputs. Open `REPORT.md` in each clip.
Inspect `../after/retake.json` and `../back/retake.json`. The second
should list no field changes and zero changed frames on the same
build and device. Use `./taktvale-3d look retake ../before ../repeat`
to repeat the original capture directly. To play the full mission with
the edit, run `./taktvale-3d --look ../more frontier play scenes/emberford.json`.
The clip has no HUD. To enable it for play, set `/look/hud` to `true`
in a separate copy first.

## Test a local party

The following commands use four client processes and one headless
server on the same computer. No display or account is required.
Use a private local directory and keep the port on loopback.

```sh
./taktvale-party frontier create ../river --mission scenes/emberford.json
./taktvale-party frontier advance ../river 901
./taktvale-party frontier lab dedicated 4 ../crew --gap 2 1263 3425 --world ../river
./taktvale-party frontier inspect ../river
./taktvale-party frontier export ../river ../party.json
```

Check `../crew/report.json` for `offline_match`, `traffic.receipts` and
`traffic.catchup`. To resume an interrupted host use the same
`--world` and a fresh report directory. Clients can reconnect from
the start of the mission or any matching save. For two player windows
use `./taktvale-3d frontier host 4252 2` and
`./taktvale-3d frontier join 4252 1` in separate terminals.

## Controls

Use WASD to move, right drag to turn, the wheel to zoom and Esc to exit.
F5 changes time of day. F6, F7, F8 and F9 inspect indirect light,
postprocessing, bounce count and lighting grids where available.
F10 shows the geometry reflected in metal and water, disables dynamic
reflections and returns to the composite on consecutive presses with
full quality.

- **Emberford** — Follow the diamond. E gathers, crafts or delivers.
  Q eats a berry. J and K attack. Left Shift dodges and Space jumps
  in combat. G hands control to the guide or takes it back in Play.
  P pauses, period steps and C changes the camera.
- **Ridgewater** — Left Shift runs. F follows a nearby animal and
  toggles back to the traveler. Use P to pause and period to step.
- **Bellback** — Close with W. Use J for a fast cut and K for a heavy
  attack. Dodge with Shift. Jump over the expanding wave with Space.
  Watch the amber warning. P starts the demonstration and R starts
  a fresh fight. Tab pauses. Press N to step a turn.
- **Alder Reach** — Press H for recipes and C for an overview.
  Switch builders with 1 through 4. Select a resource with Q and
  press E to harvest. Make boards with B and build a cabin with N.
  P toggles pause. For an empty settlement run `./taktvale-3d camp play`.
- **Lotus Crossing** — Press P to follow the recorded route or walk
  across the bridge and turn right after the gate. Space jumps from
  the bank to the stone and from the stone to the last island.
- **Lantern Tor** — Jump with Space. Follow the path to three
  folded cranes. C changes the camera and H changes the help panel.

Emberford and Ridgewater stream generated land. If the kit contains
`terrain`, the four other worlds use a 24 MiB archive detail cache. To reduce GPU work, leave out the archive and run
`./taktvale-3d --quality lean hunt`. The lean setting keeps the same
combat rules.

## Get an edit report from an agent

Work from the extracted folder. Ask the agent to inspect
`scenes/lotus.studio.json`, use `studio schema` to make a revision-bound
patch and run `studio report`. The resulting `REPORT.md` links the
before and after shots, changed fields and both route histories.

```sh
./taktvale-3d studio shot scenes/lotus.studio.json ../first-view
./taktvale-3d studio sight scenes/lotus.studio.json
./taktvale-3d studio report scenes/lotus.studio.json ../edit.json ../comparison
```

Use `studio frames PROJECT PLAN NEW_DIR` for up to sixteen views in one
run. Get a sample plan from the `frames` field of `studio schema`.
These commands work without opening the editor.

## Edit the garden

Only kits with `studio_ui: true` in `kit.json` include the optional
**Open-Lotus-Studio** launcher and `studio open` command. If available,
open the launcher. The window title shows your new workspace.
Use Space to preview the route. Pick the third item in Route, turn off
the jump and scrub to the red marker at input 309. Press Ctrl+Z to
restore the jump. Drag the view to orbit and right drag to pan. Add
a lamp under Props. Cycle its type or click a coordinate and type.
Save with Ctrl+S or capture with F12. The editor reads installed
Segoe UI or Arial on Windows and DejaVu or Liberation 2 on Linux.

Ask an agent to read `studio schema`, inspect the latest
`save-NNNN/project.json` or `initial/project.json` and prepare
`inbox.json` in the workspace using that revision. Click Review edit
and inspect each field, the preview and the route. Press Enter to
accept or Escape to discard. Undo a whole proposal with Ctrl+Z.

## Try an edit with an agent

Use a fresh writable output directory outside the installation for
every capture or save. Keep your source files for repeat runs.

```sh
./taktvale-3d studio schema
./taktvale-3d studio inspect scenes/lotus.studio.json
./taktvale-3d --light dusk shots 112 cameras/lotus.json ../bridge scenes/lotus.json
./taktvale-3d route-bench scenes/lotus.json
./taktvale-party replay scenes/bellback.tvh 62
./taktvale-3d hunt cues 62 2
./taktvale-3d --light dusk hunt shots 62 cameras/impact.json ../contact
./taktvale-3d --light dusk hunt shots 62 cameras/impact.json ../check --replay ../contact/prefix.tvh
./taktvale-3d hunt compare ../contact ../check
./taktvale-3d --light dusk camp shots 155 cameras/camp.json ../harvest scenes/alder-fair.json
./taktvale-3d camp new ../home scenes/alder-fair.json
./taktvale-3d camp resume ../home
```

For the garden, prepend `--mesh terrain/lotus.tvm --cache-mib 24`
before `--light` to include any optional sculpture. Use this only in a
kit with terrain files. Ask an agent to copy `scenes/lotus.json`, turn
off the jump at `route[2]` and check the return to spawn. Restore that
jump and check the original trajectory with `room3 run` on standard
input or with the benchmark.

Ask a coding agent to explain the 42-damage crown strike on turn 62
and check the first fighter's duplicate contact on turn 63. The supplied
party recording comes from the unedited encounter script. Compare
its turn 62 with the viewer's cue report. Have it
copy the camera plan, move the eye closer, replay both sets and verify
that their `prefix.tvh` files match. Compare images only with matching
plans. To edit settlement orders, copy `scenes/alder-fair.json` and pass
that plan to `camp demo` or `camp shots`. A settlement count includes
that many inputs. Use zero for the initial view.

Use `./taktvale mcp` for the local rules tools over standard I/O in a
separate working directory. No desktop service is installed. For a
trusted loopback test, run `./taktvale-3d hunt host 4242 2` and
`./taktvale-3d hunt join 4242 1` in separate terminals on the same
computer. The host controls seat 0. Keep the test local.

The installation includes the CLI, party and settlement tools, 3D
player, character tool, JSON examples and camera plans. See `kit.json`
for compiler details, dependency inventory, file digests and optional
terrain metadata. Use the supplied archive checksum to detect damage.
Keep the licenses and notices with the build.
