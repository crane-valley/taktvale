# Bellback collapse and Warden recovery

[Stage a fight](bellback-stage.md#make-a-take) to see Bellback's head
strike the court, its six legs spread and the bell rock on its mount.
Watch a Warden brace on one arm, draw the knees in and regain footing
from the actual fallen pose. Both sequences run from recorded inputs.
The host still decides the damage, the return position and the first
input after recovery.

## Reproduce both sequences

Put `taktvale-bellback` on the path. Run the following from
[examples/knockdown](../viewer/bellback/examples/knockdown). Leave each
output directory absent. Start with the built-in fight and dusk scene
for the [collapse shot](../viewer/bellback/examples/knockdown/collapse.json).

```sh
taktvale-bellback inspect collapse
taktvale-bellback clip-plan collapse.json
taktvale-bellback clip collapse.json Collapse
taktvale-bellback clip-check Collapse
```

Use the [alternate brief](../viewer/bellback/examples/knockdown/brief.json)
and its matching scene for a damaging ripple and a recorded recovery.

```sh
taktvale-bellback --brief brief.json --scene scene.json inspect landing
taktvale-bellback --brief brief.json --scene scene.json inspect rise
taktvale-bellback --brief brief.json --scene scene.json clip-plan rise.json
taktvale-bellback --brief brief.json --scene scene.json clip rise.json Rise
taktvale-bellback clip-check Rise
taktvale-bellback --brief brief.json --scene scene.json clip fall.json Fall
taktvale-bellback --brief brief.json --scene scene.json --wind calm clip mantle.json Still
taktvale-bellback --brief brief.json --scene scene.json --wind gale clip mantle.json Gust
```

`inspect`, `clip-plan` and `clip-check` run without a GPU. Open the clip's
`index.html` to step through Windows captures. With the graphics debug
layer, try `verify collapse` or replace `inspect rise` above with
`verify rise`. The check compares GPU and CPU vertices, reports
`soft_floor_vertices` and redraws the readback to check the pixels.

| Recording | Boundary | What to check |
| --- | --- | --- |
| Built-in | 1257–1258 | The last live pose gives way to 21 moving bodies. |
| Built-in | 1264, 1269 | Head and belly reach the court at separate times. |
| Built-in | 1357 | The feet spread out and the bell settles. |
| Knockdown | 930 | Compare the same hem in Still and Gust. Use `--wind combat` for local attack wind alone. |
| Knockdown | 1006–1007 | P1 falls with a sabre in the right hand. |
| Knockdown | 1052, 1060 | Inspect the floor from `landing` and `reverse`. |
| Knockdown | 1102–1169 | P1 rolls, braces, draws in the knees and pushes up. |
| Knockdown | 1170–1246 | The feet alternate on the short return to the starting mark. |
| Knockdown | 1247 | The host emits `stood` and accepts live input. |

Collapse and [Rise](../viewer/bellback/examples/knockdown/rise.json) span
126 and 178 frames respectively at 60 fps. [Fall](../viewer/bellback/examples/knockdown/fall.json)
covers the entire knockdown and return in 166 frames at 30 fps. The
[mantle study](../viewer/bellback/examples/knockdown/mantle.json)
spans 149 frames at 60 fps.

## Edit a scene

The [dusk scene](../viewer/bellback/examples/dusk.json) and the
[knockdown study](../viewer/bellback/examples/knockdown/scene.json) enable
the following object. Add it to a trail scene to use the same behavior
when a journey enters combat.

```json
{
  "dynamics": {
    "impulse_percent": 100,
    "wind_percent": 100
  }
}
```

Both integers range from 0 to 200. Impulse scales the extra kick on
release. At zero the limbs still inherit their animation velocities and
fall under gravity. Wind scales the mantle's response to the shared field.
At zero it still trails turns and contacts the body. Remove `dynamics` to
restore the authored pose and the optional `impact.mantle_percent` spring.
With dynamics enabled that spring reads as zero in `impact_motion`. Hit
holds, plume motion and dust stay available. The solver follows the held
weapon sample while the field, joint steps and combat clock keep advancing.

Watch `inspect` under `dynamics.actors` for zero-based slots, down ticks,
hips, head and hem in court metres, the mantle rotation vector in degrees,
the largest active joint gap in millimetres, the lowest free collider
point in metres and the final substep's contact count. The contact count
includes self contact and support within a 0.5 mm tolerance. Use `zones`
or `checks` for the actual combat decisions. Replay the same inputs with
the object removed to compare `state`, `trace` and the saved journal.

A recovering actor also reports a local tick, a ground focus in metres
and a phase in `recovery`. With no return in progress this field is null.
After defeat, `dynamics.guardian` reports the three upper body positions,
bell rotation relative to the shell, six foot positions, contacts,
separation and floor clearance. `touchdown_ticks` counts physics updates
starting at one on the lethal boundary. Its head and shell entries stay
null until the corresponding body reaches the court.

## Handing off the guardian

The [fall asset](../viewer/bellback/examples/bellback-fall.physics.json)
has 21 rigid bodies, 48 sphere or capsule shapes and 20 joints. Each leg
has three links. The head, shell and bell move independently. Jaw, horns,
cheek tassels, tail and banners keep their local mounts. Preserve the
rendered axes, including mirrored and stretched parts, when moving a
mount. The live [combat shapes](../action/src/hunt/bellback.physics.json)
remain the sole movement and damage definition.

The player retains two compact samples of the animated guardian, including
hit holds and authored motion. At defeat, [the binding](../viewer/bellback/src/battle/physics/guardian.rs)
places the joint pivot midway between each pair of animated anchors.
The captured relative orientation sets the zero of each joint's rotation
limits. Linear and angular velocities inherited from animation are capped
at 3.5 m/s and 3 rad/s before applying the lethal contact impulse. A damped
torsion spring reacts on both the shell and bell.

Standing travelers remain at the host's final positions. Their movement
capsules block the fall. Limit the correction for an initial overlap to
0.6 m/s per contact across the solver sweeps. The moving guardian in turn
blocks loose limbs and cloth. Only first contact with the floor triggers
impact dust for the head and shell, subject to the scene's dust setting.

## Getting up from a fall

The [Warden asset](../viewer/bellback/examples/warden.physics.json) has
12 bodies, 20 shapes and 11 joints. A freely rotating wrist joint keeps
the sabre with the hand. In the last 144 ticks of the host's 240-tick
down interval, [the recovery](../viewer/bellback/src/battle/physics/rise.rs)
samples the settled pose. Chest orientation and head offset choose the
roll or brace and the support side. Two-link solves guide palms and boots.
Each limb carries the previous bend direction into the new reach plane
and unwinds gradually. The sword moves clear of the bent knee before
the Warden returns to guard. The mantle keeps simulating.

For a return up to 3.6 m long with more than 2.8 m of horizontal clearance
from the guardian's centre at handoff, the Warden can step back to the
start. The colour camera follows the visual return. Longer or obstructed
returns rise in place and keep the host's relocation on the stand tick.
The straight segment check is a staging heuristic. It does not search for
a path around moving obstacles. Victory cancels any pending stand and
releases a partial recovery. No animation can delay the first live input.

## Runtime boundary

* One accepted tick advances the [Rust solver](../viewer/src/dynamics/mod.rs)
  by three 1/180 s substeps. Each pass projects parent-local rotation
  vector bounds, solves the coupled anchor axes and checks contacts in
  stable order for six sweeps. Resolve velocity, restitution and friction
  after projection. Angular bounds use the shortest rotation vector,
  in degrees per component in the asset. They are approximate under load.
* The rigid pass uses the court plane, self contact, joint collision
  exclusions and the guardian's current compound shapes.
  The mantle pass treats the wearer as kinematic. Wind cannot move a
  downed body through the cloak. The cloth channel uses a hinged hem
  capsule, a spring while standing and weighted vertex displacement.
  One volume supplies the render and the solver at the same tick.
  The soft floor folds the mantle and selected downed garments and
  tassels over the last 4 cm. The raised mantle trim stays separate.
* Body calculations use local double precision. Subtract the integer
  origin from posed obstacle endpoints in widened arithmetic before
  converting to metres. A placed expedition uses the same court frame,
  including when the world clock exceeds exact floating-point ticks.
* Rendering samples the last complete tick. A backward seek, a restored
  checkpoint or a campaign departure rebuilds the pose from recorded
  inputs. A long relocation resets the mantle at the new animation.
  The solver never writes the host, damage, movement, journals or network
  commands. The visual transforms have no cross-platform bitwise guarantee.

## Scope and alternatives

This is a visual solver for two segmented models and a flat court. The
contacts are discrete. Fast or already overlapping parts can still clip,
and the guided recovery has no full-body collision solve. Separate fallen
Wardens do not collide with each other. Editing either physics asset
requires rebuilding the player. There is no continuous sweep, general
cloth mesh or hair simulation. Unsupported simulation blockers fail
explicitly. Movement and combat stay under the [host rules](bellback-collision.md).

A single get-up clip is straightforward to author but needs alignment to
each landing. Capturing the pose and solving the contacts procedurally
keeps the limbs close to their initial positions without a clip library.
The tradeoff is rig-specific dimensions and more poses to test. Compare
against authored clips again when more body types become available.

The authored spring remains useful for inexpensive shots. A general
[joint solver](https://rapier.rs/docs/user_guides/rust/joints/) would
bring a broader range of constraint and contact behavior. This
implementation keeps one asset compiler, explicit one-way coupling and
CPU inspection without another runtime dependency. The cost is maintaining
the contact code and checking every new shape and rig. No speed or
quality advantage over a general engine has been established. Revisit
the choice before increasing the actor count or supporting arbitrary rigs.

Design references include [pose snapshots](https://dev.epicgames.com/documentation/en-us/unreal-engine/animation-pose-snapshot-in-unreal-engine),
[rigid-body animation](https://dev.epicgames.com/documentation/en-us/unreal-engine/animation-blueprint-rigid-body-in-unreal-engine),
[secondary motion](https://dev.epicgames.com/documentation/en-us/unreal-engine/animation-blueprint-animdynamics-in-unreal-engine)
and [position-based rigid body dynamics](https://diglib.eg.org/items/114b20b0-8543-4c54-bd04-42ee60c71946).
The hard projections here do not implement a general compliant joint model.
