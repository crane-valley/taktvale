# Taktvale Studio

Inspect and edit a traversal course in the native 3D client. Start with
[Lotus Crossing](lotus-crossing.md) or [Lantern Tor](lantern-player.md).
The player, editor and offline route report use the same Rust movement
rules. A camera, sky or lamp edit can change the picture while keeping
the entire movement history identical. A stone changes collision, and
moving a crane can change which pickups the traveller collects.

Open **Open-Lotus-Studio** from the [play kit](play-kit.md), or run
`taktvale-3d studio launch lotus`. The window title shows the new workspace.
Look under `%LOCALAPPDATA%\Taktvale\Studio` on Windows and
`$XDG_STATE_HOME/Taktvale/Studio` on Linux, with `~/.local/state` as the
Linux default. To control where the project is stored, run the following
from the extracted kit or a folder with the client on the executable path.

```sh
taktvale-3d studio new lotus bridge.json
taktvale-3d studio open bridge.json work
```

Use a new file or directory in a trusted local folder for each output.
Prepend `--mesh terrain/lotus.tvm --cache-mib 24` before `studio` in a
detailed kit to include the streamed garden. The launcher does this for
you. An archive and its garden must match. The editor needs the player's
Vulkan driver, an X11 session on Linux and locally installed fonts. It
tries Segoe UI and Consolas or Arial on Windows, DejaVu or Liberation 2
on Linux. Rendering to files needs the fonts and driver. Inspection,
editing, previewing data and exporting need neither.

## Walk through an edit

1. In **Route**, choose the third leg. The playhead moves to input 278.
   Turn off **Jump at start**. A red mark appears at input 309 when
   the traveller returns to spawn. The last crane goes missing from
   the route total. Drag the ruler to see the missed jump. Undo it.
2. Select **Props** and press **+**. Drag the X value or click to
   type in metres. Press Enter to commit, Escape to cancel. Cycle the
   type to try a warm light, a cool one or a solid step. Save before
   asking an agent to change the same project.
3. Select **Cameras**. Drag the scene to orbit, right drag to pan and
   turn the wheel to zoom. Edit eye and target separately. Changing
   an anchor keeps that point in place at the current input. Try
   **Depth** and **Contact** to inspect the frame. Return to **Lit**.
4. Press **Capture**. Use the `project.json` from that directory with
   `studio play PROJECT` to walk the course or press P in the player to
   replay its inputs from spawn. The player uses its own interactive
   camera. Studio starts at the project's saved input and lens.

| Action | Controls |
| --- | --- |
| Preview | Space toggles playback. Left and Right step. Home and End jump to the ends. |
| Inspect | C cycles cameras. F1–F3 select colour, depth and contact. F5 cycles the sky. |
| Place | G toggles markers. Select and drag a visible marker in XZ. Set Y in the inspector. |
| Change | Insert adds, Ctrl+D duplicates and Delete removes. Scroll the outliner for longer lists. |
| History | Ctrl+Z undoes. Ctrl+Y or Ctrl+Shift+Z redoes. A drag counts as one edit. |
| Files | Ctrl+S saves. F12 captures the workspace and its clean view. Ctrl+I opens a proposed edit. |

The history keeps up to 64 local edits. Seeking, selecting an existing
camera and playing change the saved view and revision without adding
an undo entry. A second close request within four seconds discards
unsaved changes. The initial export and explicit saves remain on disk.
Each save and capture uses a new numbered directory. A failed write
can leave a partial output. Use only a completed export.

## Work with a coding agent

The agent can inspect a saved project, try edits in memory and send a
proposal back to the window. There is no background listener. Each patch
needs the exact `revision` from `inspect`, including the selected camera
and playhead. Start with `work/initial/project.json` or the latest
`save-NNNN/project.json`. Write an ordinary UTF-8 file named
`work/inbox.json` with the following shape, replacing the base string.

```json
{
  "version": 1,
  "base": "revision from inspect",
  "edits": [
    { "op": "light", "light": "night" },
    { "op": "prop", "prop": { "id": 1, "kind": "rose", "at": [6144, 7424, 7808] } },
    { "op": "leg", "index": 2, "leg": { "ticks": 43, "x": 1, "z": 0, "jump": false } },
    { "op": "seek", "tick": 309 }
  ]
}
```

