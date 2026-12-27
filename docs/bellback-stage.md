# Lake court

Use one verified [Emberford](emberford.md) expedition to review a four-seat
fight on the Windows x64 [native stage](../rhi/d3d12/src/stage.rs). Direct
the travelers with a brief, recover their actual actions from a journal,
or inspect a named event without starting the renderer. A new court over
the lake uses the existing travelers, guardian, weapons, zones, flags,
trail history and wind. The Vulkan [Reed Hollow player](bellback-player.md)
keeps its own setting and controls.

![Travelers in red and blue attack the antlered guardian on the lake court](screenshots/bellback.jpg)

To build a new journey, start with [Cinder Bend](expedition-projects.md).
The player can create an editable project, check the four routes and
goals, then export a map, a starting checkpoint and the full replay.

To measure a single replay, use [startup](replay-startup.md). Compare
full verification, the first offscreen frame and a hidden presentation.
Use [captures](device-lifetime.md#group-independent-captures) to compare
independent recordings, camera settings or overlays in one Windows process.

In a visible session, open [settings](player-services.md) with **F4**,
Xbox **Menu** or DualSense **Options**. The court and full expedition
share bindings, language, display, focus, frame limit and sound settings.

## Make a take

In `viewer/bellback`, use the pinned toolchain. Windows builds need
`TAKTVALE_DXC` set to the x64 Windows SDK compiler [at build
time](direct-queue.md). The standalone crate has no wgpu or editor feature.
Linux builds the CPU commands only.

```sh
cargo build --release --locked
```

To build and verify a Windows archive, start at the repository root with
the [artifact launcher](artifact-retention.md#project-commands). Look for
the ZIP under `dist` in the reported package directory.

```powershell
cargo fetch --locked --manifest-path viewer/bellback/Cargo.toml --target x86_64-pc-windows-msvc
& $Artifacts project $Scratch . playkit bellback --bellback
```

Use the [kit guide](../viewer/examples/playkit/BELLBACK.md) on Windows.
For a packaged trip and four [cooked views](cooked-views.md), use
`--bellback-cooked` in place of `--bellback`.
The [cooked kit guide](../viewer/examples/playkit/BELLBACK-COOKED.md)
includes the export and recook commands.
For a ready-to-edit attack and its repair, build the optional
[blade workshop](play-kit.md#blade-workshop).
The builder tests the extracted brief against the original recording without
a graphics device. To exercise a GPU separately, run the following commands
in a writable folder with the executable on the path.

```sh
taktvale-bellback plan
taktvale-bellback inspect flare
taktvale-bellback watch flare
taktvale-bellback zones flare Contact.png
taktvale-bellback album Gallery
taktvale-bellback --save Gallery/save.json --scene Gallery/scene.json --wind Gallery/wind.json shot flare Again.png
```

The default guide is Cold Signal. Select one source before the command.

- `--brief FILE` compiles a [mission and cue sheet](emberford.md).
- `--save FILE` opens a local or placed save, including an interrupted session.
- `--cooked FILE ID` plays a [binary expedition](../formats/expedition/README.md).
  Use its full BLAKE3-256 identifier from a trusted build or kit manifest.
  Use [the expedition kit](play-kit.md#cooked-expedition) to ship it with a scene.

The player indexes shots while verifying the actual inputs. It discards
the index on a bad suffix, clock or digest. The clock is the expedition
boundary after the last accepted input. The hunt
has a separate local counter. The first contact in the example follows
expedition input 964 at boundary 965 and hunt boundary 64. The current
guide uses [compound movement](bellback-collision.md). Loading an older
recording preserves its original movement and contact times.

<details>
<summary>Retake the opening image</summary>

The [guardian and travelers](character-art.md#bellback) above appear one
tick after first contact. To retake the shot, copy [dusk.json](../viewer/bellback/examples/dusk.json),
set `size` to `[3840, 2160]` and replace the `shots` array with the following
view. Run `taktvale-bellback --save original.json --scene my-scene.json shot strike Strike.png`
from the extracted kit with your copy named `my-scene.json`.

```json
[
  {
    "id": "strike",
    "event": "contact",
    "shift": 1,
    "camera": {
      "focus": "pair",
      "azimuth": -30,
      "elevation": 2,
      "distance": 9.75,
      "height": 2.45,
      "fov": 42
    }
  }
]
```

</details>

`plan` lists entry, first accepted swing, dodge, jump, first contact against
the guardian, first hurt player, defeat and the last recorded encounter
boundary. A [rules 3 encounter](guardian-phases.md) also records
`phase_one`, `phase_two`, `phase_three` and `phase_four` at the start
of the first wind-up in each reached phase. Events apply to the team.
An unavailable event yields
`missing_event`. An offset beyond the fight yields `outside_encounter`.
In the default scene a frame argument accepts a shot ID or an absolute expedition boundary
inside the recorded fight. Numeric requests use the default camera.
`inspect` includes the checks, accepted inputs, strikes, wind, pose hashes
and contact points. The projected `screen_uv` is normalized from top left
and can fall outside the frame. It describes projection without occlusion.

Use `scene` to print the [default scene](../viewer/bellback/examples/dusk.json).
Change `--scene FILE` and `--wind calm|breeze|gale|combat|FILE` independently.
Each album reserves a new directory. It records the fully resolved inputs,
an image and GPU timings per available cut, the journal, JSON report and
a script-free `index.html`. A cut with collision candidates includes a
second image at the same boundary and lens. Toggle it to inspect the weapon,
hurt regions, hazard and accepted contacts. The report keeps integer
squared distances, thresholds and decisions. The page rounds centres and
radii to metres for display. A hit also depends on dodge and attack-window
rules. Use the checks when a rendered blade or flash hides a hit point.

## Photograph the whole expedition

Use the [trail scene](../viewer/bellback/examples/trail.json) with the
same brief, save or cooked expedition. The renderer builds the playable portion of its
valley from the mission. The approach, court, return and handoff share
one clock and a single four-lane journal. The original lake scene
continues to select only the encounter.

```sh
taktvale-bellback --scene trail.json --brief cold-signal.json plan
taktvale-bellback --scene trail.json --save original.json inspect hearth
taktvale-bellback --scene trail.json watch
taktvale-bellback --scene trail.json hud hearth Camp.png
taktvale-bellback --scene trail.json album Trail
taktvale-bellback --scene Trail/scene.json --save Trail/save.json --wind Trail/wind.json shot home Arrival.png
```

The kit includes these files. In a source tree, use
`--scene examples/trail.json` from `viewer/bellback` and omit the brief
or save option for the built-in party. Linux supports planning,
inspection, input plans and headless parties. Windows adds the window,
stills, pose readback and album.

| Event | Recorded boundary |
| --- | --- |
| `departure` | 0, including an empty journal |
| `gather`, `forge`, `fire`, `rally`, `delivery` | First successful gather, forge, hearth build, post visit or seal delivery in receipt order |
| `return`, `freeze` | First input that sends the party home or ends play in the cold, plus one |
| `end` | Last recorded boundary, including a stop partway through a task |

Combat events retain their meanings. `last` still names the last
encounter frame. A missing event stays missing. A shifted cut outside
the journal is `outside_recording`. The album lists skipped shots and
requires at least one available cut. A useful failure scene contains
`end` with zero shift and `player` focus.

Use `"focus": "event"` on one of the five receipt events to track the
traveler and site of the action, even when the recorded traveler has
already advanced to a new objective. `take.boundaries.route` records
the moment, zero-based slot and site index. `inspect` reports the shot
boundary separately from the moment. Its `expedition` object includes
the camp, travelers, next site and waypoint, actions, obstacles, fire
sources and terminal state. Positions in the journal are fixed point
(4096 units per metre), sites use whole metres, and camera points are
in metres relative to the den. During a fight use `fight` for player
positions and `checks` for hits. Outside combat, `pair` leads toward
the next objective and `guardian` targets it. The orbit shortens against
terrain, authored props and shelter roofs. F3 shows prop and traveler
footprints. V toggles the guide marker.

This is a bounded stage. Sites and spawns can span 160 m on each axis.
The terrain adds 32 m on each side. The tracked traveler must stay
within 16 m of the site and spawn rectangle. The fixed landscape has
a budget of 1,500,000 triangle-list vertices. The den uses a paved
surface over the mission's flat patch. Procedural detail, the outer
hills, ripples and glints have no simulation effect. Only mission props
block travel. The solar map tracks the party in whole texels and the
closest local emitter supplies the stage light. A different camera may
still need a new angle for scenery or other party members.

## Follow the travelers

On the trail, identify each [traveler](character-art.md#emberford) by
the silhouette of their hat. In seat order the crests are a fox, a
hare, a stag and a butterfly. The lantern hangs from the pack. The
mantle, hair and hat ornaments follow the traveler's turns and footfalls.
Stride advances with distance traveled. Each planted boot keeps its
contact point as the body moves past it. Dust and loose leaves drift
away from the footprint.

The `smithy` shot follows the forge. A traveler approaching the forge
can raise a mallet. A successful forge action brings it down with a
flash and sparks. At the `hearth`, the fire catches and the pot starts to
steam. Leave a traveler standing close to the lit fire to see them
warm their hands. The fire, smoke and steam follow the scene wind.
These details use the recorded turns and the selected wind preset.
Pausing or seeking needs no particle history from the GPU. Entering
the court switches to the encounter poses and effects.

## Animate a pickup

The blade stays in its sheath on the trail. A traveler leans toward
the next available resource. A successful pickup transfers the timber
bundle into both hands, or a piece of ore or fruit into one hand.
A second traveler who loses a claim to the same site receives no
duplicate. The elbow bends to keep the glove within reach of the
shoulder.

Edit the optional `pickup` object in the expedition scene to change the
timing. Omit it to keep the original timber model and skip the gathering
gesture. Travel and camp animations remain active. The court scene does
not accept pickup settings.

| Field | Unit | Range | Trail value |
| --- | --- | --- | --- |
| `approach_m` | Distance to the next available resource in metres | 1.5 to 3.5 | 2.45 |
| `crouch_m` | Maximum additional hip drop in metres | 0 to 0.32 | 0.24 |
| `lift_ticks` | Ticks from gathering to raising the item | 4 to 48 | 13 |
| `stow_ticks` | Ticks to put it away and return to the walking pose | 4 to 48 | 16 |

Use `inspect` to check the pose on either host platform. Use `clip` on
Windows x64 for a sequence. These commands use an extracted kit.

```sh
taktvale-bellback --scene trail.json --save original.json inspect harvest
taktvale-bellback --scene trail.json --save original.json inspect 137
taktvale-bellback --scene trail.json --save original.json inspect 154
taktvale-bellback --scene trail.json --save original.json clip forage.json Pickup
taktvale-bellback clip-check Pickup
```

Look up the zero-based `slot` in `expedition.pickups`. Each visible
gesture reports its phase, site, kind, pose weight, glove coordinates
in metres and projected UV. `acquired` is the successful boundary and
`item_m` is the position of a visible item. Both are null during
approach. The item recedes as the traveler stows it. In the sample,
slot 0 approaches at 133, lifts driftwood at 137 and has a free hand
again by 166. More than one seat can gather in the same tick.

Only the current objective and receipts from completed turns drive the
motion. Replaying a prefix reconstructs it for live play, a joined
session or a photograph. Gathering, forging or building a fire supersedes the
previous pickup on that seat. The pose and parcel are visual feedback. Editing
them leaves movement, collection range, inventory and the journal intact.

## Follow a fighter through a hit

The [fighters scene](../viewer/bellback/examples/fighters.json) has two
short studies. The [attack](../viewer/bellback/examples/attack.json) follows
the first traveler to strike the guardian. The
[reaction](../viewer/bellback/examples/recoil.json) follows the first one
to take damage. Try these commands from the extracted kit.

```powershell
.\taktvale-bellback.exe --save original.json --scene fighters.json inspect attack
.\taktvale-bellback.exe --save original.json --scene fighters.json inspect brace
.\taktvale-bellback.exe --save original.json --scene fighters.json clip-plan recoil.json
.\taktvale-bellback.exe --save original.json --scene fighters.json clip attack.json Cut
```

Use `focus` set to `event` with `swing`, `dodge`, `jump`, `contact` or
`hurt`. The first three choose the first accepted action, breaking ties by
slot. The last two follow the attacker or victim in the first confirmed
strike of the requested kind, in simulation order. A rejected request or
a near miss cannot supply the actor. The camera follows that traveler
through the handles, including frames before the event. The clip plan
names the boundary and zero-based slot in `subject`. Taking control
returns the camera to the selected seat.

Both motion strengths default to 100. To isolate a hit, use the same
recording and camera and change one value in the scene.

```json
{ "fighter_motion": { "attack_percent": 100, "reaction_percent": 0 } }
```

Both fields are required if the object is present. Use integers from
0 to 100. Zero for both restores the previous fighter motion. In the
court, including this object adds `fighter_pose` to `inspect`. Compare
the hip, head, boot, grip and blade tip anchors in metres relative to
the den. These are rigid part transforms before cloth displacement.
A missing weapon part yields a null anchor. Use `checks` for collision
and `explain` for actual damage.

A strike loads the hips, plants the lead foot, turns the shoulders
and follows through. The first and last samples of the authored weapon
path guide the windup and recovery. During an active input the blade
ends at the simulated sample unless an impact delays the visible swing.
A hit stores its direction at contact. A sweep uses the tangent of the
moving hazard, a crash drives down and a ripple pushes outward. Knees
absorb the drop before the head and cape settle. Recent hits soften
into the next swing. The reaction itself leaves the foot targets in
place. It cannot move a collider, cancel a move or reduce the recovery
time.

Cold Signal records the first strike at boundary 965 and the first
injury at 1020. Inspect `brace` four inputs after the injury. Compare
the same frame at different reaction strengths. A different movie
can put another traveler in either role or finish before the shot.

## Simulate a knockdown

The [physics guide](bellback-dynamics.md) includes two 60 fps shots.
Use `collapse` in the built-in fight to see Bellback fall across six
articulated legs. Use `rise` with the knockdown brief and scene to follow
the Warden from a fallen pose through the first steps back to the start.
Compare the same mantle in still air and a gale with the mantle recipe.
Omit `dynamics` to use the original authored poses.

## Time a hit and a landing

The [dusk scene](../viewer/bellback/examples/dusk.json) adds a short
pause to a connecting attack. The mantle trails the turn, the lighter
plume springs back sooner, and a landing kicks up grains and a soft
cloud that drifts with the wind. Add the following object to a scene
to try the same response in another recording.

```json
{
  "impact": {
    "hitstop_ticks": 3,
    "mantle_percent": 100,
    "plume_percent": 100,
    "dust_percent": 100
  }
}
```

Supply all four integers. Set a control to zero to disable it or omit
`impact` to disable the group. Each percentage ranges from 0 to 100.
A physical mantle takes precedence over `mantle_percent`. In that case
`impact_motion` reports a zero spring offset and `dynamics` reports the
actual hem position.
`hitstop_ticks` accepts 0 to 4 extra samples at 60 Hz. Three gives a
50 ms hold on a heavy hit or the first hit of a guardian attack. Light
attacks use half the setting, rounded up. A short attack window limits
the hold so the pose can catch up by the next damage window or the
end of the attack. A miss has no hold. Sparks, wind, other actors and
the game clock keep advancing. Use `zones` or `checks` for the live
collision samples.

Inspect the supplied take at the end of a heavy hold, six ticks after
a landing, and during the guardian's sweep.

```sh
taktvale-bellback --save original.json --scene dusk.json inspect 968
taktvale-bellback --save original.json --scene dusk.json inspect 1008
taktvale-bellback --save original.json --scene dusk.json inspect 1023
```

In the court, `inspect` reports `impact_motion` with each traveler's
swing delay, mantle and plume offsets in metres, and any active landing.
`clip-plan` exposes `swing_lag_ticks` by slot and `guardian_lag_ticks`
per frame. Use a 60 fps clip to see each step of the hold. Compare the
same boundaries with one control at zero. The visible pose can change
while the recorded `state` and `trace` stay identical.

## Animate the guardian

Use [guardian.json](../viewer/bellback/examples/guardian.json) to stage the
same fight from six angles. Turn the head into the swing, delay the bell or
raise the front feet. Only the displayed pose and its shadow change. The
journal still owns the attack clock, range, invulnerability and damage.

```sh
taktvale-bellback --brief cold-signal.json --scene guardian.json plan
taktvale-bellback --brief cold-signal.json --scene guardian.json inspect gather-force
taktvale-bellback --brief cold-signal.json --scene guardian.json clip-plan sweep.json
taktvale-bellback --brief cold-signal.json --scene guardian.json clip slam.json Slam
```

A shot with event `sweep`, `crash` or `ripple` targets the boundary after the
first active input of that attack type in the recording. No player needs
to be in range. A fight cut short before activation has no such event.
Cold Signal reaches the sweep at 1020 and the crash at 1230. The guardian
falls before the ripple. Use [sweep.json](../viewer/bellback/examples/sweep.json)
and [slam.json](../viewer/bellback/examples/slam.json) for the first two.
Anchor follows the event, even when you edit the windup in the brief.

To try one change, replace the scene's `guardian_motion` with this object.
The head turns during windup and swings back as the attack becomes active.
The same keys apply on each repetition.

```json
{
  "sweep": [
    { "phase": "windup", "percent": 75, "turn_deg": 18, "bell_deg": -12 },
    { "phase": "active", "percent": 0, "turn_deg": -5, "jaw_deg": 16 },
    { "phase": "recovery", "percent": 20, "bell_deg": 8 }
  ]
}
```

Each track holds up to 16 keys. Include at least one key across all tracks.
Use integer percentages from 0 to 100 in strictly increasing time order.
The end of one phase is the start of the next. Give that instant one key.
Windup 0 and recovery 100 are reserved for the original pose. Offsets ease
between keys with zero slope at each end. Each key defaults omitted offsets
to zero. Omit the whole field to keep the original motion.

| Integer offset | Range | Change |
| --- | --- | --- |
| `turn_deg` | ±30 | Head yaw |
| `pitch_deg` | ±18 | Head tilt |
| `jaw_deg` | ±24 | Mouth opening, limited to 0–0.95 radians |
| `bell_deg` | ±20 | Bell swing |
| `lift_percent` | ±100 | Front leg lift, limited to the rig's full range |

While a track applies, `inspect` and the frames in `clip-plan` include
`guardian_motion`. Its `start` is the local hunt input. `phase_tick` counts
from zero within `phase`, and `phase_ticks` gives the duration. `offset`
holds the interpolated adjustments before the rig limits. The clip page
shows the phases and offsets as you step. For a controlled comparison,
remove `guardian_motion` from a copy and keep the save, wind, camera and
clip request fixed. Compare the frames at equal boundaries and check that
`state` and `trace` agree. Use `explain` to check what the game decided.

## Capture an event in motion

Give the player a shot name and a short window around the action. It
finds the moment in the supplied journal, even after a decision moves
the action to a different tick. No running game, editor or screen
recorder is needed. These commands use the files in the kit.

```sh
taktvale-bellback --scene trail.json --save original.json clip-plan strike.json
taktvale-bellback --scene trail.json --save original.json clip strike.json Impact
taktvale-bellback clip-check Impact
taktvale-bellback --scene Impact/scene.json --save Impact/save.json --wind Impact/wind.json clip Impact/clip.json Retake
```

Use [strike](../viewer/bellback/examples/strike.json) for the first
contact, [forage](../viewer/bellback/examples/forage.json) for the
first pickup or [arrival](../viewer/bellback/examples/arrival.json)
for a handoff at the last boundary. The standalone court uses its own
shot names. For example, change `first-hit` to `flare` for the dusk
scene. A clip uses one camera and one continuous stretch of road or
combat. Use separate clips across a court transition.

| Version 1 field | Meaning |
| --- | --- |
| `shot` | ID in the current scene. Reuses the orbit and the recorded subject of an event view. |
| `anchor` | `event` puts the recorded event under the marker. `shot` includes the still's signed shift. |
| `fps` | Positive integer divisor of 60. Independent of the display cap. |
| `frames_before`, `frames_after` | Number of images on each side. The anchor contributes one more. Either side may be zero. |
| `arc_degrees` | Signed total change in azimuth, up to 180 degrees either way. |
| `distance_change_m` | Signed total change in requested radius, up to 12 m either way. Negative moves closer. |

Supply every field including `"version": 1`. The 2 KiB request can
select 2 to 240 images over at most 600 ticks and 165,888,000 total
output pixels. The camera eases around the anchor while keeping its
authored orbit at that instant. Existing subject framing and terrain
clearance still apply. A stationary orbit uses two zero changes.

On Windows or Linux, `clip-plan` checks the recording and prints the
event and still boundaries, anchor index, subject, input hashes and
per-image camera, tick, state and trace. A missing event, an invalid
orbit or a window past either end fails before rendering. For example,
the included harvest still is at 133. The successful gather is at 137,
so the forage clip centers the action on boundary 137. A 30 fps clip
shows every other boundary. Playback still applies every input.

On Windows x64, `clip` uses one offscreen D3D12 stage. Choose a new
directory. Open `index.html` to play once, step, jump to the anchor or
open an original PNG. Browser playback is approximate. Use individual
frames for precise timing. The directory includes the normalized inputs,
`plan.json`, numbered PNGs and a final `report.json` with renderer details,
GPU timings and file digests. An interrupted run leaves evidence in place.
Retry with a fresh directory.

`clip-check` takes just the directory. It replays the bundled inputs
without a GPU, rebuilds the schedule and checks the plan, page, PNG
headers, order and file hashes against the capture. It rejects an
incomplete set or extra numbered suffix. It does not authenticate the
producer, re-render pixels or validate GPU timings.

For an optional silent video, use an external [image sequence encoder](https://ffmpeg.org/ffmpeg-formats.html#image2-1)
after a successful check. For the supplied 54-frame strike request
with even image dimensions, the following command writes an MP4.
Use the actual `fps` and `checked_frames` after editing the request.

```sh
ffmpeg -nostdin -n -framerate 30 -start_number 0 -start_number_range 1 -i Impact/frame-%04d.png -frames:v 54 -c:v libx264 -threads 1 -preset veryfast -crf 16 -pix_fmt yuv420p -movflags +faststart Impact.mp4
```

## Play the whole expedition

Use `--scene trail.json` for all four roles, including the headless
ones. The [kit controls](../viewer/examples/playkit/BELLBACK.md#walk-the-trail)
cover travel and combat. A solo player begins paused. G toggles a
single seat between keyboard control and the mission script. Other
seats recalculate their commands from the current state. The host
and guests continue exchanging the same world-space inputs across
both transitions. Each active window follows its own seat. An
event-focused cut hands the orbit to that traveler on takeover.

```sh
taktvale-bellback --scene trail.json play 136 Gather.json
taktvale-bellback --scene trail.json --save Gather.json play Continued.json
taktvale-bellback --scene trail.json controls hearth PlayerView.png
taktvale-bellback --scene trail.json branch harvest.json Later.json
taktvale-bellback --scene trail.json --save Later.json inspect smithy
taktvale-bellback --scene trail.json host 4259 2 Lead.json --orders harvest.json --fast
taktvale-bellback --scene trail.json join 4259 1 Guest.json --guide
```

Run the last two lines in separate terminals on the same trusted
computer. Use a fresh path per command. The [party protocol](#connect-the-court)
applies, with these differences.

- `entry` exports boundary zero. `play`, `host` and `join` resume an
  unfinished save at its last admitted boundary. With a brief, the
  default party or a finished recording they start at departure.
  Combat ending leaves the seat under the same control on the road.
- `branch` and `--orders` also accept travel events and `use` and
  `eat` buttons. The [harvest plan](../viewer/bellback/examples/harvest.json)
  waits on inputs 136 through 159 and gathers on 160. Check
  `manual.interactions`, the camp at boundary 137 and the later forge
  at 402 instead of 378. P2 still gathers on 136. The party delivers
  at 1624 in both histories.
- `controls FRAME NEW.png` previews the solo controls, markers, route
  arrow and orbit without opening a window. `hud` shows the replay view.
  The keyboard stops outward travel 15 m beyond the rectangle of
  sites and spawns. Authored orders and saves are replayed verbatim.
  Keep their tracked traveler inside the 16 m margin for photography.
- `play-smoke [FRAME] NEW_SAVE` exercises one keyboard action and
  hands off to the guide for up to 35 more turns in six hidden paints.

## Take over a seat

On the lake, `play NEW_SAVE` controls the scene's zero-based seat from entry. When
a journal ends during the encounter, resume at its last boundary.
`play FRAME NEW_SAVE` takes over an earlier cut. All four input streams
before the cut stay intact. From the cut, the three other travelers use
the party policy on the actual state. A paused start lets you orient
the camera. Use the [controls](../viewer/examples/playkit/BELLBACK.md#play-a-seat)
or `hud FRAME NEW.png` to check the game view without opening a window.

The game records world-space commands. WASD rotates with the camera in
45-degree increments. A tap latches for a turn. Holding J or K keeps
asking for attacks. Jump and dodge trigger on key-down. Releasing focus
clears the latch and held keys. A normal close during combat saves the
current prefix. After the crew leaves the arena, closing completes the
return trip with the party policy. Keep the output path private and
new. The window reserves the path at launch and verifies the recording
before writing on exit. Crashes or power loss can leave an empty or
partial output. `play-smoke NEW_SAVE` exercises six hidden paints and
a short fixed input sequence with the debug layer.

## Extract and compare recorded choices

An agent can start from actual controls on Windows or Linux. In
`viewer/bellback`, extract 25 inputs starting one turn before the
party's first successful gather. Keep this control sample and edit
a copy or use the included delayed pickup.

```sh
taktvale-bellback --scene examples/trail.json extract 0 gather -1 25 Before.json
taktvale-bellback --scene examples/trail.json diff Before.json examples/harvest.json
taktvale-bellback --scene examples/trail.json compare Before.json examples/harvest.json Study
```

The first two commands need no GPU. The last adds the Windows gallery.
Use the same `--save` or `--brief` on each command to study another
recording. The first argument after `extract` is the zero-based seat.
The event names a **boundary**. Add the signed offset to get the first
**input**. The input at 136 produces the observation at 137. A
negative shift from `end` can capture the last inputs of an interrupted
trip. The interval must be present in the recording. The limits on
offsets, steps, duration and file size below apply to extraction too.
Use a shorter window if the input changes too often.

The new plan repeats consecutive equal commands and finishes with
`party`. The tool reads the plan back through the party order parser
and checks every selected command before writing. Only one seat is
copied. In a multiplayer recording, other travelers or later commands
can differ once the guide takes over. Check each branch's
`first_changed_input` and end trace against the source.

Both comparisons report the first differing input and counts by seat
during the plan, then the same statistics under `inputs.after` for the
shared remainder. `inputs.unpaired` gives each recording's unmatched
tail length. No idle or missing actions are inferred. Milestone
`delta` is right minus left in boundaries. A missing observation has
no delta. Check `subjects` for a change in who acted or where.

| First observation | Original pickup | Delayed pickup |
| --- | --- | --- |
| Gather | P1 timber at 137 | P2 stone at 137 |
| P1 timber | 137 | 161 |
| Forge | 378 | 402 |
| Fire | 466 | 466 |
| Delivery | 1624 | 1624 |

The [original pickup](../viewer/bellback/examples/gather.json)
reproduces the built-in guide. P2 gathers stone at 137 on both
sides. All 25 selected commands differ for P1, followed by 148
more under the guide. No other seat changes its inputs. The same
delivery time hides a 24-turn delay in gear preparation.

## Try a different decision

The CPU command `branch PLAN NEW_SAVE` replays a verified prefix,
takes over one seat and verifies the resulting journal. It works
on Windows and Linux. A version 1 plan is at most 16 KiB. Set `seat`
to 0–3 and `from` to an event in the **source** recording and a
signed `shift` of up to 3600 boundaries. The resolved boundary is the
first input index to replace. Supply 1–128 `steps` with positive
`ticks` totalling at most 3600. Each step repeats a world-space
`input` with `x` and `z` in −1, 0, 1 and `button` from
`wait`, `light`, `heavy`, `dodge` or `jump`. An overrun fails the
plan. Set `finish` to `pause` to retain the prefix or `party` to let
all four agents finish. The report splits accepted actions and damage
during manual control from final receipts. The anchor shows the original
event boundary in both histories, or null for a shorter branch.
`first_changed_input` covers overlapping rows only.

```sh
taktvale-bellback branch examples/commit.json Long.json
taktvale-bellback branch examples/evade.json Short.json
taktvale-bellback --save Short.json inspect 1020
taktvale-bellback --save Long.json explain 1020
taktvale-bellback --save Short.json explain 1020
taktvale-bellback compare examples/commit.json examples/evade.json Pair
```

The two [heavy](../viewer/bellback/examples/commit.json) and
[light](../viewer/bellback/examples/evade.json) plans differ in the
very first button. Both start at input 954 and run through 1026. Both
request a dodge on 1016. Across the four seats only one of these 292
commands differs. P4 is still recovering from the heavy attack on 1016.
In the other history the light attack has finished. At boundary 1020 the
same sweep hits P4 or meets an active dodge.

| Choice | Damage dealt / taken in the span | P4 HP on 1020 | Delivery boundary | Rewards |
| --- | --- | --- | --- | --- |
| Heavy | 42 / 24 | 76 | 1624 | One per seat |
| Light | 13 / 0 | 100 | 1635 | One per seat |

`explain FRAME` accepts a shot ID such as `flare` or a boundary. It
runs on the CPU. Read `defence[3].last_attempt` for P4. Recovery from
the heavy attack blocks the request until input 1027. In the light
branch, protection starts at 1016 and ends just before 1032.
Compare the [recorded contacts](emberford.md#explain-a-recorded-decision)
at 1020 and 1021. Look for the previous strike when a sweep still
overlaps the same player.

Use `evade FRAME SLOT [NEW_DIR]` for a CPU search of one recorded hit.
Try it on the heavy branch from the two plans above.

```sh
taktvale-bellback --save Long.json --scene examples/fighters.json evade 1020 3 Study
taktvale-bellback --save Study/branch.json --scene Study/scene.json --wind Study/wind.json inspect 1020
```

The [search](emberford.md#find-a-dodge-in-a-recording) keeps all four
movement tracks and the other three players' buttons. The heavy branch
already asks for a dodge at 1016. Changing the heavy press at 954 to
light lets that request succeed. The verified branch stops after the
sweep. It leaves the rest of the expedition open.

Without a directory the player prints just the JSON result. With a fresh
directory it also writes `index.html`, `report.json`, `original.json`,
`scene.json`, `wind.json` and, if a candidate succeeds, `branch.json`.
Choose a cell in the offline timing grid to see why an input failed.
For both saves pass the **numeric boundary** to `inspect`, `shot` or
`watch`. The exported camera uses the chosen seat and orbit settings.
It follows each take independently. An event such as the original hit
may disappear in the new recording.

`compare` uses the native Windows renderer. Both plans must share a source,
seat, reference boundary, start and duration. Court recordings must still
contain the reference boundary in combat. A trail that stops earlier
uses the last common boundary for both views. The report keeps the source
`anchor` separate from the displayed `boundary`. The original camera
tracks the selected seat once, then both outcomes reuse that lens.
Open `Pair/index.html` or
inspect `Pair/report.json`. The report includes input differences by
seat so an agent can detect changes in the other players' responses.
When combat checks exist, each side also records a `contact` explanation.
The page shows tests involving the selected seat. The outlined box
marks the input behind the displayed pose. The strip covers incoming
checks only. Expand a distance check for the squared values.
Retake the pair with `--save Pair/source.json --scene Pair/scene.json
--wind Pair/wind.json compare Pair/left.plan.json Pair/right.plan.json NewPair`.

## Connect the court

Use one trusted computer. All network roles reuse the [expedition
protocol](emberford-party.md#frames-on-the-wire), the same mission and
the same admitted input prefix. No listening address other than IPv4
loopback is available. The protocol has no authentication or encryption.
Keep the port local.

Start a player host, wait for the listening event and join in another
terminal. The first example opens one Windows x64 window. The second
process needs no desktop. Omit `--guide` there for a second game window.
The kit includes Host, Partner and Join launchers for this pair.

```sh
taktvale-bellback host 4258 2 Host.json
taktvale-bellback join 4258 1 Partner.json --guide
```

The player host occupies slot 0. The host count is 2 to 4 including
that player. The slot selects both the camera subject and the input
stream, overriding the scene seat. Green marks indicate the last
turn's connected seats. A connected seat can still use the guide.
G switches local control and the mission script. The other play
controls apply except pause. Focus loss releases held input and stops
repeated draws by default. The host continues at 60 turns per second. In the lake scene the
party returns to camp on the script after combat.

**Court starting point.** A brief, the sample or a completed recording starts
at the original encounter entry. Use `--save` with an unfinished combat
recording to resume at its end. A joining guest can have an earlier
matching prefix. It replays missing commands and checks the host stamp
before offering its first input. Leave with Escape. The host uses
the script for an absent guest after detecting the loss. Rejoin the free
slot with the earlier save or the same brief. This example does not
elect a replacement host.

**Recording.** Give each process a fresh output name. The worker keeps the
admitted commands and writes a standard expedition save on exit. A late
paint can leave `display.last_applied` behind the saved boundary on manual
exit. Read `stop`, `end`, `traffic` and `save_sha256` in the terminal JSON.
If the connection fails, inspect stderr and the retained prefix. Even
a refused connection can leave its input prefix at the requested path.
The file is reserved at startup. An abrupt process kill can leave an
empty or incomplete file. Use the [durable host](emberford-recovery.md)
for recovery from a host process crash.

### Drive separate processes from plans

Launch these commands in separate terminals. The host prints its port
on stderr as JSON. Use port 0 on the host to select a free port, then
read `port` before joining. The host waits for all invited slots. Only a
headless host accepts `--fast`. Omit it for a paced session.

```sh
taktvale-bellback host 4259 4 Leader.json --guide --fast
taktvale-bellback join 4259 1 Two.json --guide
taktvale-bellback join 4259 2 Three.json --guide
taktvale-bellback join 4259 3 Four.json --orders examples/evade.json
taktvale-bellback --save Leader.json inspect 1020
```

Each `--orders` file uses the [branch format](#try-a-different-decision)
with the assigned slot and `finish` set to `party`. Resolve the event
against that client's reference recording once. Use the plan during
its absolute input interval in the encounter and the mission script
elsewhere. A shifted attack by another participant does not move that
interval. Inputs prior to joining are never resubmitted. `submitted`
counts explicit seat commands, including wait inputs. Look at the
recording for accepted moves and damage. A plan starting after the
last live combat input can submit zero commands.

To stop early, append `--until BOUNDARY` after the driver option and
before `--fast`. Use the same boundary for all peers to save a consistent
prefix. A guest can use an earlier limit to test departure. A host
stopping early closes the connection. A guest still waiting for commands
then reports an error. Inspect `end.finished` before checking rewards.

### Use a dedicated host

For a [placed expedition](bellback-world.md), pass the same world
checkpoint with `--save` on the entry and guest commands. The player
preserves the placement through the fight and the trip home.

Write the court entry for the [headless server](emberford-party.md#use-a-dedicated-server).
The server owns no player slot. Launch both guests after the server starts.

```sh
taktvale-bellback entry Entry.json
taktvale-party frontier serve 4260 2 Session --resume Entry.json
taktvale-bellback join 4260 0 Red.json --guide
taktvale-bellback join 4260 1 Blue.json --guide
```

Pass the same `--brief` or `--save` before the operation on each
Bellback command for a custom mission. The standalone kit does not
include the server executable. Use the `action` crate for the host.

### Check a window

After building the Windows player, run
`cargo test --locked --release --test party -- --ignored` from
`viewer/bellback`. This requires a desktop session and the D3D12 debug
layer. The hidden guest catches up before its first dodge, switches
to its script and compares the saved inputs with the host. To test
either window role manually from a harness, use `--smoke` in place
of `--guide` with a paced host. The hidden window draws at most six
480 × 270 frames at 30 fps. It continues processing the session until
completion or the requested limit.

### Local observations

The rules 1 four-process orders example reached boundary 1645 on
Windows x64 and Linux x64. The host received three receipts. Repeating
with a Linux dedicated host, three Linux guests and one Windows guest
running the P4 plan produced four receipts and zero fallback turns.
All three sessions saved the same bytes on all participants and hosts,
with one reward per member. The dedicated run used one physical computer
with local guest networking. This leaves physical LAN, relay, untrusted
peers and long-duration play untested.

A Windows guest waited about two minutes after requesting shutdown on
a cloned socket while the original socket was receiving its first turn.
The [Winsock timeout rules](https://learn.microsoft.com/en-us/windows/win32/winsock/sol-socket-socket-options)
recommend closing a socket after a blocking receive timeout. A window
guest now uses cancellable nonblocking reads, keeps partial messages and
backs off during lobby waits. The headless loop still uses blocking reads.
Check scheduling and power
on other machines before generalizing the polling intervals.

## Edit a scene

The version 1 document has a 16 KiB ceiling. Unknown keys are errors.

| Field | Domain |
| --- | --- |
| `size`, `fps` | 320–3840 × 180–2160, window cap 1–240. Default 1280 × 720 at 30 fps. The hunt runs at 60 inputs/s. |
| `samples`, `shadow_size` | 1 or 4 samples. Square solar map of 512, 1024 or 2048 texels per side. |
| `expedition` | Optional boolean. Set to true to [follow the entire journal](#photograph-the-whole-expedition). |
| `seat`, `indicators` | Focus traveler 0–3 and toggle markers. The recording drives all four. |
| `leaves`, `sparks` | 0–512 wind-blown leaves and 0–128 tapered sparks per accepted strike. Trail emitters use up to 36 sparks per fire or work effect and nine glints per pickup. Zero disables each respective detail. |
| `lighting` | Sun direction toward the light with positive Y and length 0.5–2. RGB sunlight, sky and ground 0–5, mist 0–1 and fog density 0–0.01. |
| `camera` | Aim at `court`, `guardian`, `player` or `pair`. Azimuth ±360°, elevation 0–85°, distance 1–40 m, focus height 0.25–7 m, vertical field of view 20–86°. Pair expands the radius with separation. |
| `fighter_motion` | Optional [fighter controls](#follow-a-fighter-through-a-hit) for attack and reaction strength. |
| `impact` | Optional [hitstop, mantle, plume and landing dust](#time-a-hit-and-a-landing) in the court. |
| `guardian_motion` | Optional [attack tracks](#animate-the-guardian) for `sweep`, `crash` and `ripple`. |
| `shots` | 1–16 entries. Unique lowercase IDs start with a letter and allow digits and hyphens up to 28 characters. Each has an event, signed boundary shift within ±3600 and a camera. |

`watch` plays from entry on the lake or departure on the trail. `watch FRAME` opens paused. The window uses the
same redraw pacer and fractional clock as Timber Crossing. A pause stops
continuous draws. Focus loss pauses by default. Preferences can keep
local time running at the usual frame limit or cap redraws at 15 FPS.
The clock resets on resize, suspension and focus changes. `smoke` is a six-frame hidden window check at 30 fps with
resize, a zero-size interval, reverse seek, a contact view and restoration.
Use a machine with the debug layer for `smoke` and `verify`.

## Articulation boundary

The original player already constructs a compact book of indexed rigid
parts and animates their joints. Sharing the CPU pose builder preserves
weapon placement, wind flex and event history. A separate native pass
expands each pose once for the depth and colour passes. CPU expansion
would write about 21.7 MiB for 568,716 vertices on every sample frame.
The example instead supplies 11,312 joint bytes and 18,016 tile bytes,
plus the separate effect geometry. The expansion still consumes device
space. Compare indexed vertex pulling or a smaller working set if the
compute write or vertex bandwidth limits a larger party.

The single direct queue binds the book, joints, tile lookup and vertex UAV
through [raw root descriptors](https://learn.microsoft.com/en-us/windows/win32/direct3d12/using-descriptors-directly-in-the-root-signature).
The CPU checks complete part ranges, absolute point indices, palette
selectors, every joint destination and every tile before dispatch.
One [dispatch group](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-id3d12graphicscommandlist-dispatch)
covers up to 128 consecutive vertices. Caps are 512 parts, 4096 joints,
65,535 tiles and 64 MiB each for the book and expanded stream. The queue
uses [buffer transitions and decay](https://learn.microsoft.com/en-us/windows/win32/direct3d12/using-resource-barriers-to-synchronize-resource-states-in-direct3d-12).
A slot cannot reuse its upload inputs until its fence retires. Keep replaced
output allocations alive across submissions. Window draws avoid per-frame
readback. Only the painted pipeline uses the lake court material response.

`verify FRAME` compares every field in a separate scalar evaluation with
device readback, then rebinds the exact readback as conventional geometry
and compares RGBA. On one RTX 4070 Ti, `verify flare` checked 568,716 vertices
at 1280 × 720 with four samples. Maximum absolute error was below 0.000001,
all 921,600 pixels matched and the debug layer reported no warnings.
Windows and Linux agreed on the serialized CPU inspection of this frame
with the pinned build. This checks a given recording and driver. It leaves
cross-device images, sustained frame pacing and a comparison with the
original court open. The game state and its digests never consume pixels,
GPU time or simulated wind.
