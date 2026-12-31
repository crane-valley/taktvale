# Compound collision contract

## Decision and scope

A rig is a reusable physics attachment for a stable model ID. An instance
supplies world-space bone poses and activation state. The mesh, animation
clips, textures and rendering API remain outside the library. A host can
compute a coarse authoritative pose before a presentation client adds
secondary motion. A shared asset does not grant cosmetic animation authority
over movement or hits.

This prototype targets reproducible CPU queries on Windows x64 and a
headless Linux host. The [existing controller](../../action/space/src/lib.rs)
supports static axis-aligned solids. Its units and axis order are retained.
Approximating an entire creature with one of those boxes would close the
passage beneath its body. Per-bone primitives preserve that passage.

[Physics bodies](https://dev.epicgames.com/documentation/en-us/unreal-engine/physics-bodies-in-unreal-engine)
and [constraints](https://dev.epicgames.com/documentation/en-us/unreal-engine/physics-constraints-in-unreal-engine)
are useful reference concepts. The 5.9 implementation review covered
aggregate shape ownership, kinematic bone updates, separate query filtering,
hierarchical bounds and swept collision. The code here uses independent
integer geometry and a sparse region index. It requires no engine SDK,
source, shader or asset from that reference.

[Rapier colliders](https://rapier.rs/docs/user_guides/rust/colliders/) would
pair with an existing dynamics solver. A general solver would offer more
joint behavior. The current task needs integer contact thresholds, a small
headless build, auditable candidate ordering and direct validation from
JSON. This implementation depends only on the serialization stack already
used by the action crate. It has no measured speed advantage over a general
solver. Revisit the choice with representative four-player workloads, memory
and p95/p99 step time before adopting dynamics. In particular, measure shape
reconstruction, memory churn in the ordered index, small-hull costs and
candidate counts. Compare a local BVH, contiguous arrays or cached immutable
shape data before using this prototype for dense crowds.

## Three kinds of identity

| Scope | Stability |
| --- | --- |
| Model, body and bone | Bind explicitly by ID. Mesh or LOD changes may retain the rig. Rebind a renamed bone and validate every pose. |
| Shape | A unique ID in a rig. The pair (instance, shape) identifies one contact target across all occupied regions. |
| Part | A gameplay tag shared by one or more shapes. The host decides how many admitted strikes one attack window may cause. |

All asset, bone and instance identifiers start with an ASCII lowercase
letter. Lowercase letters, digits, hyphens and underscores are allowed up
to 48 bytes. The CLI also accepts a digit, underscore or hyphen at the start
of a query label. Use version 1 in assets, poses and requests. Input documents
use strict fields and fixed integer units. The CLI rejects unknown fields,
duplicate object keys and repeated case IDs. Asset tables accept 1–64 bodies,
1–128 shapes in total, 1–64 materials and 1–64 parts.

## Shape and body data

- Each body has one distinct bone and at least one shape. A shape names
  a part and material. Its optional `center` and `rotation` are bone-local.
  A positive rotation uses right-handed XYZ axes, Y up. A quaternion stores
  signed integer XYZW components in ±32767. It may have any nonzero norm.
  Each rotation divides by the squared norm and rounds to the nearest
  coordinate, breaking ties away from zero. Apply the shape rotation,
  centre offset, bone rotation and world translation in that order.
  Rotation, at both levels, defaults to [0, 0, 0, 1]. Bake scale into the
  authored lengths.
- `sphere.radius`, `capsule.radius`, `capsule.half_length` and each
  `box.half_extents` component must be positive. A capsule extends along
  local Y and its half length excludes the caps. A convex core is the hull
  of 4–12 distinct noncoplanar points. Limits on local centre components,
  dimensions and hull point components are 16 m. A collapsed pose is rejected.
- `movement`, `damage`, `attack`, `cloth` and `ragdoll` each accept
  `ignore`, `overlap` or `block`. Missing channels are ignored. At least
  one must participate. A walk only stops for movement blockers.
- A part has a multiplier of 0–10000 per thousand and an optional positive
  `break_hp`. `Part::damage` scales one accepted hit, rounds down and
  saturates the remaining durability at zero. The caller owns durability,
  duplicate-hit policy and publication of broken part IDs on the next pose.
  A broken part removes all of its shapes. Disabling a shape removes only
  that shape. Neither operation creates debris or changes the visible mesh.
- A material has friction in 0–4000 per thousand and restitution in 0–1000
  per thousand. Mass is positive grams. Centre of mass uses bone-local
  coordinates. Positive principal moments use g·cm² and must satisfy the
  inertia triangle inequalities. They are capped at 2^53−1 to preserve
  exact JSON integers in common authoring tools. Enter the mass of the
  complete body once. Overlapping shapes never add mass automatically.
- Joint parent and child IDs form a forest. Each joint supplies two local
  anchors, lower and upper angle triples in ±180 degrees and optional
  adjacent-body collision permission. The inspector transforms both anchors
  so an author can detect gaps. The masses, material coefficients, angle
  limits and adjacent-body flag describe future dynamics. The library does
  not integrate forces, solve a ragdoll or simulate cloth.

## World coordinates and lifetime

The [room convention](../../docs/lantern-tor.md) sets the grid. This
prototype also targets the world conventions recorded at revision
`4ae3b35` in `docs/world-conventions.md`. A new actor faces −Z. The
example assets have local +Z fronts. Their poses describe actual bone
placements. Turn a +Z mount by π about Y once for a neutral actor facing
−Z. Keep the authored bone axes. For Bellback the adapter already maps
+Z to the recorded aim, so no second correction applies. Positive π/2
about +Y maps −Z to −X. The integer four-component rotation represents
the direction of a unit quaternion. Norm cancellation avoids a separate
floating-point normalization in the collision step.

One metre equals 4096 units. Absolute components span [−2^49, 2^49) in signed
64-bit integers. Split with Euclidean division into a signed 32-bit region
of 64 m and a local remainder in [0, 262144). `Position::world` rejects
noncanonical remainders. `Position::translated` takes a signed
`Displacement`, checks the sum and normalizes through the same address
rules. `relative_to` returns a displacement and can span opposite world
limits. At the JSON boundary positions, deltas and local offsets are XYZ
triples in grid units. Subtract an origin before converting to floating
point for presentation. All query decisions use integer arithmetic.

A pose has the model ID, each required bone exactly once in world space and
optional `disabled_shapes` and `broken_parts` lists. The caller supplies
bone transforms after hierarchy evaluation. Validating and compiling the
entire replacement before mutating the index preserves the previous
instance on failure. Remove old memberships before publishing the new ones.
Regions store stable keys in ordered sets. Empty regions are released.
Bounds are closed and a shape ending exactly on a region plane also occupies
the positive-side cell. A shape spans at most 64 m on any axis and occupies
at most eight cells. An instance can span more through separate shapes.
No dense storage is allocated between distant actors. Streaming and tick
scheduling belong to the host.

## Queries

An inspection request contains `pose`, optional `end_pose` and named
arrays of up to 64 `probes`, 64 `rays` and 16 `walks`. See the
[standing](examples/standing.json) and [moving](examples/whip.json)
examples. Empty lists are valid. Use a fresh request to change a pose.

### Close contact and displacement

A probe is a segment from `a` to `b`, a nonnegative `radius` up to 16 m,
a channel and optional translation `delta`. Equal endpoints give a ball.
Its swept bounds must fit 64 m on each axis. The static test compares the
distance between a swept point or segment core and a target core against
the sum of radii. A nonparallel translation sweeps a filled parallelogram.
Face crossings and containment cover the interiors. Endpoint, edge and
face projections cover the remaining closest features. For a small hull
all supporting triangles cover its boundary. Squared distances retain
the integer quotient and a nonzero-remainder bit. This suffices to compare
against an integer radius squared, including a sub-unit miss.

`distance_floor` is the minimum core separation rounded down. `tangent`
means exact equality to the radius sum. For a zero-radius line crossing
a solid the threshold is zero throughout the interior. Use `trace` for an
entry time. Distance to a core cannot measure how deep a point sits inside
a solid. A static probe returns all hits in key order.

A walk keeps its capsule upright. Radius is 1–32768 units. Height ranges
from the diameter to 16 m. Travel components and the horizontal escape
budget are bounded by 16 m. Initial overlap searches eight horizontal
directions, with ties preferring +X, −X, +Z, −Z, then the signed diagonals
++, +−, −+, −−. In each direction the overlapping convex blockers occupy
a contiguous interval starting at the origin. Binary search finds its
first clear lattice point. Exclude paths through other blockers. Take the
shortest remaining displacement. When none qualifies, return `trapped`
without moving. This policy checks eight rays. Other escape paths may exist.
The requested movement then sweeps X, Z and Y independently. An exact
tangent may slide. Search the monotone swept prefix, never just the final
position. Keep ground support, jumping, steps and crush damage in the host.

### Long rays

A finite zero-width ray accepts a displacement of up to 4096 m per component.
Integer plane traversal visits touched cells, including tied axes. Shared
keys are tested once. Plane clipping handles convex targets. For spheres
and capsules, endpoint projections and the common perpendicular determine
whether a prefix intersects. The earliest intersecting prefix is reported
in 2^24 bins. A bin spans at most one coordinate unit per axis. The point
is evaluated at the upper bound with displacement truncated toward zero.
Here `tick` is a dimensionless ray fraction in 2²⁴ steps and has no
connection to the simulation clock. Order by this fraction then (instance,
shape). `first_block` is an optional zero-based
index. Hits behind it remain available to the inspector.

### Moving bones

Supply a second pose to test the same probes against moving shapes.
`query` describes the initial frozen pose. `crossings` contains the
additional time-dependent result. Split at teleports, membership changes
and curves. Each moving shape's combined bounds and each relative straight
sweep core must fit 64 m per axis.

- `sweep` confirms intersection under relative translation.
- `sample` confirms contact with a moving capsule. Each ordered endpoint
  follows its own straight line between the poses. Recursive interval tests
  use the maximum endpoint speed and a rounding allowance. The limit is 127
  subdivisions per shape and probe, down to 1/16384 of the interval.
- `uncertain` preserves an unresolved interval. Request additional pose
  samples or let the host use its explicit fallback. Never pay damage from
  this status alone.

A rotating capsule's endpoint chords may differ from the true swept arc.
The sampler must provide intermediate keys for nonlinear paths. Rotating
boxes and convex hulls on a participating channel reject the transition
query. A raw pose can still query those orientations separately. This
contract does not establish continuous collision for arbitrary animated
triangle meshes.

## Live use

[The Bellback host](../../docs/bellback-collision.md) owns the rules 2 pose,
movement channel, arena and replay policy. Its data belongs to the simulation
and ships separately from the visual model. The laboratory uses the host's
WorldAnchor to compare local contacts against translated copies.

Still open are shared character-to-character blocking, continuous motion for
animated obstacles between ticks and dynamic simulation of material, inertia
and joint records. These need explicit crush recovery and replay policies.
Keep secondary motion out of the authoritative clock.
