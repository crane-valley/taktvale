# Edit and replay a captured look

A look stores the editable sources for lighting, wind, particles and
vegetation. The client can read them from a stand-alone directory,
a new [expedition report](emberford-player.md), an expedition clip or
a [wildlife album](ridgewater-trail.md). This lets an agent work from a
specific picture without reconstructing the original command line.
The client also saves these sources with tree and ground cover studies.

[Fir Creek](fir-creek.md) adds a separate `scene.json` to its captures.
Use `creek retake` with the same forest pack. Its authored and scattered
models use the forest scene's own settings. The shared wind, effects,
lighting and quality settings are editable through `look`.

## Change just one effect

Use a terminal with `taktvale-3d` on the path. Choose fresh output
directories under a trusted local parent. The inspection and editing
commands run without a GPU. Taking pictures requires a Vulkan device.
None of these commands opens a window.

```sh
taktvale-3d --light dusk --wind gale --boulder slate look export valley
taktvale-3d --look valley frontier --slot 1 clip 959 11 1 contact first
taktvale-3d --look first look set /effects/emitters/impact/gain 0.05 dim
taktvale-3d --look first look diff dim
taktvale-3d --look dim look retake first second
taktvale-3d --look dim look set /effects/emitters/impact/gain 3.7 undo
taktvale-3d --look undo look retake first restored
taktvale-3d look retake first repeat
```

Open `REPORT.md` in each output and compare `frame-0009.png`. For an
agent, read `retake.json`. It contains the field changes, original and
new pixel digests, changed frame count, mean absolute RGB differences
and the share of pixels with a channel change greater than 24 levels.
Check the recorded adapter, shader, character assets and executable
where available. Environmental changes can also affect the image.
A retake measures a change. The existing `frontier compare` and
`wilds compare` still require matching settings and check their own
tolerances. Use `frontier clip-check` to verify a clip.

A retake reuses the saved inputs, slot, cameras, boundaries and
cadence. It checks the source evidence before rendering and validates
the resulting frames against the original camera and replay data.
An intentional change to the mission, camera plan, HUD or guides
belongs in a new recording or storyboard. A clip or wildlife album
always saves `hud` as false. For interactive play turn it back on.

```sh
taktvale-3d --look second look set /look/hud true playable
taktvale-3d --look playable frontier play
taktvale-3d --look playable --light day wilds demo
```

## Source files

| File | Example path | Meaning |
| --- | --- | --- |
| `look.json` | `/look/quality` | Lighting, quality, HUD and selection of the optional rock |
| [wind.json](wind.md) | `/wind/velocity_xz/0` | Background flow, gusts and attack gain |
| [effects.json](particles.md) | `/effects/emitters/cinders/rate_hz` | Named emitters for the hearth, smoke and combat |
| [trees.json](trees.md) | `/trees/fir/growth` | Growth rules, colours and cuts by branch address |
| [cover.json](ground-cover.md) | `/cover/moss/mesh_per_m2` | Terrain and mesh density, size, wind and slope masks |
| [boulder.obj](ground-cover.md) | `/boulder.obj` in diffs | Optional geometry for authored rocks in Emberford |

Use `look profile` to print the selected lighting source and
`--look DIR look validate` to check all five recipes, the model budget
and optional OBJ. The result shows effective settings. The source
keeps `auto` for choices that depend on the tier. Zero for
`bounces` or `gi_levels` means automatic selection. Use `gi` set to
`"off"` to disable indirect light. All fields of `look.json` are required.

Use `look set /FILE/FIELD VALUE NEW_DIR` for an existing field, array
or element. Paths use JSON Pointer syntax, starting with a file stem.
Use one JSON value for the replacement. For example, in a shell with
single-quoted strings use `look set /look/light '"night"' evening`.
In a text editor edit a copy of the sources, then validate the directory
and inspect a diff. Object fields print in stable order. Generated
outputs use UTF-8 and LF. Keep only the editable settings and desired
inputs under version control. Store image evidence separately.

Place `--look DIR` before other presentation flags. Later explicit flags
override the loaded values for that invocation. For example, add
`--wind calm` or `--effects off` before a study. Use `--boulder FILE`
and export a new look to replace a rock. Set `/look/boulder` to
`false` to export without it. An enabled rock always reads the local
`boulder.obj`. The source cannot name a path or a command.

Use `look retake SOURCE NEW_DIR` to read the original settings, or put
`--look DIR` first to photograph the same inputs with another look.
Retakes accept expedition reports, clips and wildlife albums with
`look.json`. To repeat a tree or ground cover study, run its study
command with `--look SOURCE`. Older reports can still be checked
with their original comparison commands. A look contains no game
rules, character meshes, compiled shaders, credentials or server state.

## Local checks

The release client ran on Windows x64 with a discrete Vulkan adapter
and Linux x64 with software Vulkan. In a Windows run the following
four edits each changed one source field. All 29 original frames
matched their unedited retakes. Undo restored every digest and every
field in all four cases.

| Input | Changed field | Frames changed |
| --- | --- | ---: |
| Hearth clip, slot 2 | Cinder rate from 27 to 77 | 5 of 5 |
| Strike clip, slot 1 | Impact gain from 3.7 to 0.05 | 6 of 11 |
| Expedition report, slot 3 | Fir growth from 1 to 0.57 | 8 of 8 |
| Wildlife album | Wind X from −7.4 to 4.25 | 5 of 5 |

The strike images at boundaries 959 through 963 matched. The first
changed image was boundary 964. Changing or omitting a source, the
camera or a frame in separate clip copies failed before the output
directory was created. Earlier tree-profile reports still compared
successfully on the same adapter with the new checker.
