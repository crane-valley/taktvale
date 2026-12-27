# Emberford and the lake court

Unzip the entire Taktvale folder on a Windows x64 PC with a Direct3D 12
GPU. Use a folder you can write to. This kit includes the round trip,
compiled shaders, mission and four-seat recording. It works offline.

Open settings with **F4**, Xbox **Menu** or DualSense **Options**.
Use Tab or a shoulder button for Preferences. Choose one of ten menu
languages, windowed or borderless display, a frame limit and what happens
when you switch away. Local time pauses by default. A remote host keeps
running. Choose **DualSense / Steam Input** for PlayStation labels on a
translated pad. Save with S, Y or Triangle to keep changes on this PC.
To quit with a controller, confirm Exit twice in Preferences.

Open the **Cinder Bend** folder for a second expedition with an
editable four-seat project and an offline route map. Its README
covers the launchers, mission, cameras and wind.

| Open | What happens |
| --- | --- |
| `Hike.cmd` | Lead P1 through gathering, the fight and the return journey. |
| `Hike Host.cmd` | Start a two-seat expedition as P1. Run Hike Partner or Hike Join next. |
| `Hike Partner.cmd` | Connect the guided P2 without a second window. |
| `Hike Join.cmd` | Play P2 in a second window. |
| `Journey.cmd` | Watch the party from the trailhead through the fight to the handoff. |
| `Field Album.cmd` | Record the journey. Open `index.html` in the new Trail folder. |
| `Motion.cmd` | Film the first hit. Open `index.html` in the new Motion folder to step through it. |
| `Attack.cmd` | Film the first traveler who strikes the guardian. Open the new Attack folder. |
| `Recoil.cmd` | Film the first traveler who takes a hit. Open the new Recoil folder. |
| `Escape.cmd` | Test P4's dodge timing. Open `index.html` in the new Escape folder. |
| `Guardian.cmd` | Pause just before the guardian sweeps. |
| `Sweep.cmd` | Film the head turn and bell swing. Open the new Sweep folder. |
| `Slam.cmd` | Film the rising front legs and landing. Open the new Slam folder. |
| `Gather.cmd` | Film the pickup. Open `index.html` in the new Pickup folder. |
| `Play.cmd` | Take over one traveler with three autonomous teammates. |
| `Host.cmd` | Open the two-seat lobby as P1. Run Partner or Join next. |
| `Partner.cmd` | Follow the guide as P2 in a second process without rendering a second window. |
| `Join.cmd` | Open a second game window as P2 instead of using Partner. |
| `Harvest Study.cmd` | Compare two pickups in a new Harvest folder. Open its `index.html`. |
| `Counter.cmd` | Make two runs with different attacks. Open the new Counter folder and compare the results in `index.html`. |
| `Start.cmd` | Compile the local brief and watch the encounter from entry. |
| `First Contact.cmd` | Pause on the first hit against the guardian. |
| `Watch Original.cmd` | Review the fight from the included expedition save. |
| `Contact Zones.cmd` | Write the collision view for the first hit to a new PNG. |
| `Album.cmd` | Photograph the named shots. Open `index.html` in the new Album folder. |

## Follow an expedition

Journey uses the party and terrain from `cold-signal.json`. Edit
`trail.json` to change the lighting, camera and evidence you want back.
Press 1 through 9 to cut to a named moment, Space to pause or resume
and the arrows to inspect individual steps. Drag to look around. The
travel panel shows the next site, supplies, team warmth and camp.
F3 shows collision footprints on the road and hit volumes in battle.
V toggles the route marker. Use Escape to exit.

From PowerShell in the extracted folder, check the cut list, photograph
the camp or inspect a new recording. Use fresh output paths.

```powershell
.\taktvale-bellback.exe --brief cold-signal.json --scene trail.json plan
.\taktvale-bellback.exe --brief cold-signal.json --scene trail.json hud hearth Camp.png
.\taktvale-bellback.exe --save original.json --scene trail.json album MyJournal
.\taktvale-bellback.exe --save MyJournal/save.json --scene MyJournal/scene.json --wind MyJournal/wind.json shot home Delivery.png
```

Set a shot's camera focus to `event` to follow whoever gathered,
forged, lit the fire, rallied or delivered first. A signed shift is
measured from that action. The harvest shot looks back a few inputs
to show the resource before collection. To inspect a failed attempt,
change one shot to event `end` with shift 0 and focus `player`. Even a
save that stopped before the fight has a last recorded boundary.

