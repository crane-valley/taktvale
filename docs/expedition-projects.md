# Author a four-seat expedition

**Cinder Bend** is a playable example built on [Emberford](emberford.md).
Four travelers take separate routes up a valley, prepare a camp, meet
a guardian and bring a seal home. An agent can change the journey,
test it and show what happened with the same five files a person edits.

Build the [Bellback player](bellback-stage.md#make-a-take) or extract
the Windows kit and open [Cinder Bend](../viewer/examples/playkit/CINDER.md).
Linux supports the CPU commands. Only the Windows x64 client needs a GPU
for live play and photography. A project uses the existing four seats,
survival rules, terrain and encounter model.

To carry supplies and rewards between several missions, start with
[The Beacon Road](expedition-campaigns.md). It uses a separate mission
template for each destination.

## Rehearse and capture

Use a new directory name for every output. These examples put the player
on the command path. In the kit, use `..\taktvale-bellback.exe` from
the Cinder Bend folder.

```powershell
taktvale-bellback project new River
taktvale-bellback project check River
taktvale-bellback project build River First
taktvale-bellback project verify First
taktvale-bellback --project First inspect first-hit
```

`new` writes the five source files. `check` reads only those names,
compiles the cues against actual stage transitions, validates placement,
replays the guide and checks the goals. It produces one JSON report on
stdout. `build` also writes the source snapshot and the four files below.
`verify` recompiles the snapshot with the current tool and compares all
four files byte for byte.

| File | Use |
| --- | --- |
| `index.html` | Open the offline route map. Choose a traveler, scrub to a boundary or jump to a named shot. |
| `start.json` | Start the expedition at boundary zero with the guide already resolved. |
| `save.json` | Recover the result, including the world anchor, clocks and admitted inputs. |
| `report.json` | Read goals, issues, final HP, camp, cue intervals, shot status, state, trace and file digests. |

The map follows the four valley positions at each saved boundary.
They stay still while the fight uses its own court. Use `inspect` for
the actors and contacts in that interval. The two recordings use the
[placed save format](bellback-world.md). Keep world ticks as decimal
strings. Cinder Bend crosses the exact integer range of a JavaScript
number by its third step.

On Windows, try the built copy with these commands.

```powershell
taktvale-bellback --project First watch
taktvale-bellback --project First play MyRun.json
taktvale-bellback --project First album Album
taktvale-bellback --project First shot first-hit Strike.png
```

`--project` loads the five inputs and resolves the guide again. Use it
with a source or a snapshot. It supplies the scene, wind and expedition
together. To inspect a custom recording, use `--save MyRun.json --scene
First/scene.json --wind First/wind.json` instead. To start a local
party, give each player the same snapshot and use `--project First`
before [host or join](bellback-stage.md). A headless participant can
use `start.json` with the [party server](emberford-party.md).

## Give the agent one edit

Ask the agent to take red to the lookout after forging, keep the other
three routes and the existing deadline, and report the first hit and
delivery before and after the detour. Start from `River`. Set
`/routes/0` in `mission.json` to this array.

```json
["red-oak", "anvil", "lookout", "bridge", "hollow", "lantern"]
```

```powershell
taktvale-bellback project build River Detour
taktvale-bellback project verify Detour
taktvale-bellback --project Detour shot first-hit Detour.png
```

| Guide | Court entry | First hit | Delivery | Deadline margin |
| --- | ---: | ---: | ---: | ---: |
| Original | 853 | 917 | 1663 | 137 |
| Lookout detour | 891 | 955 | 1706 | 94 |

Check `take.boundaries`, `take.expedition_end` and `shots` in each
report. These are local boundaries. One input advances the expedition
from boundary *t* to *t + 1*. Named shots follow events across edits.
The final HP array follows seat order, starting with red at index zero.

## Edit contract

| Source | Contents |
| --- | --- |
| [project.json](../viewer/bellback/examples/cinder-bend/project.json) | Version 1, one-line title of 1 to 80 characters, [anchor and first tick](world-checkpoint.md), goals |
| [mission.json](../viewer/bellback/examples/cinder-bend/mission.json) | Terrain, named sites, obstacle layout, routes, recipes, weapons and encounter |
| [cues.json](../viewer/bellback/examples/cinder-bend/cues.json) | Input replacements relative to the encounter or return. A valid command can be ignored by the game while a hero is busy. |
| [scene.json](../viewer/bellback/examples/cinder-bend/scene.json) | Expedition camera, named shots, lighting, display cap and capture settings |
| [wind.json](../viewer/bellback/examples/cinder-bend/wind.json) | Wind and gust response used for presentation |

Use distinct shot IDs from the scene in `goals.shots`. An empty list
allows all shots to be skipped. At the end the party must have
delivered, the local boundary must be at most `goals.finish_by`, every
traveler must have at least `goals.min_hero_hp` HP left and every
required shot must be available. Shot availability checks event and
time, leaving framing and visibility for the reviewer.

| Exit | Interpretation for an agent |
| ---: | --- |
| 0 | Valid operation. Review the result on stdout. |
| 3 | Valid rehearsal with unmet goals. Read `issues` on stdout. A build still exports the full evidence. |
| 2 | Invalid operation, input or failed rebuild. Read the JSON error on stderr and fix the problem before using the output. |

On a fresh copy, changing `/boss/health` from 640 to 1000 still lets
the party win. Delivery at 1967 produces `{"code":"late","by":167}`.
Other issues include `no_delivery`, `low_hp` and `missed_shot`. Invalid
route names and conflicting cues have a `problem.file` and a
`problem.pointer` where available. A typo in the second stop of the
third route points to `/routes/2/1`.

A build uses a fresh directory, writes the report last and reads the
result back. An interruption can leave partial files. Keep the inputs
and retry in a new directory. The input and output byte counts and
SHA-256 digests refer to the exact files. Reformatting an input
changes its receipt. Rebuild comparisons assume the same tool version.
They check reproducibility. They cannot establish who made a project
or whether an unknown HTML file is safe. Use a trusted player to
rebuild unfamiliar JSON into a new directory before opening the map.

## Apply a weapon edit

Use `taktvale-bellback project weapon DIR RESULT OUT` with an editable
project, the result directory from [the strike tool](../tools/strikes/README.md)
and a new output directory. A successful transfer produces a full
project build. Keep the original folder to undo the change.

```powershell
taktvale-bellback project build River Run
taktvale-strike edge heavy Limits Run/save.json
taktvale-strike bake Limits/outside Lower
taktvale-bellback project weapon River Lower NewRoute
taktvale-bellback project verify NewRoute
```

`Lower/after.json` answers what changed with the four recorded input
lanes held fixed. It stops at the earlier of the recorded end or the
edited mission's terminal boundary. `NewRoute/save.json` shows how
the party responds with fresh decisions. This second run recompiles
the original cues at the new encounter and return times. A goal
failure still writes the diagnostic project and returns 3. An invalid
cue or a stale study returns 2.

Only the verified `before.json` and `after.json` in the strike result
supply the edit. The first must match the current compiled recording.
The second must preserve its placement and input prefix and change a
single weapon path. Its replay must reach the end of the supplied
inputs or finish the mission. An unchanged path, a second weapon edit
or a different mission is rejected. Work from a new guide after
each transfer.

The tool patches the changed numbers in `mission.json` when the sample
count is unchanged. A change in length replaces the selected array.
The other four files stay byte-identical. Only the command's stdout
adds `weapon.pointer`, `weapon.source_trace` and `weapon.fixed_inputs`
to the new guide's report. Keep that receipt alongside the fixed-input
comparison. The exported project can be verified on its own. Try the
[worked repair](../viewer/examples/playkit/WORKSHOP.md#change-the-route-outcome-with-a-single-blade-sample)
to see both outcomes for a hit at boundary 917.
