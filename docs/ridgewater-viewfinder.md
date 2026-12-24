# Ridgewater viewfinder

Take three photographs of one hart along the river. Choose a moment, change
the angle and decide which shots to keep. Play uses the observations already
delivered to a single traveler. The traveler and the herd follow the recorded
journey. The shutter has no effect on their positions or actions.

For timing and a read-only check of the opening or resumed view, use the
[startup probe](stage-startup.md).

## First trip

Extract the [field kit](ridgewater-kit.md) and run **Play.cmd** on Windows
x64 with D3D12. Press Space when the hart is resting. Press F to find the next
change in its motion, then photograph the walk. Wait for flight by pressing F
again. Adjust the lens before taking the last photo. Enter prints the three
clean photos to a new album and the launcher checks it before opening it.
Escape leaves a journal you can resume.

| Control | Action |
| --- | --- |
| Left, Right | Move one recorded observation back or forward. |
| Home, End | Jump to the first or last observation. |
| F | Find a later observation of the same subject in a different motion. |
| Tab, B | Cycle forward or back through nearby subjects in distance and ID order. |
| T | Find the subject of the first kept shot or one specified in the brief. |
| A, D | Orbit around the subject in ten-degree steps. |
| W, S | Raise or lower the eye by 32 cm. |
| Q, E or wheel | Widen or narrow the vertical field of view by three degrees. |
| C or right click | Reset the lens for this subject. |
| Space or left click | Try to keep this view. |
| Backspace | Remove the last kept shot and return to its camera. |
| R | Start the assignment again while retaining the input log. |
| H | Show or hide the controls. |
| Enter | Print a completed album and exit. |
| Escape | Dismiss help or save the journal and exit. |

The left card shows your next task. The right card shows the selected actor,
its distance from the traveler and the current lens. Diamonds on the timeline
mark kept shots. You can revisit any view. A new shot must follow the last
one by at least the gap in the brief. If an earlier choice leaves no time for
the last shot, undo it and take it earlier.

A lens follows its subject between observations. The camera resets if the
terrain invalidates the eye or the subject leaves the nearby set. The
[assignment rules](ridgewater-kit.md#give-an-agent-a-brief) check the animal,
distance, motion, timing and projected body center. Inspect the actual shot for
branches or other animals blocking the view. A valid brief can be impossible
on a particular route. Use `compose` to check for a solution.

## Reproduce a player's choices

From the extracted folder, use PowerShell 7 and fresh output paths.

```powershell
$Camera = '.\taktvale-ridgewater.exe'
& $Camera practice dusk.rwv three-moments.json field-trip.json Journal
& $Camera check Journal/route.rwv Journal/camera.json Journal/brief.json
& $Camera preview Journal/route.rwv Journal/brief.json Journal/inputs.json Finder.png
& $Camera play Journal/route.rwv Journal/brief.json Retry --resume Journal/inputs.json
```

The [twelve inputs](../viewer/ridgewater/examples/field-trip.json) try a
second photo too early, reach the last shot, undo it and choose a wider view.
Expect five attempts, three kept shots at ticks 0, 6 and 84, and a final
vertical field of view of 42 degrees. Try removing the last `"shutter"` from
a copy of the inputs to resume before taking that shot.

`practice` also runs without graphics on Linux. It prints a JSON report and
can omit the last argument to avoid creating files. `preview` captures the
finder with guides on Windows. The [camera](ridgewater-camera.md) can print
a partial selection with `photo`. Only a complete assignment can be printed
directly from play.

Input files use version 1 with a `steps` array. Pass up to 2,048 commands
in 128 KiB of UTF-8 JSON. The limit includes resumed commands. Run
`--help` for the list. In addition to the controls, use `{"seek":84}` to
select an exact observed tick and `{"subject":2148008960}` to select a
nearby actor. Missing observations and invalid selections fail. A missed
shutter is a valid action with its reason in `attempts`.

Each new journal contains the full `route.rwv`, original `brief.json`,
`inputs.json` and `session.json`. At least one kept shot adds `camera.json`.
A printed journal has an `Album` subdirectory. Keep these paths private if
the party's routes should stay private. The saved inputs bind the confirmed
view history and the exact assignment bytes. Replaying restores choices,
including misses and lens edits. Window focus, help and timing are local.
Retain the journal if printing fails. A directory without `session.json` may
be incomplete.

## Check the display path

```powershell
& $Camera play dusk.rwv three-moments.json Smoke --smoke field-trip.json
& $Camera audit Smoke/Album three-moments.json
& $Camera compare Smoke/Album Retry/Album
```

For the comparison, press Enter in the preceding complete retry without
changing the lens. The hidden test presents one initial frame and one per
action with D3D12 validation. It accepts up to 48 additional actions and
prints a complete assignment automatically. The launcher accepts the same
test through `TAKTVALE_FINDER_SMOKE=1`. Set `TAKTVALE_NO_OPEN=1` as well
to skip the album window and pauses. Use a desktop session for presentation.
A hidden run does not exercise physical keys, mouse input or focus changes.

The finder draws on demand at 1280 × 720 with four samples and a 2048-square
sun shadow. It spaces active updates at least 34 ms apart and waits when
idle or unfocused. District changes rebuild the local mesh on the CPU and
[replace its GPU buffer](native-stage.md#valley-photographs) on the same
queue. This discrete camera can pause during a crossing. The `wall_us`
report gives wall time for the window loop, initialization and draw calls
inside that loop, and return from its final wait callback when available.
It excludes the later journal and album writes. Draw time can include
submission waits. Use the album's individual GPU measurements for rendering
costs.