## Check the weight of a strike

Run Attack and Recoil. Open each new folder's `index.html` and step
through the action. Anchor selects the strike. In the supplied trip
the red fighter hits at boundary 965 and the purple fighter takes a
hit at 1020. Both clips record 60 frames per second. The camera follows
whoever performed that action in your save.

Open `fighters.json` and reduce `fighter_motion.reaction_percent` to
zero. Run Recoil again and step four frames past the marker. Compare
the head and cape against the same feet. To compare the approach to
contact, change `attack_percent` and rerun Attack. Choose whole numbers
from 0 through 100. Neither setting changes the damage or the timing.

```powershell
.\taktvale-bellback.exe --save original.json --scene fighters.json inspect brace
.\taktvale-bellback.exe --save original.json --scene fighters.json clip-plan attack.json
```

The `fighter_pose` points are in metres. Use `checks` to see the
collision volumes. A camera with `focus` set to `event` can also
follow an accepted `swing`, `dodge` or `jump`.

## Try hitstop and landing dust

Open a copy of `dusk.json`. Its `impact` controls work independently.
Set `hitstop_ticks` to 0 through 4. Three holds the attack pose for up
to 50 ms after contact. A miss plays straight through. Set
`mantle_percent`, `plume_percent` or `dust_percent` to a whole number
from 0 to 100. Zero switches off that effect.

```powershell
.\taktvale-bellback.exe --save original.json --scene dusk.json watch 968
.\taktvale-bellback.exe --save original.json --scene dusk.json inspect 1008
```

Use the first command with your copy to compare the sword at 968 or
the guardian's head at 1023. Look under `impact_motion` for the dust
six ticks after the landing. For a close-up, add the `impact` object to
`fighters.json` and film the same attack. Damage and input timing stay
the same.

## Direct a guardian attack

Open Guardian and press Space to watch the swing. In `guardian.json`,
edit `guardian_motion.sweep` to change one head turn or the bell swing.
Run Sweep and open the new folder's `index.html`. Use Anchor to see
the first active tick, then step back to study the warning. Run Slam
to examine the `crash` track. The shots follow the recorded attack even
if you change its windup. These edits affect only the pose.

Use phases `windup`, `active` and `recovery`, in order. Each track
accepts up to 16 keys. Choose a whole percent from 0 through 100.
Leave the start of windup and end of recovery free. The end of one
phase and the start of the next are the same instant. At each key set
any of `turn_deg` (±30), `pitch_deg` (±18), `jaw_deg` (±24), `bell_deg`
(±20) and `lift_percent` (±100). Other offsets return to zero at that key.
Omit the section to compare with the original performance.

```powershell
.\taktvale-bellback.exe --brief cold-signal.json --scene guardian.json inspect gather-force
.\taktvale-bellback.exe --brief cold-signal.json --scene guardian.json clip-plan slam.json
```

## Film a short action

Motion follows `strike.json`. Drag the slider, use Previous or Next to
step one image, or press Anchor to see the hit. Play all runs once.
Click the image to open it at full size. The sequence works offline.

Gather follows the first successful pickup in the edited brief.
In `trail.json`, edit `pickup` to change how close the traveler comes
before reaching (1.5 to 3.5 m), how far they crouch (0 to 0.32 m)
and how many ticks they take to lift and stow an item (4 to 48 each).
Omitting that object restores the previous walking pose. Only a
successful gather puts an item in the free hand.

To film a pickup or a delivery, start with `forage.json` or
`arrival.json`. Test a change with `clip-plan` before capturing.
Choose a new output folder for every take.

```powershell
.\taktvale-bellback.exe --scene trail.json --brief cold-signal.json clip-plan forage.json
.\taktvale-bellback.exe --scene trail.json --brief cold-signal.json clip forage.json Pickup
.\taktvale-bellback.exe clip-check Pickup
.\taktvale-bellback.exe --scene Pickup/scene.json --save Pickup/save.json --wind Pickup/wind.json clip Pickup/clip.json Again
```

Set `anchor` to `event` for the action itself, or `shot` to apply the
shift in the scene. The two frame counts exclude the anchor. Use 30 fps
for an image every two ticks. Set both `arc_degrees` and
`distance_change_m` to zero to keep a fixed orbit. Actions near the
start or end need shorter clips. The check reads the full recording,
rebuilds the camera schedule and verifies the PNG hashes without
opening a window. Keep the whole directory to reproduce the take.