```sh
taktvale-3d studio schema
taktvale-3d studio inspect work/initial/project.json
taktvale-3d studio preview work/initial/project.json work/inbox.json
taktvale-3d studio apply work/initial/project.json work/inbox.json edited.json
taktvale-3d studio export edited.json revised
taktvale room3 run < revised/room.json
```

For this deliberate missed jump, `room3 run` returns exit code 3 and
`complete: false`. Compare its `trajectory` to the Studio report.

`preview` returns zero-based field paths, old and new values and the
resulting report without creating a file. A missing value is null.
`apply` writes a new project only after checking the entire proposal.
For an interactive review choose **Review edit**. The game image,
timeline and field list show the proposed result. Scroll for more
changes. Accept with Enter or discard with Escape. Until then the
editor blocks other edits and saves. Accepting preserves the whole
proposal as one undo step. The editor uses the bytes reviewed, even
if the inbox later changes. Save the result to publish a new base.

### Project format 1

Use `studio new tor` or `studio new lotus` with a new file for complete
examples. All objects have fixed fields. The editor accepts at most
128 KiB per JSON input and 1 to 64 operations in a patch. Names and
IDs identify items to insert or replace. A remove operation must find
an existing item. The final state must include an active camera, a
valid playhead and a route that passes the [room checks](lantern-tor.md).
An incomplete pickup goal is a valid edit.

| Operation | Payload |
| --- | --- |
| `seek` | `tick` is the zero-based input just applied. The actor pose and events include that input. |
| `light` | `light` is `day`, `dusk` or `night`. |
| `activate`, `remove_camera` | `name` matches a camera. |
| `camera` | `shot` follows the [camera format](cameras.md). Choose `origin`, `focus` or `traveller` for either anchor. |
| `prop`, `remove_prop` | `prop` has an ID from 1 to 255, `at` and a `kind` of `amber`, `jade`, `rose` or `stone`. Remove by `id`. |
| `beacon`, `remove_beacon` | `beacon` has an ID from 1 to 16 and `at`. Remove by `id`. |
| `leg` | `index` starts at zero. `leg` has a positive duration in ticks, X and Z in −1 through 1 and a jump flag for the first input. |
| `route` | `legs` replaces the entire route. Use 1 through 128 legs and up to 3,600 inputs. |

Positions in `at` use 4,096 integer units per metre with Y up. Each
coordinate must be within 96 m of zero. A lamp uses its base and a
stone its top centre. Each stone adds a 2 × 0.5 × 2 m solid with ID
1,000 plus the prop ID. Use up to 32 props and up to 16 lamps and
cranes combined. A camera uses metres. All 1 to 8 cameras must be
usable along the route. The editor view stays at 1280 × 720. Exported
plans retain their independent height and diagnostic settings.

## Check a result

```sh
taktvale-3d studio render edited.json first
taktvale-3d studio render edited.json again
taktvale-3d studio compare first again
taktvale-3d studio exercise lotus exercise-log
```

The export contains `project.json`, `room.json`, `cameras.json` and
`report.json`. Use the project to retain lamps and the authored garden.
The room contains gameplay data alone. The report includes the layout,
full trajectory digest, completion, jumps, pickups, returns and selected
frame. A render adds the 1600 × 960 editor view in `studio.png`, the
1280 × 720 game view in `view.png` and provenance in `render.json`.
The viewport is the game's render target sampled in the UI pass.
The native window redraws on demand, during playback and while
streamed pages are pending.

Strict comparison requires the same executable, adapter and identical
pixels for both images. With `studio compare --portable DIR DIR`, verify
both image digests locally and compare only the game views using the
[portable thresholds](lantern-player.md#capture-acceptance-criteria).
Font rendering and local UI state can differ. Use the same archive,
cache budget, detail threshold, project, display mode and lighting.
A digest detects mismatches within a capture. Trust the capture source
separately.

`exercise` opens a hidden window and drives the same hit zones and input
handlers. It previews, discards, accepts and undoes a proposed change,
checks a stale retry, orbits the camera, types a lens value, moves a
lamp and crane, removes the first jump, captures the return, restores
the jump and reloads a save. Its extra `review-test` export records
the preview for this isolated exercise. `studio smoke PROJECT` runs the
standalone player for nine presentations.

This first editor covers two existing traversal environments. The
terrain and character sources stay in their own import pipelines.
The local CLI assumes a trusted caller with access to the specified
paths. Studio file operations are separate from the read-only MCP
surface and do not grant a model access to the filesystem.
