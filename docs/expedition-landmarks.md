# Lanterns at Low Tide

Four travelers follow the river inland. Bring the seal back to camp,
then spend some of the supplies on a passage through the cedars or the
slate channel. The cedar route offers a shortcut. The basin replenishes
supplies before the last guardian.

Light a fire to relight a beacon. Forge equipment to put the sails in
motion. [Inspect the change or film a signal](expedition-signals.md)
on the saved route, including from a fresh start of the player.

The [campaign](../viewer/bellback/examples/low-tide/campaign.json) is
a playable five-chapter project. The [scene](../viewer/bellback/examples/low-tide/scene.json)
gives the maps their landmarks, colors, moving details, lighting and
camera shots. Edit either file with a text editor or a coding agent.

## Try a draft

In a current campaign kit, run `taktvale-bellback road new MyRiver`,
then `taktvale-bellback --campaign MyRiver --route wharf inspect first-flame`.
The [draft workflow](campaign-drafts.md) reads edits to either JSON
source on each invocation.

## Make a copy and play

Use the [campaign kit builder](campaign-kits.md) on Windows x64. From a
prepared source tree, set up the
[artifact launcher](artifact-retention.md#project-commands) at the repository root.

```powershell
$sample = 'viewer/bellback/examples/low-tide'
& $Artifacts project $Scratch . playkit bellback --campaign "$sample/campaign.json" --scene "$sample/scene.json"
```

Extract the verified ZIP under `dist` in the reported folder. Run `Taktvale/Start.cmd`.
At camp, use the left and right arrows to choose an available chapter.
Enter takes a seat and starts paused. G hands all four seats to the guide. See the
[player controls](../viewer/examples/playkit/CAMPAIGN.md).
The scene requests 1280 × 720 at a 30 fps display limit. The simulation
still advances at 60 ticks per second.

## Rehearse, inspect and capture

The following commands run inside the extracted `Taktvale` directory.
Use new output names on each run. The guide controls all four travelers
during practice. Stop at the beginning of the cedar chapter and finish
by taking the shortcut.

```powershell
.\taktvale-party.exe campaign check Campaign
.\taktvale-bellback.exe road practice Campaign wharf,cedars Cut --stop 60 --scene trail.json
.\taktvale-bellback.exe road practice Campaign cedars,lighthouse Home --resume Cut --scene trail.json
.\taktvale-bellback.exe --save Cut/active.json --scene trail.json inspect mill
.\taktvale-bellback.exe --save Cut/active.json --scene trail.json shot mill Mill.png
.\taktvale-bellback.exe road preview Campaign Menu.png --scene trail.json
```

The other complete routes are `wharf,cedars,basin,lighthouse` and
`wharf,slate,basin,lighthouse`. Use `--save` on a finished attempt
with `inspect first-hit` or `shot last-stand Fight.png` for combat.
A shot with a named event needs a recording that reached it.
The five departure views are `trailhead` for wharf, `mill` for cedars,
`quarry` for slate, `basin` for basin and `last-light` for lighthouse.
They target the departure boundary even in a longer save.
`road preview` frames the supply camp with its menu. Only the PNG
commands in the example need a D3D12 device.

To test the camera before rendering, run
`taktvale-bellback --save Cut/active.json --scene trail.json sight mill all`.
The [sightline guide](expedition-sightlines.md) covers obstructions and
how to apply a suggested camera from JSON.

## Restyle a crossing

In a copy of `trail.json`, change the paint of `cedar-mill` to
`indigo` and rotate its sails toward the camera with
`yaw_degrees` set to 66. Reuse the same save and shot. Compare the
`state`, `trace`, `boundary`, `camera` and `expedition.landmarks`
fields. Use a new PNG to check visibility and contrast.

A scene may specify up to 16 landmarks in expedition mode.

```json
{
  "id": "cedar-ferry",
  "land_seed": 82433,
  "at": [-10, 15],
  "form": "windmill",
  "yaw_degrees": 82,
  "paint": "indigo"
}
```

- Use a unique ID of 1–28 characters, beginning with a lowercase ASCII
  letter and continuing with lowercase letters, digits or hyphens.
- Match the mission's `land.seed` and the exact XZ cell of one
  `boulder` in `land.props`. Each seed and cell pair can appear once.
  The visible district includes the bounds of the party spawns and
  sites plus 32 m on each side. A full campaign load checks that
  every seed exists and every matching mission has the anchor. A
  single save activates only its own seed.
- Use `lighthouse` or `windmill`. The entrance faces +Z at zero degrees.
  Positive yaw turns toward +X. The accepted range is −360 to 360.
  The paint options are `vermilion` (default), `jade`, `indigo` and `ochre`.
- The existing rock supplies the ground footprint. Only the camera adds
  clearance for the tower and the swept area of the sails. The flag
  follows the shared wind field. A working mill turns once per 552 local ticks at full speed.
  A scene edit can change the camera near a tower. Moving the underlying
  rock changes the game and requires a new journey.

`inspect` returns the base and focal point in meters relative to the den,
signed shore clearance in centimeters, and projected coordinates for
base, focus and top. The upper left is (0, 0). A null projection is
outside the depth range. Values outside [0, 1] are beyond a screen edge.
A point can be in frame and still hidden by foliage, another structure
or the menu. Verify the captured image before presenting it.

To change a route, encounter or supply rule, edit the
[campaign source](campaign-authoring.md) and check every path before
producing a fresh kit. No landmark data is added to a save, the
authority simulation or the network protocol.