## Walk the trail

Open **Hike**. Press G to start with the guide. Press G again when
you want to take over. You can also start directly with WASD. Drag
to turn the camera and follow the yellow arrow to the next waypoint.
The trip takes about 27 seconds with the guide. Press Tab to pause
solo play while you look around.

- Press E within reach of a site to gather, craft, light a fire,
  assemble the party or deliver the seal. Hold E to retry. Everyone
  draws from the same supplies. Press Q once to eat berries.
- In the court, use J or K to attack, Shift to dodge and Space to jump.
  The trip continues after the battle. Turn back toward the beacon.
- Press Escape to save. Use your `Trek-*.json` name below. If the
  journal is unfinished, the next run starts from its last turn.
  A completed journal starts from departure. Specify a frame to
  start there instead. Always supply a new output name.

```powershell
.\taktvale-bellback.exe --scene trail.json --save Trek-123-456.json play Resume.json
.\taktvale-bellback.exe --scene trail.json --brief cold-signal.json play 136 Gather.json
.\taktvale-bellback.exe --scene trail.json --save original.json controls 136 Prompt.png
.\taktvale-bellback.exe --scene trail.json --save original.json branch harvest.json Delayed.json
.\taktvale-bellback.exe --scene trail.json --save Delayed.json inspect smithy
```

The last two commands hold P1 back for 24 turns before gathering
and inspect the new forge time. They work without a window or GPU.

