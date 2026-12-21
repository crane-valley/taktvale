# Taktvale play kit for developers

Start with **Watch-Bellback** for a four-person fight or
**Build-Alder-Reach** to take over a lantern-lit village. **Explore-Lantern-Tor**
opens a traversal course. **Cross-Lotus-Bridge** opens a garden with a
stepped bridge, two jumps and four folded birds. **Open-Lotus-Studio**
lets you edit the course, scrub its timeline and review a proposed change. Use **Play-Bellback** to join the fight
and **Watch-Harvest-Fair** to see how four builders raise the village.

On Windows extract the whole ZIP, then run a `.cmd` launcher. On
Linux extract the tar archive and run a `.sh` launcher from an X11
session. The player needs a Vulkan driver. Try the commands below
from the extracted Taktvale directory. In PowerShell use
`.\taktvale-3d.exe` for `./taktvale-3d` and adapt the other names
the same way. The binaries are unsigned local development builds.

## Controls

Use WASD to move, right drag to turn, the wheel to zoom and Esc to exit.
F5 changes time of day. F6, F7, F8 and F9 inspect indirect light,
postprocessing, bounce count and lighting grids where available.
F10 shows the geometry reflected in metal and water, disables dynamic
reflections and returns to the composite on consecutive presses with
full quality.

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

If the kit contains `terrain`, the launchers use a 24 MiB terrain
detail cache. To reduce GPU work, leave out the archive and run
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

Open **Open-Lotus-Studio**. The window title shows your new workspace.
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
./taktvale-3d studio open scenes/tor.studio.json ../workspace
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
