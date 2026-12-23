# Bellback movement and replay

## Decision

Give the host a bone-bound compound obstacle. Player movement and attack
queries need different envelopes. A weapon must still reach the existing
crown and shell targets. A traveler needs room for a hat in front of a
moving jaw. A single enclosing box would close the gap beneath a larger
creature. Use the headless [compound library](../physics/compound/DESIGN.md)
and keep the same rigid-body samples on every host. Rendered gestures,
wind, skinning and camera choices have no authority over collision.

## Compatibility

The hunt script and expedition mission select movement through `rules`.
Rules 1 retain the old movement, helper decisions and transcripts. Rules 2
bind the Bellback movement asset and solver as part of the ruleset.
The script and mission identities already include that value. Keep the
serialized formats, existing attack windows, damage zones, input packets,
save structure and clock unchanged. An old consumer must reject a rules 2
mission. A new consumer must keep the original rules when loading a rules
1 journal. Do not rewrite recordings. Changes to the baked rig or movement
semantics require a new rules version. This is a tested Rust simulation
extension outside the scope of the existing combat proofs.

## Step order

1. Sample the boss after advancing its movement and cast. Pose the movement
   shapes in integer world units using the shell and crown at this local
   input tick. The actor's authored +Z faces the current target.
2. Apply the arena's existing motion and jump rules. Resolve any initial
   overlap with the updated pose and sweep the traveler's movement against
   the compound. Check the resulting feet against the arena, then commit
   the corrected position and vertical motion.
3. Evaluate the existing strikes at the resulting positions. Preserve
   player-to-player traversal and separate knockdown and reward rules.
   On error reject the tick before publishing a new hunt state.

The [movement asset](../action/src/hunt/bellback.physics.json) defines two
shell shapes and four head shapes. `face-clearance` reserves space for the
traveler's hat only on the movement channel. It cannot absorb a weapon hit.
The controller can escape by at most 4 m horizontally after a pose change,
then sweeps X, Z and Y in that order. It accepts tangency. Cache a posed
world only while the aim and both zone samples are unchanged. Rebuild it
from the simulation after a load. This is a discrete pose per tick.
The host does not yet sweep a rotating bone between two animation keys
or simulate joints, broken parts, hair or cloth. The native player can
use the same guardian's ragdoll and cloth channels as obstacles for
[Warden dynamics](bellback-dynamics.md). Those poses stay local to the client.

Under rules 2 Bellback can keep targeting the closest traveler at the
head as well as at the body. A helper within crown range can attack during
a cast even when the body centre is farther away. More crown hits now land
during the guide. Cold Signal uses 525 HP (previously 470) to keep the
second lowered-face sequence playable. This tuning belongs to the new
guide only. The normal mission still has 2,600 HP.

## Verification

Use the [collision laboratory](../tools/collision-lab/README.md) for the
original journal, its rules 2 replay with identical inputs and 470 HP, the
updated guide and translated world anchors. The old recording intersects
a chin, muzzle or skull volume on 68 boundaries. Both the fixed-input
trial and the current guide have zero standing movement overlaps.
The latter covers 1,428 traveler observations. A shorter fight has fewer
samples, so compare the same input prefix separately from the guide.

The native stage also checks the actual hat, mask, visor and jaw vertices.
Run from the repository root with the pinned toolchain.

```sh
cargo test --locked --manifest-path viewer/bellback/Cargo.toml --bin taktvale-bellback the_front_traveler -- --nocapture
```

On the frontal approach the test compares the foremost face vertex with
the rearmost hat or mask vertex along world +Z. It samples boundaries
1046–1101 and 1245–1257 with and without the authored guardian motion.
The smallest gap in these 138 poses was 0.053 m at 1257 with motion and
0.055 m without it. This bound covers those meshes and poses. It excludes
weapons, decorative whiskers, other angles and user-edited animations.
For a visual check, use the [stage](bellback-stage.md) to capture the
same boundary from a courtyard camera and a side camera. Hold the scene,
wind, journal commands and initial health fixed within each comparison.
An old save deliberately retains its original placement.
