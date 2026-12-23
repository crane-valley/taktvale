# Warden knockdown and mantle physics

A Warden can lose the grip on the sabre, land on one shoulder and settle
against the court. During play the same character carries a suspended
mantle. Its hem follows motion, wind and nearby attack gusts. The
[compound asset](../viewer/bellback/examples/warden.physics.json) gives
the solver the masses, inertia, materials, shapes and joint limits.

## Reproduce a fall

Build the [native player](bellback-stage.md#make-a-take) and put
`taktvale-bellback` on the path. Run these commands from
[examples/knockdown](../viewer/bellback/examples/knockdown). Leave each
output directory absent before starting. The [brief](../viewer/bellback/examples/knockdown/brief.json)
uses a real damaging ripple and a recorded recovery. It never requests
a particular pose.

```sh
taktvale-bellback --brief brief.json --scene scene.json inspect landing
taktvale-bellback --brief brief.json --scene scene.json clip-plan fall.json
taktvale-bellback --brief brief.json --scene scene.json --wind breeze clip fall.json Fall
taktvale-bellback clip-check Fall
taktvale-bellback --brief brief.json --scene scene.json --wind calm clip mantle.json Still
taktvale-bellback --brief brief.json --scene scene.json --wind gale clip mantle.json Gust
taktvale-bellback --brief brief.json --scene scene.json watch landing
```

The first two commands and `clip-check` run without a GPU. On Windows x64
open each clip's `index.html` to step through the actual renders. Compare
the same frame in Still and Gust. The camera, inputs and fight agree. For
local attack wind alone select `--wind combat`.

| Boundary | What to check |
| --- | --- |
| 930 | The `mantle` shot follows the red traveler's shoulders from behind. |
| 1006–1007 | P1 passes from animation to free motion on the first down event. |
| 1052 | The `landing` shot shows the limbs, head and released blade. |
| 1060 | The `reverse` shot exposes the mantle, its attachment and the floor. |
| 1246–1247 | The last down tick gives way to the authoritative respawn. |

The [fall](../viewer/bellback/examples/knockdown/fall.json) spans 166
frames at 30 fps. The [mantle shot](../viewer/bellback/examples/knockdown/mantle.json)
spans 149 frames at 60 fps. With the Windows debug layer, run `verify reverse`
in place of `watch landing` to compare the GPU vertex stream against an
independent scalar evaluation. The check reports `soft_floor_vertices` and
redraws the readback to check the resulting pixels.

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

## Runtime boundary

* The [binding](../viewer/bellback/src/battle/physics/binding.rs) maps
  the segmented model to 12 bodies, 18 sphere or capsule shapes and 10
  joints. Each Warden owns an independent instance. The blade has no
  joint and follows the grip until release. Editing the asset currently
  requires rebuilding the player.
* One accepted tick advances the [Rust solver](../viewer/src/dynamics/mod.rs)
  by three 1/180 s substeps. Each pass projects parent-local rotation
  vector bounds, solves the coupled anchor axes and checks contacts in
  stable order for six sweeps. Resolve velocity, restitution and friction
  after projection. Angular bounds use the shortest rotation vector,
  in degrees per component in the asset. They are approximate under load.
* The rigid pass uses the court plane, self contact, joint collision
  exclusions and the posed [guardian](../action/src/hunt/bellback.physics.json).
  The mantle pass treats the wearer as kinematic. Wind cannot move a
  downed body through the cloak. The cloth channel uses a hinged hem
  capsule, a spring while standing and weighted vertex displacement.
  One volume supplies the render and the solver at the same tick.
  Only the physical mantle uses the soft floor in the final 4 cm.
  It preserves depth separation between the folded surface and trim.
* Body calculations use local double precision. Subtract the integer
  origin from posed obstacle endpoints in widened arithmetic before
  converting to metres. A placed expedition uses the same court frame,
  including when the world clock exceeds exact floating-point ticks.
* Rendering samples the last complete tick. A backward seek, a restored
  checkpoint or a campaign departure rebuilds the pose from recorded
  inputs. A respawn starts from the new animation without the old velocity.
  The solver never writes the host, damage, movement, journals or network
  commands. The visual transforms have no cross-platform bitwise guarantee.

## Scope and alternatives

This is a small visual solver for the segmented Warden and a flat arena.
It handles discrete contacts. Fast or deeply overlapping parts may still
penetrate. There is no collision between separate ragdolls, continuous
sweep, general cloth mesh, hair simulation, simulated boss skeleton or
blended get-up animation. Unsupported simulation blockers fail explicitly.
Existing movement and combat compounds remain under the
[host rules](bellback-collision.md).

The authored spring remains useful for inexpensive shots. A general
[joint solver](https://rapier.rs/docs/user_guides/rust/joints/) would
bring a broader range of constraint and contact behavior. This first
implementation keeps one asset compiler, explicit one-way coupling and
CPU inspection without another runtime dependency. The cost is maintaining
the contact code and checking every new shape and rig. No speed or
quality advantage over a general engine has been established. Revisit
the choice before increasing the actor count or supporting arbitrary rigs.

Design references include [rigid-body animation](https://dev.epicgames.com/documentation/en-us/unreal-engine/animation-blueprint-rigid-body-in-unreal-engine),
[secondary motion](https://dev.epicgames.com/documentation/en-us/unreal-engine/animation-blueprint-animdynamics-in-unreal-engine)
and [position-based rigid body dynamics](https://diglib.eg.org/items/114b20b0-8543-4c54-bd04-42ee60c71946).
The hard projections here do not implement a general compliant joint model.