For a local party open **Hike Host**, then **Hike Partner**. Use
**Hike Join** in place of Partner for a second window. This pair
uses port 4259. The [party rules](#start-a-local-party) below apply
throughout the expedition. Use the same `--scene trail.json` and
unfinished `--save` for both processes to continue the trip together.

## Change one decision

Use **Harvest Study** to compare two choices at the same moment.
P1 gathers the wood now or 24 turns later. The gear is ready later
in the second run. The first gathering and the final delivery still
happen at the same times. Check **Only differences** to see who made
the first pickup in each run.

To make your own study, choose the same recording on each line.
This extracts one seat's actual inputs. The seat number starts at
zero. The first input is one step before the recorded gather event.

```powershell
.\taktvale-bellback.exe --scene trail.json --save original.json extract 0 gather -1 25 Before.json
Copy-Item -LiteralPath Before.json -Destination After.json
```

Edit the `steps` in After.json. Keep the same total duration and
the same start. Use world-space directions from −1 to 1. Try moving
the first `use` later or spend a turn on `eat`. The other three
travelers follow the mission. Compare their actions as well.

```powershell
.\taktvale-bellback.exe --scene trail.json --save original.json diff Before.json After.json
.\taktvale-bellback.exe --scene trail.json --save original.json compare Before.json After.json MyStudy
```

Open `MyStudy/index.html`. Use `report.json` for the first differences
and both journals to retake a shot. A dash in the timeline means that
a milestone or its timing difference was unavailable. If either trip
stops before the selected event, the pictures show the last boundary
that both recordings contain.

## Play a seat

Play starts paused at the fight. Move with WASD relative to the camera.
Hold J for light attacks or K for heavy attacks. Press Shift to dodge
or Space to jump. A movement or action key starts play. Tab pauses
or resumes. Drag to orbit, scroll to zoom, V toggles combat markers,
F3 toggles contacts and H hides the key guide. Home restores the
scene camera. Choose another traveler with `seat` in `dusk.json`
(0 through 3). The three remaining travelers decide each turn from
the new game state.

Escape or closing the window saves the four actual input streams to
a fresh `MyRun-*.json`. Closing during combat keeps a resumable prefix.
Once the fight switches to the return trip, the party completes that
trip on its own when the window closes. Use Hike to control exploration
and delivery.

From PowerShell inside the kit, use your file name in place of `MyRun.json`.
Omit a frame to resume at the end of a partial encounter. Supply a named
shot or boundary to take a different action from that point.

```powershell
.\taktvale-bellback.exe --save MyRun.json --scene dusk.json watch
.\taktvale-bellback.exe --save MyRun.json --scene dusk.json play Next.json
.\taktvale-bellback.exe --save original.json --scene dusk.json play draw SecondTry.json
```

## Start a local party

On one trusted computer, open **Host** first. When the court opens, run
**Partner** and return to the first window. P2 plays from a separate
process and P3 and P4 follow the mission. You can open **Join** in place
of Partner to drive P2 from another window. Only the focused window
takes keyboard input. G hands that seat to the guide or takes it back.
A green mark beside a party member means its process is connected,
including a guest running the guide.

The court launchers use the same editable brief and loopback port 4258.
Keep that port local. This sample has no account checks or encryption.
The host waits up to two minutes for players. Switching windows or
pressing Tab does not pause a party. Press Escape to leave. A departing
guest can return with Join while the host is still playing. Its script
covers the gap. Wait until the green mark disappears before returning.
If the host leaves early, a guest can see a connection error.

Use a fresh path for each participant. Host and guest recordings keep
the last inputs available to each process on exit. Open a recording
with the watch command above. To continue together, pass the same
unfinished encounter save to both processes. Use one line per terminal.

```powershell
.\taktvale-bellback.exe --save MidFight.json --scene dusk.json host 4258 2 NextHost.json
.\taktvale-bellback.exe --save MidFight.json --scene dusk.json join 4258 1 NextGuest.json --guide
```

## Compare the counterattack

Counter uses the original journal and the two small input plans in this
folder. P4 starts a heavy attack in `commit.json` and a light attack in
`evade.json`. Both plans request a dodge at the same moment. Look at the
weapon recovery, incoming hit and final party result. Open the report or
use the following commands to generate one new replay and inspect it.

```powershell
.\taktvale-bellback.exe --save original.json branch evade.json Quick.json
.\taktvale-bellback.exe --save Quick.json watch 1020
.\taktvale-bellback.exe --save Quick.json explain 1020
.\taktvale-bellback.exe --save original.json --scene dusk.json compare commit.json evade.json Pair
```

In the comparison, look at the outlined input under each image. A hit
on the left and a dodge on the right follow the same request at 1016.
Expand the distance check to see why the weapon was in reach. The
next input on the left shows A because this sweep already hit P4.
The JSON report includes both decisions and the surrounding inputs.

## Find a way out of the sweep

Double-click Escape to test the timing of P4's dodge in the original fight.
In the new folder, open `index.html`. Choose a cell to see which button
was blocked or why the sweep still landed. The suggested change keeps the
other three players' controls. An accepted dodge must protect P4 through
the whole attack without taking another hit.

From PowerShell, use a new folder name. The player prints the full result
as JSON. The recording of the successful branch stops at the close of the
attack. Watch the same numeric boundary in both recordings. The hurt
marker itself can disappear when the dodge works.

```powershell
.\taktvale-bellback.exe --save original.json --scene fighters.json evade recoil 3 Dodge
.\taktvale-bellback.exe --save Dodge/original.json --scene Dodge/scene.json --wind Dodge/wind.json watch 1020
.\taktvale-bellback.exe --save Dodge/branch.json --scene Dodge/scene.json --wind Dodge/wind.json watch 1020
```

Omit the directory to read the JSON result without writing files.
When no trial succeeds, the new folder contains the trial data and
the source recording. It has no `branch.json`.

## Check a hit

Open First Contact. Press F3 to see the hit volumes and V to toggle combat
markers in the colour view. Use the left and right arrows for single
inputs. The first contact in the original recording takes the guardian
from 525 to 483 HP. The album has a checkbox to view the same pose as
collision geometry. It also lists the outcome and distances for each
candidate the game tested.

In watch mode, Space or Tab pauses and resumes playback. At the end, Space starts over.
Use 1 through 6 for the included cuts, drag to orbit, scroll to zoom, Home
to restore the default camera and R to replay from entry. Escape closes
the window. Playback defaults to 30 frames per second. The simulation
uses 60 inputs per second.

## Make another take

Keep a copy of the folder. Edit `dusk.json` for camera, light and frame
settings or `cold-signal.json` to direct the party. Changes take effect at
launch. The original journal stays in `original.json`. From PowerShell in
the kit folder, try the following commands.

```powershell
.\taktvale-bellback.exe --brief cold-signal.json --scene dusk.json plan
.\taktvale-bellback.exe --brief cold-signal.json --scene dusk.json inspect flare
.\taktvale-bellback.exe --brief cold-signal.json --scene dusk.json shot flare new.png
.\taktvale-bellback.exe --save original.json --scene dusk.json --wind gale album NewTake
```

A named cut follows its game event if the timing changes. A missing event
is reported in the plan. If a command fails, check the message and use a
fresh file or directory name. The report includes the save, scene and wind
settings needed to retake a shot with this build.
